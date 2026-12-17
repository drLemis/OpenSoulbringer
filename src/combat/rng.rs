//! Deterministic RNG abstraction for the combat formulas.
//!
//! The original engine calls the MSVC CRT `_rand()` wrapper at `0x006a857f`.
//! `_rand()` returns a 15-bit value in `0..=32767`. The armored damage formula
//! calls it exactly four times when active: once for variance, then once per
//! channel in channel order 0, 1, 2. The overflow/NA bypass path and dead
//! target checks call it zero times.

use std::collections::VecDeque;

/// Source of 15-bit random values matching the original `_rand()` contract.
pub trait CombatRng {
    /// Return a value in `0..=32767`.
    ///
    /// Implementations must be deterministic for a fixed seed or sequence.
    fn next_rand(&mut self) -> i32;
}

/// Scripted RNG stub for tests and replay.
///
/// Values are returned in insertion order. Once the queue is empty, the stub
/// returns `fallback` (0 by default). Every call increments `calls()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StubRng {
    values: VecDeque<i32>,
    fallback: i32,
    calls: usize,
}

impl StubRng {
    /// Create a stub returning `values` in order.
    pub fn new(values: &[i32]) -> Self {
        Self {
            values: values.iter().copied().collect(),
            fallback: 0,
            calls: 0,
        }
    }

    /// Create an empty stub that always returns 0.
    pub fn zeros() -> Self {
        Self::new(&[])
    }

    /// Set the value returned after the queued values are exhausted.
    pub fn with_fallback(mut self, fallback: i32) -> Self {
        self.fallback = fallback;
        self
    }

    /// Return the number of `next_rand` calls made so far.
    pub fn calls(&self) -> usize {
        self.calls
    }

    /// Return the number of unused queued values.
    pub fn remaining(&self) -> usize {
        self.values.len()
    }
}

impl CombatRng for StubRng {
    fn next_rand(&mut self) -> i32 {
        self.calls += 1;
        self.values.pop_front().unwrap_or(self.fallback)
    }
}

/// Seedable MSVC CRT `_rand()` compatible generator.
///
/// The state update is `state = state * 214013 + 2531011` (wrapping 32-bit)
/// and the returned value is `(state >> 16) & 0x7fff`, i.e. bits 16..30.
/// The CRT default seed is 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsVcRand {
    state: u32,
}

impl MsVcRand {
    /// Create a generator with `seed`.
    pub const fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    /// Return the current internal state.
    pub const fn state(self) -> u32 {
        self.state
    }
}

impl Default for MsVcRand {
    fn default() -> Self {
        Self::new(1)
    }
}

impl CombatRng for MsVcRand {
    fn next_rand(&mut self) -> i32 {
        self.state = self.state.wrapping_mul(214013).wrapping_add(2531011);
        ((self.state >> 16) & 0x7fff) as i32
    }
}
