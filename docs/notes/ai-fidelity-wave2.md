# AI and pathfinding fidelity wave 2 (P7.4 / issue #51)

Status: implemented in `src/ai/**` and tested by
`tests/ai_fidelity_wave2.rs`; research evidence recorded in
`ghidra/notes/ai-fidelity-wave2.md`. No original game file was modified, the
original game was not launched, and no commit was made.

## 1. Decoded rules implemented

### 1.1 Surface categories (`AI+0x24` / `FUN_10003cc0`)

- Confirmed remap table at `0x1007c0e0`: `[9, 1, 2, 3, 4, 8, 5, 6, 7, 0]`;
  incoming categories `>= 10` map to `0`.
- Parameters are stored raw at `map+0x64[cell]` (param B) and
  `map+0x68[cell]` (param A); the EXE loader `0x0058f810` clamps both to at
  least `2`.
- `AiSurface::new(category, param_a, param_b)` now performs the confirmed
  remap and keeps the loader's `>= 2` parameter clamp.
  `AiSurface::from_stored_category` builds an already-remapped surface, and
  `AiSurface::raw_category()` returns the raw loader category.
  `PASSABLE_FLAT` is raw `9` (stored `0`); `HARD_COLLISION_FLAT` is raw `0`
  (stored `9`).
- `AI+0x2c` (`FUN_10003f20`) special-cell pass clears moving-object flag
  `0x2000`; exposed as `clear_special_cell_flag` and
  `COLLISION_FLAG_SPECIAL_CELL_CLEAR`.

Before: `AiSurface::new` clamped categories above `9` to `9` and stored the
raw category, so flat/hard/special categories did not match the AI map arrays.
After: stored categories match `0x10003cc0`; existing surface values built
through `AiSurface::new` remain self-consistent for existing tests.

### 1.2 Path query window and direct segment (`FUN_10062030`,
`FUN_1001b1b0`)

- `FUN_10062030` computes a clamped search window around the destination cell
  using `max(0, target - margin)` / `min(extent, target + margin)` and calls
  `FUN_10060980`. Exposed as `NavGrid::path_search_window(target,
  margin_cells) -> GridSearchWindow`, with `GridSearchWindow::contains`, and
  `NavGrid::find_path_astar_in_window(from, to, margin_cells)`.
- `FUN_1001b1b0` constructs a direct ray/segment, applies the
  `FUN_1001ba90` collision mask/group filter, then AABB and narrow-phase
  `+0x50` tests. Implemented as:
  - `collision::segment_intersects_extents`, `segment_intersects_proxy`
  - `collision::direct_segment_hit(from, to, self_proxy, candidates)`
    (first blocker in deterministic input order)
  - `NavGrid::direct_segment_cells/clear` (deterministic supercover grid
    traversal including corner side cells)
  - `PathProvider::find_direct_path` / `direct_segment_clear`; controllers
    (`steer_toward`) try the direct path before falling back to A*.
- `FUN_10020a40` / `FUN_10021220` both try `FUN_1001b1b0` first and use
  margin `100.0` for the fallback path query. The Rust navigation fallback
  remains A*; `FUN_10060980`'s exact segment/worklist search is still open.

### 1.3 `.tyy` / `.tyz` record views

- `PathfindTyyBRecord` decodes the 10-byte `b` record from `FUN_10036180`:
  byte 0 cached-orientation bit, byte 1 orientation code, four little-endian
  `u16` endpoint coordinates at `+2,+4,+6,+8` (`x1,y1,x2,y2`).
- `PathfindTyyCRecord` decodes the verified `c` source fields at `+0x18`
  (`bounded` bit `0x10`, direction low nibble) and `+0x1a`/`+0x1c` words from
  `FUN_100363f0`/`FUN_10036480`/`FUN_100365b0`; runtime cache bytes
  `+0x00..+0x14` are preserved raw.
- `PathfindTyz::edge(index)`, `edges()`, and `table_entry(index)` expose the
  parsed neighbor/weight pairs and the `4*N-4` CSR-like table.

### 1.4 Controller branches and busy guard

- **Engage** (`FUN_10020cf0` / `FUN_10020d30` / `FUN_10020a40`):
  - destination cell is clamped to the nav grid bounds instead of only `u16`;
  - path failure sets the `+0x88` flag, clears movement and completes on the
    following update (previously blocked Engage stayed active forever);
  - `wait_flag` (`+0x8c`) clears and skips movement for that update.
- **Wander** (`FUN_10021220` / `FUN_100215c0`):
  - path failure removes the Wander controller (done flag `+0x80`) instead
    of looping in `Blocked`;
  - `path_distance` and `path_length_threshold` now follow `10021220`:
    remaining path distance uses the polyline through pending waypoints, and
    the threshold is capped at `+0x78` (run speed scale) when distance exceeds
    it, otherwise `0`;
  - `restricted` now enforces the `1007c54c` leash from the EXE restricted
    wrappers: past `2800.0` from home, return to home until within `350.0`;
  - `attack_on_sight` requires a clear direct segment on the nav grid and
    still respects `attack_if_provoked_only`.
- **Busy guard** (`FUN_100046e0`): exact formula is
  `if (actor[0x114] != 0) return actor[0x98] == 0; return actor[0] != 0`.
  Added `original_busy_guard_with_root`, `busy_guard_root` on `AiActor` and
  `ActorSnapshot`, and `AiEngine::set_busy_guard_fields_with_root`.
  The older two-field `original_busy_guard` remains as a compatibility
  wrapper assuming root `0`.
- **Attack wrapper constants** (`FUN_10004940` and the other attack commands
  plus `FUN_1002b550`) exported:
  `ATTACK_APPROACH_EXIT_DISTANCE = 1200.0`,
  `ATTACK_APPROACH_START_DISTANCE = 2500.0`,
  `ATTACK_COOLDOWN_BASE = 2500.0`, `ATTACK_COOLDOWN_JITTER = 1100.0`, and
  restricted leash constants `350.0`, `2800.0`, `3938.0`.
  Attack approach behavior itself still uses the configurable Rust
  approximation because the inner ability/frame-list controller is open.

## 2. Tests and verification

New tests in `tests/ai_fidelity_wave2.rs` (16 tests):

- surface remap all `0..=15` and inverse/raw category, parameter clamp,
  flat/hard constants;
- fallback `hcoll`/`invis` grid category remap and passability;
- clamped search window and windowed A* (gap in/out of window);
- supercover direct segment clear/blocked, direct-path waypoint storage in
  Engage;
- direct-segment collision query with AABB/circle shapes, miss/hit,
  group/id/mask filters and broad/narrow-phase helpers;
- special-cell flag `0x2000` clear;
- `.tyy` `b`/`c` record decode fields and `.tyz` edge/table accessors;
- Engage path failure completes on the next update;
- unreachable Wander completes instead of sticking;
- Wander remaining distance and `path_length_threshold` cap;
- restricted Wander returns home at `2800.0` and releases at `350.0`;
- Wander LOS and `IfProvoked` gate;
- busy-guard root/0x114/0x98 formula and engine snapshot;
- attack wrapper constants.

Commands/results (2026-12-17):

- `cargo test --test ai_nav --test ai_engine --test ai_collision --test ai_script --test ai_fidelity_wave2`:
  ai_collision 3 passed, ai_engine 14 passed, ai_fidelity_wave2 16 passed,
  ai_nav 10 passed + 2 ignored, ai_script 10 passed; 0 failed.
- `cargo test --lib`: 176 passed, 2 ignored, 1 failed in an out-of-scope
  concurrently edited file: `render3d::pages::tests::page_decode_applies_palette_and_optional_flip`
  expected `[198, 0, 0, 255]`, got `[199, 0, 0, 255]`.
  With that single test skipped:
  `cargo test --lib -- --skip render3d::pages::tests::page_decode_applies_palette_and_optional_flip`
  passes 176/0 failed/2 ignored.
- `cargo fmt --check`: exit 0.
- With `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`
  (read-only original data, no game launch):
  - `cargo test --test session_closure_real_data --test session_closure_p1_real_data -- --ignored --test-threads=1`:
    6 + 4 passed, 0 failed (14.57 s + 5.17 s).
  - `cargo test --test ai_nav -- --ignored --test-threads=1`: 2 passed.
  - `cargo test --test session_ai_combat`: 8 passed, 2 ignored; ignored
    real-data pair 2 passed.

## 3. Remaining gaps

1. `FUN_10060980` waypoint/visibility search and `FUN_10033680` graph build
   are not ported; fallback A* and windowed A* remain. The exact `.tyy`
   `c`-record field semantics beyond `+0x18..+0x1d` and the `tyz` table
   section ordering are open.
2. `pathfind.tyy`/`pathfind.tyz` files are parsed and typed but not wired
   into the session `WorldMap` adapter or `NavGrid`.
3. Surface category gameplay consumers (`map+0x60/+0x64/+0x68` beyond the
   remap store) were not identified in the AI functions traced.
4. Base controller movement sub-object (`100201f0`/`10020470`), attack
   ability/frame-list controller (`1007c534`/`1007c4d0`/`1007c54c`), and
   move/look-at script controller internals remain approximated.
5. Filter wrapper persists two separate inner controllers and switches
   between them on every update; Rust keeps the single Wander -> Attack
   replacement model and only adds the LOS/provocation gate.
6. Target-history memory (`FUN_1005a4e0`, 15 s timeout at `_DAT_1007e0e0`),
   engine target/lock callbacks `+0xcc/+0xd0/+0xf4`, and the `AI+0x17c` guard
   controller state are not wired into session/AI actor state.
7. `AttackDemoIfProvoked` and restricted stack ordering uses the existing
   single-controller approximation; the exact multi-controller stack
   (`1000a920`/`1000a9e0`/`1007f57c`) is open.

## 4. Session wiring notes for the main agent

- No session file was edited. `src/session/ai_combat.rs` already builds
  `AiSurface::new(info.category, ...)`; it now receives the confirmed
  category remap automatically. If raw `.spt`/`hcoll` categories are needed
  elsewhere, use `AiSurface::raw_category()`.
- Optional follow-up: wire `.tyy`/`.tyz` loading into the map/session load
  path and use the typed views; expose `busy_guard_root` through session
  bridges if actor root state is ever populated; add session combat target
  history if exact filter-wrapper switching is wanted.
