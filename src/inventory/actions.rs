//! Parser for `data/actions.dat` (verified record layout from
//! `ghidra/notes/gameplay-gaps.md` section 2.1.1).
//!
//! The retail file contains one `START ... END` record per line with 26
//! whitespace-separated tokens. The loader `FUN_0040d8d0` stores 44-byte
//! records starting at `0x0365ea20` with a maximum of 1000 entries. The
//! mapping from tokens to record fields is:
//!
//! | Record offset | Token index (0-based) | Field |
//! |---:|---:|---|
//! | `+0x00` | 1 | action ID (`i32`) |
//! | `+0x04` | 2 | object definition ID (`#` = null) |
//! | `+0x24` | 3 | action label (`actNNN` / dictionary key) |
//! | `+0x08` | 4 | `adNNNN` string (`#` = null) |
//! | `+0x0c` | 5 | integer parameter |
//! | `+0x10` | 6..13, 21..24 | flag bits (`0x02,0x01,0x04,0x08,0x10,0x20,0x40,0x80`, then `0x100,0x200,0x400,0x800`) |
//! | `+0x14` | 14 | weapon class token (`M1H`/`F1H`/`dagger`=1, `M2H`=2, `MSL`=3, other=0) |
//! | `+0x16` | 15 | small unsigned parameter |
//! | `+0x18` | 16 | capture/animation string (`#` = null) |
//! | `+0x1c` | 17 | integer parameter |
//! | `+0x1e` | 18 | small unsigned parameter |
//! | `+0x20` | 19 | integer parameter |
//! | `+0x28` | 20 | spell school/label (`#` = null) |
//!
//! Unknown/opaque token data is preserved in [`ActionRecord::raw_tokens`].

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

use crate::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, ATTACK_WRAPPER_COOLDOWN_JITTER_MS, ATTACK_WRAPPER_COOLDOWN_MS,
    ATTACK_WRAPPER_ENGAGE_DISTANCE, ATTACK_WRAPPER_WINDOW_MS,
};

/// Number of tokens in one `actions.dat` record line (`START ... END`).
pub const ACTION_TOKEN_COUNT: usize = 26;
/// Maximum number of records accepted by the original loader.
pub const ACTIONS_MAX_RECORDS: usize = 1000;
/// Loaded record stride in the original global table (`0x2c` bytes).
pub const ACTIONS_RECORD_STRIDE: usize = 0x2C;
/// Number of contiguous item-use actions with callbacks (`0..=81`).
pub const ACTION_ITEM_USE_LIMIT: i32 = 82;

/// Required-skill sentinel used by weapon/spell actions (`token 19`): the
/// original comparison rejects any character without `stat >= 9999`, so the
/// action is effectively disabled.
pub const ACTION_SKILL_REQUIREMENT_DISABLED: i32 = 9999;

/// Decoded action category from the EXE registration routines.
///
/// Evidence (`ghidra/notes/gameplay-gaps.md` 2.1.1 and the registration code):
/// - IDs `0..=81` use the item-use callback table (`FUN_0068f430`).
/// - Token 14 weapon-class rows use the weapon-action path (`FUN_004162a4`).
/// - IDs `256..=332` use the ability/spell path (`FUN_00416664`).
/// - IDs `400..=411` use the utility/object action path (`FUN_00416404`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    ItemUse,
    Weapon,
    AbilitySpell,
    Utility,
}

/// Character skill stat compared against the decoded action requirement.
///
/// `FUN_0041ea30` compares descriptor `+0x0a` (token 19) against character
/// stat 8 (`+0x28`) for zero-cost actions and against stat 9 (`+0x2a`) when
/// token 5 (descriptor `+0x0e`) is nonzero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionRequirementStat {
    /// Character stat `+0x28` (token 5 == 0: weapon/physical actions).
    Combat,
    /// Character stat `+0x2a` (token 5 != 0: ability/spell actions).
    Magic,
}

/// Flag bit from token index 6 (`+0x10` bit 1).
pub const ACTION_FLAG_TOKEN6: u32 = 0x02;
/// Flag bit from token index 7.
pub const ACTION_FLAG_TOKEN7: u32 = 0x01;
/// Flag bit from token index 8.
pub const ACTION_FLAG_TOKEN8: u32 = 0x04;
/// Flag bit from token index 9.
pub const ACTION_FLAG_TOKEN9: u32 = 0x08;
/// Flag bit from token index 10.
pub const ACTION_FLAG_TOKEN10: u32 = 0x10;
/// Flag bit from token index 11.
pub const ACTION_FLAG_TOKEN11: u32 = 0x20;
/// Flag bit from token index 12.
pub const ACTION_FLAG_TOKEN12: u32 = 0x40;
/// Flag bit from token index 13.
pub const ACTION_FLAG_TOKEN13: u32 = 0x80;
/// Flag bit from token index 21.
pub const ACTION_FLAG_TOKEN21: u32 = 0x100;
/// Flag bit from token index 22.
pub const ACTION_FLAG_TOKEN22: u32 = 0x200;
/// Flag bit from token index 23.
pub const ACTION_FLAG_TOKEN23: u32 = 0x400;
/// Flag bit from token index 24.
pub const ACTION_FLAG_TOKEN24: u32 = 0x800;

/// Token index to flag bit mapping in the original file order.
const FLAG_TOKEN_BITS: [(usize, u32); 12] = [
    (6, 0x02),
    (7, 0x01),
    (8, 0x04),
    (9, 0x08),
    (10, 0x10),
    (11, 0x20),
    (12, 0x40),
    (13, 0x80),
    (21, 0x100),
    (22, 0x200),
    (23, 0x400),
    (24, 0x800),
];

/// Error loading or parsing an `actions.dat` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionError {
    /// File read failed.
    Io { path: String, message: String },
    /// A non-empty record line does not start with `START`.
    MissingStart { line: usize },
    /// A record line does not end with `END`.
    MissingEnd { line: usize },
    /// A record line has fewer tokens than the 26-token record shape.
    TruncatedRecord {
        line: usize,
        token_count: usize,
        expected: usize,
    },
    /// A record line has more tokens than the 26-token record shape.
    UnexpectedTokenCount {
        line: usize,
        token_count: usize,
        expected: usize,
    },
    /// A numeric field failed to parse.
    InvalidInteger {
        line: usize,
        field: &'static str,
        value: String,
    },
    /// A flag token was not `0` or `1`.
    InvalidFlag {
        line: usize,
        token_index: usize,
        value: String,
    },
    /// Two records share the same action ID.
    DuplicateId { line: usize, id: i32 },
    /// The file has more records than the original 1000-entry table.
    TooManyRecords { count: usize, maximum: usize },
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, message } => write!(f, "{path}: {message}"),
            Self::MissingStart { line } => write!(f, "line {line}: expected START"),
            Self::MissingEnd { line } => write!(f, "line {line}: expected END"),
            Self::TruncatedRecord {
                line,
                token_count,
                expected,
            } => write!(
                f,
                "line {line}: truncated action record ({token_count} tokens, expected {expected})"
            ),
            Self::UnexpectedTokenCount {
                line,
                token_count,
                expected,
            } => write!(
                f,
                "line {line}: malformed action record ({token_count} tokens, expected {expected})"
            ),
            Self::InvalidInteger { line, field, value } => {
                write!(f, "line {line}: invalid integer for {field}: '{value}'")
            }
            Self::InvalidFlag {
                line,
                token_index,
                value,
            } => write!(
                f,
                "line {line}: invalid flag token {token_index}: '{value}' (expected 0 or 1)"
            ),
            Self::DuplicateId { line, id } => {
                write!(f, "line {line}: duplicate action ID {id}")
            }
            Self::TooManyRecords { count, maximum } => {
                write!(f, "too many action records ({count}, maximum {maximum})")
            }
        }
    }
}

impl std::error::Error for ActionError {}

/// Weapon class encoded in token 14 (`+0x14`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum WeaponClass {
    None = 0,
    /// `M1H`, `F1H`, or `dagger`.
    OneHand = 1,
    /// `M2H`.
    TwoHand = 2,
    /// `MSL`.
    Missile = 3,
}

impl WeaponClass {
    /// Parse the raw weapon class token.
    pub fn from_token(token: &str) -> Self {
        if token.eq_ignore_ascii_case("M1H")
            || token.eq_ignore_ascii_case("F1H")
            || token.eq_ignore_ascii_case("dagger")
        {
            Self::OneHand
        } else if token.eq_ignore_ascii_case("M2H") {
            Self::TwoHand
        } else if token.eq_ignore_ascii_case("MSL") {
            Self::Missile
        } else {
            Self::None
        }
    }

    /// Numeric value stored in the `u16` field at record `+0x14`.
    pub const fn value(self) -> u16 {
        self as u16
    }
}

/// One parsed `actions.dat` record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActionRecord {
    /// Record `+0x00`: action/ability ID (unique).
    pub id: i32,
    /// Record `+0x04`: object definition ID, `None` for `#`.
    pub object_id: Option<String>,
    /// Record `+0x24`: action label/dictionary key (token 3).
    pub label: String,
    /// Record `+0x08`: `adNNNN` string, `None` for `#`.
    pub sound_key: Option<String>,
    /// Record `+0x0c`: integer parameter (token 5).
    pub param_5: i32,
    /// Record `+0x10`: combined flag word (tokens 6..13, 21..24).
    pub flags: u32,
    /// Record `+0x14`: weapon class numeric value.
    pub weapon_class: u16,
    /// Raw token 14 string (preserved even for unknown values).
    pub weapon_class_token: String,
    /// Record `+0x16`: small unsigned parameter (token 15).
    pub param_15: u16,
    /// Record `+0x18`: capture/animation string, `None` for `#`.
    pub capture: Option<String>,
    /// Record `+0x1c`: integer parameter (token 17).
    pub param_17: i32,
    /// Record `+0x1e`: small unsigned parameter (token 18).
    pub param_18: u16,
    /// Record `+0x20`: integer parameter (token 19).
    pub param_19: i32,
    /// Record `+0x28`: spell school/label, `None` for `#`.
    pub spell_label: Option<String>,
    /// Raw flag token values in record order
    /// (`6..=13`, then `21..=24`), each `0` or `1`.
    pub flag_tokens: [u8; 12],
    /// All 26 original tokens, preserving unknown/opaque fields verbatim.
    pub raw_tokens: Vec<String>,
    /// 1-based source line number.
    pub line: usize,
}

impl ActionRecord {
    /// True when `bit` is set in [`ActionRecord::flags`].
    pub const fn has_flag(&self, bit: u32) -> bool {
        self.flags & bit != 0
    }

    /// Flag token value by source token index (`6..=13` or `21..=24`).
    pub fn flag_token(&self, token_index: usize) -> Option<u8> {
        FLAG_TOKEN_BITS
            .iter()
            .position(|(index, _)| *index == token_index)
            .map(|slot| self.flag_tokens[slot])
    }

    /// True for IDs with an item-use callback (`0..=81`).
    pub const fn is_item_use(&self) -> bool {
        self.id >= 0 && self.id < ACTION_ITEM_USE_LIMIT
    }

    /// Item-use description for IDs `0..=81` when this record matches the
    /// static object mapping.
    pub fn item_use_spec(&self) -> Option<super::item_use::ItemUseSpec> {
        if !self.is_item_use() {
            return None;
        }
        super::item_use::item_use_spec(self.id as u8)
    }

    /// True for records that carry a weapon class.
    pub const fn is_weapon_action(&self) -> bool {
        self.weapon_class != 0
    }

    /// Decoded action category.
    pub const fn kind(&self) -> ActionKind {
        if self.is_item_use() {
            ActionKind::ItemUse
        } else if self.weapon_class != 0 {
            ActionKind::Weapon
        } else if self.id >= 400 && self.id <= 411 {
            ActionKind::Utility
        } else {
            ActionKind::AbilitySpell
        }
    }

    /// Token 5 (`+0x0c`, low `u16` stored at descriptor `+0x0e`): resource or
    /// power cost checked against character secondary value `+0x30` in
    /// `FUN_0041ea30`. Retail weapon actions use `0`; spell actions use
    /// `8..=600`.
    pub fn resource_cost(&self) -> u16 {
        self.param_5.clamp(0, i32::from(u16::MAX)) as u16
    }

    /// Token 15 (`+0x16`, descriptor `+0x04`): action/animation frame index.
    ///
    /// For weapon actions `FUN_004162a4` stores this value at descriptor `+4`
    /// and `FUN_0045ca8c` matches active weapon action records on it. The
    /// frame-list update (`FUN_1004ecf0`) copies the same field into actor
    /// field `+0x44`. Retail values are `0..=26`.
    pub fn frame_index(&self) -> u16 {
        self.param_15
    }

    /// Token 17 (`+0x1c`, low `u16` stored at descriptor `+0x12`): capture /
    /// animation resource identifier. Retail values are constant per capture
    /// name (for example `MSP_LGT2` -> `234`, `MSP_PER2` -> `715`).
    pub fn capture_resource_id(&self) -> u16 {
        self.param_17.clamp(0, i32::from(u16::MAX)) as u16
    }

    /// Token 18 (`+0x1e`, descriptor `+0x0c`): action execution / targeting
    /// mode. `FUN_004171d4` and `FUN_004168cc` dispatch on this byte:
    /// `4..=6` call the action callback directly, `7..=9` use an
    /// entity/position target, and `1..=3` face the target before execution.
    pub fn execution_mode(&self) -> u8 {
        (self.param_18 & 0xff) as u8
    }

    /// Token 19 (`+0x20`, descriptor `+0x0a`): required skill value.
    ///
    /// `FUN_0041ea30` compares it against character stat 8 (`+0x28`) when
    /// token 5 is zero and stat 9 (`+0x2a`) when token 5 is nonzero. The
    /// retail sentinel `9999` disables the action and returns `None` here.
    pub fn skill_requirement(&self) -> Option<u16> {
        if self.param_19 == ACTION_SKILL_REQUIREMENT_DISABLED || self.param_19 < 0 {
            None
        } else {
            Some(self.param_19.min(i32::from(u16::MAX)) as u16)
        }
    }

    /// Stat compared against [`ActionRecord::skill_requirement`].
    pub fn requirement_stat(&self) -> ActionRequirementStat {
        if self.resource_cost() == 0 {
            ActionRequirementStat::Combat
        } else {
            ActionRequirementStat::Magic
        }
    }

    /// Decoded availability check matching `FUN_0041ea30` (cost, skill
    /// requirement, and the `9999` disable sentinel).
    pub fn usable_with(
        &self,
        combat_skill: u16,
        magic_skill: u16,
        available_resource: i16,
    ) -> bool {
        let cost = self.resource_cost();
        if cost != 0 && i32::from(available_resource) < i32::from(cost) {
            return false;
        }
        let Some(requirement) = self.skill_requirement() else {
            return false;
        };
        match self.requirement_stat() {
            ActionRequirementStat::Combat => combat_skill >= requirement,
            ActionRequirementStat::Magic => magic_skill >= requirement,
        }
    }

    /// True when the action uses a ranged/missile delivery.
    pub const fn is_ranged_action(&self) -> bool {
        self.weapon_class == WeaponClass::Missile as u16
    }

    /// True when the record carries an animation capture string.
    pub fn has_capture(&self) -> bool {
        self.capture.is_some()
    }

    /// Weapon class parsed from token 14.
    pub fn weapon_class_enum(&self) -> WeaponClass {
        match self.weapon_class {
            1 => WeaponClass::OneHand,
            2 => WeaponClass::TwoHand,
            3 => WeaponClass::Missile,
            _ => WeaponClass::None,
        }
    }

    /// Verified outer attack-wrapper timing applying to attack actions.
    ///
    /// The exact mapping from `actions.dat` parameters (`param_5`,
    /// `param_15`, `param_17`..`param_19`) to per-action window durations is
    /// still open in the research notes; until then this returns the verified
    /// wrapper constants (`1200/2500/2500` ms plus random `1100` ms cooldown
    /// jitter). The action's capture parameters are returned unchanged in
    /// [`AttackActionTiming`].
    pub fn attack_timing(&self) -> AttackActionTiming {
        AttackActionTiming {
            action_id: self.id,
            weapon_class: self.weapon_class,
            approach_distance: ATTACK_WRAPPER_ENGAGE_DISTANCE,
            attack_distance: ATTACK_WRAPPER_ATTACK_DISTANCE,
            window_ms: ATTACK_WRAPPER_WINDOW_MS,
            cooldown_base_ms: ATTACK_WRAPPER_COOLDOWN_MS,
            cooldown_jitter_ms: ATTACK_WRAPPER_COOLDOWN_JITTER_MS,
            capture: self.capture.clone(),
            param_15: self.param_15,
            param_17: self.param_17,
            param_18: self.param_18,
            param_19: self.param_19,
        }
    }
}

/// Attack timing associated with one `actions.dat` action record.
///
/// The wrapper constants are verified from the `0x20`-byte wrapper object
/// (`+0x10 = 1200.0f`, `+0x14 = 2500.0f`, `+0x18 = 2500.0f` and random
/// `FUN_1005c5f0(1100.0)` jitter). The per-column action mapping remains
/// documented as open.
#[derive(Debug, Clone, PartialEq)]
pub struct AttackActionTiming {
    pub action_id: i32,
    pub weapon_class: u16,
    pub approach_distance: f32,
    pub attack_distance: f32,
    pub window_ms: f64,
    pub cooldown_base_ms: f64,
    pub cooldown_jitter_ms: f64,
    pub capture: Option<String>,
    pub param_15: u16,
    pub param_17: i32,
    pub param_18: u16,
    pub param_19: i32,
}

impl AttackActionTiming {
    /// Next attack delay range `[base, base + jitter]` in milliseconds.
    pub fn cooldown_range_ms(&self) -> (f64, f64) {
        (
            self.cooldown_base_ms,
            self.cooldown_base_ms + self.cooldown_jitter_ms,
        )
    }
}

/// Parsed `actions.dat` table.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActionsFile {
    records: Vec<ActionRecord>,
    by_id: BTreeMap<i32, usize>,
}

impl ActionsFile {
    /// Parse `actions.dat` text.
    pub fn parse_str(text: &str) -> Result<Self, ActionError> {
        let mut records = Vec::new();
        let mut by_id = BTreeMap::new();
        for (line_index, raw_line) in text.lines().enumerate() {
            let line_number = line_index + 1;
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let tokens: Vec<&str> = line.split_whitespace().collect();
            if tokens.first().copied() != Some("START") {
                return Err(ActionError::MissingStart { line: line_number });
            }
            if tokens.len() < ACTION_TOKEN_COUNT {
                return Err(ActionError::TruncatedRecord {
                    line: line_number,
                    token_count: tokens.len(),
                    expected: ACTION_TOKEN_COUNT,
                });
            }
            if tokens.len() > ACTION_TOKEN_COUNT {
                return Err(ActionError::UnexpectedTokenCount {
                    line: line_number,
                    token_count: tokens.len(),
                    expected: ACTION_TOKEN_COUNT,
                });
            }
            if tokens[ACTION_TOKEN_COUNT - 1] != "END" {
                return Err(ActionError::MissingEnd { line: line_number });
            }
            if records.len() >= ACTIONS_MAX_RECORDS {
                return Err(ActionError::TooManyRecords {
                    count: records.len() + 1,
                    maximum: ACTIONS_MAX_RECORDS,
                });
            }

            let id = parse_i32(tokens[1], "id", line_number)?;
            let object_id = nullable_token(tokens[2]);
            let label = tokens[3].to_owned();
            let sound_key = nullable_token(tokens[4]);
            let param_5 = parse_i32(tokens[5], "param_5", line_number)?;
            let mut flags = 0u32;
            let mut flag_tokens = [0u8; 12];
            for (slot, (token_index, bit)) in FLAG_TOKEN_BITS.iter().enumerate() {
                let value = parse_flag(tokens[*token_index], *token_index, line_number)?;
                flag_tokens[slot] = value;
                if value != 0 {
                    flags |= *bit;
                }
            }
            let weapon_class_token = tokens[14].to_owned();
            let weapon_class = WeaponClass::from_token(&weapon_class_token).value();
            let param_15 = parse_u16(tokens[15], "param_15", line_number)?;
            let capture = nullable_token(tokens[16]);
            let param_17 = parse_i32(tokens[17], "param_17", line_number)?;
            let param_18 = parse_u16(tokens[18], "param_18", line_number)?;
            let param_19 = parse_i32(tokens[19], "param_19", line_number)?;
            let spell_label = nullable_token(tokens[20]);
            if by_id.contains_key(&id) {
                return Err(ActionError::DuplicateId {
                    line: line_number,
                    id,
                });
            }
            let slot = records.len();
            by_id.insert(id, slot);
            records.push(ActionRecord {
                id,
                object_id,
                label,
                sound_key,
                param_5,
                flags,
                weapon_class,
                weapon_class_token,
                param_15,
                capture,
                param_17,
                param_18,
                param_19,
                spell_label,
                flag_tokens,
                raw_tokens: tokens.iter().map(|token| (*token).to_owned()).collect(),
                line: line_number,
            });
        }
        Ok(Self { records, by_id })
    }

    /// Parse raw file bytes as UTF-8/lossy text.
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, ActionError> {
        let text = String::from_utf8_lossy(bytes);
        Self::parse_str(&text)
    }

    /// Read and parse an `actions.dat` file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ActionError> {
        let path = path.as_ref();
        let bytes = std::fs::read(path).map_err(|error| ActionError::Io {
            path: path.display().to_string(),
            message: error.to_string(),
        })?;
        Self::parse_bytes(&bytes)
    }

    /// Parse an `actions.dat` string.
    pub fn parse_file_str(text: &str) -> Result<Self, ActionError> {
        Self::parse_str(text)
    }

    /// Number of records.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// True when no records were parsed.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Records in file order.
    pub fn records(&self) -> &[ActionRecord] {
        &self.records
    }

    /// Look up a record by action ID.
    pub fn get(&self, id: i32) -> Option<&ActionRecord> {
        self.by_id.get(&id).and_then(|slot| self.records.get(*slot))
    }

    /// True when the action ID exists.
    pub fn contains_id(&self, id: i32) -> bool {
        self.by_id.contains_key(&id)
    }

    /// Iterate records in ascending action-ID order.
    pub fn records_by_id(&self) -> impl Iterator<Item = &ActionRecord> {
        self.by_id.values().map(|slot| &self.records[*slot])
    }

    /// All records with IDs `0..=81` in ID order.
    pub fn item_use_records(&self) -> Vec<&ActionRecord> {
        (0..ACTION_ITEM_USE_LIMIT)
            .filter_map(|id| self.get(id))
            .collect()
    }

    /// Maximum action ID in the table, if any.
    pub fn max_id(&self) -> Option<i32> {
        self.by_id.keys().next_back().copied()
    }

    /// Minimum action ID in the table, if any.
    pub fn min_id(&self) -> Option<i32> {
        self.by_id.keys().next().copied()
    }

    /// Number of records with IDs `0..=81`.
    pub fn item_use_count(&self) -> usize {
        self.by_id
            .keys()
            .filter(|id| **id >= 0 && **id < ACTION_ITEM_USE_LIMIT)
            .count()
    }

    /// Count records that carry a weapon class.
    pub fn weapon_action_count(&self) -> usize {
        self.records
            .iter()
            .filter(|record| record.is_weapon_action())
            .count()
    }

    /// Records bound to an object definition ID (case-insensitive), ordered by
    /// action ID.
    pub fn records_for_object<'a>(&'a self, object_id: &str) -> Vec<&'a ActionRecord> {
        self.records_by_id()
            .filter(|record| {
                record
                    .object_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(object_id))
            })
            .collect()
    }

    /// Weapon actions bound to an object definition ID ordered by the decoded
    /// frame index (token 15), then action ID. This is the order used by the
    /// action sidebar (at most five actions per object).
    pub fn weapon_actions_for_object(&self, object_id: &str) -> Vec<&ActionRecord> {
        let mut actions: Vec<&ActionRecord> = self
            .records_for_object(object_id)
            .into_iter()
            .filter(|record| record.kind() == ActionKind::Weapon)
            .collect();
        actions.sort_by_key(|record| (record.frame_index(), record.id));
        actions
    }

    /// Find the weapon action matching the equipped object, weapon class, and
    /// active frame selector, mirroring the scan in `FUN_0045ca8c`
    /// (`desc+4 == frame_index`, `desc+2 == weapon_class`, `desc+6/+8 ==`
    /// weapon object index/group).
    pub fn weapon_action_for(
        &self,
        object_id: &str,
        weapon_class: WeaponClass,
        frame_index: u16,
    ) -> Option<&ActionRecord> {
        self.records_by_id().find(|record| {
            record.kind() == ActionKind::Weapon
                && record.weapon_class == weapon_class.value()
                && record.frame_index() == frame_index
                && record
                    .object_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(object_id))
        })
    }
}

fn nullable_token(token: &str) -> Option<String> {
    if token == "#" {
        None
    } else {
        Some(token.to_owned())
    }
}

fn parse_i32(token: &str, field: &'static str, line: usize) -> Result<i32, ActionError> {
    token
        .parse::<i32>()
        .map_err(|_| ActionError::InvalidInteger {
            line,
            field,
            value: token.to_owned(),
        })
}

fn parse_u16(token: &str, field: &'static str, line: usize) -> Result<u16, ActionError> {
    token
        .parse::<u16>()
        .map_err(|_| ActionError::InvalidInteger {
            line,
            field,
            value: token.to_owned(),
        })
}

fn parse_flag(token: &str, token_index: usize, line: usize) -> Result<u8, ActionError> {
    match token {
        "0" => Ok(0),
        "1" => Ok(1),
        _ => Err(ActionError::InvalidFlag {
            line,
            token_index,
            value: token.to_owned(),
        }),
    }
}

/// Parse `actions.dat` text.
pub fn parse_actions_str(text: &str) -> Result<ActionsFile, ActionError> {
    ActionsFile::parse_str(text)
}

/// Parse `actions.dat` bytes.
pub fn parse_actions_bytes(bytes: &[u8]) -> Result<ActionsFile, ActionError> {
    ActionsFile::parse_bytes(bytes)
}

/// Load and parse an `actions.dat` file.
pub fn load_actions_file(path: impl AsRef<Path>) -> Result<ActionsFile, ActionError> {
    ActionsFile::load(path)
}
