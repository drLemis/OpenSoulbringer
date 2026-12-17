//! Parser for `obj.dat` item definitions and `iobjs.dat` model indices.
//!
//! `obj.dat` is a text table of 310 records in the retail game. Each normal
//! record has 130 whitespace tokens:
//!
//! ```text
//! START <type> <T2> <T3> <T4> <T5> <T6> <id> <icon> <model> ...
//!       ... <T120> <T121> <T122> ; ; ; <T126> <T127> <T128> END
//! ```
//!
//! Line 202 (`mscroll_firefly`) has 129 tokens and omits one zero-valued field
//! before the semicolon-separated effect fields. The parser records that
//! anomaly, inserts a zero placeholder at the missing max-stack position, and
//! preserves the raw 129-token line.
//!
//! Retail definitions populate three active buckets: type 1 (general items),
//! type 5 (weapons), and type 6 (armor/rings). The manager has eight buckets,
//! so the database keeps eight vectors for save-facing indices.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::inventory::error::InventoryError;

/// Item bucket numbers used by `obj.dat`.
pub const BUCKET_GENERAL: u8 = 1;
pub const BUCKET_WEAPON: u8 = 5;
pub const BUCKET_ARMOR: u8 = 6;

/// Number of manager buckets (`manager+0x08` count array).
pub const BUCKET_COUNT: usize = 8;

/// Reference to a definition inside a type bucket. This is the pair saved in
/// live item `+0x10` (bucket) and `+0x12` (index).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DefRef {
    pub bucket: u8,
    pub index: u16,
}

impl DefRef {
    pub const fn new(bucket: u8, index: u16) -> Self {
        Self { bucket, index }
    }
}

/// Active item category (the three buckets used by retail data).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemCategory {
    General,
    Weapon,
    Armor,
}

impl ItemCategory {
    pub fn from_bucket(bucket: u8) -> Option<Self> {
        match bucket {
            1 => Some(Self::General),
            5 => Some(Self::Weapon),
            6 => Some(Self::Armor),
            _ => None,
        }
    }

    pub const fn bucket(self) -> u8 {
        match self {
            Self::General => 1,
            Self::Weapon => 5,
            Self::Armor => 6,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Weapon => "weapon",
            Self::Armor => "armor",
        }
    }
}

/// Item class / cursor-sound class from token T6 (`+0x32` low byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ItemClass {
    None,
    KeyQuestWand,
    FoodHerbMushroom,
    MeleeWeapon,
    PotionScrollBomb,
    Bow,
    Other(u16),
}

impl ItemClass {
    pub fn from_raw(raw: u16) -> Self {
        match raw {
            0 => Self::None,
            1 => Self::KeyQuestWand,
            2 => Self::FoodHerbMushroom,
            3 => Self::MeleeWeapon,
            4 => Self::PotionScrollBomb,
            5 => Self::Bow,
            other => Self::Other(other),
        }
    }

    pub const fn raw(self) -> u16 {
        match self {
            Self::None => 0,
            Self::KeyQuestWand => 1,
            Self::FoodHerbMushroom => 2,
            Self::MeleeWeapon => 3,
            Self::PotionScrollBomb => 4,
            Self::Bow => 5,
            Self::Other(value) => value,
        }
    }
}

/// Body/equipment slot class from token T32 (`+0x53`).
///
/// The UI maps these values to internal equipment slot indices; see
/// `equipment_slots_for_body_slot` in `equipment.rs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodySlotClass {
    /// Not armor/accessory (weapons, general items, containers).
    None,
    /// Two ring slots (internal equipment slots 9 and 10).
    Ring,
    /// Off-hand slot (internal equipment slot 4); no retail definitions use it.
    Offhand,
    /// Unused class in retail data; follows a special drop/use path.
    Unused3,
    Gloves,
    Boots,
    Head,
    Cloak,
    Body,
    Legs,
    Arms,
    Other(u8),
}

impl BodySlotClass {
    pub fn from_raw(raw: u8) -> Self {
        match raw {
            0 => Self::None,
            1 => Self::Ring,
            2 => Self::Offhand,
            3 => Self::Unused3,
            4 => Self::Gloves,
            5 => Self::Boots,
            6 => Self::Head,
            7 => Self::Cloak,
            8 => Self::Body,
            9 => Self::Legs,
            10 => Self::Arms,
            other => Self::Other(other),
        }
    }

    pub const fn raw(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Ring => 1,
            Self::Offhand => 2,
            Self::Unused3 => 3,
            Self::Gloves => 4,
            Self::Boots => 5,
            Self::Head => 6,
            Self::Cloak => 7,
            Self::Body => 8,
            Self::Legs => 9,
            Self::Arms => 10,
            Self::Other(value) => value,
        }
    }
}

/// Ranged/ammo class from token T34 (`+0x56`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AmmoKind {
    None,
    Bow,
    Crossbow,
    Arrow,
    Bolt,
    Ebow,
    SpecialArrow,
    Other(u16),
}

impl AmmoKind {
    pub const fn from_raw(raw: u16) -> Self {
        match raw {
            0 => Self::None,
            1 => Self::Bow,
            2 => Self::Crossbow,
            3 => Self::Arrow,
            4 => Self::Bolt,
            5 => Self::Ebow,
            6 => Self::SpecialArrow,
            other => Self::Other(other),
        }
    }

    pub const fn raw(self) -> u16 {
        match self {
            Self::None => 0,
            Self::Bow => 1,
            Self::Crossbow => 2,
            Self::Arrow => 3,
            Self::Bolt => 4,
            Self::Ebow => 5,
            Self::SpecialArrow => 6,
            Self::Other(value) => value,
        }
    }
}

/// Packed definition flag field at `+0x70`.
///
/// Bits follow `ghidra/notes/items.md` section 2.4:
/// T12=0x1, T13=0x2, T15=0x8, T14=0x10, T16=0x4, T19..T25=0x20..0x800,
/// T29=0x1000 (container), T4=0x2000, T17 subtype one-hot 0x4000..0x80000,
/// T5=0x100000 (auto-identified).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ItemFlags(pub u32);

impl ItemFlags {
    pub const BIT_T12: u32 = 0x0000_0001;
    pub const BIT_T13: u32 = 0x0000_0002;
    pub const BIT_T16: u32 = 0x0000_0004;
    pub const BIT_T15: u32 = 0x0000_0008;
    pub const BIT_T14: u32 = 0x0000_0010;
    pub const BIT_T19: u32 = 0x0000_0020;
    pub const BIT_T20: u32 = 0x0000_0040;
    pub const BIT_T21: u32 = 0x0000_0080;
    pub const BIT_T22: u32 = 0x0000_0100;
    pub const BIT_T23: u32 = 0x0000_0200;
    pub const BIT_T24: u32 = 0x0000_0400;
    pub const BIT_T25: u32 = 0x0000_0800;
    pub const CONTAINER: u32 = 0x0000_1000;
    pub const BIT_T4: u32 = 0x0000_2000;
    pub const SUBTYPE_BASE: u32 = 0x0000_4000;
    pub const AUTO_IDENTIFIED: u32 = 0x0010_0000;

    pub const fn from_raw(raw: u32) -> Self {
        Self(raw)
    }

    pub const fn raw(self) -> u32 {
        self.0
    }

    pub const fn has(self, bit: u32) -> bool {
        self.0 & bit != 0
    }

    pub const fn is_container(self) -> bool {
        self.has(Self::CONTAINER)
    }

    pub const fn is_auto_identified(self) -> bool {
        self.has(Self::AUTO_IDENTIFIED)
    }

    pub const fn auto_identify_or_subtype_flag(self) -> bool {
        self.has(Self::BIT_T4)
    }

    /// T17 one-hot subtype index `0..=5` (sword/dagger/axe/blunt/spear-bow).
    pub const fn weapon_subtype(self) -> Option<u8> {
        let sub = self.0 & (0x000F_C000);
        if sub == 0 {
            return None;
        }
        let bit = sub.trailing_zeros();
        if bit >= 14 && bit <= 19 {
            Some((bit - 14) as u8)
        } else {
            None
        }
    }
}

/// Description of a tolerated line-format anomaly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseAnomaly {
    /// One token was missing; the parser inserted `inserted` at `token_index`
    /// in its working token vector while preserving `raw_tokens`.
    MissingToken {
        token_index: usize,
        field: &'static str,
        inserted: &'static str,
    },
}

/// One parsed `obj.dat` definition.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDef {
    pub bucket: u8,
    pub index: u16,
    pub category: ItemCategory,

    /// Token T7 (`+0x00`): object ID string.
    pub id: String,
    /// Token T8 (`+0x04`): 2D inventory icon name.
    pub icon: String,
    /// Token T9 (`+0x14`): 3D model filename without `.ob`.
    pub model: String,
    /// Token T2 (`+0x24`): identified display-name localization key.
    pub identified_name_key: String,
    /// Token T3 (`+0x2B`): unidentified display-name localization key.
    pub unidentified_name_key: String,
    /// Token T6 (`+0x32`): item class / cursor-sound class.
    pub class: ItemClass,
    /// Token T10 (`+0x34`): identified description key.
    pub identified_desc_key: String,
    /// Token T11 (`+0x3B`): unidentified description key.
    pub unidentified_desc_key: String,
    /// Token T18 (`+0x44`): base condition/durability.
    pub durability: i32,
    /// Token T26 (`+0x48`): weight.
    pub weight: i32,
    /// Token T27 (`+0x4C`): base value/price.
    pub value: i32,
    /// Token T28 (`+0x50`): max stack count.
    pub max_stack: u8,
    /// Token T30 (`+0x51` candidate): container max weight. The note lists a
    /// `u8` field, but retail tokens are 1, 500, and 1000, so the parser keeps
    /// the full `u16` value rather than truncating `sack`/`backpack`.
    pub container_max_weight: u16,
    /// Token T31 (`+0x52`): container slot capacity (25 in retail data).
    pub capacity: u8,
    /// Token T32 (`+0x53`): body/equip slot class.
    pub body_slot: BodySlotClass,
    /// Token T33 (`+0x54`): armor subtype/material class.
    pub armor_subtype: u8,
    /// Token T34 (`+0x56`): ranged/ammo class.
    pub ammo_class: u16,
    /// Token T35 (`+0x58`): unknown; nonzero only for `apple` (256).
    pub unknown_t35: u16,
    /// Token T36 (`+0x5C`): armor rating/defense.
    pub armor_rating: i32,
    /// Tokens T37..T39 (`+0x60..+0x68`): armor coefficients.
    pub armor_coeff: [f32; 3],
    /// Token T40 (`+0x6C`): charges/uses base.
    pub charges: u16,
    /// Packed flags at `+0x70`.
    pub flags: ItemFlags,
    /// Four 20-bit attribute/shop masks at `+0x74..+0x80`.
    pub masks: [u32; 4],
    /// Raw text of the three semicolon-delimited effect fields in encounter
    /// order (empty in retail data). Loader buffer order is field3/field1/field2
    /// at `+0x84..+0x86`.
    pub effect_lists_raw: [String; 3],
    /// Numeric values parsed from each raw effect field when present.
    pub effect_values: [Vec<u16>; 3],
    /// Count byte per effect field (0 in retail data).
    pub effect_counts: [u8; 3],
    /// Token T121 (`+0xE4`): unknown.
    pub unknown_t121: i32,
    /// Token T122 (`+0xE8`): unknown.
    pub unknown_t122: i32,
    /// Token T126 (`+0xEC`): unknown selector/class.
    pub unknown_t126: i32,
    /// Token T127 (`+0xF0`): unknown float.
    pub unknown_t127: f32,
    /// Token T128 (`+0xF4`): unknown float.
    pub unknown_t128: f32,

    /// `iobjs.dat` model index when a model table was attached.
    pub model_index: Option<u32>,
    /// 1-based source line number in `obj.dat`.
    pub line_number: usize,
    /// Number of whitespace tokens in the source line (130 normally, 129 for
    /// the known anomaly).
    pub token_count: usize,
    /// Raw source line without its line terminator.
    pub raw_line: String,
    /// Every source token in order, including `START`/`END`.
    pub raw_tokens: Vec<String>,
    /// Format anomaly recorded while parsing, if any.
    pub anomaly: Option<ParseAnomaly>,
}

impl ItemDef {
    pub const fn def_ref(&self) -> DefRef {
        DefRef {
            bucket: self.bucket,
            index: self.index,
        }
    }

    /// `IsMultiple` / `+0x50`: true when max stack is greater than one.
    pub const fn is_multiple(&self) -> bool {
        self.max_stack > 1
    }

    /// `IsContainer` / `+0x70 & 0x1000`.
    pub const fn is_container(&self) -> bool {
        self.flags.is_container()
    }

    /// Global/definition auto-identify bit (`T5` / `+0x100000`).
    pub const fn auto_identified(&self) -> bool {
        self.flags.is_auto_identified()
    }

    /// T17 one-hot subtype index `0..=5`.
    pub const fn weapon_subtype(&self) -> Option<u8> {
        self.flags.weapon_subtype()
    }

    /// T34 ammo class enum view.
    pub const fn ammo_kind(&self) -> AmmoKind {
        AmmoKind::from_raw(self.ammo_class)
    }

    /// Cursor/drop sound ID selected by class T6 (verified table in items.md).
    pub const fn cursor_sound(&self) -> Option<u16> {
        match self.class.raw() {
            1 => Some(0x1C3),
            2 => Some(0x1C1),
            3 => Some(0x1C2),
            4 => Some(0x1C5),
            5 => Some(0x1C6),
            _ => None,
        }
    }
}

/// Parsed `iobjs.dat` model filename table. Indices are 0-based.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IobjsTable {
    models: Vec<String>,
}

impl IobjsTable {
    pub fn parse_file(path: impl AsRef<Path>) -> Result<Self, InventoryError> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|error| InventoryError::io(path, &error))?;
        Self::parse_bytes(path, &bytes)
    }

    pub fn parse_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> Result<Self, InventoryError> {
        let path = path.as_ref();
        let text = std::str::from_utf8(bytes).map_err(|error| {
            InventoryError::parse(
                path.display().to_string(),
                1,
                format!("invalid UTF-8: {error}"),
            )
        })?;
        Self::parse_text(&path.display().to_string(), text)
    }

    pub fn parse_text(path: &str, text: &str) -> Result<Self, InventoryError> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let header = lines
            .next()
            .ok_or_else(|| InventoryError::parse(path, 1, "missing MODELS=<count> header"))?;
        let count_text = header.strip_prefix("MODELS=").ok_or_else(|| {
            InventoryError::parse(
                path,
                1,
                format!("expected MODELS=<count>, found {header:?}"),
            )
        })?;
        let expected: usize = count_text.parse().map_err(|_| {
            InventoryError::parse(path, 1, format!("invalid MODELS count {count_text:?}"))
        })?;
        let mut models = Vec::with_capacity(expected);
        for (offset, line) in lines.enumerate() {
            let line_number = offset + 2;
            if line.contains('=') {
                return Err(InventoryError::parse(
                    path,
                    line_number,
                    format!("unexpected directive in model list: {line:?}"),
                ));
            }
            models.push(line.to_owned());
        }
        if models.len() != expected {
            return Err(InventoryError::parse(
                path,
                expected + 2,
                format!(
                    "MODELS header declares {expected} entries but file has {}",
                    models.len()
                ),
            ));
        }
        Ok(Self { models })
    }

    pub fn len(&self) -> usize {
        self.models.len()
    }

    pub fn is_empty(&self) -> bool {
        self.models.is_empty()
    }

    pub fn models(&self) -> &[String] {
        &self.models
    }

    /// Find a model index case-insensitively. Both `"Apple"` and `"apple.ob"`
    /// match the stored `"apple.ob"` entry.
    pub fn find_model_index(&self, model_name: &str) -> Option<u32> {
        let wanted = model_name.trim();
        let wanted_stem = strip_ob_suffix(wanted);
        self.models
            .iter()
            .position(|entry| {
                entry.eq_ignore_ascii_case(wanted)
                    || strip_ob_suffix(entry).eq_ignore_ascii_case(wanted_stem)
            })
            .map(|index| index as u32)
    }
}

fn strip_ob_suffix(name: &str) -> &str {
    let bytes = name.as_bytes();
    if bytes.len() >= 3 && name[bytes.len() - 3..].eq_ignore_ascii_case(".ob") {
        &name[..bytes.len() - 3]
    } else {
        name
    }
}

/// Parsed `obj.dat` definition database with case-insensitive ID lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemDatabase {
    buckets: Vec<Vec<ItemDef>>,
    by_id: HashMap<String, DefRef>,
    models: IobjsTable,
}

impl ItemDatabase {
    /// Load `obj.dat` and `iobjs.dat` from a game root (root/data/*.dat) or a
    /// data directory directly.
    pub fn load(root: impl AsRef<Path>) -> Result<Self, InventoryError> {
        let root = root.as_ref();
        let obj_path = find_data_file(root, "obj.dat").ok_or_else(|| InventoryError::Io {
            path: root.join("data").join("obj.dat").display().to_string(),
            message: "obj.dat not found under game root or data directory".to_owned(),
        })?;
        let iobjs_path = find_data_file(root, "iobjs.dat").ok_or_else(|| InventoryError::Io {
            path: root.join("data").join("iobjs.dat").display().to_string(),
            message: "iobjs.dat not found under game root or data directory".to_owned(),
        })?;
        let bytes = fs::read(&obj_path).map_err(|error| InventoryError::io(&obj_path, &error))?;
        let mut db = Self::parse_obj_bytes(&obj_path, &bytes)?;
        let iobjs = IobjsTable::parse_file(&iobjs_path)?;
        db.attach_models(iobjs);
        Ok(db)
    }

    pub fn parse_obj_file(path: impl AsRef<Path>) -> Result<Self, InventoryError> {
        let path = path.as_ref();
        let bytes = fs::read(path).map_err(|error| InventoryError::io(path, &error))?;
        Self::parse_obj_bytes(path, &bytes)
    }

    pub fn parse_obj_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> Result<Self, InventoryError> {
        let path = path.as_ref();
        let path_string = path.display().to_string();
        let text = std::str::from_utf8(bytes).map_err(|error| {
            InventoryError::parse(path_string.clone(), 1, format!("invalid UTF-8: {error}"))
        })?;
        Self::parse_obj_text(&path_string, text)
    }

    pub fn parse_obj_str(text: &str) -> Result<Self, InventoryError> {
        Self::parse_obj_text("<memory>", text)
    }

    pub fn parse_obj_text(path: &str, text: &str) -> Result<Self, InventoryError> {
        let mut buckets: Vec<Vec<ItemDef>> = (0..BUCKET_COUNT).map(|_| Vec::new()).collect();
        let mut by_id: HashMap<String, DefRef> = HashMap::new();

        for (line_index, line) in text.lines().enumerate() {
            let line_number = line_index + 1;
            if line.trim().is_empty() {
                continue;
            }
            let mut def = parse_obj_line(line, line_number, path)?;
            let bucket_index = def.bucket as usize;
            let index = buckets[bucket_index].len();
            let index_u16 = u16::try_from(index).map_err(|_| {
                InventoryError::parse(
                    path,
                    line_number,
                    format!("bucket {} has too many definitions", def.bucket),
                )
            })?;
            def.index = index_u16;
            let def_ref = def.def_ref();
            let key = def.id.to_ascii_lowercase();
            if by_id.insert(key, def_ref).is_some() {
                return Err(InventoryError::DuplicateDefinition {
                    id: def.id.clone(),
                    line: line_number,
                });
            }
            buckets[bucket_index].push(def);
        }

        Ok(Self {
            buckets,
            by_id,
            models: IobjsTable::default(),
        })
    }

    pub fn attach_models(&mut self, models: IobjsTable) {
        for bucket in &mut self.buckets {
            for def in bucket {
                def.model_index = models.find_model_index(&def.model);
            }
        }
        self.models = models;
    }

    pub fn models(&self) -> &IobjsTable {
        &self.models
    }

    pub fn set_model_index(
        &mut self,
        def_ref: DefRef,
        model_index: Option<u32>,
    ) -> Result<(), InventoryError> {
        let def = self.get_mut(def_ref).ok_or(InventoryError::UnknownDefRef {
            bucket: def_ref.bucket,
            index: def_ref.index,
        })?;
        def.model_index = model_index;
        Ok(())
    }

    pub fn get_mut(&mut self, def_ref: DefRef) -> Option<&mut ItemDef> {
        self.buckets
            .get_mut(def_ref.bucket as usize)?
            .get_mut(def_ref.index as usize)
    }

    pub fn defs(&self, bucket: u8) -> &[ItemDef] {
        self.buckets
            .get(bucket as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn bucket_counts(&self) -> [usize; BUCKET_COUNT] {
        let mut counts = [0usize; BUCKET_COUNT];
        for (bucket, defs) in self.buckets.iter().enumerate() {
            counts[bucket] = defs.len();
        }
        counts
    }

    pub fn total_count(&self) -> usize {
        self.buckets.iter().map(Vec::len).sum()
    }

    pub fn all_defs(&self) -> impl Iterator<Item = &ItemDef> {
        self.buckets.iter().flat_map(|bucket| bucket.iter())
    }

    pub fn get(&self, def_ref: DefRef) -> Option<&ItemDef> {
        self.buckets
            .get(def_ref.bucket as usize)?
            .get(def_ref.index as usize)
    }

    pub fn require(&self, def_ref: DefRef) -> Result<&ItemDef, InventoryError> {
        self.get(def_ref).ok_or(InventoryError::UnknownDefRef {
            bucket: def_ref.bucket,
            index: def_ref.index,
        })
    }

    pub fn find(&self, object_id: &str) -> Option<&ItemDef> {
        let def_ref = self.find_ref(object_id)?;
        self.get(def_ref)
    }

    pub fn find_ref(&self, object_id: &str) -> Option<DefRef> {
        self.by_id.get(&object_id.to_ascii_lowercase()).copied()
    }

    pub fn resolve(&self, object_id: &str) -> Result<&ItemDef, InventoryError> {
        self.find(object_id)
            .ok_or_else(|| InventoryError::UnknownDefinition {
                id: object_id.to_owned(),
            })
    }

    pub fn resolve_ref(&self, object_id: &str) -> Result<DefRef, InventoryError> {
        self.find_ref(object_id)
            .ok_or_else(|| InventoryError::UnknownDefinition {
                id: object_id.to_owned(),
            })
    }

    /// Cached-ID lookup for the special `gold` definition (type 1 bucket).
    pub fn gold_ref(&self) -> Option<DefRef> {
        self.find_ref("gold")
    }

    pub fn is_gold_ref(&self, def_ref: DefRef) -> bool {
        self.gold_ref() == Some(def_ref)
    }
}

fn find_data_file(root: &Path, file: &str) -> Option<PathBuf> {
    let direct = root.join(file);
    if direct.is_file() {
        return Some(direct);
    }
    let nested = root.join("data").join(file);
    if nested.is_file() {
        return Some(nested);
    }
    None
}

fn parse_obj_line(line: &str, line_number: usize, path: &str) -> Result<ItemDef, InventoryError> {
    let raw_tokens: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    let token_count = raw_tokens.len();
    if token_count == 0 {
        return Err(InventoryError::parse(path, line_number, "empty record"));
    }

    let anomaly;
    let working_storage;
    let tokens: &[String] = if token_count == 130 {
        if raw_tokens.first().map(String::as_str) != Some("START")
            || raw_tokens.last().map(String::as_str) != Some("END")
        {
            return Err(InventoryError::parse(
                path,
                line_number,
                "record must start with START and end with END",
            ));
        }
        anomaly = None;
        &raw_tokens
    } else if token_count == 129 {
        if raw_tokens.first().map(String::as_str) != Some("START")
            || raw_tokens.last().map(String::as_str) != Some("END")
        {
            return Err(InventoryError::parse(
                path,
                line_number,
                "record must start with START and end with END",
            ));
        }
        // The known retail anomaly (mscroll_firefly) omits the max-stack token
        // between value (T27) and the container max-weight token (T30).
        // Insert a zero placeholder at token index 28 in a working copy.
        let mut fixed = Vec::with_capacity(130);
        fixed.extend_from_slice(&raw_tokens[..28]);
        fixed.push("0".to_owned());
        fixed.extend_from_slice(&raw_tokens[28..]);
        anomaly = Some(ParseAnomaly::MissingToken {
            token_index: 28,
            field: "max_stack",
            inserted: "0",
        });
        working_storage = fixed;
        &working_storage
    } else {
        return Err(InventoryError::parse(
            path,
            line_number,
            format!("expected 130 tokens (or 129 for the known anomaly), found {token_count}"),
        ));
    };

    if !tokens[123].contains(';') || !tokens[124].contains(';') || !tokens[125].contains(';') {
        return Err(InventoryError::parse(
            path,
            line_number,
            "expected three semicolon effect fields at tokens 123..125",
        ));
    }

    let item_type = parse_u8(tokens, 1, path, line_number, "type")?;
    let category =
        ItemCategory::from_bucket(item_type).ok_or(InventoryError::UnsupportedItemType {
            line: line_number,
            item_type,
        })?;

    let id = tokens[7].clone();
    if id.is_empty() || id == ";" {
        return Err(InventoryError::parse(path, line_number, "empty item ID"));
    }

    let class_raw = parse_u16(tokens, 6, path, line_number, "class T6")?;
    let body_slot_raw = parse_u8(tokens, 32, path, line_number, "body slot T32")?;
    let ammo_class = parse_u16(tokens, 34, path, line_number, "ammo class T34")?;
    let unknown_t35 = parse_u16(tokens, 35, path, line_number, "unknown T35")?;

    let flag_token = |index: usize, name: &str| -> Result<bool, InventoryError> {
        Ok(parse_i32(tokens, index, path, line_number, name)? != 0)
    };
    let mut flags_raw = 0u32;
    if flag_token(4, "flag T4")? {
        flags_raw |= ItemFlags::BIT_T4;
    }
    if flag_token(5, "flag T5")? {
        flags_raw |= ItemFlags::AUTO_IDENTIFIED;
    }
    if flag_token(12, "flag T12")? {
        flags_raw |= ItemFlags::BIT_T12;
    }
    if flag_token(13, "flag T13")? {
        flags_raw |= ItemFlags::BIT_T13;
    }
    if flag_token(14, "flag T14")? {
        flags_raw |= ItemFlags::BIT_T14;
    }
    if flag_token(15, "flag T15")? {
        flags_raw |= ItemFlags::BIT_T15;
    }
    if flag_token(16, "flag T16")? {
        flags_raw |= ItemFlags::BIT_T16;
    }
    let subtype_raw = parse_u8(tokens, 17, path, line_number, "weapon subtype T17")?;
    if subtype_raw <= 5 {
        flags_raw |= ItemFlags::SUBTYPE_BASE << subtype_raw;
    }
    if flag_token(19, "flag T19")? {
        flags_raw |= ItemFlags::BIT_T19;
    }
    if flag_token(20, "flag T20")? {
        flags_raw |= ItemFlags::BIT_T20;
    }
    if flag_token(21, "flag T21")? {
        flags_raw |= ItemFlags::BIT_T21;
    }
    if flag_token(22, "flag T22")? {
        flags_raw |= ItemFlags::BIT_T22;
    }
    if flag_token(23, "flag T23")? {
        flags_raw |= ItemFlags::BIT_T23;
    }
    if flag_token(24, "flag T24")? {
        flags_raw |= ItemFlags::BIT_T24;
    }
    if flag_token(25, "flag T25")? {
        flags_raw |= ItemFlags::BIT_T25;
    }
    if flag_token(29, "flag T29")? {
        flags_raw |= ItemFlags::CONTAINER;
    }

    let mut masks = [0u32; 4];
    for bit in 0..20 {
        for (mask_index, mask) in masks.iter_mut().enumerate() {
            let token_index = 41 + bit * 4 + mask_index;
            let token_name = format!("mask token {}", token_index);
            if parse_i32(tokens, token_index, path, line_number, &token_name)? != 0 {
                *mask |= 1u32 << bit;
            }
        }
    }

    let mut effect_lists_raw: [String; 3] = [String::new(), String::new(), String::new()];
    let mut effect_values: [Vec<u16>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut effect_counts = [0u8; 3];
    for (field, token_index) in (123..=125).enumerate() {
        let token = &tokens[token_index];
        let content = token.split(';').next().unwrap_or("").trim().to_owned();
        if !content.is_empty() {
            let values = parse_effect_list(&content);
            if values.len() > 15 {
                return Err(InventoryError::parse(
                    path,
                    line_number,
                    format!("effect field {} has more than 15 values", field + 1),
                ));
            }
            effect_counts[field] = values.len() as u8;
            effect_values[field] = values;
        }
        effect_lists_raw[field] = content;
    }

    let armor_rating = parse_i32(tokens, 36, path, line_number, "armor rating T36")?;
    let armor_coeff = [
        parse_f32(tokens, 37, path, line_number, "armor coefficient T37")?,
        parse_f32(tokens, 38, path, line_number, "armor coefficient T38")?,
        parse_f32(tokens, 39, path, line_number, "armor coefficient T39")?,
    ];

    Ok(ItemDef {
        bucket: item_type,
        index: 0,
        category,
        id,
        icon: tokens[8].clone(),
        model: tokens[9].clone(),
        identified_name_key: tokens[2].clone(),
        unidentified_name_key: tokens[3].clone(),
        class: ItemClass::from_raw(class_raw),
        identified_desc_key: tokens[10].clone(),
        unidentified_desc_key: tokens[11].clone(),
        durability: parse_i32(tokens, 18, path, line_number, "durability T18")?,
        weight: parse_i32(tokens, 26, path, line_number, "weight T26")?,
        value: parse_i32(tokens, 27, path, line_number, "value T27")?,
        max_stack: parse_u8(tokens, 28, path, line_number, "max stack T28")?,
        container_max_weight: parse_u16(tokens, 30, path, line_number, "container max weight T30")?,
        capacity: parse_u8(tokens, 31, path, line_number, "container capacity T31")?,
        body_slot: BodySlotClass::from_raw(body_slot_raw),
        armor_subtype: parse_u8(tokens, 33, path, line_number, "armor subtype T33")?,
        ammo_class,
        unknown_t35,
        armor_rating,
        armor_coeff,
        charges: parse_u16(tokens, 40, path, line_number, "charges T40")?,
        flags: ItemFlags::from_raw(flags_raw),
        masks,
        effect_lists_raw,
        effect_values,
        effect_counts,
        unknown_t121: parse_i32(tokens, 121, path, line_number, "unknown T121")?,
        unknown_t122: parse_i32(tokens, 122, path, line_number, "unknown T122")?,
        unknown_t126: parse_i32(tokens, 126, path, line_number, "unknown T126")?,
        unknown_t127: parse_f32(tokens, 127, path, line_number, "unknown T127")?,
        unknown_t128: parse_f32(tokens, 128, path, line_number, "unknown T128")?,
        model_index: None,
        line_number,
        token_count,
        raw_line: line.to_owned(),
        raw_tokens,
        anomaly,
    })
}

fn parse_effect_list(content: &str) -> Vec<u16> {
    let mut values = Vec::new();
    for part in content.split(|ch: char| ch == ',' || ch == ' ' || ch == '\t') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Ok(value) = part.parse::<u16>() else {
            return Vec::new();
        };
        values.push(value);
    }
    values
}

fn parse_u8(
    tokens: &[String],
    index: usize,
    path: &str,
    line: usize,
    field: &str,
) -> Result<u8, InventoryError> {
    let token = tokens.get(index).ok_or_else(|| {
        InventoryError::parse(path, line, format!("missing token {index} ({field})"))
    })?;
    token.parse::<u8>().map_err(|_| {
        InventoryError::parse(
            path,
            line,
            format!("invalid {field} at token {index}: {token:?}"),
        )
    })
}

fn parse_u16(
    tokens: &[String],
    index: usize,
    path: &str,
    line: usize,
    field: &str,
) -> Result<u16, InventoryError> {
    let token = tokens.get(index).ok_or_else(|| {
        InventoryError::parse(path, line, format!("missing token {index} ({field})"))
    })?;
    token.parse::<u16>().map_err(|_| {
        InventoryError::parse(
            path,
            line,
            format!("invalid {field} at token {index}: {token:?}"),
        )
    })
}

fn parse_i32(
    tokens: &[String],
    index: usize,
    path: &str,
    line: usize,
    field: &str,
) -> Result<i32, InventoryError> {
    let token = tokens.get(index).ok_or_else(|| {
        InventoryError::parse(path, line, format!("missing token {index} ({field})"))
    })?;
    token.parse::<i32>().map_err(|_| {
        InventoryError::parse(
            path,
            line,
            format!("invalid {field} at token {index}: {token:?}"),
        )
    })
}

fn parse_f32(
    tokens: &[String],
    index: usize,
    path: &str,
    line: usize,
    field: &str,
) -> Result<f32, InventoryError> {
    let token = tokens.get(index).ok_or_else(|| {
        InventoryError::parse(path, line, format!("missing token {index} ({field})"))
    })?;
    let value = token.parse::<f32>().map_err(|_| {
        InventoryError::parse(
            path,
            line,
            format!("invalid {field} at token {index}: {token:?}"),
        )
    })?;
    if !value.is_finite() {
        return Err(InventoryError::parse(
            path,
            line,
            format!("non-finite {field} at token {index}: {token:?}"),
        ));
    }
    Ok(value)
}
