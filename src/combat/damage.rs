//! Verified combat damage math: armored damage (`0x0045ce20`) and the
//! scripted elemental resistance core (`0x0045df48`).
//!
//! All constants below were extracted from the 2000-04-20 executable at the
//! addresses noted in `ghidra/notes/ai-combat.md`.

use super::error::CombatError;
use super::rng::CombatRng;
use super::types::{DamageMode, DamageWeights, DefenseGroup, DefenseProfile};

/// `2^-15` (`0x38000000`), the scale applied after multiplying by `_rand()`.
pub const RAND_SCALE: f64 = 1.0 / 32768.0;

/// Default armored collision weights for callback `+0x198` (base 30):
/// `ST0 = 0.1`, first stack argument = `0.1`, second stack argument = `0.8`.
pub const CONTACT_198_WEIGHTS: DamageWeights = DamageWeights::new(0.1, 0.1, 0.8);

/// Default armored collision weights for callback `+0xc8` (base 50):
/// `ST0 = 0.0`, first stack argument = `1.0`, second stack argument = `0.0`.
pub const CONTACT_C8_WEIGHTS: DamageWeights = DamageWeights::new(0.0, 1.0, 0.0);

/// Base damage for callback `+0x198` (`0x005344b0`).
pub const CONTACT_198_BASE_DAMAGE: i32 = 30;

/// Base damage for callback `+0xc8` (`0x00530dc0`, actor kind 4).
pub const CONTACT_C8_BASE_DAMAGE: i32 = 50;

/// Original table at `0x006b8260`, 70 `f32` entries indexed by level `0..=69`.
///
/// Entries are the raw table values, before the final truncation to `u32`.
pub const LEVEL_VARIANCE_TABLE: [f32; 70] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 5.5, 6.0, 6.5, 7.0, 7.5, 8.0, 8.5, 9.0,
    9.5, 10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0, 21.0, 23.0, 25.0, 27.0, 29.0,
    31.0, 33.0, 35.0, 37.0, 39.0, 42.0, 45.0, 48.0, 51.0, 54.0, 57.0, 60.0, 63.0, 66.0, 69.0, 73.0,
    77.0, 81.0, 85.0, 89.0, 93.0, 97.0, 101.0, 105.0, 109.0, 114.0, 119.0, 124.0, 129.0, 134.0,
    139.0, 144.0, 149.0, 154.0, 159.0,
];

/// Last table index (`0x45` = 69).
pub const LEVEL_VARIANCE_CLAMP_INDEX: i16 = 69;

/// Per-level increment above the clamp (`0x006b8374 - 0x006b8370` = 159 - 154 = 5).
pub const LEVEL_VARIANCE_HIGH_LEVEL_STEP: f32 = 5.0;

/// Port of `FUN_00466154`: the integer variance range for a target level.
///
/// For levels `> 69`, the original walks a loop adding `5.0` per excess level
/// and uses table index `69`; the loop adds `level - 69` increments. Negative
/// levels are clamped to table index 0 here; the original would index before
/// the table, which is undefined for shipped data.
pub fn level_variance_range(level: i16) -> i32 {
    let clamped = level.min(LEVEL_VARIANCE_CLAMP_INDEX).max(0) as usize;
    let mut value = LEVEL_VARIANCE_TABLE[clamped] as f64;
    if level > LEVEL_VARIANCE_CLAMP_INDEX {
        let excess = (level - LEVEL_VARIANCE_CLAMP_INDEX) as f64;
        value += f64::from(LEVEL_VARIANCE_HIGH_LEVEL_STEP) * excess;
    }
    value.trunc() as i32
}

fn next_rand(rng: &mut dyn CombatRng) -> Result<i32, CombatError> {
    let value = rng.next_rand();
    if !(0..=32767).contains(&value) {
        return Err(CombatError::RngOutOfRange { value });
    }
    Ok(value)
}

/// Truncate a finite `f64` toward zero to `i32`, matching the inline MSVC
/// double-to-int conversion used throughout `0x0045ce20` and `0x0045df48`.
pub fn trunc_f64_to_i32(value: f64) -> Result<i32, CombatError> {
    if !value.is_finite() {
        return Err(CombatError::DamageOverflow);
    }
    if value < f64::from(i32::MIN) || value > f64::from(i32::MAX) {
        return Err(CombatError::DamageOverflow);
    }
    Ok(value.trunc() as i32)
}

fn scale_defense(stat: i16, factor: f32) -> f64 {
    // f32 factor and i16 stat are exact in f64; the product needs at most
    // 40 significant bits, then 0.5 is an exact exponent shift.
    (factor as f64) * (stat as f64) * 0.5
}

fn random_term(scaled_defense: f64, rand: i32) -> Result<f64, CombatError> {
    let integer_defense = trunc_f64_to_i32(scaled_defense)?;
    let product = (integer_defense as f64) * (rand as f64) * RAND_SCALE;
    Ok(trunc_f64_to_i32(product)? as f64)
}

/// Port of the armoured formula `0x0045ce20`.
///
/// Returns the signed HP delta, negative for damage (the original returns
/// `-sum`). When `na_bypass` is true, it immediately returns `-base` without
/// consulting the RNG or defense profile.
///
/// RNG call order: one variance roll, then one roll for channel 0 (`f0`), one
/// for channel 1 (`f1`), and one for channel 2 (`f2`).
///
/// The original `mode` selection happens inside four near-identical branches.
/// Here [`DefenseProfile::group`] selects the branch.
pub fn armored_damage(
    profile: &DefenseProfile,
    mode: DamageMode,
    base: i32,
    weights: DamageWeights,
    rng: &mut dyn CombatRng,
    na_bypass: bool,
) -> Result<i32, CombatError> {
    if na_bypass {
        return base.checked_neg().ok_or(CombatError::DamageOverflow);
    }

    let variance_range = level_variance_range(profile.level);
    let variance_rand = next_rand(rng)?;
    let variance_f = (variance_range as f64) * (variance_rand as f64) * RAND_SCALE;
    let variance = trunc_f64_to_i32(variance_f)?;
    let d0 = base
        .checked_sub(variance)
        .ok_or(CombatError::DamageOverflow)?;
    let d0_f = d0 as f64;

    let channel0_base = d0_f * (weights.channel0() as f64);
    let channel1_base = d0_f * (weights.channel1() as f64);
    let channel2_base = d0_f * (weights.channel2() as f64);

    let group: DefenseGroup = profile.group(mode);
    let defense0 = scale_defense(group.stat, group.f0);
    let defense1 = scale_defense(group.stat, group.f1);
    let defense2 = scale_defense(group.stat, group.f2);

    let rand0 = next_rand(rng)?;
    let term0 = random_term(defense0, rand0)?;
    let channel0 = channel0_base - term0 - defense0;

    let rand1 = next_rand(rng)?;
    let term1 = random_term(defense1, rand1)?;
    let channel1 = channel1_base - term1 - defense1;

    let rand2 = next_rand(rng)?;
    let term2 = random_term(defense2, rand2)?;
    let channel2 = channel2_base - term2 - defense2;

    let channel0 = if channel0 < 0.0 { 0.0 } else { channel0 };
    let channel1 = if channel1 < 0.0 { 0.0 } else { channel1 };
    let channel2 = if channel2 < 0.0 { 0.0 } else { channel2 };

    // Assembly completes channel1 + channel2 first, then adds channel0.
    let sum = (channel1 + channel2) + channel0;
    let sum_int = trunc_f64_to_i32(sum)?;
    sum_int.checked_neg().ok_or(CombatError::DamageOverflow)
}

/// Port of the scripted elemental resistance core `0x0045df48`.
///
/// `resistance` is the target float at `+0x90` (fire), `+0x94` (spirit),
/// `+0x98` (air), `+0x9c` (earth), or `+0xa0` (water). `amount` is the
/// positive scripted damage amount. The return value is the signed HP delta
/// passed to `0x0045e1ac`; it is normally negative, can be zero for resistance
/// in `[1/3, 1/2]`, and becomes positive (healing) for resistance above `1/2`.
/// One `_rand()` call is made on every path.
pub fn elemental_resistance_delta(
    resistance: f32,
    amount: i32,
    rng: &mut dyn CombatRng,
) -> Result<i32, CombatError> {
    let x = resistance as f64;
    let three_amount = amount.checked_mul(3).ok_or(CombatError::DamageOverflow)? as f64;
    let negative_three_amount = amount.checked_mul(-3).ok_or(CombatError::DamageOverflow)? as f64;
    const ONE_THIRD: f64 = 0.3333333333333333;

    let raw = if x <= 0.0 {
        three_amount
    } else if x >= 1.0 {
        negative_three_amount
    } else if x < ONE_THIRD {
        three_amount * (1.0 - 3.0 * x)
    } else if x <= 0.5 {
        0.0
    } else {
        negative_three_amount * (2.0 * x - 1.0)
    };

    // The intermediate result is stored as a double before the 0.25 scale.
    let local = raw * 0.25;
    let local_int = trunc_f64_to_i32(local)?;
    let rand = next_rand(rng)?;
    let term = trunc_f64_to_i32((local_int as f64) * (rand as f64) * RAND_SCALE)?;
    let total = -(local * 3.0 + f64::from(term));
    trunc_f64_to_i32(total)
}
