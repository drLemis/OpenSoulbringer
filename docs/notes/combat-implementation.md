# Combat Implementation (Phase 4.4)

Status: implemented in `src/combat/`. Tests: `tests/combat.rs`, 40 passing.

The authoritative reverse-engineering notes are `ghidra/notes/ai-combat.md`
and `ghidra/notes/entities.md`. This module is headless and independent of the
live entity, AI, and session types. It reaches live state through
`CombatWorld`, a trait documented with the character/actor offset mapping.

No original file was modified, the original game was not launched, and no
commit was made.

## Module Layout

| File | Contents |
|---|---|
| `src/combat/mod.rs` | Public re-exports, `COMBAT_COMMANDS`, `COMBAT_PREDICATE_PREFIXES`, `handles_command`, `handles_predicate` |
| `src/combat/types.rs` | `CombatantId`, `DamageMode`, `DefenseGroup`, `DefenseProfile`, `DamageWeights`, `Element`, `weapon_damage_mode` |
| `src/combat/error.rs` | `CombatError` |
| `src/combat/rng.rs` | `CombatRng`, `StubRng`, `MsVcRand` |
| `src/combat/damage.rs` | `armored_damage`, `elemental_resistance_delta`, level variance table, verified constants |
| `src/combat/state.rs` | `CombatState`, `CombatWorld`, attack commands/timers, damage/death/respawn, reward hooks, commands, predicates, snapshots |

## Public API Summary

### RNG

- `CombatRng::next_rand(&mut self) -> i32` returns a 15-bit value in
  `0..=32767`, matching the MSVC CRT `_rand()` wrapper at `0x006a857f`.
- `StubRng::new(&[i32])` returns queued values in order, then a configurable
  fallback (0 by default); `calls()` and `remaining()` expose test accounting.
- `MsVcRand::new(seed)` implements the MSVC LCG:
  `state = state * 214013 + 2531011`, result `(state >> 16) & 0x7fff`.
  `Default` uses seed 1; its sequence starts `41, 18467, 6334, 26500, 19169`.
- Any RNG value outside `0..=32767` returns `CombatError::RngOutOfRange`.

### Armored damage (`0x0045ce20`)

- `armored_damage(&DefenseProfile, DamageMode, base, DamageWeights, &mut rng,
  na_bypass) -> Result<i32, CombatError>` returns the signed HP delta, negative
  for damage (`-sum` in the original).
- `LEVEL_VARIANCE_TABLE` contains the 70 extracted `f32` entries from
  `0x006b8260`; `level_variance_range(level)` ports `FUN_00466154`, including
  the `+5.0` per excess level above 69 and truncation.
- `weapon_damage_mode(ai_kind_present, damage_type)` ports the `0x0041b4e0`
  defense-mode selection.
- `CONTACT_198_BASE_DAMAGE`/`CONTACT_198_WEIGHTS` are `30` and
  `DamageWeights::new(0.1, 0.1, 0.8)`.
- `CONTACT_C8_BASE_DAMAGE`/`CONTACT_C8_WEIGHTS` are `50` and
  `DamageWeights::new(0.0, 1.0, 0.0)`.

### Scripted elemental resistance (`0x0045df48`)

- `elemental_resistance_delta(resistance, amount, &mut rng)` returns the signed
  HP delta for one non-NA elemental command and consumes one RNG value.
- `Element` maps to the character resistance offsets: fire `+0x90`, spirit
  `+0x94`, air `+0x98`, earth `+0x9c`, water `+0xa0`; normal has none.

### Combat state and world adapter

`CombatState` owns:

- `attacks: BTreeMap<CombatantId, AttackSlot>` for deterministic snapshot and
  tick ordering;
- `events: Vec<CombatEvent>` pending damage, death, attack, and reward events.

Key methods:

- `issue_attack(world, actor, command)` and `issue_attack_request(world,
  AttackRequest)` validate and install an attack controller; return
  `AttackIssueOutcome::Started` or `RejectedBusy`.
- `tick(dt_ms) -> Result<CombatTickReport, CombatError>` advances active
  windows and cooldowns deterministically.
- `snapshot() -> CombatSnapshot` returns actor attack slots (sorted by actor ID)
  and pending events; `events()`, `drain_events()`, `pending_rewards()`,
  `is_busy()`, `attack_phase()`, and `attack_snapshot()` expose read-only state.
- `subtract_hp(world, target, delta, source, rng)` implements `0x0045e1ac`.
- `apply_armored_hit`, `apply_armored_hit_mode`, `apply_hit_198`,
  `apply_hit_c8`, `apply_normal_damage`, `apply_elemental_damage`, and
  `apply_subtract_hp` apply hit/damage entry points.
- `clear_damaged(world, target)` ports `0x00458b94`.
- `handle_command(command, args, world, rng) -> Result<CombatCommandResult,
  CombatError>` and `handle_predicate(atom, world) -> Result<bool,
  CombatError>` are the script-facing entry points.

`CombatWorld` requires only lookup and stat access (`resolve_name`, `contains`,
`defense_profile`, `elemental_resistance`, `hp`, `max_hp`, `set_hp`,
`damage_flags`, `set_damaged`, `is_player`). All AI/notification/reward hooks
have defaults.

### Snapshots

`CombatSnapshot` contains:

- `actors: Vec<AttackActorSnapshot>` with `actor`, `command`, `phase`, `busy`,
  `controller_active`, `elapsed_ms`, `window_remaining_ms`,
  `cooldown_remaining_ms`, and `cooldown_ms`;
- `pending_events: Vec<CombatEvent>`.

Event variants cover `AttackStarted`, `AttackRejectedBusy`,
`AttackControllerInterrupted`, `AttackWindowClosed`, `AttackCooldownFinished`,
`DamageApplied`, `DeathAnimation`, `PlayerRespawned`, `PlayerDied`,
`DamagedCleared`, and `Reward`. `drain_events` empties the pending list without
changing attack slots.

## Formula Port Notes (`0x0045ce20`)

Verified steps ported by `armored_damage`:

1. If `na_bypass` is true, return `-base` immediately. No defense profile or
   RNG is touched.
2. Variance range comes from `FUN_00466154(target)`: level `> 69` uses table
   index 69 plus `5.0 * (level - 69)`; the result is truncated to `i32`.
3. First RNG call (variance):
   `variance = trunc(R * _rand() * 2^-15)`, then `d0 = base - variance`.
4. Split `d0` into three bases. The original receives `ST0`, first stack float,
   and second stack float; the verified mapping is:
   - channel 0 base = `d0 * st0`;
   - channel 1 base = `d0 * s2` (second stack argument);
   - channel 2 base = `d0 * s1` (first stack argument).
5. Select the target defense group by mode:
   - mode 0: stat `+0x3c`, factors `+0x40`, `+0x44`, `+0x48`;
   - mode 1: stat `+0x4e`, factors `+0x50`, `+0x54`, `+0x58`;
   - mode 2: stat `+0x5e`, factors `+0x60`, `+0x64`, `+0x68`;
   - mode 3: stat `+0x6e`, factors `+0x70`, `+0x74`, `+0x78`.
   The stat is sign-extended `i16`; factors are `f32`.
6. For each channel `i` in order 0, 1, 2, call `_rand()` once:
   - `D_i = stat * factor_i * 0.5` evaluated in the original x87/double
     precision;
   - `C_i = C_i_base - trunc(D_i * _rand() * 2^-15) - D_i`;
   - if `C_i < 0`, clamp `C_i` to `0`.
7. Sum clamped channels. The assembly adds channel 1 + channel 2 first, then
   adds channel 0. Truncate the sum toward zero and negate it.

RNG call order is therefore: variance, channel 0, channel 1, channel 2 — four
calls on every non-NA, alive armored hit, regardless of zero weights or zero
defenses. The NA bypass path and the dead-target early return make zero calls.

Integer/float conversion semantics:

- All `f32` weights/factors are widened exactly to `f64`; multiplication,
  subtraction, and clamping follow the original double/x87 results.
- Intermediate double-to-int conversions truncate toward zero. The inline MSVC
  conversion in the original returns 0 for magnitude below 1 and handles sign
  separately; `trunc_f64_to_i32` matches the truncation behavior and returns
  `CombatError::DamageOverflow` for non-finite or out-of-`i32` values instead
  of wrapping.
- The original x87 stack keeps some intermediates in 80-bit precision. The Rust
  port uses `f64`; products here have small integer or exact binary inputs in
  tested cases, but a rare halfway rounding difference at the 80-to-64-bit
  boundary is theoretically possible. This is noted as a fidelity gap rather
  than a verified difference.

## Scripted Elemental Resistance (`0x0045df48`)

Verified behavior ported by `elemental_resistance_delta`:

- `x` is the target resistance `f32` widened to `f64`; `amount` is the positive
  scripted amount.
- Local scaled amount:
  - `x <= 0`: `3 * amount`;
  - `x >= 1`: `-3 * amount`;
  - `0 < x < 1/3`: `(3 * amount) * (1 - 3x)`;
  - `1/3 <= x <= 1/2`: `0`;
  - `x > 1/2` (and `< 1`): `(-3 * amount) * (2x - 1)`.
- `local = scaled * 0.25`; `local_int = trunc(local)`.
- One `_rand()` call: `term = trunc(local_int * _rand() * 2^-15)`.
- Delta `= trunc(-(local * 3 + term))`.

The resistance ranges `[1/3, 1/2]` produce zero delta, and resistance above
`1/2` yields a positive delta (healing/absorb) because the local scaled value
becomes negative. These outcomes are direct consequences of the verified
formula. Only `NA` commands bypass this function and negate `amount` directly;
they make zero RNG calls. Scripted normal damage (`0x0045b3f8`) is flat and
negates the amount without resistance or defense.

## Shared HP / Death / Respawn Semantics (`0x0045e1ac`)

`subtract_hp` performs, in order:

1. Validate target and optional source exist.
2. Player `+0xa8 & 2` guard returns a skipped outcome.
3. Relation hook: raw `3` suppresses damage; raw `-1` normalizes to `0`.
4. Target HP `== 0` returns skipped `AlreadyDead` before any mutation or RNG.
5. Set damaged bit 0 through `set_damaged(target, true)`.
6. Remove an active combat attack slot (AI `+0xa4` controller interrupt) and
   call `notify_damaged`.
7. Compute `hp + delta`; values below zero clamp to 0. Positive results above
   `i16::MAX` return `DamageOverflow` before state mutation. Then call
   `set_hp`.
8. Emit `DamageApplied`.
9. At zero HP:
   - player with `player_respawn_on_zero` (`DAT_0355632c`) is restored to
     `max_hp`, emits `PlayerRespawned`, and returns `respawned=true`,
     `died=false`;
   - player without `generic_death_on_player_zero` (`DAT_0357dbd0`) calls
     `on_player_died` and emits `PlayerDied`;
   - generic death selects a code with `select_death_animation_code` and calls
     `notify_death_animation` (AI `+0xa8`).

`select_death_animation_code` ports the verified style/relation branches:

- relation `0`:
  - style `0`: one rand, bucket 0 -> code 7, bucket 1 -> code 5;
  - style `-1`, `1`, or `3`: one rand, bucket `0..3` -> codes `0, 3, 4, 6`;
  - style `2`: one rand, bucket 0 -> 3, bucket 1 -> 2;
  - style `4`: one rand, `trunc(rand * 8 * 2^-15)` -> codes `0..7`;
  - other styles: code 0 with no rand;
- relation `1`, `2`, or `4`: code 0 with no rand;
- relation `3` or `5`: no AI `+0xa8` call and no rand.

## Attack Commands and Timer Model

Supported attack commands (`ATTACK_COMMANDS`):

| Script command | Token shape | AI vtable offset |
|---|---|---|
| `AttackDemo` | `AttackDemo <actor> [ignored]`; accepts 2 or 3 tokens | `+0x124` |
| `AttackDemo2` | `AttackDemo2 <actor>` | `+0x128` |
| `StaticAttack` | `StaticAttack <actor>` | `+0x2d0` |
| `MeleeAttack` | `MeleeAttack <actor>` | `+0x2d4` |
| `StaticMeleeAttack` | `StaticMeleeAttack <actor>` | `+0x2e8` |
| `MeleeAttackBlands` | `MeleeAttackBlands <actor>` | `+0x358` |
| `StaticMeleeAttackBlands` | `StaticMeleeAttackBlands <actor>` | `+0x35c` |

Validation:

- `AttackDemo` accepts 1 or 2 arguments; the second is ignored, matching the
  original handler that reads `param_1[1]` for both token counts.
- The other six commands require exactly 1 argument.
- Missing/empty actor names, wrong counts, bad timing, unknown actors, and
  unknown commands return explicit `CombatError` values.

Shared busy guard:

- `issue_attack_request` rejects when `CombatWorld::ai_busy(actor)` is true
  (external AI `vtable+0xb4` guard) or when the combat state already has an
  active or cooldown slot for the actor. Rejection leaves the existing slot
  unchanged and records `AttackRejectedBusy`.
- Accepted requests call `clear_controller` (controller destructor hook), insert
  the attack slot, emit `AttackStarted`, and call `on_attack_started`.
- Each of the seven commands shares the same busy/cooldown state for an actor.

Timing model:

- `DEFAULT_ATTACK_WINDOW_MS = 1200.0` and
  `DEFAULT_ATTACK_COOLDOWN_MS = 2500.0` come from the verified `0x20`-byte
  attack helper constants `0x44960000` (`1200.0f`) and `0x451c4000`
  (`2500.0f`).
- On issue, phase is `Active` with the full window remaining.
- `tick(dt_ms)` closes the window at 1200 ms (`AttackWindowClosed`) and enters
  `Cooldown` with 2500 ms remaining; after cooldown completes
  (`AttackCooldownFinished`), the slot is removed and the actor is `Idle`.
- A single large tick can emit both events in order. `dt_ms` must be finite and
  nonnegative; otherwise `InvalidTickDelta` is returned.
- During both `Active` and `Cooldown`, `busy` is true and new attacks are
  rejected. `controller_active` is true only during `Active`.

Simplification: the exact per-action timing columns in `actions.dat` are open
(parser trace of `0x0040d8d0` was not done). The two verified controller
constants are used as the shared window and cooldown rather than parsing
per-action rows.

## Script Command Mapping

### Action commands

| Command | Args | Behavior |
|---|---|---|
| `SubtractHP <char> <amount>` | 2 | Resolve char, parse `i32`, pass `amount` directly as the signed HP delta to `0x0045e1ac`. A negative script amount reduces HP; a positive amount adds HP. Missing targets return `UnknownCharacter`. |
| `NormalDamage <char> <amount>` | 2 | Validate alive, negate `amount` (checked), apply through `0x0045e1ac`. |
| `NormalDamageNA <char> <amount>` | 2 | Same effective path as `NormalDamage`; the original NA flag wraps `0x0045b3f8`, which does not consult defense. |
| `FireDamage` / `EarthDamage` / `WaterDamage` / `AirDamage` / `SpiritDamage` | 2 | Validate alive, call `elemental_resistance_delta` with the element resistance float (one RNG call), then `0x0045e1ac`. |
| `FireDamageNA` / `EarthDamageNA` / `WaterDamageNA` / `AirDamageNA` / `SpiritDamageNA` | 2 | Negate `amount` directly, consume no RNG, then `0x0045e1ac`. |
| `ClearDamaged <char>` | 1 | Clear bit 0 of `char+0xa8` through `set_damaged(false)` (other bits preserved), call `on_damaged_cleared`, emit `DamagedCleared`. |
| `AttackDemo` and the other six attack commands | 1 (2 for `AttackDemo`) | Resolve actor and call `issue_attack`; return `Attack(AttackIssueOutcome)`. |
| `AwardEP <flag-key>` | 1 | Look up optional flag value through `lookup_flag`, call `on_award_ep`, store `RewardHook::AwardEp { key, value }` in a pending `CombatEvent::Reward`. |
| `ChangeXP <target> <flag-key>` | 2 | Look up optional flag value, call `on_change_xp`, store `RewardHook::ChangeXp { target, key, value }` in a pending reward event. |

Amount parsing is strict decimal signed `i32` after trimming whitespace.
Non-integers return `InvalidArgument`; values outside `i32` return
`ArgumentOverflow`. Original `atoi` is more permissive.

Unknown command names return `CombatError::UnknownCommand`.

### Predicates

| Predicate | Behavior |
|---|---|
| `DAMAGED-<char>` | Resolves char; tests `damage_flags(id) & 1`. Missing char returns false. |
| `ISDEAD-<char>` | Resolves char; tests `hp(id) < 1` (signed `i16`). Missing char returns true, matching original `ISDEAD-` absence behavior. |
| `INCOMBAT-<char>` | Resolves char; true when the combat state has an active/cooldown slot for the actor or `CombatWorld::in_combat(id)` is true. Missing char returns false. |

Prefixes are matched case-insensitively. Empty names return `InvalidArgument`;
unknown atoms return `CombatError::UnknownPredicate`.

## Verified vs Simplified / Open

Verified and ported:

- `0x0045ce20` armored formula structure, weights/channel mapping, all four
  defense group offsets, `_rand` call order, NA bypass, level table at
  `0x006b8260` and high-level increment (`0x6b8374 - 0x6b8370 = 5`), clamp at
  zero, truncation and negation.
- `0x0045ac40` dead-target check and mode-1 call to `0x0045ce20`.
- `0x005344b0` callback `+0x198`: base 30, weights `0.1 / 0.1 / 0.8`, no
  attacker index.
- `0x00530dc0` callback `+0xc8`: source actor kind 4 check, base 50, weights
  `0.0 / 1.0 / 0.0`.
- `0x0045df48` elemental resistance branches and constants for all five
  elements.
- `0x0045e1ac` ordering: player bit-2 guard, relation handling, already-dead
  check, damaged flag, AI `+0xa4` notification, HP clamp at zero, player
  respawn max HP, player death handler path, generic death animation code
  selection `0..7`, AI `+0xa8` call.
- `0x00457f28` (`SubtractHP` signed delta), `0x0045b3f8` normal damage negation,
  `0x00458b94` damaged-bit clear, and `0x00457c18` NA wrapper.
- Attack command token shapes and the shared busy guard order (busy guard then
  controller replacement).
- Attack timing constants `1200.0f` and `2500.0f`.

Simplified or left as hooks:

- Particle/blood FX, terrain-plane checks, and audio/aggro side effects in
  `0x0045ac40`, `0x0045b3f8`, and the elemental cores are not spawned. The
  `damage_flags & 2` skip-FX guard is observed for the player damage guard.
- `FUN_00689aa0` relation lookup is represented by
  `CombatWorld::damage_relation` (`-1` normalizes to 0; 3 blocks). The original
  relation table behavior behind `DAT_035565c4`/`DAT_035565c8` is not
  reconstructed.
- `FUN_0045fe8c` death outcome is represented by
  `CombatWorld::death_animation_style` (default 0). Post-death audio and the
  `FUN_00469e74`/`0x45fb54` tail are omitted.
- Player death split: `DAT_0355632c` is `player_respawn_on_zero`; the
  `DAT_0357dbd0` condition that lets players fall through to generic cleanup is
  `generic_death_on_player_zero`. The player death handler `0x455f4c` is
  represented by `on_player_died`.
- Controller setup's animation frame/node allocations, engine callback queries,
  and per-command action objects are represented by one attack slot per actor
  with the verified timing constants and `on_attack_started` hook.
- The original busy guard criteria (`AI+0xb4`) are not reverse engineered. The
  model combines the external host busy hook with the combat-owned active and
  cooldown slot; cooldown rejects new attacks until `AttackCooldownFinished`.
- `0x46945c` damage feedback side effect, HUD flag `0x03557b1c`, and
  `0x004693fc` aggro helper are omitted.
- Exact EP/XP character/profile offsets are open. `AwardEP` and `ChangeXP` store
  pending reward hooks and optional `lookup_flag` values rather than mutating
  unverified fields; `on_award_ep`/`on_change_xp` hooks let the session apply
  them.
- `x87` 80-bit intermediate precision is approximated with `f64` as described
  above.
- Negative character levels are clamped to variance table index 0 (the original
  would read before the table).

## Tests

`cargo test --test combat` / `cargo test combat` results for this tree:

- `tests/combat.rs`: 40 passed, 0 failed, 0 ignored.
- Covered areas:
  - MSVC RNG reference sequence, stub accounting/fallback, out-of-range RNG
    error.
  - Level variance table values and levels above 69.
  - Armored damage NA bypass (zero RNG calls), variance truncation, weight and
    channel-to-defense mapping, all four defense modes against hand-computed
    values, channel zero clamping, fractional truncation, and above-69 levels.
  - Weapon defense mode mapping.
  - Elemental resistance branches including the `0.2f32` fractional truncation
    case (`-44`), zero range `[1/3, 1/2]`, absorb/heal branch above `1/2`, and
    NA bypass.
  - Callback `+0x198` base 30 and `+0xc8` base 50/kind-4 gating, dead-target
    no-RNG guard.
  - Scripted normal, elemental, NA, `SubtractHP` signed delta, `ClearDamaged`.
  - `0x0045e1ac` order, clamp at zero, damaged flag, player `+0xa8 & 2` guard,
    relation block, player respawn, player death path, death animation style and
    relation branches, `0..7` code selection.
  - All seven attack commands, `AttackDemo` optional token, validation errors,
    shared busy guard, external busy guard, deterministic ticks across window
    and cooldown boundaries, large tick event order, damage interrupting an
    active controller, deterministic snapshots/events and draining.
  - `DAMAGED-`, `ISDEAD-`, `INCOMBAT-` predicates, reward command pending hooks
    and host calls, command registry sorting, unknown command/predicate and
    argument/overflow errors.

`cargo fmt` was run on the combat source files and `tests/combat.rs`.

## Integration Notes

1. Implement `CombatWorld` in the session/entity adapter. Map fields as
   documented on the trait:
   - `hp`/`max_hp`/`set_hp` <-> `char+0x2c`/`+0x2e`;
   - `damage_flags`/`set_damaged` <-> `char+0xa8` bit 0; `set_damaged` must
     preserve bit 1 and any other bits;
   - `defense_profile` <-> level `+0x24` and the four packed defense groups;
   - `elemental_resistance` <-> `+0x90`, `+0x94`, `+0x98`, `+0x9c`, `+0xa0`;
   - `actor_kind` <-> AI actor `+0x13c` (via `AI+0x25c`/`0x1000a600`);
   - `ai_busy` <-> AI `vtable+0xb4` busy guard (`0x100046e0`);
   - `clear_controller`/`on_attack_started` <-> controller replacement at
     `actor+0x130` and AI action setup;
   - `notify_damaged` <-> AI `+0xa4` (`0x10006e50`), `notify_death_animation`
     <-> AI `+0xa8` (`0x1000a780`).
2. Route canonical script commands listed in `COMBAT_COMMANDS` to
   `CombatState::handle_command`; route `DAMAGED-`, `ISDEAD-`, and `INCOMBAT-`
   to `handle_predicate`. The session should continue routing `SetHP`,
   `HealCharacter`, `KillC`, movement/engage commands, and non-combat commands
   to their owning modules. `ISDEAD-` is listed by both entity and combat
   helpers; both use signed HP `< 1`/absence true, so either owner is safe, but
   do not double-apply side effects.
3. Use one `CombatState` per session/world and a single `CombatRng` source for
   every combat operation so RNG call order stays reproducible. The original
   uses the process-global CRT `_rand()`; `MsVcRand::new(1)` is the default-seed
   candidate and `StubRng` is for fixed tests/replays.
4. Attack collision/hit geometry stays outside this module. The collision
   layer selects the target and calls `apply_hit_198` or `apply_hit_c8` when the
   active attack window collides; the combat state records attack windows and
   cooldowns, not spatial sweeps.
5. Drain `CombatState::drain_events()` after script/update steps to update
   session UI, death actions, reward bookkeeping, and audit logs. Pending
   rewards remain readable in snapshots until drained.
6. `AwardEP`/`ChangeXP` are pending hooks. The session should inspect
   `RewardHook` and apply its real EP/XP storage (or supply flag values through
   `lookup_flag` and implement `on_award_ep`/`on_change_xp`).
7. `CombatantId` is a plain `u32` alias so the adapter can use the original
   character index directly or map a generational handle to a compact ID. The
   damage source `None` represents the original `-1` attacker index.
8. The module has no dependency on `crate::session`, `crate::entity`, or
   `crate::ai`; `src/lib.rs` already exposes `pub mod combat;`, so no other file
   needs to change for the module to compile.
