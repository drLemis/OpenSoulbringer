//! Gold helpers matching the `Gold+`, `Gold-`, and `AFFORD-` script rules.
//!
//! The original stores gold in character field `+0xA4` as a 32-bit value.
//! `Gold+` adds (`0x5396D0`), `Gold-` subtracts without an observed clamp
//! (`0x539760`), and `AFFORD-<n>` (`0x5F1A10`) performs an unsigned compare
//! `n <= gold`.

/// Add `amount` to `gold`, wrapping like a 32-bit register add.
pub fn gold_add(gold: &mut u32, amount: u32) -> u32 {
    *gold = gold.wrapping_add(amount);
    *gold
}

/// Subtract `amount` from `gold` with 32-bit wrapping.
///
/// The reverse-engineered `Gold-` path has no clamp; wrapping preserves that
/// behavior without panicking on underflow.
pub fn gold_sub(gold: &mut u32, amount: u32) -> u32 {
    *gold = gold.wrapping_sub(amount);
    *gold
}

/// `AFFORD-<n>`: true when `n <= gold` (unsigned compare).
pub fn can_afford(gold: u32, cost: u32) -> bool {
    cost <= gold
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_sub_and_afford() {
        let mut gold = 7;
        assert_eq!(gold_add(&mut gold, 10), 17);
        assert_eq!(gold_sub(&mut gold, 5), 12);
        assert!(can_afford(12, 12));
        assert!(can_afford(12, 1));
        assert!(!can_afford(12, 13));
        assert_eq!(gold_sub(&mut gold, 100), 0u32.wrapping_sub(88));
    }
}
