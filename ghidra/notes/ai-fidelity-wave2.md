# AI fidelity wave 2 research notes (P7.4 / issue #51)

Status: read-only Ghidra 12.2 headless decompilation of `data\ai.dll`
(581,632 bytes) and the already-recorded EXE disassembly/decompilation under
`C:\Users\Lemis\AppData\Local\Temp\opencode\*.c`. No original file was
modified and the original game was not launched.

Source project: `C:\Users\Lemis\AppData\Local\Temp\opencode\ai_ghidra`
(`/ai.dll`, preferred base `0x10000000`), processed with
`entity_Query.java` `decomp:` / `asm:` / `callers:` / `dump:`. Ghidra
decompilation labels are `FUN_<va>`; addresses below include the module base.

## 1. Surface categories and map records

### 1.1 `AI+0x24` / `FUN_10003cc0` (Confirmed)

`FUN_10003cc0(map, x, y, raw_category, param_a, param_b)`:

- `if raw_category < 10 { mapped = table[raw_category] } else { mapped = 0 }`.
- Table at `0x1007c0e0` (10 dwords, dumped bytes):
  `[9, 1, 2, 3, 4, 8, 5, 6, 7, 0]`.
- Stores mapped category at `map+0x60[y*map+0x10 + x]`.
- Stores `param_b` at `map+0x64[...]` and `param_a` at `map+0x68[...]`
  (argument order: `param_6` -> `+0x68`, `param_7` -> `+0x64`).
- The AI-side store does not clamp parameters; the EXE loader
  `0x0058f810` clamps both parameters to at least `2` before the call and
  clamps raw categories above `9` to `9` before passing:
  - `invis.dat` active cell (`byte0 != 0`): category = byte1, params bytes
    2/3 (`>= 2`).
  - `hcoll.dat` nonzero with no active `invis` override: category `0`
    (the earlier `9` default is overwritten by `0` in the EXE loader).
  - flat passable cell: category `9`.
  - `.spt` special cell: category = `.spt` record byte at `+0x2a`
    (`DAT_03343f82 + shape_id*0x28`), params `u16` at `+0x2c/+0x2e`
    (`>= 2`).
- No other direct consumer of `map+0x60`/`+0x64`/`+0x68` was identified in
  the examined AI pathfinding/controller functions; their gameplay meaning
  remains **Open**.

### 1.2 `AI+0x2c` / `FUN_10003f20` special-cell pass (Confirmed)

For the cell record at `map+0x30 + cell*0x14`, if `[cell+0x0c]` or
`[cell+0x10]` references a moving object, clear bit `0x2000` in the object's
flags at `+0x58` (`flags &= 0xffffdfff`).

### 1.3 Map layout (`FUN_1002f0e0`, Confirmed field offsets)

Map object is `0x84` bytes (`FUN_10003f60` initializes it):

| Offset | Meaning |
|---:|---|
| `+0x10` | width (EXE calls `AI+0x1c(width-1, height-1)`) |
| `+0x14` | height |
| `+0x24` | `b` raw 10-byte records capacity (`map+0x74 * 10`, default 2000) |
| `+0x28` | decoded `b` records (`map+0x74 * 0x10`, 16 bytes each) |
| `+0x2c` | `c` 48-byte records (`map+0x78 * 0x30`, default 1500) |
| `+0x30` | `0x14`-byte runtime cell records (`width * height * 0x14`) |
| `+0x34` | embedded spatial/collision object (`0xa8` bytes, vtable `1007e11c`; bounds words `+0x28/+0x29 = ((dim<<8)-1)<<6`) |
| `+0x38` | navigation graph object (`0x94` bytes, `FUN_10032fa0(obj,3000,3000,3000)`) |
| `+0x60/+0x64/+0x68` | surface category / paramB / paramA arrays (`width*height*4`) |
| `+0x70/+0x74/+0x78` | capacities 6000 / 2000 / 1500 |

## 2. Pathfinding entry points

### 2.1 `FUN_10062030` — search-window pre-clamp (Confirmed)

`FUN_10062030(world?, floor?, out_x, out_y, callback, margin, result_list)`
reads the destination cell from `**[map/context 0x28] >> 6`. In the EXE
loader `FUN_10020890` clamps destination cells against map dimensions, and
`FUN_10020a40` writes `(dest_cell << 6)` back into the target coordinate pair.

Confirmed clamp shape:

- `target_x = [0x28][0] >> 6`, `target_y = [0x28][1] >> 6`.
- `min_x = target_x > margin ? (int)(target_x - margin) : 0` (same for y).
- `max_x = target_x < extent_x - margin ? (int)(target_x + margin) : extent_x - 1`
  (same for y), where `extent_x = map.width << 8` via `FUN_100429f0`
  (`SHL EAX,8` on map+0x10) and `extent_y = map.height << 8` via
  `FUN_10042a00` (`SHL EAX,8` on map+0x14).
- Writes the current destination cell back to `*out_x/*out_y` and calls
  `FUN_10060980(map, floor, out_x, out_y, min_x, min_y, max_x, max_y, callback, result_list)`.
- `FUN_10020a40` (Engage path request) and `FUN_10021220` (Wander path
  request) pass margin `100.0f` when calling `FUN_10062030`; both first call
  `FUN_1001b1b0` (direct segment) and treat a blocked result as the trigger
  for the path-grid query. Nonzero `FUN_10062030` return sets path-failed
  flag (`+0x88` Engage, `+0x80` Wander done).

`FUN_10060980` itself builds candidate segment arrays from the map/nav
objects (`map+0x38`, `DAT_100b8550`, `DAT_100b8478`), classifies segments
with `FUN_1005ba50` (returns `0..4`), branches worklist nodes on code `4`,
and returns the next waypoint cell or failure. Exact segment emission,
tie-breaking, and the worklist copy order remain **Open**; the Rust fallback
A* is retained.

### 2.2 `FUN_1001b1b0` — direct segment query (Confirmed structure)

- Builds a `0xd8`-byte ray/segment object through `FUN_10066920` from the map
  coordinate pair (`**[map/context 0x28]`), using `nav+0x88 + 1` (`0x44`
  after `nav+0x88 = 0x43` set in `FUN_10003d30`).
- Spatial/collision object is `map+0x34` (`this = [map+0x38]`, `this_00 =
  [this+0x34]`).
- **Filter** `FUN_1001ba90(other, ray)` rejects same nonzero owner `+0x2c`,
  same object, `self/other & 0x800`, `self/other & 0x300`, `& 0xb00` via
  `this`/other? Exact `1001ba90` reads:
  - `if (this->+0x2c != 0 && this->+0x2c == other->+0x2c) return 0`
  - `if (other == this) return 0`
  - `if (this->+0x58 & 0x800 || other->+0x58 & 0x800) return 0`
  - `if (this->+0x58 & 0x300 || other->+0x58 & 0x300) return 0`
  - symmetric low-byte `0x41` vs `0x80` checks.
  (This is the same mask family as the wave-1 collision model; note
  `1001ba90` only checks `0x300` on both sides, while `1001a0b0` checks
  `self & 0xb00`; wave-1 `collision_filters_allow` keeps the full verified
  moving-object rule.)
- **Narrow phase** `FUN_1001bb10(this, ray)` does AABB overlap using
  `+0x34..+0x40` then calls virtual `+0x50(other, 0)`.
- Return `0` = blocked/contact (`ray+0x14 = 1`, `DAT_100a5c98` = blocker);
  return `1` = clear. Callers treat blocked as the reason to run
  `FUN_10062030`.

### 2.3 `.tyy` record decoding (Confirmed fields)

- `FUN_10036180(record10, 0x43, out16)`:
  - if `(record[0] & 1) == 0`, computes `record[1] = FUN_100368c0(x2-x1, y2-y1)`
    and sets bit 0.
  - reads four little-endian `u16` coordinates at offsets `+2, +4, +6, +8`.
  - `FUN_100368c0(dx,dy)` returns an orientation/direction code in `0..15`.
  - writes four shifted `u32` coordinates to the 16-byte output; `0x43`
    threshold shifts/expands bounds when orientation is not flat.
- `FUN_100333b0(nav, c_record_ptr)` appends the 48-byte `c` record pointer
  to `nav+0x4c[count++]`; `FUN_100333e0(nav)` calls `FUN_100363f0` on the
  record with stamp `nav+0x88 = 0x43`:
  - `FUN_100363f0` reads byte `+0x18`: `bit 0x10` = bounded/active flag,
    low nibble `0..7` = direction.
  - `FUN_10036480` and `FUN_100365b0` compute eight corner/limit values from
    `+0x1a`/`+0x1c` `u16` words and direction; runtime writes the 20-byte
    cache at `record+0x00..+0x14` (stamp `+0x00`, cached pair at `+4/+8`,
    `+0xc/+0x10`, boolean at `+0x14`).
- `pathfind.tyz` (`FUN_10033bd0`): `N` at `nav+0x74`, `E` at `nav+0x7c`,
  neighbor `u16[E]` at `nav+0x68`, weight `u32[E]` at `nav+0x70`, table
  `u16[4*N-4]` at `nav+0x6c`.
- `FUN_10033680` builds the graph without a file: for node pairs `(i,j)` it
  tests `FUN_10037f80` orientation (1/2), checks edge validity
  `FUN_10032e60`, fills neighbor/weight arrays, and writes four CSR-style
  boundary arrays in the `4*N-4` table. Exact node indexing/tie-break rules
  remain **Open**.

## 3. Controllers, wrappers, and actor guard

### 3.1 Base controller and Engage/Wander (Confirmed)

- Base controller `FUN_1001f3c0`: `+0x38 = speed * 2000`, `+0x78 = speed *
  2500`, `+0x70 = 20.0f`, `+0x3c = 1`, `+0x2c/+0x2e` destination cell.
- `FUN_100201f0` base update builds path/movement sub-objects using
  `FUN_1006ea20`/`FUN_1006eb20`/`FUN_1002c630` with `70.0f` (`0x42700000`)
  and `0.349...` (`0x3eb2b3ea`); `FUN_10020470` advances sub-controllers with
  wait double `_DAT_1007d9f0 = 3.0` (bytes at `0x1007d9f0` are
  `00 00 00 00 00 00 08 40`; earlier note that called this `0.0f` was
  incorrect).
- **Engage** (`0x10020890`, vtable `0x1007d9fc`, size `0xa0`):
  - constructor clamps destination cell to `FUN_100429f0/FUN_10042a00`
    (map width/height extents), `+0x80=0`, `+0x88=0`, `+0x8c=0`, `+0x98`
    path helper (`FUN_1004f300`).
  - `FUN_10020cf0` (`+0x10` update): if `+0x88 != 0`, clear it and return
    `2` (complete); if `+0x8c != 0`, clear it and return `1` (skip base
    update); else `FUN_100201f0`.
  - `FUN_10020d30` (`+0x18` advance): if path helper has no request and
    `+0x88 == 0`, calls `FUN_10020a40` (path request); if helper nonempty
    calls `FUN_10020470`.
  - `FUN_10020a40` direct `FUN_1001b1b0` first, else `FUN_10062030` with
    margin `100.0f`; failure sets `+0x88 = 1`.
- **Wander** (`0x100210d0`, vtable `0x1007da70`, size `0x98`):
  - `+0x74` restricted flag, `+0x80` done flag, `+0x84` wait flag, `+0x88`
    path length threshold, `+0x8c` path distance, `+0x90` path helper.
  - `FUN_10021220` path request mirrors Engage, loops up to 10
    (`WANDER_MAX_REFILL_WAYPOINTS`) calls of `FUN_10062f50` /
    `FUN_10063520` to append waypoints, sets `+0x8c = FUN_1004fd60(path)`
    (sum of segment distances). If `+0x8c > +0x78` (max 2500*speed scale)
    sets `+0x88 = +0x78`; otherwise `+0x88 = 0`. No path points sets
    `+0x80 = 1`.
  - `FUN_100215c0` (`+0x10`): `+0x80 != 0` clears and returns `2`; `+0x84
    != 0` clears and returns `1`; else base update.
  - `FUN_10021600` (`+0x18`): refill path helper, then base advance.

### 3.2 Restricted wrappers and filter priority (Confirmed structure)

- `AI+0x1b8` (`FUN_10006ef0`) wraps the active controller in a 0x20-byte
  wrapper vtable `0x1007c54c`: `+8 = inner controller`, `+0xc/+0xe = origin
  cell x/y`, `+0x10 = exit distance`, `+0x14 = base/re-enter distance`,
  `+0x18 = random/current trigger distance`, `+0x1c = inner Engage object`.
- `FUN_1002b550` wrapper update: distance from actor coordinate pair to
  stored origin; if no inner Engage and `distance > +0x18`, create Engage
  (`FUN_10020890`) at origin; if inner exists and `distance < +0x10`,
  destroy it and set `+0x18 = FUN_1005c5f0(1100.0) + +0x14`.
- EXE wrappers (`0x005cb120`, `0x005cafa0`, `0x005cac20`, `0x005cae30`,
  `0x005ca910`, `0x005caaf0`):
  - `WanderButAttackOnSight` (`0x5cb120`): `AI+0x188` Wander, pop,
    `AI+0x128` AttackDemo2, pop, `AI+0x174(actor, Attack, Wander)`.
  - `RestrictedWanderButAttackOnSight` (`0x5cafa0`): Wander wrapped with
    `AI+0x1b8(x, y, 350.0, 2800.0)`; AttackDemo2 wrapped with
    `(x, y, 350.0, 3920.0)`; then `AI+0x174(AttackWrapped, WanderWrapped)`.
  - `RestrictedWanderButAttackIfProvoked` (`0x5cac20`) uses additional
    `AI+0x1b4`/`AI+0x1d8` stacking and a `3938.0` (`0x4575a000`) attack
    leash.
  - `BrigandControl6` (`0x5ca910`): same stacked restricted pattern.
  - `WanderButAttackIfProvoked` (`0x5cae30`): stacked Wander/Attack filter
    without rectangle wrapper.
  - `AttackDemoIfProvoked` (`0x5caaf0`): installs/pops guard controller
    `AI+0x17c` (`FUN_10006d90`, vtable `0x1007c870`), installs AttackDemo2,
    wraps it `AI+0x1b8(x, y, 350.0, 2800.0)`, and attaches the popped guard
    through `AI+0x1d8` (`FUN_1000a9e0`).
- Filter controller `AI+0x174` (`FUN_10006c60`, vtable `0x1007c720`, 0x10
  bytes): busy-guard check; destroys current active controller; fields
  `+4 = first controller (arg3)`, `+8 = second controller (arg4)`, `+0xc = 1`.
  - `+0x10` update `FUN_1000d7e0` calls predicate `+0x6c` (`0x1006f260`):
    if predicate `!= 1` sets `+0xc = 1` and advances list at `+4`; if `== 1`
    sets `+0xc = 0` and advances list at `+8`.
  - `FUN_1006f260` returns `(FUN_1005a400(map, "P") == 0)`: it looks up the
    player character `"P"` through engine callbacks, rejects locked/absent
    player, then `FUN_1005a4e0` checks engine target/lock callbacks
    (`+0xcc`, `+0xd0`, `+0xf4`) and a target-history list with a 15.0-second
    timeout (`_DAT_1007e0e0` double `15.0`). In `WanderButAttackOnSight`,
    +4 is AttackDemo2 and +8 is Wander, so visible/recently-targeted player
    runs Attack; otherwise Wander.
- Restricted-wander leash constants: `350.0` (`0x43af0000`), `2800.0`
  (`0x452f0000`), `3920.0` (`0x45750000`), `3938.0` (`0x4575a000`).
- Attack wrapper constants (`FUN_10004940`, all seven attack commands):
  `+0x10 = 1200.0` (`0x44960000`), `+0x14 = 2500.0` (`0x451c4000`),
  `+0x18 = 2500.0`; cooldown reset `FUN_1005c5f0(1100.0) + 2500.0`.

### 3.3 Busy guard exact formula (Confirmed)

`AI+0xb4` `FUN_100046e0(ai, actor)` disassembly:

```
if (actor[0x114] != 0) return actor[0x98] == 0;
return actor[0] != 0;        // returns the dword at actor+0
```

Earlier wave-1 notes omitted the `actor+0` return for `0x114 == 0`; the
Rust model now has `original_busy_guard_with_root(field_0, field_114,
field_98)` and preserves `busy_guard_root` with default `0` so existing
field-based tests stay compatible.

### 3.4 Other confirmed controller hooks

- `AI+0x1cc` (`FUN_1000a8c0`): pop `actor+0x130` returning it and zeroing.
- `AI+0x1d0` (`FUN_1000a8e0`): set `actor+0x130` to arg3, destroying any
  existing controller.
- `AI+0x1d8` (`FUN_1000a9e0`) / `AI+0x1d4` (`FUN_1000a920`): attach a
  controller to the current wrapper's internal list or build wrapper
  vtable `0x1007f57c`.
- `AI+0x17c` (`FUN_10006d90`): replaces active controller with 8-byte guard
  vtable `0x1007c870`; `+0x14` `FUN_10017d70` returns `1` once when stored
  flag `+4` is nonzero then clears it; `+0x04` `FUN_1000d840` resets flag.
- `AI+0xa8` (`FUN_1000a780`): clears `actor+0x130`, `actor+0x12c`,
  `actor+0x134` unless `actor+0x13c == 4`, then zeroes `actor+8`, sets
  `actor+0x120 = 1`, `actor+0x124 = code`.
- `AI+0xf0` (`FUN_1000ad40`) role remains open (not traced this pass).

## 4. Remaining open items

1. Exact `FUN_10060980` search body (segment candidate generation, worklist
   branch copy order, `1005ba50` tie-break, `10065...` outputs) and the
   `FUN_10033680` graph-builder node indexing are not fully decoded; Rust
   keeps deterministic A* fallback and exposes windowed A* plus direct
   segment helpers.
2. `pathfind.tyy`/`tyz` loader integration into the session `WorldMap`
   adapter is not wired; only typed parse views are available.
3. Meaning of stored surface categories `0..9` beyond the remap/store
   evidence was not found in traced AI functions.
4. Base controller movement sub-object path (`100201f0`/`10020470`) and
   attack ability/frame-list timing (`1007c534`/`1007c4d0`) remain open;
   attack wrapper constants are decoded and exported but approach-distance
   behavior remains on the configurable Rust approximation.
5. Exact filter/target-history engine callback semantics (`+0xcc`, `+0xd0`,
   `+0xf4`) and 15-second target memory expiry are not wired into
   `AiActor`; Wander LOS uses the deterministic grid direct segment as a
   documented approximation.
