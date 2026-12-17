//! Plain combat data types independent of the live entity and AI stores.
//!
//! The session/entity adapter maps a character record (`0x1D0` bytes) to these
//! values: level is `i16` at `+0x24`, each [`DefenseGroup`] is an `i16` stat
//! followed by three `f32` factors (see [`DefenseProfile`]), and elemental
//! resistance floats are at `+0x90` (fire), `+0x94` (spirit), `+0x98` (air),
//! `+0x9c` (earth), and `+0xa0` (water).

/// Stable combat-facing identifier for a character.
///
/// The live entity store can map its generational handle or character slot
/// index to this value. A `u32` matches the original character array index used
/// by the damage callbacks (`-1` attacker is represented as `Option::None`).
pub type CombatantId = u32;

/// Defense group selector for the armored damage formula (`0x0045ce20`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum DamageMode {
    /// Mode 0: stat at `+0x3c`, factors at `+0x40`, `+0x44`, `+0x48`.
    Mode0 = 0,
    /// Mode 1: stat at `+0x4e`, factors at `+0x50`, `+0x54`, `+0x58`.
    /// The armoured collision path `0x0045ac40` always uses this mode.
    Mode1 = 1,
    /// Mode 2: stat at `+0x5e`, factors at `+0x60`, `+0x64`, `+0x68`.
    Mode2 = 2,
    /// Mode 3: stat at `+0x6e`, factors at `+0x70`, `+0x74`, `+0x78`.
    Mode3 = 3,
}

impl DamageMode {
    /// Return the table index for the mode (`0..=3`).
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Parse a raw mode byte `0..=3`.
    pub const fn from_u8(mode: u8) -> Option<Self> {
        match mode {
            0 => Some(Self::Mode0),
            1 => Some(Self::Mode1),
            2 => Some(Self::Mode2),
            3 => Some(Self::Mode3),
            _ => None,
        }
    }
}

/// Select the defense mode used by the weapon damage path (`0x0041b4e0`).
///
/// `ai_kind_present` is the result of `FUN_0045cca4(target) != 0`, which asks
/// the AI actor kind lookup (`vtable+0x25c` then `vtable+0x26c`). When that
/// lookup is zero, mode 1 is always used. Otherwise `damage_type` maps:
/// `0 -> mode 0`, `1..=4 -> mode 2`, `5..=10 -> mode 3`, `>= 11 -> mode 1`.
pub const fn weapon_damage_mode(ai_kind_present: bool, damage_type: i32) -> DamageMode {
    if !ai_kind_present {
        return DamageMode::Mode1;
    }
    match damage_type {
        0 => DamageMode::Mode0,
        1..=4 => DamageMode::Mode2,
        5..=10 => DamageMode::Mode3,
        _ => DamageMode::Mode1,
    }
}

/// One defensive stat group from the character record.
///
/// `stat` is a sign-extended `i16`; `f0`, `f1`, and `f2` are `f32` factors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefenseGroup {
    pub stat: i16,
    pub f0: f32,
    pub f1: f32,
    pub f2: f32,
}

impl DefenseGroup {
    /// A group with a zero stat and zero factors.
    pub const ZERO: Self = Self {
        stat: 0,
        f0: 0.0,
        f1: 0.0,
        f2: 0.0,
    };

    /// Construct a group from its four fields.
    pub const fn new(stat: i16, f0: f32, f1: f32, f2: f32) -> Self {
        Self { stat, f0, f1, f2 }
    }
}

/// Target combat stats needed by the armored damage formula.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DefenseProfile {
    /// Signed level from `char+0x24`.
    pub level: i16,
    /// Four defense groups selected by [`DamageMode`].
    pub groups: [DefenseGroup; 4],
}

impl Default for DefenseProfile {
    fn default() -> Self {
        Self {
            level: 0,
            groups: [DefenseGroup::ZERO; 4],
        }
    }
}

impl DefenseProfile {
    /// Construct a profile with the same defense group in all four slots.
    pub const fn uniform(level: i16, group: DefenseGroup) -> Self {
        Self {
            level,
            groups: [group; 4],
        }
    }

    /// Return the group for `mode`.
    pub const fn group(&self, mode: DamageMode) -> DefenseGroup {
        self.groups[mode.index()]
    }
}

/// Weight trio passed to the armored damage formula.
///
/// The original function receives one x87 `ST0` float and two stack floats.
/// The three channels are:
///
/// - channel 0 base uses `st0` and defense factor `f0`;
/// - channel 1 base uses `s2` (second stack argument) and factor `f1`;
/// - channel 2 base uses `s1` (first stack argument) and factor `f2`.
///
/// The mapping is verified from `0x0045ce20`: its `[esp+0x320]`/`[esp+0x324]`
/// stack weights are stored for `dVar7`/`dVar6`, while `ST0` is saved at
/// `0x45cecd`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DamageWeights {
    pub st0: f32,
    pub s1: f32,
    pub s2: f32,
}

impl DamageWeights {
    /// Construct a weight trio in `(ST0, first stack, second stack)` order.
    pub const fn new(st0: f32, s1: f32, s2: f32) -> Self {
        Self { st0, s1, s2 }
    }

    /// Return the base multiplier for channel 0.
    pub const fn channel0(self) -> f32 {
        self.st0
    }

    /// Return the base multiplier for channel 1.
    pub const fn channel1(self) -> f32 {
        self.s2
    }

    /// Return the base multiplier for channel 2.
    pub const fn channel2(self) -> f32 {
        self.s1
    }
}

/// Scripted damage elements. `Normal` has no resistance float; the other five
/// map to the character resistance fields at `+0x90..+0xa0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Element {
    Normal,
    Fire,
    Earth,
    Water,
    Air,
    Spirit,
}

impl Element {
    /// Return the character-record offset of the resistance float, or `None`
    /// for normal (unresisted) damage.
    pub const fn resistance_offset(self) -> Option<i32> {
        match self {
            Self::Normal => None,
            Self::Fire => Some(0x90),
            Self::Spirit => Some(0x94),
            Self::Air => Some(0x98),
            Self::Earth => Some(0x9c),
            Self::Water => Some(0xa0),
        }
    }
}
