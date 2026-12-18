# World and map loading (Phase 4.1)

Status: Phase 4.1 reverse-engineering notes for the GOG/Steam 2000-04-20 build
`E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(3,293,184 bytes, image base `0x400000`). No game file was modified and the
original game was not launched. All work used a temporary Ghidra 12.2 project
outside the repository and read-only inspection of the game data. The helper
script `ghidra/scripts/world_load_Query.java` contains the Ghidra queries used
for this note.

Labels:

- **Confirmed**: read directly from executable instructions, globals, or data.
- **Likely**: strong inference from the code path.
- **Hypothesis**: unverified.

All addresses are virtual addresses with the image base included.

## 1. Level registry and load call flow

### 1.1 `maps.dat` registry

| VA | Role | Evidence |
|---|---|---|
| `0x00672cb0` | Initializes the global `CLevelList` object and calls `FUN_005fa3f0("maps.dat")` | **Confirmed**. Allocates 8 bytes into `DAT_034e9eb0`; count at `+0x00`, list head at `+0x04`. |
| `0x005fa3f0` | Parses each logical line of `maps.dat` into a `0x14`-byte entry | **Confirmed**. Allocates an entry, calls `FUN_005fa640`, prepends it at `+0x10`, increments count. |
| `0x005fa640` | Copies the four fields into four heap strings | **Confirmed**. Entry `+0x00` map code (`ER`), `+0x04` level name (`eriv`), `+0x08` map file name (`east.map`), `+0x0c` start position (`ER_allis_hut_out`), `+0x10` next. |
| `0x005fa2d4` | Finds an entry by map code and returns entry `+0x08` (map file) | **Confirmed**. |
| `0x005fa334` | Finds an entry by map code and returns entry `+0x04` (level name) | **Confirmed**. |

`maps.dat` has 58 entries. Its first line is
`ER eriv east.map ER_allis_hut_out` (double tabs collapse in the tokenizer).
The map code is the two-character key used by map-change requests. The entry
field at `+0x0c` (start position) is parsed and stored, but no runtime consumer
of that field was identified in the EXE.

### 1.2 Level list, level switch, and map load

| VA | Role | Evidence |
|---|---|---|
| `0x0058dc48` | Runtime map load entry: `(levelName, mapFile)` | **Confirmed**. Linear-searches level name at `DAT_035376fc + index*0x100` (count `DAT_034fac14`), stores the byte index in `DAT_03561330`, builds the current level code/name string at `DAT_02140530`, copies `mapFile` to `DAT_02bb3f38`, then calls `FUN_004c2a00()`. |
| `0x0058dc40` | Thin wrapper around `0x0058dc48` | **Confirmed**. Used by new-game startup and editor. |
| `0x0054c694` | Map change by 2-character map code | **Confirmed**. Builds a NUL-terminated 2-char code, calls `0x005fa334` for the level name and `0x005fa2d4` for the map file, then `0x0058bcf8`. |
| `0x0058bcf8` | Level transition orchestrator | **Confirmed**. Saves/tears down state, calls `0x0058dc48`, then `0x0058f810`, restores screen state. |
| `0x0058a100` | Startup/new-game flow | **Confirmed**. For the initial game it calls `0x0058dc40("eriv", "east.map")` (both startup branches use level `eriv`, map `east.map`) and then `0x0058f810`. |
| `0x0058e770` | Debug "test loading map" loop over all levels | **Confirmed**; not the normal map-change path. It uses `0x006b54f6` (`SetCurrentDirectoryA`) with a per-level path buffer at `0x03559330 + index*0x100`, opens `<maps.dat map file>`, loads each map, and calls `0x0058f810`. |

The persistent level-name table starts at `0x035376fc` (records of `0x100`
bytes, one per level), with count `DAT_034fac14`. Its population function was
not traced. The per-level path/name buffer starts at `0x03559330` and also uses
a `0x100`-byte stride. During normal level load the current directory is the
level directory (confirmed by `0x0058e770` calling `0x006b54f6`, which wraps
`SetCurrentDirectoryA`, and by relative opens such as `cam.dat`, `invis.dat`,
`tele.dat`, `hcoll.dat`, and `<map>.hed` in `0x0058f810`/`0x004c2a00`).

### 1.3 `FUN_004c2a00` — map data loader

`FUN_004c2a00` (`0x004c2a00`, body to `0x004c3548`) loads one map. Verified
order:

1. `0x00686fa0`, `0x00687640`: reset per-tile runtime/object state.
2. `0x004c3f30`: load plane/placement tables by replacing the path extension
   of `DAT_02bb3f38` with `.spt` and `.spg`:
   - `.spt` -> `0x03343f60`, records `0x28` bytes, count `DAT_0336b060`
     (plane/slope definitions).
   - `.spg` -> `0x0336b068`, records `0x24` bytes, count `DAT_0338e2e8`
     (use not traced in this phase).
3. `0x004c4ba0`: open the `.hed` sidecar and parse the text lines
   `MAP NAME:%s`, `DIMENSIONS: WIDTH:%d HEIGHT:%d`, `VER:%d`.
   Sets width `DAT_03559124`, height `DAT_03559128`, version `DAT_0347ce6c`,
   and stores the map name in `DAT_02bb3f38`. Current maps report `VER:4`,
   width 128, height 128 (`LICHE.hed`/`EAST.hed`).
4. Load `.map` into the tile array at `0x02bb3f4c`:
   - version `0` and `1` use legacy record parsing in `0x004c2a00`
     (`0x004c3236` and `0x004c30bb`, `0x68`-byte records).
   - versions `2`, `3`, and `4` call `0x004c52f8` (`0x004c30a7`), which reads
     the whole file into the tile array. The shipped maps are version 4.
     Each tile is `0x38` (56) bytes, and the file size is
     `width * height * 0x38` (`128*128*56 = 917504` for `EAST.map`).
5. Per-tile pass `0x004c355c` over the `0x38`-byte records; then
   `0x004c4d40` loads `.rom` into per-tile byte grids `0x03561334` and
   `0x034acefc` (`0x10000` bytes each; each byte is one tile cell).
   `0x03561334` is used as the per-tile layer/visibility mask in terrain
   drawing (`0x0050cf60`).
6. For every cell whose tile byte `+0x2a` is nonzero, call
   `0x004ad228(cell)`.
7. `0x004a2700`: append three text placement lists to one array at
   `0x03571334` (record size `0x4c`, count `DAT_034ea0ec`; `0x596d04`
   separately caps hex-stone additions at `0x100` entries):
   `tele.dat`, `spos.dat`, then `hexstone.dat`. Text format:
   `%d,%d,%f,%d,%d,%s,%s`. Record layout:
   `+0x00 u16 x`, `+0x02 u16 y`, `+0x04 f32 angle`, `+0x08 u16 width`,
   `+0x0a u16 height`, `+0x0c char[32] name1`, `+0x2c char[32] name2`.
   `spos.dat` has `NULL` as the second name; `tele.dat` has names such as
   `ER_ALLIS_HUT_OUT` and `m_ER_ALLIS_HUT_IN`.
8. Load `hcoll.dat` into `0x034ea0f4` (one byte per cell, up to 65536 bytes);
   on open failure the 65536-byte buffer is zeroed.
9. `0x004c40d4(0x60)`: memory-maps the current level's `b16s.b16` texture
   container and uploads its pages through the D3d7Lib renderer
   `OverWriteTexture` (`+0x60`) into level material slots (starting around
   slot `0x1c`; exact page-to-slot table is open).
10. `0x004c51fc` and `0x004dba48` save/write side data (not part of the
    read path of interest); `0x004c3e60`/`0x004c4ce0`/`0x004c4ce0` are helper
    extension-changers for `.spt`/`.gps`/`.rom`.

### 1.4 `FUN_0058f810` — post-load level activation

`FUN_0058f810` (`0x0058f810`) runs after `0x004c2a00` and performs level
activation and AI setup:

- Loads `cam.dat` from the current level directory into `0x03575fc0`.
  Record stride is `0x20`: six 32-bit integers then a NUL-terminated name
  (observed names up to 7 characters). See section 5.
- Allocates `width*height*4` bytes at `DAT_03537630` via `0x006891f0`, then
  loads `invis.dat` into it (`ReadFile`/`0x006a8b6b`); if the file is missing
  the buffer is zero-filled.
- Calls AI DLL methods through object `DAT_0357e1b4` (see section 3).
- Calls `0x00688d60` to load `areas.dat`, `0x00481bd0` to save door data, and
  several other level-init helpers.

### 1.5 `doors.dat`

- Load: `0x00482290` opens `doors.dat` relative to the level directory and
  calls `0x004824b0`, which parses each `DOOR` record as text:
  `DOOR <id> <slot_count> <state?> <field> <speed> <closed_flag?> <field> <level>`
  followed by one line per component with `id x1 y1 z1 x2 y2 z2 angle1 angle2`.
  Parsed fields are copied into runtime door records.
- Runtime door array: base `0x034fac20`, stride `0xe0`, count `DAT_03532c20`.
  Matches the `0xe0`-byte save `D` record size. Observed offsets:
  `+0x90` component slot count, `+0x91` door state byte, `+0x94` door id
  (`char[32]`), `+0xb4` `f32` speed, `+0xb8` `f32` closed flag, `+0xbd`
  level name (`char[32]`).
- Save: `0x00481bd0` writes `doors.dat`; it writes `lostdoors.dat` if a level
  file cannot be written. `0x00481fa0` formats one text record.
- Script predicates read the runtime records: `DOORSTILL-` at `0x005f1950`
  calls `0x005f5af4`, which searches `(level, id)` and tests the `+0x91`
  byte. The decompiled condition accepts byte values `4`, `8`, and `0x10`
  (exact runtime state bit mapping is open). `DOOROPEN-`/`DOORCLOSED-`
  handlers are `0x005f2500`/`0x005f25c0` and call `0x00482934`.

### 1.6 `pathfind.tyy` / `pathfind.tyz`

Neither string occurs in `SoulbringeVCnoeax.exe`. They occur only in
`data\ai.dll` (preferred base `0x10000000`): `pathfind.tyy` at `0x10081108`
and `pathfind.tyz` at `0x1008114c` (also `temppathfind.*` and source path
`E:\rpgai\pathmaker.cpp`). Pathfinding file I/O and pathfinding algorithms
therefore belong to `ai.dll`, not the EXE. The EXE only calls the AI interface
object at `DAT_0357e1b4`.

## 2. Coordinate system, tile grid, and tile struct

### 2.1 Coordinate conversion

**Confirmed** from `0x005d6e1c` (height lookup), `0x0047a914` (character
movement), `0x004c7a3c` (object placement), and `0x0050f710` (terrain
projection):

- World X and Y are unsigned 16-bit integers in 24.8 fixed-point units with
  **256 units per tile**.
- `tileX = x >> 8`; `tileY = y >> 8`; `fracX = x & 0xFF`; `fracY = y & 0xFF`.
- `cell = tileY * width + tileX`, with `width = DAT_03559124` and
  `height = DAT_03559128` (u16 globals from the `.hed` file).
- Valid terrain height interpolation clamps `x` to `[0, (width-2)*256]` and
  `y` to `[0, (height-2)*256]`; i.e. the last row/column are border cells.
- Z/height is an integer in the same world units (`1/256` tile). Tile base
  height is the signed 32-bit value at tile `+0x24`. Camera default height
  offset is `2048.0` (8 tiles) and initial horizontal offset is `2048.0`
  (8 tiles), confirming the scale convention.
- Examples: `tele.dat` `ER_ALLIS_HUT_OUT` `(15360, 3328)` = tile `(60, 13)`;
  `spos.dat` `pP_START` `(20070, 4432)` = tile `(78, 17)` with fractions
  `0.398` and `0.3125`.

The NWOBJ X/Y integer ranges (694..64105) fit this same u16 world-unit
scheme. Maps up to 256x256 tiles use the full 0..65535 coordinate range.

### 2.2 Tile struct (`0x02bb3f4c`, stride `0x38`)

Each raw `.map` record maps directly into this 56-byte runtime struct for
version 4 maps:

| Offset | Type | Meaning | Evidence |
|---:|---|---|---|
| `+0x00..+0x1f` | 8 x 32-bit | 16.16 fixed-point corner values; `0x004c355c` rounds/min-max normalizes them, and `0x0050ecf0`/`0x0050ef80` read the high 16 bits of three values per tile as triangle texture coordinates | **Confirmed** read/write sites; exact corner-to-UV mapping is open |
| `+0x20` | u8 | Material/texture index passed as the `material` argument to D3d7Lib `AddTri` (`+0xbc`) in `0x0050cf60`/`0x0050ecf0` | **Confirmed**; observed 0..19 in `EAST.map` |
| `+0x21..+0x23` | 3 bytes | Padding/reserved, zero in shipped map | **Confirmed** |
| `+0x24` | i32 | Tile base height in world units | **Confirmed** used by height interpolation and projection |
| `+0x28` | u8 | Per-tile light/shade-like value, multiples of 8 (0..248 in `EAST.map`). `0x0050f710` applies distance fade to it; `0x005d6e1c` adds small random increments to neighboring cells after height lookup | **Confirmed** code use; gameplay meaning open |
| `+0x29` | u8 | Flags, 0..3. Bit `0x02` selects the alternate diagonal in flat-tile bilinear interpolation (`0x005d6e1c`, `0x0047a914`). Bit `0x01` is tested in `0x0050cf60` render path | **Confirmed** |
| `+0x2a` | u8 | Slope/plane flag. Zero = flat floor tile (height comes from bilinear interpolation of four tile base heights). Nonzero = slope tile (height and AI surface come from the plane record). `0x004c1ae4` clears bits `0x04`/`0x10` during planar correction; `0x004c2a00` calls `0x004ad228` for nonzero cells | **Confirmed**; exact flag bits open |
| `+0x2c` | u16 | Plane index into the `.spt` table at `0x03343f60` (`*0x28` stride) | **Confirmed** |
| `+0x2e` | u8 | Mostly zero; nonzero in a handful of `EAST.map` cells; use not traced | **Open** |
| `+0x2f` | u8 | Tested as zero before drawing normal terrain triangles in `0x0050cf60`; all zero in `EAST.map` | **Confirmed** check; meaning hypothesis (hidden/alternate tile class) |
| `+0x30` | i32 | Initialized `-1` in `.map`; used as a per-tile runtime object/link head in terrain draw (`&DAT_02bb3f7c` indexed by cell) | **Confirmed** code use |
| `+0x34` | i32 | Zero in almost all cells; observed value 8 in four `EAST.map` cells; use not traced | **Open** |

### 2.3 Plane table (`0x03343f60`, stride `0x28`, from `.spt`)

Confirmed fields used by EXE code:

| Offset | Type | Meaning |
|---:|---|---|
| `+0x10..+0x16` | 4 x i16 | Corner height offsets relative to tile base height (used by plane branches in `0x005d6e1c` and `0x004c172c`) |
| `+0x22` | u8 | Plane type `0..9` (AI surface category; selects height-in-plane test) |
| `+0x24` | u16 | Threshold A (height plane test, also AI parameter `max(2, value)`) |
| `+0x26` | u16 | Threshold B (height plane test, also AI parameter `max(2, value)`) |

Observed `EAST.spt`: 243 records; type counts `0:197, 4:18, 9:14, 2:9,
3:4, 1:1`.

### 2.4 Height lookup formula (`0x005d6e1c`, also reused in `0x0047a914`/`0x004c7a3c`)

With clamped `x,y`, tile `(tx,ty)`, fractions `fx,fy` in `0..255`, and:

- `h00 = tile(tx,ty).height`
- `h10 = tile(tx+1,ty).height`
- `h01 = tile(tx,ty+1).height`
- `h11 = tile(tx+1,ty+1).height`

Flat tile (`tile+0x2a == 0`):

- if `(tile+0x29 & 2) == 0`:
  - if `fy < fx`: `h = (h10*256 + (h00-h10)*(256-fx) + (h11-h10)*fy) >> 8`
  - else: `h = (h01*256 + (h00-h01)*(256-fy) + (h11-h01)*fx) >> 8`
- else:
  - if `fx + fy < 257`: `h = (h00*256 + (h10-h00)*fx + (h01-h00)*fy) >> 8`
  - else: `h = (h11*256 + (h10-h11)*(256-fx) + (h01-h11)*(256-fy)) >> 8`

(The code adds a sign-correction term before `>>8`.)

Slope tile (`tile+0x2a != 0`):

- plane = `0x03343f60 + planeId*0x28`, type = plane byte `+0x22`.
- Base plane height = `tile.height + *(i16*)(plane + 0x10)`.
- Types `0` and `9` always use the plane height.
- Types `1..8` use the plane height only when `fx`/`fy` satisfy threshold
  tests against plane `+0x24` (`A`) and `+0x26` (`B`):
  - `1`: `fy < A`
  - `2`: `fx > 256 - B`
  - `3`: `fy > 256 - A`
  - `4`: `fx < B`
  - `5`: `fy < A || fx < B`
  - `6`: `fy < A || fx > 256 - B`
  - `7`: `fy > 256 - A || fx > 256 - B` (renderer `0x50273f` and height lookup `0x5d70af`)
  - `8`: `fy > 256 - A || fx < B` (renderer `0x503dc6` and height lookup `0x5d7127`)
  Otherwise the code falls back to the flat-tile bilinear formula.

## 3. Collision, walkability, invisibility, areas, and queries

### 3.1 `hcoll.dat` and `invis.dat`

- `hcoll.dat` is loaded into `0x034ea0f4` as one byte per cell (observed
  values 0 and 1 only in `eriv`/`ash`).
- `invis.dat` is loaded into `DAT_03537630` as 4 bytes per cell
  (`cell*4+0..3`). In `eriv`, most cells are `00 CD CD CD`; only 12 cells have
  nonzero byte 0.

In `0x0058f810` these arrays feed the AI world interface:

1. `AI +0x1c(width-1, height-1)` returns map handle `DAT_034fa71c`.
2. For each cell, compute surface category and two parameters:
   - If `invis[cell*4] == 0`:
     - if `tile+0x2a == 0`: category = `hcoll[cell] != 0 ? 0 : 9`;
       params = default (`2` / from tile?) **Confirmed branch**.
     - else: if `hcoll[cell] != 0` category = 9; otherwise category =
       `plane[planeId].type` (`+0x22`), paramA = `max(2, plane.u16@+0x24)`,
       paramB = `max(2, plane.u16@+0x26)`.
   - If `invis[cell*4] != 0`:
     - category = `invis[cell*4+1]`
     - paramA = `max(2, invis[cell*4+2])`
     - paramB = `max(2, invis[cell*4+3])`
   - category is clamped to 9 if greater than 9.
3. Call `AI +0x24(ai, handle, x, y, category, paramA, paramB)` per cell.
4. Call `AI +0x28(ai, handle)`.
5. Second per-cell pass: call `AI +0x2c(ai, handle, x, y)` when:
   - `invis[cell*4] != 0`, or
   - `hcoll[cell] != 0`, or
   - slope tile (`tile+0x2a != 0`) and
     `*(i16*)(plane + 0x10) < 0x15E` (350).
6. Call `AI +0x30(ai, handle)`.

The meanings of surface categories `0..9` and whether water/wall/LOS blocking
is encoded inside `ai.dll` are **open** because the AI DLL was not reversed in
this phase. Confirmed EXE-side facts: hcoll/invis/plane type are the only
inputs; `hcoll` is a hard-collision byte; `invis` entry overrides both
category and two parameters.

### 3.2 `areas.dat` and rectangle membership

- Loader: `0x00688d60` reads `areas.dat` into an array at `0x03532c2c`
  (record stride `0x128` = 296 bytes, count `DAT_03532c28`).
- Record layout:
  - `+0x000..+0x0FF`: up to 32 rectangles, each 4 x u16
    `(minX, minY, maxX, maxY)`.
  - `+0x100`: i32 rectangle count.
  - `+0x104`: i32 (observed zero; meaning open).
  - `+0x108`: char[32] area name.
- `0x00688310(name)` returns the area index by case-insensitive name.
- `0x00688fa0(x, y, areaIndex)` loops `0..count-1` and calls
  `0x00688f40(x, y, areaIndex, rectIndex)`, which returns 1 when
  `minX <= x <= maxX && minY <= y <= maxY`.
- `0x00688d60` is called from `0x0058f810` (level activation) and
  `0x00598bf0`.

### 3.3 Script query handlers

| Script form | Handler VA | Behavior |
|---|---|---|
| `POS-<char>-<object>` | `0x005f0d20` -> `0x00546cc8` -> `0x004245f8` | Parses hyphen-separated tokens after `POS-`, looks up character by name in `DAT_0365ad2c` array (count `DAT_03575f3c`), checks whether the character holds/references the named script object by scanning object tables (`DAT_0359f508`) and character inventory/ref fields (`+0x100`, `+0x164`). |
| `INAREA-<char>-<area>` | `0x005f1140` -> `0x004870c8` | Looks up character, gets position `*(u16*)(*(char+0xac)+0x14)` = X and `+0x16` = Y, finds area by name, calls `0x00688fa0`. |
| `ONMAP-<char>` | `0x005f1af0` -> `0x005f8884` | Returns 1 when character name exists in `DAT_0365ad2c`; no map-name comparison in `0x005f8884`. |
| `THISLEVEL-<level>` | `0x005f2350` | Case-insensitive compare of the token after `THISLEVEL-` with `DAT_035376fc + DAT_03561330*0x100`. |
| `OBJINAREA-<object>-<area>` | `0x005f1ca0` | Resolves the object name through `DAT_0359f508` tables to a runtime position, finds area by name, calls `0x00688fa0`. |
| `CARTINAREA-<id>-<area>` | `0x005f1f30` -> `0x00482cc8` | Resolves cart id through cart index table (`DAT_03537640`), gets cart position, calls `0x00688fa0`. |
| `CARTXPASTPOSID-` / `CARTYPASTPOSID-` | `0x005f2090` / `0x005f21f0` -> `0x005f59c8` / `0x005f5908` | Axis-ordered cart/posid checks. |
| `DISTFROM-<a>-<b>-<n>` | `0x005f2680` | Finds both character positions. Let `ax = posA_x`, etc. Computes `dx = (ax >> 5) - (bx >> 5)`, `dy = (ay >> 5) - (by >> 5)`, then compares `sqrt(dx*dx + dy*dy) * 32.0 <= atoi(n) << 8`. Algebraically this is **Euclidean distance <= n tiles**, quantized to 32-world-unit steps. |
| `DOORSTILL-<door>` | `0x005f1950` -> `0x005f5af4` | Searches runtime door records for `(current level, door id)` and tests byte `+0x91` (`4`, `8`, or `0x10`). |
| `DOOROPEN-` / `DOORCLOSED-` | `0x005f2500` / `0x005f25c0` -> `0x00482934` | Door state checks. |
| `FLYING-<dove>` | `0x005f12b0` -> `0x00476da4` | Dove/flying state query. |
| `LOCKED-<char>` | `0x005f3d80` -> `0x005f7754` | Calls AI interface `+0xf0` with character handle `*(char+0xb0)`. |
| `CANBEHIT-` / `ISFROZEN-` | `0x005f3e40` / `0x005f3f00` | Adjacent handlers; not registered through `0x005f3fc0` list; likely AI/filter queries (open). |

## 4. NWOBJ placements and map object script commands

### 4.1 Loader and record layout

| VA | Role | Evidence |
|---|---|---|
| `0x00672350` | Creates object manager object at `DAT_02142574` (`0x0c` bytes) and calls `0x00600120` | **Confirmed**. |
| `0x00600120` | `CNewWorldObjectManager::SetupLoad()`/loader: opens `nwobj.dat`, reads count via stream helper, allocates `0x34`-byte records, prepends to manager `+0x08`, parses each top-level row and its children | **Confirmed**. |
| `0x00600330` | Zero-initializes a 0x34-byte object record | **Confirmed**. |
| `0x00600370` | Parses one top-level NWOBJ row and its child rows | **Confirmed**. |
| `0x00600650` | Parses one child row: `item_type`, `id`, `count`, `chance` | **Confirmed**. |
| `0x005ffb14` | Save-stream restore for the manager (`CHAR_WOBJ_MAN_START` / `_END` markers) | **Confirmed**. |
| `0x004d8aa0`, `0x005ff440`, `0x005ffd80`, `0x005fe180` | Editor/debug add/remove/report helpers for NWOBJ | **Confirmed**; not the runtime spawn path. |

Top-level NWOBJ record (size `0x34`, manager list link at `+0x30`):

| Offset | Type | Meaning |
|---:|---|---|
| `+0x00` | char* | `item_type` |
| `+0x04` | char* | `id` |
| `+0x08` | i32 | `count` |
| `+0x0c` | char* | `map` level name |
| `+0x10` | i32 | `x` world coordinate (1/256 tile) |
| `+0x14` | i32 | `y` world coordinate |
| `+0x18` | i32 | `field6` — vertical Z offset added to terrain height |
| `+0x1c` | i32 | `chance` (10..100) |
| `+0x20` | i32 | `field7` (0/1) initial visible/revealed flag |
| `+0x24` | i32 | visible flag copied from `field7` at load; `Reveal` writes 1 here |
| `+0x28` | i32 | placed/spawned flag, initialized 0; set to 1 after spawn |
| `+0x2c` | ptr | child item list (`0x14`-byte nodes: `+0 type str`, `+4 id str`, `+8 count`, `+0xc chance`, `+0x10 next`) |
| `+0x30` | ptr | next top-level NWOBJ record |

### 4.2 `Reveal`, initial spawn, and field meanings

- `Reveal <item_type> <id>` handler at `0x005ecc3b` calls `0x004d9a04`
  (searches manager list for matching `item_type`/`id`, sets record `+0x24`
  = 1), then calls `0x005f36c4(manager, currentLevelName)`.
- `0x005f36c4` is also called from the level script load hook `0x00596d04`
  at `0x00596dd0`. It walks the manager list and for records where
  `map == currentLevelName`, `visible(+0x24) != 0`, and `placed(+0x28) == 0`:
  1. Calls `0x004c7a3c(type, id, x, y, field6, chance, count)`:
     - creates a runtime script object with `0x0053b5dc(type, id, chance)`;
     - sets runtime X at `+0x00`, Z at `+0x02`, Y at `+0x04` (u16);
     - sets Z = terrain height at `(x,y)` plus `field6`; `field6 == -1` is a
       sentinel meaning use terrain height with no offset;
     - passes `chance` to `0x0053b5dc`, which stores
       `template_field_0x44 * chance * 0.01` at runtime object `+0x0e`;
     - stores `count` at runtime object `+0x4a`;
     - inserts the object into per-cell list `DAT_02142778[cell]` and writes
       the current level name at object `+0x38` via `0x0053bd1c`.
  2. Iterates the child item list (`record+0x2c`), creates each child via
     `0x0053b5dc(..., 100)` and stacks/adds it via `0x00542458`, then sets
     child count at object `+0x4a` and child chance at object `+0x0e`.
  3. Marks `record+0x28 = 1`.
- Consequences for previously unknown NWOBJ fields (**Confirmed**):
  - `field6` is not an angle. It is the Z/elevation offset in the same world
    coordinate units as X/Y/terrain height; `-1` is a ground-snap sentinel.
    The 155..360 values on food/items correspond to items placed on tables.
  - `field7` is the initial visibility/reveal flag: `1` spawns at level
    script load; `0` stays hidden until a script `Reveal` sets `+0x24 = 1`.
    This explains why all 16 `Reveal` targets in NWOBJ have `field7 = 0`.
  - `chance` is passed into runtime object creation and scales a template
    field (`+0x44`) by `0.01 * chance`, stored as a 16-bit value at runtime
    object `+0x0e`. Its exact gameplay label (condition/quality/HP?) is open.
    For contained child items the value is stored directly at `+0x0e`.

### 4.3 `PlaceC` and other object/position commands

| Command | Handler VA | Behavior |
|---|---|---|
| `Reveal <type> <id>` | `0x005ecc3b` | `0x004d9a04` sets record `+0x24 = 1`; then `0x005f36c4` spawns newly visible map objects. |
| `PlaceC <char> <posid> [mcap]` | `0x005ed765` (4-token form) -> `0x005f620c`; `0x005ed78f` (3-token form) -> `0x005f625c` | Looks up `<posid>` against `name1` at `0x03571340 + i*0x4c` in the combined `tele/spos/hexstone` table; resolves/creates character via `0x005c9640` and character template array `0x012b3a58`. `mcap` is special-cased by `0x005f620c` against string at `0x03698280`. |
| `DeleteObjectsInWorldWithID <id>` | `0x005bf340` -> `0x0053a3e4` | Removes matching script world object(s) by ID. |
| `DeleteObjectInWorldWithIDAndDebstr <id> <text>` | `0x005bf3d0` -> `0x00539ff8` | Similar targeted removal. |
| `SetLevelSet` | `0x005ecc14` -> `0x005f5ba8` | Level/script flag state. |
| `MoveC <char> <posid> [run]` | G7 `0x005c90e5`/`0x005c9099` -> `0x005ca7f0` | Finds character pointer and position record; calls AI DLL `+0xf4`. |
| `MoveCDir <char> <posid>` | G7 `0x005c900e`/`0x005c905a` -> `0x005ca230` | Calls AI DLL `+0xf8`. |
| `MoveC_1tel <char> <tele/posid> <posid>` | G7 `0x005c9177`/`0x005c9124` -> `0x005ca430` | Builds script object argument list and calls AI DLL `+0xfc`; handles teleport-like movement. |

The G7 handlers only parse and resolve names/posids; pathfinding and movement
are delegated to the `ai.dll` interface object (`DAT_0357e1b4`).

## 5. Terrain and object draw path

### 5.1 Camera and projection

- `cam.dat` is parsed by `0x0058f810` into `0x03575fc0` (count
  `DAT_035767c0`, stride `0x20`): six signed 32-bit fields plus a name.
  Verified field mapping from `0x00450964` (save current camera) and
  `0x004508a8` (load named/indexed camera):
  - fields 0..2 = eye `(X, Y, Z)` in world units;
  - fields 3..5 = target `(X, Y, Z)` in world units;
  - name = camera preset name (max 7 chars + NUL).
- Current camera globals:
  - eye: `DAT_03575f4c` (X), `DAT_03575f50` (Y), `DAT_03575f54` (Z);
  - target: `DAT_03575f64` (X), `DAT_03575f68` (Y), `DAT_03575f6c` (Z);
  - roll/angle: `DAT_03575f7c`; zoom/scale: `DAT_03575f48`;
  - initial defaults from `0x004547d0`: target = `(width*128, height*128,
    terrainHeightAtCenter)`, eye = target + `(0, +2048, +2048)` in map
    coordinate order `(X, Y, Z)`; constants `2048.0` at `0x0367ae10` and
    `0x0367ae14`. This is an oblique/isometric-style 45-degree view.
- Per-frame `0x0067c310` calls `0x0067c920(eyeX, eyeZ, eyeY, targetX, targetZ,
  targetY, roll, zoom)` (graphics axis order `X, height, Y`). `0x0067c920`
  builds the 16-float view/projection matrix at `0x02092ee4..0x02092f10` and
  sets `DAT_02b90cd8 = -zoom`. Constants `0x036a85d8..0x036a85e8` = `1.0`
  normalize the basis; `0x006b8528` holds the identity matrix.
- Visible tile bounds: `0x00510110` computes `DAT_035376ec`..`DAT_035376f8`
  (min/max tile X and Y) from camera position `DAT_03575f64/68`, FOV
  constants `0x0368854c..0x03688578`, and map width/height.
- Projection of tile corners (`0x0050f710`): for each visible cell, uses the
  matrix row coefficients and per-tile base height to compute:
  - `w = M20*z + M21*y + M22*x + M23` (globals `0x02092f04..0x02092f10`);
  - `sx = centerX + (M00*z + M01*x + M02*y + M03) * zoom / w`;
  - `sy = centerY + (M10*z + M11*x + M12*y + M13) * zoom / w`;
  - stores `(sx, sy, w)` in the 24-byte-per-cell projection table based at
    `0x02f33f4c` and a distance-faded shade value at `+0x14`
    (`0x02f33f60 + cell*0x18`).
  `0x0050ecf0`/`0x0050ef80` then convert `sy` to screen Y as
  `DAT_03673708 - sy` (screen-height minus Y), set D3D `z` from
  `w * (1/65536)` (`0x03688460` = 1.526e-5), `rhw = 1.0 / w`, and copy
  per-vertex diffuse/specular/UV values from tile corner data.

### 5.2 Terrain and object drawing

- `0x004dcf20` is the per-frame world render/update entry (called from game
  update `0x005edbd4` and editor paths). It clears per-frame object visibility
  lists, calls `0x0050f710` to project the visible tile rectangle, calls
  `0x0050cf60` to draw terrain and collect/draw objects, and calls
  `0x005557?`/`0x00558da8` object/effect renderers as needed.
- `0x0050cf60` loops the visible tile rectangle (`y` from `DAT_035376f0` to
  `DAT_035376f8`, `x` from `DAT_035376ec` to `DAT_035376f4`):
  - checks per-tile layer/visibility byte `DAT_03561334[cell]` against
    current layer `DAT_02a988b8` (layer `0`/`5` special cases);
  - skips tiles with `tile+0x2a` nonzero unless their plane type is `0`;
  - skips tiles with `tile+0x2f != 0`;
  - calls `0x0050ecf0` for the upper triangle and `0x0050ef80` for the lower
    triangle (or `0x0043b470` for degenerate cases);
  - each helper calls D3d7Lib `AddTri` (offset `+0xbc`) and `CommitTri`
    (`+0xdc`) into bucket `0`, with material = tile byte `+0x20`, and writes
    three vertices of 32 bytes: `screenX`, `screenH - screenY`, `z`, `rhw`,
    diffuse, specular, `u`, `v`.
  - calls `FUN_004fb4fc` for special tile/water/effect geometry when the tile
    flag passes;
  - after terrain, calls `RenderAllBuffers` (`+0x48`) when `DAT_035767dc == 0`;
    then a second pass over visible cells draws objects stored in per-cell
    list `DAT_02142778` using `0x00505fa8`/`0x00557384`, and `0x00558da8` for
    other effects. `0x00557384` uses D3d7Lib `AddTriToOrderTable` (`+0xcc`)
    and `CommitTriToOrderTable` (`+0xec`) to depth-sort object triangles.
- Level texture pages: `0x004c40d4(0x60)` memory-maps `<level>\b16s.b16` and
  uploads its 256x256 pages through D3d7Lib `OverWriteTexture` (renderer
  offset `+0x60`) into level material slots. Global `tpage%d.b16` pages are
  loaded at startup by `0x004c45c0(0, 0x70)`. Material IDs are small integers
  (`tile+0x20` observed 0..19 in `EAST.map`); the exact material-id to texture
  slot/page mapping is open.

## 6. Player position, saves, and starting positions

### 6.1 Live player position

- Player character index is global `DAT_006b80dc`.
- Global character pointer array `DAT_0365ad2c` has count `DAT_03575f3c`.
- Each character is a `0x1d0`-byte object; field `+0xac` points to a
  `0x44`-byte movement/physics object allocated by `0x0059b0f0`
  (`operator_new(0x44)` then `0x00534750`).
- Live world map position is stored in that `0x44`-byte object:
  - `+0x14 u16` = world X (`1/256` tile);
  - `+0x16 u16` = world Y (`1/256` tile);
  - `+0x0c u16` = character index (set by `0x0059b0f0`).
  Verified readers: `INAREA-` (`0x004870c8`), area trigger updater
  `0x006804d0`, `DISTFROM-` (`0x005f2680`), `CARTINAREA-` (`0x00482cc8`),
  `POS-`/object checks.
- Z/height for a character is looked up from the map at its X/Y via
  `0x005d6e1c`/`0x0047a914`; `0x0047a914` updates movement/height/facing.

### 6.2 `s_main.sav` and `_ai.sav`

- `s_main.sav` header (256-byte area name + 20-byte world map name) is
  written by `0x0059c3c0` (`HEADERSTART`..`HEADEREND`); `LASTTELE` is handled
  by `0x005a06b4` (save) and `0x005a0714` (load last teleport). `ER_JETTY` in
  the observed save is a location-message teleport name, not a stored X/Y
  coordinate.
- `P` records: writer `0x0059c8f0`, reader `0x0059ce40`. The reader loads
  `0x1d0` bytes per character raw plus a variable trailing block, allocates a
  fresh `0x1d0`-byte character object, relocates embedded script pointers, and
  calls `0x0059b0f0` to create a new `0x44`-byte physics object. No stored
  X/Y/Z in the `P` payload was found; field `+0xac` in the saved copy is a
  stale heap pointer and is overwritten by `0x0059b0f0`.
- AI save file `_ai.sav` path is prepared by `0x0059d660`
  (`DAT_0202f260 = <prefix>_ai.sav`). `0x00598190` (load-game flow) calls AI
  DLL method `+0x210(ai, &DAT_0202f260)` and `+0x214` to restore AI state;
  `0x00598880` (save-game flow) writes it. Player/character positions are
  most likely stored in `s_ai.sav` and restored through the AI interface
  (Hypothesis, not verified by reversing `ai.dll`).

### 6.3 Known starting positions

- New game startup (`0x0058a100`) loads level `eriv`, map `east.map`, then
  runs level scripts. `eriv.s` setup executes `PlaceC P pP_START`.
- `spos.dat` `pP_START` in `levels\eriv`:
  `20070,4432,0.785315,64,64` -> world `(20070, 4432)` (tile 78.40, 17.31),
  angle `0.785315` rad (45 deg), trigger rect `64x64`.
- `eriv.s` also places `ALLIS` at `pALLIS_START` =
  `20065,4153,0.000000,64,64`.
- `maps.dat` `ER` start position field `ER_allis_hut_out` matches
  `tele.dat` line 1:
  `15360,3328,4.711890,256,256,ER_ALLIS_HUT_OUT,m_ER_ALLIS_HUT_IN` ->
  world `(15360, 3328)` (tile 60, 13), angle `4.711890` rad, `256x256`
  trigger rect. Its consumer in the EXE was not located; `eriv.s` uses
  `ER_ALLIS_HUT_OUT` through `MoveC_1tel` and `PlaceC P pP_START`.
- `PA`/`MoveC_1tel` map changes use 2-character map codes resolved through
  `maps.dat` (`0x0054c694`), not the start-position field.

## 7. Open questions and confidence

1. **Level-name table source**: array `0x035376fc` / count `0x034fac14`
   population was not traced. High confidence in the read/lookup behavior.
2. **`maps.dat` field 3 consumer**: stored at entry `+0x0c`; no runtime
   consumer found in the EXE. Could be editor/debug or legacy.
3. **AI surface semantics and LOS/pathfinding**: EXE passes category `0..9`
   and two params into `ai.dll`; `pathfind.tyy/tyz` live only in `ai.dll`.
   Walkability/water/wall/LOS rules inside `ai.dll` are not reversed here.
4. **`chance`**: confirmed code flow scales a template field by `chance/100`
   into runtime object `+0x0e`; the semantic name of template `+0x44` and the
   gameplay meaning of `+0x0e` are unverified.
5. **Tile `+0x28`**: used as a distance-faded shade/light-like value in
   terrain projection and randomized on nearby cells by `0x005d6e1c`;
   intended gameplay meaning (lighting, trampling, decals?) is open.
6. **Tile corner 16.16 fields `+0x00..+0x1f`**: consumed as texture coordinates
   by `0x0050ecf0`/`0x0050ef80`; exact corner order and UV scale constants
   (`0x036884xx`) need one focused check before implementing terrain UVs.
7. **Door state byte `+0x91`**: `DOORSTILL-` tests `{4,8,0x10}` while
   `doors.dat` text and save `D` records show values `0,1,2`; runtime
   conversion/bit meanings need confirmation.
8. **Player save location**: `s_main.sav` lacks a position field in the
   observed `P` layout; `_ai.sav` through AI `+0x210` is the likely holder
   (Hypothesis).
9. **Material/texture slot mapping**: tile `+0x20` selects the material
   argument; exact mapping from material ID to level `b16s.b16`/global
   `tpage*.b16` texture slots is open.

Confidence summary: the loader call chain, `maps.dat`/tile/plane/area record
layouts, coordinate conversion, height interpolation, rectangle queries,
NWOBJ field layout (`field6` Z offset, `field7` initial reveal, `chance`
scaling path), and terrain draw triangulation path are supported by direct
code evidence. AI-internal rules, exact UV constants, and `_ai.sav` layout
remain open.
