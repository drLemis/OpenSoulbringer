# P6.4 wave 1 gameplay fidelity

Status: implemented in `src/inventory/**`, `src/combat/**`, `src/ai/**`, and
`src/session/**`. Research source: `ghidra/notes/gameplay-gaps.md`. No original
game file was modified, the original game was not launched, and no commit was
made.

> **Update 2026-12-19 (#76).** Later wave 1 and #76 work supersede the
> event/status-only scroll and wand behavior and the direct entity damage
> description below. Scroll and wand casts now execute deterministic world
> effects after the `SpellCast` event and do not shift Seculorum. Timed
> poison/sickness damage and bomb detonations now route through
> `CombatState::apply_normal_damage` with combat events, death handling, and AI
> mirroring. See `docs/notes/magic-implementation.md`.

## 1. `actions.dat` parser

- Added `src/inventory/actions.rs` (re-exported by `src/inventory/mod.rs`).
- Record shape: 26 whitespace tokens per `START ... END` line, maximum 1000
  records, 44-byte (`0x2c`) record stride. Blank lines are ignored.
- Typed `ActionRecord` fields match the verified token mapping:
  - token 1 `id` (`i32`, unique);
  - token 2 `object_id` (`#` = `None`);
  - token 3 `label` (`actNNN`/dictionary key);
  - token 4 `sound_key` (`adNNNN` or `#`);
  - token 5 `param_5` (`i32`);
  - tokens 6..13 and 21..24 flags:
    `0x02/0x01/0x04/0x08/0x10/0x20/0x40/0x80` then
    `0x100/0x200/0x400/0x800`, plus `flag_tokens: [u8; 12]`;
  - token 14 `weapon_class` numeric value and raw token
    (`M1H`/`F1H`/`dagger`=1, `M2H`=2, `MSL`=3, other=0);
  - token 15 `param_15` (`u16`);
  - token 16 `capture` (`#` = `None`);
  - token 17 `param_17` (`i32`);
  - token 18 `param_18` (`u16`);
  - token 19 `param_19` (`i32`);
  - token 20 `spell_label` (`#` = `None`);
  - `raw_tokens: Vec<String>` preserves all 26 original tokens, including
    unknown/opaque data.
- Errors: missing `START`/`END`, truncated or oversized record, invalid
  integer/flag token, duplicate ID, record-table overflow, and file I/O errors.
- API: `ActionsFile::parse_str`, `parse_bytes`, `load`, `parse_actions_str`,
  `parse_actions_bytes`, `load_actions_file`; lookup `get`, `records`,
  `records_by_id`, `item_use_records`, `weapon_action_count`.
- `ActionRecord::attack_timing` returns the verified wrapper constants and
  preserves the action's capture/animation parameters.

## 2. Full item-use runtime effects

- Added `src/inventory/item_effects.rs` with `ItemEffectRuntime`,
  `ItemEffectSnapshot`, `ItemEffectEvent`, `ItemEffectTickAction`.
- Timed slots (`0x466bbc`):
  - 100 slots (`MAX_TIMED_EFFECTS`), stable slot indices `0..99`, duration
    `100 s` default, strength `0.5` default, handler kinds `Heal`, `Mana`,
    `Damage`, `Shield`, `Cure`, `Status`.
  - The 101st allocation is rejected and counted in
    `timed_effect_rejections`.
- Status array (`0x035559a4`):
  - 32-slot capacity (`MAX_STATUS_EFFECTS`); same-owner/same-name apply
    refreshes the duration.
  - `ptn_haste`/`ptn_strength` use the verified `1000.0 s` duration.
- Afflictions (`0x02092f68`):
  - `Poison`, `Sickness`, `Mad`, `Drunk` kinds; safe cap 64.
  - Poison damage per one-second tick is `max(1, round(strength))`.
  - Sickness emits zero-damage tick events and expires after `100 s`.
  - `ptn_curing`/`herb_cure` remove the first matching affliction.
  - `ale`/`ptn_booze` add the drunk state; `mshrm_bigmana`/`mshrm_sick` add
    sickness.
- Timed tick model (approximation, documented in code):
  - One simulated second per tick (`TIMED_EFFECT_TICK_MS = 1000`).
  - Heal/mana slots add `strength` per tick; fractional amounts accumulate per
    slot and only whole integer points are applied.
  - The per-handler original amount math remains open.
- Bombs (`0x47e7dc`/`0x47e61c`/`0x47e45c`/`0x47e29c`):
  - Deterministic `1000 ms` fuse, owner-centered area effect, per-kind
    approximate damage/radius:
    - `hurt_bomb`: 30 damage, radius 150;
    - `poison_bomb`: 10 damage + poison affliction (strength 10), radius 150;
    - `explode_bomb`: 60 damage, radius 225;
    - `skeleton_bomb`: 20 damage, radius 150.
  - The original helper parameters/radii remain open; session applies area
    damage and records `BombDamage` events.
- Scrolls/wands:
  - Scrolls consume one stack unit; wands consume one charge and keep the
    wand. Empty wands report `applied=false` and emit no effects.
  - Each cast emits `SpellCast` with source `scroll` or `wand`.
  - Buff spells `haste`, `strength`, `shield`, `rage`, and `firefly` also add
    a `100 s` status.
  - Update 2026-12-19 (#76): `GameSession::use_item` now runs
    `apply_item_spell_world_effect` after the item-use events. This executes
    the mapped scroll/wand damage, status, cure, teleport, banish, or marker
    effect through the shared combat/item pipeline. Scroll and wand casts do
    not alter Seculorum. Map effects and failure markers are documented in
    `docs/notes/magic-implementation.md`.
- Messages/key/script hooks:
  - Flute IDs `60..=64` post `BFLUTE1..5`; `mortan_scroll` posts
    `BMORTAN_TEL_SCROLL`; `bart_scroll` posts `BBART_SCROLL_ON_FAITHSTONE`.
  - Key/door IDs (`32..=44` except empty callbacks `36`/`43`) emit
    `KeyDoorHook` with marker `nf_tdoor`.
  - `talendrah` emits `ScriptHook { label: "talendrah" }`.
- Session integration:
  - `GameSession::use_item` applies immediate HP/mana, acid damage
    (`mshrm_acid`, 50), and then applies the runtime spec. Scroll and wand
    `SpellCast` events then run their world effects. All events append to
    `pending_events` as `SessionEvent::ItemEffect`.
  - `GameSession::tick` runs the item-effect tick after entity tick (step 4b).
    Heal/mana actions keep direct handling. Timed damage and bomb area damage
    now route through `apply_session_normal_damage` (shared combat pipeline,
    death handling, AI mirroring) as documented in
    `docs/notes/magic-implementation.md`.
  - `GameSnapshot` gains `item_effects: ItemEffectSnapshot`; transient state
    is cleared in `persistent_snapshot`, map load, and save load.
  - Accessors: `GameSession::item_effects`, `item_effects_mut`,
    `item_effect_snapshot`.
- `mshrm_poison` now carries `poison_strength = Some(10.0)` (two timed slots
  plus poison affliction).

## 3. Attack timing and special death tail

- Verified outer wrapper constants exported from `src/combat/state.rs`:
  - approach/engage distance `2500.0` (`+0x14`);
  - attack distance `1200.0` (`+0x10`);
  - active window `1200 ms`;
  - base cooldown `2500 ms` (`+0x18`);
  - random cooldown jitter `1100 ms` (`FUN_1005c5f0(1100.0)`), giving next
    attack delay range `[2500, 3600)` ms.
- `AttackTiming::wrapper`, `wrapper_cooldown_range_ms`,
  `with_wrapper_cooldown_roll`, `wrapper_attack_timing`,
  `CombatState::issue_attack_with_wrapper_roll`.
- Existing deterministic default `1200 ms` window and `2500 ms` base cooldown
  are kept because the per-action `actions.dat` column mapping to window
  durations is still open.
- `ActionRecord::attack_timing` maps each record to the verified wrapper
  constants and returns the action's capture parameters unchanged.
- Death animation tail:
  - `CombatWorld::special_death_flag` reads cinfo profile `+0x34`
    (`FUN_00689b20`).
  - New `select_death_animation_code_with_flag`: special flag returns code `4`
    with zero RNG calls; otherwise delegates to the existing relation/style
    selector.
  - `CombatState::subtract_hp` uses this path and emits `DeathAnimation`.
  - Session adapter maps the target character's matched cinfo profile
    `special_death_flag`.

## 4. Wave 1 AI and collision extras

- Added `src/ai/collision.rs`:
  - `BoundingExtents` broad-phase AABB, box/circle narrow-phase
    `CollisionShape`, `CollisionProxy` with `+0x2c` group and `+0x58` flags.
  - Exact confirmed filter masks: same ID/group skip; `other & 0x800`,
    `self & 0xb00`, `other & 0x300`; symmetric low-byte pair `0x41` with the
    other side `0x80`; `0x10` facing limiter helper.
  - `dispatch_collision` returns `PrimaryContact198`, `PrimaryStub150`,
    `SecondaryStub19C`, or `SecondaryStub1A0`. Per-class narrow-phase math and
    the stub/live selection condition remain open.
- Controller wrapper fields/constants:
  - `EngageController`: `path_margin` (100), `destination_cell`,
    `path_failed_flag`, `wait_flag`, `path_distance`;
  - `WanderController`: `path_length_threshold`, `path_distance`,
    `max_refill_waypoints` (10);
  - `FollowController`: `long_range`, `within_range`, squared activation
    threshold `750^2`/`1000^2`;
  - constants `ENGAGE_PATH_MARGIN`, `ENGAGE_BASE_ARRIVAL`,
    `WANDER_PATH_MARGIN`, `WANDER_MAX_REFILL_WAYPOINTS`,
    `FOLLOW_RANGE_NORMAL`, `FOLLOW_RANGE_LONG`.
- Busy guard:
  - `original_busy_guard(0x114, 0x98)` implements
    `if 0x114 == 0 { false } else { 0x98 == 0 }`.
  - `AiActor`/`ActorSnapshot` preserve `busy_guard_114` and `busy_guard_98`;
    `AiEngine::set_busy_guard_fields` derives the guard from them.

## 5. Tests and results

New synthetic tests:

- `tests/inventory_wave1.rs` (5 tests): parser fields/flags/weapons/opaque
  tokens and all item-use records; malformed/truncated errors; timed
  heal/mana/status/expiration/capacity; poison/sickness/cure/drunk/snapshot;
  bombs/spells/messages/key/script hooks.
- `tests/session_item_effects.rs` (3 tests): session food/potion/timed
  ticks/status/mana drain; poison/sickness/cure/acid/`herb_bheal` double
  consumption; session bombs/spells/wand charges/messages/key hooks.
- `tests/combat_attack_timing.rs` (3 tests): wrapper constants and jitter
  range; window/cooldown transitions with jitter; special death flag code 4
  without RNG.
- `tests/ai_collision.rs` (3 tests): broad/narrow phase shapes and callback
  dispatch; group/flag mask filters; controller fields, thresholds, and busy
  guard formula.
- `tests/inventory_wave1_real_data.rs` (2 ignored tests): real
  `actions.dat` parse (368 records, 82 item-use records, 182 weapon actions,
  IDs `0..=693`, 160 flag-bearing records, 335 `act*` labels, 92 null object
  IDs) and real `obj.dat` food/potion/scroll/wand scenario with deterministic
  ticks.

Commands/results:

- `cargo test --lib --tests` (default, shared tree): all binaries passed,
  605 passed, 0 failed, 56 ignored.
- With `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:
  ignored suites `ai_nav`, `dialogue_real_data`, `inventory_real_data`,
  `inventory_wave1_real_data`, `save_original_data`, `session_ai_combat`,
  `session_closure_p1_real_data`, `session_closure_real_data`,
  `session_fidelity`, and `session_real_data`: 24 passed, 0 failed. This
  includes the existing `save-1` byte-identical resave tests.
- `rustfmt --edition 2024` was run on all changed source/test files.

Original-data parse output:

- `actions.dat`: 368 records, 82 item-use actions, 182 weapon actions, IDs
  `0..=693`; all 82 item-use object IDs match `ITEM_USE_OBJECT_IDS`.

## 6. Remaining P6.4 gaps

1. **Timed handler math**: exact per-tick heal/mana/poison/shield/status
   formulas and `0x004585a8` terrain-plane side effect are still open; the
   one-second tick/fractional accumulation model is documented and
   deterministic.
2. **Bomb/spell world callbacks:** exact bomb radii/fuse and scroll/wand spell
   projectiles, area targeting, and visual/audio effects remain open.
   Update 2026-12-19 (#76): scroll/wand world effects now run deterministic
   damage/status/teleport/banish markers through the shared combat pipeline,
   and bomb damage uses the normal-damage death pipeline. Exact retail
   coefficients and visual effects remain approximate
   (`docs/notes/magic-implementation.md`).
3. **Attack column mapping**: decoded in `docs/notes/combat-action-timing.md`
   (token 5 cost, token 15 frame index, token 17 capture resource, token 18
   execution mode, token 19 skill requirement, token 20 school, cinfo ability
   range/cooldown floats) with shared player/AI action timing and active-window
   damage. Model action-set frame durations (`0x0218375c`) remain open and the
   per-frame windup/active/recovery split is documented as a fallback.
4. **Collision narrow-phase/selection**: per-class `+0x50` shape math and the
   condition choosing live `+0x198` versus stub `+0x150`/`+0x19c`/`+0x1a0`
   remain open; mask filtering and AABB/circle geometry are implemented.
5. **Death animation constants**: exact probability constants at
   `0x0367b760..0x0367b788` remain open beyond the special death flag path.
6. **AI controllers**: exact Engage/Wander/Follow/attack decision branches,
   filter/rectangle/guard wrapper behavior, sight/LOS/provocation predicate,
   and cross-system tick order remain open.
7. **Pathfinding**: original grid graph search (`0x10062030`/`0x10060980`)
   and surface-category rules remain open; fallback A* is still used.
8. **Loot / shop**: loot generation/chance, `WillBuy`, and remaining
   `actions.dat` columns remain open.
