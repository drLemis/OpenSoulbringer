# P6.4 wave 0 gameplay fidelity

Status: implemented in `src/combat/**`, `src/entity/**`, `src/inventory/**`,
`src/dialogue/**`, `src/ai/pathfind.rs`, `src/ai/engine.rs`, and
`src/session/**`. Research source: `ghidra/notes/gameplay-gaps.md`. No original
game file was modified, the original game was not launched, and no commit was
made.

> **Update 2026-12-19.** This wave 0 note records the initial item-use
> foundation. Later wave 1 and #76 work added timed-effect slots and ticking,
> status runtime consumers (movement, HUD, combat bonuses), scroll/wand world
> effects through the shared combat pipeline, and magic/spellbook state.
> Statements below that item-use world effects or timed damage remain open are
> superseded by `docs/notes/gameplay-fidelity-wave1.md` and
> `docs/notes/magic-implementation.md`.

## 1. Update order (newest-first / reverse insertion)

- **Evidence**: `FUN_10038830` prepends each node to the AI map list
  (`map+0x3c` / `map+0x54`), and `FUN_1001a4b0` walks from the head. Newest
  spawned/inserted objects update first.
- **AI actors**: `AiEngine` keeps an explicit prepend-order list
  `actor_update_order`. `spawn_actor` and `restore_actor` insert at the front;
  `remove_actor` removes the ID. Each inner substep uses that list for update
  order and `AiClock::last_update_order`. Normal monotonic spawns therefore
  map to descending `ActorId`; explicit restore order is preserved even when
  IDs are not monotonic. Pre-substep views still snapshot actor positions.
- **Entities**: `EntityStore::tick` visits characters and objects newest-first
  (descending stable ID, matching reverse insertion). `EntityTickReport` exposes
  `character_update_order` and `object_update_order`. Snapshots and save
  records remain ascending ID order so `save-1` stays byte-identical. Doors
  keep ascending ID order; cross-system entity ordering remains open.
- **Spawn mapping**: entity ID / actor ID increases on each spawn, so newest
  spawn = highest ID = first update. Existing save/load suites stay green.

## 2. Normal combat path, damage relation, and SetGoodBad

- **Contact callback correction**: `GameSession` now routes every normal AI
  attack/contact hit through `CombatState::apply_hit_198` (base 30, weights
  `0.1/0.1/0.8`, mode 1), including actor kind `4`. It no longer maps kind `4`
  to `apply_hit_c8`. `apply_hit_c8` (base 50, weights `0/1/0`, kind `4` guard)
  remains only as an explicit debug-overlay/test API.
- **Damage relation**: the cinfo parser now reads token 8 into
  `Profile::relation` (`+0x20`), token 14 into `Profile::special_death_flag`
  (`+0x34`), and token 19 into `Profile::change_xp_value` (`+0x4c`).
  `SessionCombatWorld::damage_relation` resolves the target character's profile
  through the dialogue profile registry and returns its relation; a missing
  character/profile returns `-1`, which normalizes to `0`.
  - Relation `3` blocks damage before HP change and before any RNG roll in
    both scripted damage and armored hit paths (`RelationBlocked`).
  - Relation `-1` behaves as `0`; relation `0` is normal damage.
  - Death animation relation branches remain unchanged (`3`/`5` select none).
- **SetGoodBad**: `SetGoodBad` still updates live alignment and presentation
  factions, and now also writes the character template field `+0x18` (`1` for
  `good`, `0` for `bad`/other) through `EntityStore::set_character_good_bad`,
  stored on `CharacterDefinition::good_bad`. This template field is separate
  from the cinfo damage relation; setting good/bad does not unblock relation
  `3`.

## 3. EP/XP progression

- **AwardEP** (`AwardEP <flag-key>`):
  - Requires the flag to exist (`lookup_flag` returns `Some`).
  - Adds the flag `i16` value to player `Character.ep` (`char+0x34`) with
    wrapping `i32`-style addition.
  - The level is the low byte of `Character.flags` (`char+0x38`); `set_level`
    preserves upper flag bytes. `CharacterSnapshot` exposes `level`.
  - Thresholds use the 41-entry table at `0x006b8410`
    (`EP_LEVEL_THRESHOLDS`), levels `0..=40`. For levels above 40, the threshold
    is `250000 + (level - 40) * 1_000_000` (`level 41 -> 1,250,000`).
  - While `EP >= threshold(level)`, the level byte increments and the session
    `skill_points` counter (`DAT_006b84b4` analogue) increments by `6` per level
    gained. `GameSession::skill_points()` and `GameSnapshot::skill_points`
    expose it; it is transient and reset on save load.
  - Missing player or missing flag produces no mutation.
- **ChangeXP** (`ChangeXP <target-profile> <flag-key>`):
  - Requires the flag to exist.
  - Scans the cinfo profile registry by profile ID (case-insensitive, exact ID)
    and writes the flag `i16` value into `Profile::change_xp_value` (`+0x4c`).
  - Does not modify `Character.ep`. The profile values are exposed through
    `DialogueView::profile_change_xp` and `GameSession::game_snapshot()`.
  - `RewardHook` events remain recorded in the pending reward/session event
    streams.
- Both thresholds and profile writes are covered by synthetic tests and an
  ignored `eriv` scenario.

## 4. Shop pricing

Implemented in `src/inventory/shop.rs` using confirmed formulas:

- **Sell to shop** (`0x0063cfe4`, factor `F = shop+0x24`; the existing
  `Shop::buy_factor` field):
  - `D = def.durability` (`+0x44`, i32), `d = instance.durability` (`+0x0e`),
    `V = def.value` (`+0x4c`).
  - `D == 0`: `P = V * F`.
  - Else: `P = floor(V / 2) * (floor(d / D) + 1.0) * F`.
  - `F == 0.0 -> 0`; else `P < 1.0 -> 1.0`; result `trunc(P)`.
- **Buy from shop** (`0x0063e910` modes 2/7, factor `F = shop+0x28`; the
  existing `Shop::sell_factor` field):
  - `P = V * F`; `F == 0.0 -> 0`; else `P < 1.0 -> 1.0`; result `trunc(P)`.
- **Repair** (`0x0063e910` modes 4/`0xd`, factor `+0x28`):
  - `P = V * 0.5 * F * ((D - d) / D)`; `P < 1.0 -> 1.0`.
  - `CRUC_SHOP` (`free_repair()` / `free_repair_shop`) returns `0.0`.
  - Zero factor returns `0`; non-positive base durability returns `0`.
- **Identify** (`0x0063e910` mode 3):
  - Containers (`def.is_container()`) return `0`.
  - Non-containers: `P = V * 0.05`; `P < 1.0 -> 1.0`; result `trunc(P)`.
- APIs: `sell_price`, `sell_price_for_item`, `buy_price`, `buy_price_for_def`,
  `repair_price`, `repair_price_for_item`, `identify_price`,
  `identify_price_for_id`, `free_repair`, `price_factors`. Field names were
  kept for compatibility; the offset assignment is documented.

## 5. Pathfind parsers

- **`pathfind.tyy`** complete layout (`20 + 4a + 10b + 48c + 8WH`):
  - header `u32 a, b, c, W, H` (`header.width/height` are the header words,
    equal to level dimensions minus 1).
  - `records_b: Vec<[u8; 10]>` (`b` records), `records_c: Vec<[u8; 48]>`
    (`c` records), `markers: Vec<u32>` (`a` entries), `grid0: Vec<u32>` and
    `grid1: Vec<u32>` (`W * H` entries each). `grid_value`/`grid_row` read
    `grid1`; `grid0_value`/`grid0_row` read `grid0`.
  - Exact length validation with `TruncatedHeader`, `InvalidHeader`,
    `SizeOverflow`, `TruncatedSection`, `TruncatedGrid`, and
    `UnexpectedLength` errors.
- **`pathfind.tyz`** complete layout (`6E + 8N`):
  - `first = N` (`node_count`), `second = E` (`edge_count`),
    `neighbors: Vec<u16>` (E), `weights: Vec<u32>` (E), `table: Vec<u16>`
    (`4N - 4`).
  - Exact length validation and `N > 0` check; errors match the `.tyy` style.
- Fallback nav (`NavGrid` A*/BFS) is unchanged and still used by controllers.
- The ignored real-data test parses all 58 shipped map `.tyy`/`.tyz` files,
  checks exact size formulas, record/array lengths, `altomb4` counts
  (`a=1230,b=318,c=155,W=H=127` and `N=1061,E=4824`), and value ranges.

## 6. Container weight

- `Inventory::add_item` does not enforce `ItemDef::container_max_weight`.
  Research shows definition `+0x51` has no call sites in the EXE; the getter is
  unused. `fits_weight` remains an optional query helper.
- `container_max_weight` stays stored as `u16` to preserve retail tokens
  `500`/`1000`; no weight rejection is added.
- Test inserts two weight-100 items into a container with max weight 50 and
  succeeds.

## 7. Dialogue

- Added `skip_flag` (`0x0355910c`) and `abort_flag` (`0x02b92004`) to
  `Dialogue` and `DialogueView`, with `skip_flag()`, `abort_flag()`,
  `set_skip_flag`, `set_abort_flag`, `clear_interrupt_flags`, and
  `update_input_flags(mode, skip_held, abort_held)`.
- **Frame rules** (`update_input_flags`):
  - `mode == 0` clears both skip and abort flags.
  - `mode != 0`: held skip sets skip; held abort while no choice menu is active
    clears `speaking` and sets abort. Skip/abort held while a choice menu is
    active resolves the menu with `Choice = 0`.
  - Flags persist across mode-nonzero frames with no key held.
- **Line start** (`FUN_005444ac`): abort or skip blocks `Say`/`QuickSay`/
  `UnimportantSay` with no state change (`Say`/`QuickSay` return `Completed`,
  `UnimportantSay` returns `Dropped`). `Say` and `QuickSay` overwrite an active
  line and reset voice part to `'a'`, part index 0, and elapsed ticks 0.
  `UnimportantSay` is dropped while speaking.
- **Choice menu**: skip/abort on entry to `GetChoice` forces `Choice = 0`,
  clears the abort flag (entry-clear rule), and returns `Completed`. Skip/abort
  while waiting closes the menu with `Choice = 0`. Default selection remains
  mouse-only (`hit_test_choice`/`click_choice_at`); `Dialogue::tick()` never
  selects a row, and keyboard selection remains an explicit QoL caller API.
- **AddChoice >16**: the original writes past its 16-slot static array; Rust
  keeps the safe `DialogueError::ChoiceListFull { capacity: 16 }` error without
  mutating rows, documented and tested on both direct and command paths.
- Legacy one-shot `skip_speech`/`cancel_choice`/`skip` remain for callers and
  replay input.

## 8. Item-use effects (partial wave 0)

- Added `src/inventory/item_use.rs`:
  - `ITEM_USE_OBJECT_IDS` maps all 82 actions `0..=81` to their `actions.dat`
    object IDs (`apple..mshrm_nothing`).
  - `item_use_spec(action_id)` / `item_use_spec_for_object_id` describe
    verified effects: immediate HP/mana values, timed heal/mana/status effect
    counts (`100 s`, strength `0.5` defaults), status names
    (`haste`/`strength` at `1000 s`), cures, drunk, sickness, poison strength,
    acid damage, bomb labels, scroll/wand spell labels, flute/message strings,
    key/door marker, `talendrah` hook, stack consume count (1 or 2 for
    `herb_bheal`), and wand charge consume.
  - `CharacterInventory::use_backpack_item` consumes one stack unit through the
    existing delete/decrement rule (or two units for `herb_bheal`) or one wand
    charge; empty wands report `applied=false`.
  - `GameSession::use_item` applies immediate HP (clamped to max HP and skipped
    for dead characters), immediate mana add/drain on `secondary[0]` clamped to
    `i16`, logs outcomes in `item_use_log` / `GameSnapshot::item_use_log`, and
    exposes `item_use_log()`.
  - Update 2026-12-19: later waves implemented timed-effect slots and ticks,
    bomb area damage through the combat death pipeline, scroll/wand world
    effects, status runtime consumers, and magic/spellbook state. Remaining
    open fidelity items: exact per-tick handler math, the `0x4585a8`
    terrain-plane side effect, exact retail spell/status formulas, and visual
    effects (`docs/notes/magic-implementation.md`).

## 9. Tests and results

New/updated synthetic tests:

- `tests/session_fidelity.rs` (5 default tests): newest-first entity/AI update
  order, cinfo relation `3` blocking before RNG and `-1` normalization,
  `SetGoodBad` template field vs relation, `AwardEP` thresholds
  (`74/75`, `149/150`, `249/250`, `250000`, `1250000`, multi-level jump,
  points `+6`), `ChangeXP` profile `+0x4c` only, and session `use_item`
  heal/mana/wand/flute/consumption.
- `tests/inventory.rs` additions: sell/buy/repair/identify formulas,
  durability ratios, zero-factor and minimum-1 clamps, `CRUC_SHOP` free repair,
  container weight non-enforcement, all-82 action mapping and stack/wand
  consumption.
- `tests/dialogue.rs` additions: QuickSay overwrite/voice reset,
  skip/abort frame semantics and blocking, `GetChoice`/menu skip/abort result
  `0`, mouse-only default selection, 17th `AddChoice` safe error, cinfo
  token/relation parsing.
- `tests/ai_engine.rs`, `tests/ai_script.rs`, `tests/session_ai_combat.rs`:
  update-order expectations and actor-kind-4 now asserting `+0x198` base 30
  (HP 100 -> 70) rather than debug `+0xc8`.
- `tests/ai_nav.rs`: full `.tyy`/`.tyz` synthetic layout tests and error cases.
- `tests/session_closure_p1.rs`: updated `ChangeXP` expectation (no EP
  mutation).

Commands/results (this tree):

- `cargo test --lib --tests` -> all binaries passed (0 failed; existing
  ignored count only). `tests/session_fidelity.rs` 5 passed, `inventory` 13
  passed, `dialogue` 20 passed, `ai_engine` 14 passed, `ai_script` 10 passed,
  `ai_nav` 10 passed, `combat` 40 passed, `session_ai_combat` 8 passed.
- With `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:
  - `cargo test --test ai_nav --test session_fidelity --test session_ai_combat
    --test session_real_data --test inventory_real_data --test
    dialogue_real_data --test save_original_data --test
    session_closure_real_data -- --ignored` -> all passed:
    - `ai_nav`: 2 passed (all 58 `pathfind.tyy`/`.tyz` files, nav grid).
    - `session_fidelity`: 2 passed (`eriv` combat/shop/dialogue scenario,
      `save-1` byte-identical resave).
    - `session_ai_combat`: 2 passed (`eriv` deterministic replay, `save-1`
      resave).
    - `session_real_data`: 2 passed (`eriv`/`tpalace`, `save-1` resave).
    - `inventory_real_data`: 2 passed; `dialogue_real_data`: 1 passed;
      `save_original_data`: 1 passed; `session_closure_real_data`: 6 passed.
- `rustfmt --edition 2024` was run on every changed source/test file.

## 10. Remaining P6.4 sub-waves

1. **Item-use full effects** (partly updated by wave 1 and #76): timed
   effect slots and ticks, bomb helpers, spell routines, message/key/door
   hooks, timed status runtime, poison/sickness/cure, and data-driven
   `actions.dat` parsing now have deterministic implementations. Exact
   handler math, `0x4585a8` terrain-plane side effects, and retail formulas
   remain open (`docs/notes/magic-implementation.md`).
2. **AI controllers**: exact Engage/Wander/Follow/Attack fields and constants
   (path margin 100, 10-waypoint Wander, Follow 750/1000 thresholds, attack
   1200/2500/1100 wrappers, guard/filter/rectangle wrappers, sight/LOS and
   provoked field).
3. **Pathfinding algorithm**: replace fallback A*/BFS use on original maps with
   the `0x10062030`/`0x10060980` waypoint/segment search and direct-segment
   query `0x1001b1b0`; decode `.tyy` record fields and `.tyz` table semantics;
   surface category rules `0..9`.
4. **Attack timings**: map `actions.dat` columns and cinfo ability entries to
   capture windows/windups/cooldowns and remove remaining invented constants.
5. **Collision geometry**: bounding extents, AABB broad-phase, narrow-phase
   `+0x50`, collision masks/group filtering, primary/secondary callback slots.
6. **Death animation tail**: `FUN_0045ff3c` code `4` special path and RNG tail
   constants; cross-system tick order (`0x5EDBD4`, `0x58A100`).
