//! Character model and save-record conversion.

use super::bytes::{
    RawBytes, copy_fixed, read_u16, read_u32, write_cstr, write_f32, write_i16, write_i32,
    write_u16, write_u32,
};
use super::error::EntityError;
use super::ids::{CharacterId, ObjectId, WorldPosition};
use super::save::{
    BACKPACK_SLOT_COUNT, CHARACTER_RECORD_SIZE, CharacterSaveRecord, EXTRA_REF_COUNT,
    HELD_SLOT_COUNT, SaveIndex,
};

/// Default maximum HP for a synthetic character definition.
pub const DEFAULT_CHARACTER_MAX_HP: i16 = 100;
/// Default inventory slot count (`+0x164`).
pub const DEFAULT_INVENTORY_CAPACITY: u8 = 25;

/// EP/level threshold table at `0x006b8410` (41 entries for levels `0..=40`).
pub const EP_LEVEL_THRESHOLDS: [u32; 41] = [
    0, 75, 150, 250, 400, 600, 1000, 1500, 2000, 2500, 3000, 4000, 5000, 6000, 7500, 9000, 11000,
    13000, 15000, 17000, 20000, 25000, 30000, 35000, 40000, 45000, 50000, 55000, 60000, 65000,
    75000, 85000, 95000, 110000, 130000, 150000, 170000, 190000, 210000, 230000, 250000,
];

/// Added threshold for each level above 40 (`AwardEP` loop from `level` down
/// to `41`, adding `1,000,000` per iteration).
pub const EP_HIGH_LEVEL_THRESHOLD_STEP: u64 = 1_000_000;

/// Global skill/stat point increment at `DAT_006b84b4` per level gained.
pub const EP_LEVEL_UP_POINTS: u32 = 6;

/// Raw `Character::stats` indices for the five manual character statistics in
/// `CharacterStat::ALL` order: Combat, Strength, Speed, Magic, Health.
///
/// The mapping uses the verified ring/stat offsets: Strength `+0x22`
/// (`stats[5]`), Speed `+0x24` (`stats[6]`), Health `+0x26` (`stats[7]`),
/// Combat `+0x28` (`stats[8]`), and Magic/mind `+0x2a` (`stats[9]`). The
/// original advancement-point formula for derived HP/mana and defense is still
/// open; spending points updates these live stat fields.
pub const CHARACTER_PANEL_STAT_SLOTS: [usize; 5] = [8, 5, 6, 9, 7];

/// Highest attainable character level (manual printed page 16).
pub const MAX_CHARACTER_LEVEL: u8 = 41;

/// Threshold needed to advance from `level` to `level + 1`.
///
/// Levels `0..=40` read [`EP_LEVEL_THRESHOLDS`]; the helper retains the
/// extrapolated formula above 40 for raw table callers (`level 41` needs
/// `1,250,000`), but [`Character::award_ep`] never advances past
/// [`MAX_CHARACTER_LEVEL`].
pub fn ep_level_threshold(level: u8) -> u64 {
    let level = u32::from(level);
    if level <= 40 {
        u64::from(EP_LEVEL_THRESHOLDS[level as usize])
    } else {
        u64::from(EP_LEVEL_THRESHOLDS[40]) + EP_HIGH_LEVEL_THRESHOLD_STEP * u64::from(level - 40)
    }
}

/// Actor-model state attached to a character (`0x44`-byte record at `+0xAC`).
#[derive(Debug, Clone, PartialEq)]
pub struct ActorModelState {
    /// Unknown prefix bytes at `+0x00..+0x08`.
    pub raw_prefix: [u8; 8],
    /// Index of the owning character in the runtime array (`+0x0C`).
    pub owner_index: Option<u16>,
    /// Scale candidate (`+0x18`), initial `1.0`.
    pub scale: f32,
    /// Bounds candidates (`+0x1C`, `+0x20`, `+0x24`), initial `1.0`.
    pub bounds: [f32; 3],
    /// Word at `+0x28`.
    pub word_28: u32,
    /// Word at `+0x2C`.
    pub word_2c: u32,
    /// Model/profile definition name (pointer at `+0x30`).
    pub profile_name: String,
    /// Count from the model/profile definition (`+0x04`).
    pub profile_count: u32,
    /// Template zero array (`+0x34`).
    pub template_zeros: Vec<u32>,
    /// Template one array (`+0x38`), saved in the P record trailer.
    pub template_ones: Vec<u32>,
    /// Random seed value (`+0x3C`), saved in the P record trailer.
    pub random_value: u32,
    /// Word at `+0x40`, saved in the P record trailer.
    pub word_40: u32,
}

impl Default for ActorModelState {
    fn default() -> Self {
        Self {
            raw_prefix: [0; 8],
            owner_index: None,
            scale: 1.0,
            bounds: [1.0; 3],
            word_28: 0,
            word_2c: 0,
            profile_name: String::new(),
            profile_count: 0,
            template_zeros: Vec::new(),
            template_ones: Vec::new(),
            random_value: 0,
            word_40: 0,
        }
    }
}

/// High-level AI behavior hook for a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AiBehaviorMode {
    #[default]
    Idle,
    Scripted,
    Wander,
    Follow,
    Engage,
}

/// Walk-mode hook used by `SetWalkType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WalkMode {
    #[default]
    Default,
    Walk,
    Run,
    Other(i32),
}

/// Script-set good/bad alignment for a character (`SetGoodBad`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Alignment {
    Good,
    Bad,
    Neutral,
}

impl Alignment {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Good => "good",
            Self::Bad => "bad",
            Self::Neutral => "neutral",
        }
    }

    pub fn parse(token: &str) -> Option<Self> {
        let lower = token.trim().to_ascii_lowercase();
        match lower.as_str() {
            "good" | "friendly" | "peaceful" => Some(Self::Good),
            "bad" | "hostile" => Some(Self::Bad),
            "neutral" | "none" | "#" => Some(Self::Neutral),
            _ => None,
        }
    }
}

/// Actor/AI state separate from the serialized character record.
///
/// The original game stores these values inside the engine actor object behind
/// `DAT_0357E1B4`. Phase 4.3 and Phase 4.4 extend these hooks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterAiState {
    /// Current behavior mode.
    pub behavior: AiBehaviorMode,
    /// Freeze flag set by `FreezeC` and cleared by `UnFreezeC`.
    pub frozen: bool,
    /// Hit-test permission set by `CanBeHit` / `CannotBeHit`.
    pub can_be_hit: bool,
    /// Lock flag set by `Lock` / `UnLock`.
    pub locked: bool,
    /// Walk mode set by `SetWalkType`.
    pub walk_mode: WalkMode,
    /// Engage or face target character.
    pub target: Option<CharacterId>,
    /// Current scripted movement target.
    pub movement_target: Option<WorldPosition>,
    /// Animation or capture state name.
    pub animation: Option<String>,
    /// Alignment set by `SetGoodBad`.
    pub alignment: Option<Alignment>,
}

impl Default for CharacterAiState {
    fn default() -> Self {
        Self {
            behavior: AiBehaviorMode::Idle,
            frozen: false,
            can_be_hit: true,
            locked: false,
            walk_mode: WalkMode::Default,
            target: None,
            movement_target: None,
            animation: None,
            alignment: None,
        }
    }
}

/// Character definition registered by `AddCharacter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterDefinition {
    /// Script ID, for example `P`, `ALLIS`, or `ER_BRIG_2`.
    pub script_id: String,
    /// Model/profile name passed to `AddCharacter`.
    pub profile: String,
    /// Optional model index from the profile definition.
    pub model_index: Option<u32>,
    /// Opaque profile data from the original definition node (`+0x18`).
    pub profile_data: String,
    /// Default maximum HP when `PlaceC` spawns from this definition.
    pub default_max_hp: i16,
    /// Default HP when `PlaceC` spawns from this definition.
    pub default_hp: i16,
    /// Default EP value.
    pub default_ep: u32,
    /// Default character flags (`+0x38`).
    pub default_flags: u32,
    /// Template good/bad field `+0x18` written by `SetGoodBad`: `1` for good,
    /// `0` for bad. This is distinct from the cinfo profile relation at
    /// `+0x20`.
    pub good_bad: i32,
}

impl CharacterDefinition {
    /// Create a definition with the synthetic default stats.
    pub fn new(script_id: impl Into<String>, profile: impl Into<String>) -> Self {
        Self {
            script_id: script_id.into(),
            profile: profile.into(),
            model_index: None,
            profile_data: String::new(),
            default_max_hp: DEFAULT_CHARACTER_MAX_HP,
            default_hp: DEFAULT_CHARACTER_MAX_HP,
            default_ep: 0,
            default_flags: 0x101,
            good_bad: 0,
        }
    }
}

/// Pending character template used by `PlaceC` when no active character exists.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingCharacter {
    /// Script ID.
    pub script_id: String,
    /// Model/profile name.
    pub profile: String,
    /// Model index.
    pub model_index: Option<u32>,
    /// Max HP.
    pub max_hp: i16,
    /// Current HP.
    pub hp: i16,
    /// EP value.
    pub ep: u32,
    /// Gold value.
    pub gold: u32,
    /// Character flags.
    pub flags: u32,
    /// Stat block.
    pub stats: [u16; 10],
    /// Profile floats.
    pub profile_floats: [f32; 25],
    /// Actor-model state.
    pub actor_model: ActorModelState,
    /// Initial facing angle in radians.
    pub facing: f32,
    /// `mcap` placement flag.
    pub mcap: bool,
}

impl PendingCharacter {
    /// Create a pending template from a script ID and profile.
    pub fn new(script_id: impl Into<String>, profile: impl Into<String>) -> Self {
        Self {
            script_id: script_id.into(),
            profile: profile.into(),
            model_index: None,
            max_hp: DEFAULT_CHARACTER_MAX_HP,
            hp: DEFAULT_CHARACTER_MAX_HP,
            ep: 0,
            gold: 0,
            flags: 0x101,
            stats: [0; 10],
            profile_floats: [0.0; 25],
            actor_model: ActorModelState::default(),
            facing: 0.0,
            mcap: false,
        }
    }
}

/// Parameters for spawning an active character.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSpawn {
    /// Script ID.
    pub script_id: String,
    /// Model/profile name.
    pub profile: String,
    /// Optional model index.
    pub model_index: Option<u32>,
    /// World position.
    pub position: WorldPosition,
    /// Facing angle in radians.
    pub facing: f32,
    /// Actor-model state.
    pub actor_model: ActorModelState,
    /// Opaque engine actor handle (`+0xB0`).
    pub actor_handle: Option<u32>,
    /// Current HP (`+0x2C`).
    pub hp: i16,
    /// Maximum HP (`+0x2E`).
    pub max_hp: i16,
    /// Secondary stat pair (`+0x30`).
    pub secondary: [i16; 2],
    /// EP value (`+0x34`).
    pub ep: u32,
    /// Gold value (`+0xA4`).
    pub gold: u32,
    /// Character flag word (`+0x38`).
    pub flags: u32,
    /// Stat block (`+0x18`).
    pub stats: [u16; 10],
    /// Unknown word at `+0x3C`.
    pub unknown_3c: u32,
    /// Profile/rate floats (`+0x40`).
    pub profile_floats: [f32; 25],
    /// Unknown word at `+0xA8`.
    pub unknown_a8: u32,
    /// Opaque tail `+0xB4..+0x100` (76 bytes).
    pub raw_tail_b4: [u8; 0x4C],
    /// Inventory slot capacity (`+0x164`).
    pub inventory_capacity: u8,
    /// Backpack/object references (`+0x100`).
    pub backpack: [Option<ObjectId>; BACKPACK_SLOT_COUNT],
    /// Unknown bytes `+0x165..+0x174` (15 bytes).
    pub raw_unknown_165: [u8; 15],
    /// Held/equipment object references (`+0x174`, `+0x178`, `+0x17C`).
    pub held: [Option<ObjectId>; HELD_SLOT_COUNT],
    /// Extra object references (`+0x180..+0x1CC`).
    pub extra_refs: [Option<ObjectId>; EXTRA_REF_COUNT],
    /// Optional serial ID. The store assigns one when this is `None`.
    pub serial_id: Option<u32>,
    /// Visibility flag.
    pub visible: bool,
    /// `mcap` placement flag from the four-token `PlaceC` form.
    pub mcap: bool,
    /// AI/actor state hooks.
    pub ai: CharacterAiState,
    /// Optional raw `0x1D0`-byte record template. Unknown blocks come from
    /// this template when it is present.
    pub raw_record: Option<Vec<u8>>,
}

impl Default for CharacterSpawn {
    fn default() -> Self {
        Self {
            script_id: String::new(),
            profile: String::new(),
            model_index: None,
            position: WorldPosition::default(),
            facing: 0.0,
            actor_model: ActorModelState::default(),
            actor_handle: None,
            hp: DEFAULT_CHARACTER_MAX_HP,
            max_hp: DEFAULT_CHARACTER_MAX_HP,
            secondary: [0; 2],
            ep: 0,
            gold: 0,
            flags: 0x101,
            stats: [0; 10],
            unknown_3c: 0,
            profile_floats: [0.0; 25],
            unknown_a8: 0,
            raw_tail_b4: [0; 0x4C],
            inventory_capacity: DEFAULT_INVENTORY_CAPACITY,
            backpack: [None; BACKPACK_SLOT_COUNT],
            raw_unknown_165: [0; 15],
            held: [None; HELD_SLOT_COUNT],
            extra_refs: [None; EXTRA_REF_COUNT],
            serial_id: None,
            visible: true,
            mcap: false,
            ai: CharacterAiState::default(),
            raw_record: None,
        }
    }
}

impl CharacterSpawn {
    /// Create spawn parameters with the given script ID and profile.
    pub fn new(script_id: impl Into<String>, profile: impl Into<String>) -> Self {
        Self {
            script_id: script_id.into(),
            profile: profile.into(),
            ..Self::default()
        }
    }

    /// Set the world position.
    pub fn with_position(mut self, position: WorldPosition) -> Self {
        self.position = position;
        self
    }

    /// Set HP and maximum HP.
    pub fn with_hp(mut self, hp: i16, max_hp: i16) -> Self {
        self.hp = hp;
        self.max_hp = max_hp;
        self
    }
}

/// Live character entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Character {
    /// Stable store ID.
    pub id: CharacterId,
    /// Script ID (`+0x00`, case-insensitive lookup key).
    pub script_id: String,
    /// Model/profile name.
    pub profile: String,
    /// Optional model index.
    pub model_index: Option<u32>,
    /// World position. X/Y use 24.8 fixed-point units, Z uses world units.
    pub position: WorldPosition,
    /// Facing angle in radians.
    pub facing: f32,
    /// Actor-model record state.
    pub actor_model: ActorModelState,
    /// Opaque engine actor handle (`+0xB0`).
    pub actor_handle: Option<u32>,
    /// Current HP (`+0x2C`).
    pub hp: i16,
    /// Maximum HP (`+0x2E`).
    pub max_hp: i16,
    /// Secondary mana/energy pair (`+0x30`).
    pub secondary: [i16; 2],
    /// EP/experience value (`+0x34`).
    pub ep: u32,
    /// Gold value (`+0xA4`).
    pub gold: u32,
    /// Character flag word (`+0x38`).
    pub flags: u32,
    /// Stat block (`+0x18`).
    pub stats: [u16; 10],
    /// Unknown word at `+0x3C`.
    pub unknown_3c: u32,
    /// Profile/rate floats (`+0x40`).
    pub profile_floats: [f32; 25],
    /// Unknown word at `+0xA8`.
    pub unknown_a8: u32,
    /// Opaque tail `+0xB4..+0x100` (76 bytes).
    pub raw_tail_b4: [u8; 0x4C],
    /// Inventory slot capacity (`+0x164`).
    pub inventory_capacity: u8,
    /// Backpack/object references (`+0x100`).
    pub backpack: [Option<ObjectId>; BACKPACK_SLOT_COUNT],
    /// Unknown bytes `+0x165..+0x174` (15 bytes).
    pub raw_unknown_165: [u8; 15],
    /// Held/equipment object references (`+0x174`, `+0x178`, `+0x17C`).
    pub held: [Option<ObjectId>; HELD_SLOT_COUNT],
    /// Extra object references (`+0x180..+0x1CC`).
    pub extra_refs: [Option<ObjectId>; EXTRA_REF_COUNT],
    /// Sequential serial ID (`+0x1CC`).
    pub serial_id: u32,
    /// Alive flag. `is_dead()` also checks `hp < 1`.
    pub alive: bool,
    /// Visibility flag.
    pub visible: bool,
    /// `mcap` placement flag.
    pub mcap: bool,
    /// Actor/AI state hooks.
    pub ai: CharacterAiState,
    raw_record: RawBytes,
}

impl Character {
    pub(crate) fn from_spawn(
        id: CharacterId,
        serial_id: u32,
        spawn: CharacterSpawn,
    ) -> Result<Self, EntityError> {
        if spawn.script_id.is_empty() {
            return Err(EntityError::InvalidRecordData {
                kind: "character",
                message: "script_id is empty".to_owned(),
            });
        }
        let raw_input = spawn.raw_record.is_some();
        let raw =
            match spawn.raw_record.as_ref() {
                Some(bytes) => RawBytes::from_vec(bytes.clone(), CHARACTER_RECORD_SIZE)
                    .ok_or_else(|| EntityError::InvalidRecordData {
                        kind: "character",
                        message: format!("raw record length must be {CHARACTER_RECORD_SIZE}"),
                    })?,
                None => RawBytes::zeroed(CHARACTER_RECORD_SIZE),
            };
        let mut raw_tail_b4 = spawn.raw_tail_b4;
        let mut raw_unknown_165 = spawn.raw_unknown_165;
        if raw_input {
            let tail_len = raw_tail_b4.len();
            copy_fixed(&mut raw_tail_b4, 0, &raw.bytes[0xB4..0xB4 + tail_len]);
            let unknown_len = raw_unknown_165.len();
            copy_fixed(
                &mut raw_unknown_165,
                0,
                &raw.bytes[0x165..0x165 + unknown_len],
            );
        }
        let mut actor_model = spawn.actor_model;
        if actor_model.profile_count == 0 && !actor_model.template_ones.is_empty() {
            actor_model.profile_count = actor_model.template_ones.len() as u32;
        }
        let alive = spawn.hp > 0;
        Ok(Self {
            id,
            script_id: spawn.script_id,
            profile: spawn.profile,
            model_index: spawn.model_index,
            position: spawn.position,
            facing: spawn.facing,
            actor_model,
            actor_handle: spawn.actor_handle,
            hp: spawn.hp,
            max_hp: spawn.max_hp,
            secondary: spawn.secondary,
            ep: spawn.ep,
            gold: spawn.gold,
            flags: spawn.flags,
            stats: spawn.stats,
            unknown_3c: spawn.unknown_3c,
            profile_floats: spawn.profile_floats,
            unknown_a8: spawn.unknown_a8,
            raw_tail_b4,
            inventory_capacity: spawn.inventory_capacity,
            backpack: spawn.backpack,
            raw_unknown_165,
            held: spawn.held,
            extra_refs: spawn.extra_refs,
            serial_id,
            alive,
            visible: spawn.visible,
            mcap: spawn.mcap,
            ai: spawn.ai,
            raw_record: raw,
        })
    }

    /// Raw stored record template (length `0x1D0`).
    pub fn raw_bytes(&self) -> &[u8] {
        self.raw_record.as_slice()
    }

    /// True when the character is dead by the `ISDEAD-` rule.
    pub fn is_dead(&self) -> bool {
        !self.alive || self.hp < 1
    }

    /// True when the character is alive.
    pub fn is_alive(&self) -> bool {
        !self.is_dead()
    }

    /// Set current HP and synchronize the alive flag.
    pub fn set_hp(&mut self, hp: i16) {
        self.hp = hp;
        self.alive = hp > 0;
    }

    /// Character level byte at `+0x38` (low byte of the flag word).
    pub fn level(&self) -> u8 {
        (self.flags & 0xFF) as u8
    }

    /// Replace the level byte at `+0x38`, preserving the upper flag bytes.
    pub fn set_level(&mut self, level: u8) {
        self.flags = (self.flags & 0xFFFF_FF00) | u32::from(level);
    }

    /// Apply `AwardEP` progression to this character.
    ///
    /// Adds the signed flag value to the EP field at `+0x34` (wrapping add as
    /// in the original `i32` mutation), then while the character is below
    /// [`MAX_CHARACTER_LEVEL`] and `EP >= threshold(level)` increments the
    /// level byte at `+0x38`. Returns the number of levels gained; the caller
    /// credits `EP_LEVEL_UP_POINTS` per level to the global `DAT_006b84b4`
    /// counter. Level 41 is the manual's highest attainable level.
    pub fn award_ep(&mut self, value: i16) -> u32 {
        self.ep = self.ep.wrapping_add(i32::from(value) as i32 as u32);
        let mut level = self.level();
        let mut gained = 0u32;
        while level < MAX_CHARACTER_LEVEL && u64::from(self.ep) >= ep_level_threshold(level) {
            let next = level.wrapping_add(1);
            if next == 0 || next > MAX_CHARACTER_LEVEL {
                break;
            }
            level = next;
            gained = gained.saturating_add(1);
        }
        self.set_level(level);
        gained
    }

    /// Five manual character statistics in `CharacterStat::ALL` order:
    /// Combat, Strength, Speed, Magic, Health.
    pub fn panel_stats(&self) -> [u16; 5] {
        CHARACTER_PANEL_STAT_SLOTS.map(|slot| self.stats[slot])
    }

    /// Replace the five manual character statistics, preserving the other raw
    /// stat slots.
    pub fn set_panel_stats(&mut self, values: [u16; 5]) {
        for (value, slot) in values
            .into_iter()
            .zip(CHARACTER_PANEL_STAT_SLOTS.into_iter())
        {
            self.stats[slot] = value;
        }
    }

    /// Raw Strength stat (`+0x22`, `stats[5]`) used as a melee damage bonus.
    pub fn strength_stat(&self) -> i32 {
        i32::from(self.stats[CHARACTER_PANEL_STAT_SLOTS[1]])
    }

    /// Restore HP to maximum when the character is alive.
    ///
    /// Returns `true` when HP changed.
    pub fn heal(&mut self) -> bool {
        if self.is_dead() {
            return false;
        }
        self.hp = self.max_hp;
        self.alive = self.hp > 0;
        true
    }

    /// First free backpack slot inside the active capacity.
    pub fn find_free_backpack_slot(&self) -> Option<usize> {
        let capacity = usize::from(self.inventory_capacity.min(BACKPACK_SLOT_COUNT as u8));
        (0..capacity).find(|&slot| self.backpack[slot].is_none())
    }

    /// True when this character references `object_id` from the backpack,
    /// held slots, or extra reference slots.
    pub fn references_object(&self, object_id: ObjectId) -> bool {
        self.backpack.iter().any(|slot| *slot == Some(object_id))
            || self.held.iter().any(|slot| *slot == Some(object_id))
            || self.extra_refs.iter().any(|slot| *slot == Some(object_id))
    }

    /// Remove all references to `object_id`. Return the number of cleared slots.
    pub fn clear_object_refs(&mut self, object_id: ObjectId) -> usize {
        let mut cleared = 0;
        for slot in &mut self.backpack {
            if *slot == Some(object_id) {
                *slot = None;
                cleared += 1;
            }
        }
        for slot in &mut self.held {
            if *slot == Some(object_id) {
                *slot = None;
                cleared += 1;
            }
        }
        for slot in &mut self.extra_refs {
            if *slot == Some(object_id) {
                *slot = None;
                cleared += 1;
            }
        }
        cleared
    }

    /// Clear the AI engagement target when it equals `character_id`.
    pub fn clear_ai_target(&mut self, character_id: CharacterId) -> bool {
        if self.ai.target == Some(character_id) {
            self.ai.target = None;
            true
        } else {
            false
        }
    }

    /// Variable-length actor-model trailer for the P save record.
    pub fn extra_save_block(&self) -> Vec<u8> {
        let count = self.actor_model.profile_count;
        let mut out = Vec::with_capacity(12 + 4 * count as usize);
        out.extend_from_slice(&count.to_le_bytes());
        for index in 0..count as usize {
            let value = self
                .actor_model
                .template_ones
                .get(index)
                .copied()
                .unwrap_or(0);
            out.extend_from_slice(&value.to_le_bytes());
        }
        out.extend_from_slice(&self.actor_model.random_value.to_le_bytes());
        out.extend_from_slice(&self.actor_model.word_40.to_le_bytes());
        out
    }

    /// Build the raw `0x1D0`-byte P record with object pointers converted to
    /// record indices or `-1`.
    pub fn save_body(&self, index: &SaveIndex) -> Vec<u8> {
        let mut out = self.raw_record.bytes.clone();
        write_cstr(&mut out[0x00..0x18], &self.script_id);
        for (slot, value) in self.stats.iter().enumerate() {
            write_u16(&mut out, 0x18 + slot * 2, *value);
        }
        write_i16(&mut out, 0x2C, self.hp);
        write_i16(&mut out, 0x2E, self.max_hp);
        write_i16(&mut out, 0x30, self.secondary[0]);
        write_i16(&mut out, 0x32, self.secondary[1]);
        write_u32(&mut out, 0x34, self.ep);
        write_u32(&mut out, 0x38, self.flags);
        write_u32(&mut out, 0x3C, self.unknown_3c);
        for (slot, value) in self.profile_floats.iter().enumerate() {
            write_f32(&mut out, 0x40 + slot * 4, *value);
        }
        write_u32(&mut out, 0xA4, self.gold);
        write_u32(&mut out, 0xA8, self.unknown_a8);
        if let Some(handle) = self.actor_handle {
            write_u32(&mut out, 0xB0, handle);
        }
        copy_fixed(&mut out, 0xB4, &self.raw_tail_b4);
        for (slot, value) in self.backpack.iter().enumerate() {
            write_i32(
                &mut out,
                0x100 + slot * 4,
                index.object_index_or_null(*value),
            );
        }
        out[0x164] = self.inventory_capacity;
        copy_fixed(&mut out, 0x165, &self.raw_unknown_165);
        for (slot, value) in self.held.iter().enumerate() {
            write_i32(
                &mut out,
                0x174 + slot * 4,
                index.object_index_or_null(*value),
            );
        }
        for (slot, value) in self.extra_refs.iter().enumerate() {
            write_i32(
                &mut out,
                0x180 + slot * 4,
                index.object_index_or_null(*value),
            );
        }
        write_u32(&mut out, 0x1CC, self.serial_id);
        out
    }

    /// Build the full P save record including the variable-length trailer.
    pub fn save_record(&self, index: &SaveIndex) -> CharacterSaveRecord {
        let count = self.actor_model.profile_count;
        let profile_array: Vec<u32> = (0..count as usize)
            .map(|slot| {
                self.actor_model
                    .template_ones
                    .get(slot)
                    .copied()
                    .unwrap_or(0)
            })
            .collect();
        CharacterSaveRecord {
            script_id: self.script_id.clone(),
            serial_id: self.serial_id,
            body: self.save_body(index),
            profile_array_count: count,
            profile_array,
            random_value: self.actor_model.random_value,
            word_40: self.actor_model.word_40,
            extra: self.extra_save_block(),
        }
    }

    /// Read the first stat value with bounds checking.
    pub fn stat(&self, index: usize) -> Option<u16> {
        self.stats.get(index).copied()
    }

    /// Read a raw u16 from the stored record template.
    pub fn raw_u16(&self, offset: usize) -> Option<u16> {
        if offset + 2 <= self.raw_record.bytes.len() {
            Some(read_u16(&self.raw_record.bytes, offset))
        } else {
            None
        }
    }

    /// Read a raw u32 from the stored record template.
    pub fn raw_u32(&self, offset: usize) -> Option<u32> {
        if offset + 4 <= self.raw_record.bytes.len() {
            Some(read_u32(&self.raw_record.bytes, offset))
        } else {
            None
        }
    }
}
