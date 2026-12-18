# Soulbringer level and map format

This note records the verified layout of the `.map` grid and the related per-level files under `levels/<level>/`.
It is based on file analysis of all 58 levels plus targeted checks against the decompiled game code in `SoulbringeVCnoeax.exe`.
Values marked **Verified** come from file invariants or from direct code references. Values marked **Hypothesis** or **Open** need more work.

## Coordinate system and common rules

- Every level has one map described by `<code>.hed` and `<code>.map`. The game root is `E:\SteamLibrary\steamapps\common\Soulbringer`.
- The map is a row-major grid of `W` columns and `H` rows of cells. Cell `(x, y)` has linear index `y * W + x`.
- Each grid cell covers a `256 x 256` world-unit square. World cell index is `x = floor(X / 256)` and `y = floor(Y / 256)`. **Verified** by object lookup code (`X >> 8`, `Y >> 8`) and by matching object coordinates to object-list heads in cells.
- `X` increases with column `x`, and `Y` increases with row `y`. The origin is the top-left corner `(0, 0)`. No axis flip is applied by the map lookup code.
- World heights are integers in the same units as the `H` field in `<code>.dat` object lines. The default palace floor height is `1728`.
- All multi-byte binary fields are little-endian.

## Header file `<code>.hed`

The header is a small CRLF or LF text file. Example:

```
MAP NAME:tpal.map
DIMENSIONS: WIDTH:128 HEIGHT:128
VER:4
```

Parsing rules from the game (function `004c4ba0`):

- `MAP NAME:%*s` reads the map file name.
- `DIMENSIONS: WIDTH:%d HEIGHT:%d` reads `W` and `H`.
- `VER:%d` reads the version. Every real map in the shipping data has `VER:4`. The folder `thard` also contains an unused `ddoor.hed` with `VER:3`.

The `.map` file size is always `W * H * 56`. Observed dimension sets:

| Size | Dimensions | File size | Count |
|---|---:|---:|---:|
| 32x32 | `32 x 32` | 57,344 | 1 |
| 64x64 | `64 x 64` | 229,376 | 3 |
| 128x128 | `128 x 128` | 917,504 | 37 |
| 256x128 or 128x256 | `256 x 128` or `128 x 256` | 1,835,008 | 16 |
| 128x174 | `128 x 174` | 1,247,232 | 1 |

## `.map` cell record (56 bytes)

The 112-byte period seen in byte-comparison tests comes from pairs of adjacent cells, not from a 112-byte record.
Adjacent cells often belong to the same alternating flat/terrain pattern, so comparing `i` with `i + 2` cells (112 bytes) gives a higher match rate than comparing `i` with `i + 1` cells (56 bytes).
The real record size is 56 bytes. The game loads the file directly into an in-memory cell array with stride `0x38` (56) and indexes it as `cell[y * W + x]`. **Verified** (`004c52f8`, `004c2a00`, `004bd888`, `0047a914`).

Record layout:

| Offset | Size | Type | Field | Status |
|---:|---:|---|---|---|
| `0x00` | 4 | u32 | `us0` fixed point, low 24 bits | Verified by validation strings `us0..us3`, `vs0..vs3` |
| `0x04` | 4 | u32 | `us1` | Verified |
| `0x08` | 4 | u32 | `us2` | Verified |
| `0x0C` | 4 | u32 | `us3` | Verified |
| `0x10` | 4 | u32 | `vs0` | Verified |
| `0x14` | 4 | u32 | `vs1` | Verified |
| `0x18` | 4 | u32 | `vs2` | Verified |
| `0x1C` | 4 | u32 | `vs3` | Verified |
| `0x20` | 1 | u8 | Texture page id, observed `0..95` | Verified as a byte field by old loader path; editor has `tpage` and `Texture Page:` strings |
| `0x21` | 3 | bytes | Most often `00 00 00` or a level-wide constant such as `8A 47 00` in `tpalace`; one cell can differ | Reserved or legacy bytes. The old loader only writes byte `0x20` |
| `0x24` | 4 | i32 | Cell corner height in world units. Bytes `0x26..0x27` are zero in all inspected maps | Verified (`Height of floor`, height interpolation) |
| `0x28` | 1 | u8 | Lighting/render value. Observed values are multiples of 8 from 0 to 248 | Partially verified (read and clamped to 127 in `005d6e1c`; exact meaning open) |
| `0x29` | 1 | u8 | Flags. Bit `0x02` selects the alternate quad diagonal for height interpolation. Bit `0x01` is usually set and has unknown meaning | Bit `0x02` verified in `0047a914` |
| `0x2A` | 1 | u8 | `has_spt` flag. `0` = standard heightmap cell. Nonzero = use `.spt` record at `0x2C` for geometry and height. Nonzero values are mostly `0xF0..0xFF` | Verified (`0047a914`, `0058f810`) |
| `0x2B` | 1 | u8 | Always zero in all maps | Padding |
| `0x2C` | 2 | u16 | `.spt` record index when `has_spt != 0` | Verified (`0047a914`) |
| `0x2E` | 2 | u16 | Unknown. Usually zero. Rare small values `0..60` exist. Byte `0x2F` is nonzero in one `mine` cell | Open |
| `0x30` | 4 | i32 | Head object index for this cell. `-1` = no objects. Other values index objects from `<code>.dat` in file order | Verified (`004c2070`, `006865e0`, `0058f810`) |
| `0x34` | 4 | i32 | Cell flags. Bit `0x08` is the `invistile` hidden-tile flag: terrain renderers skip the normal quad and `.spt` geometry for cells with this bit, while height, walkability, and collision still use the cell. Some levels have a constant nonzero base value such as `4` or `6` on all cells | Verified by `00496ea8` and the `eriv` hidden cells `(77..78, 16..17)` |

Notes:

- Some cells in a level may be unused or out of play. For example, `eriv` cell `(0, 0)` has zero UVs, zero height, and all flags zero.
- Bit `0x08` of cell flags at `0x34` is separate from `invis.dat`. The flag hides terrain/special geometry for the cell; `invis.dat` holds per-cell render/surface overrides and does not set the hidden flag.
- Bytes `0x23`, `0x27`, `0x2B`, and `0x2F` are zero in all maps except one byte `0x2F` in `mine`.
- Treat bytes `0x21..0x23` as reserved. Preserve them on write, but do not depend on them on read.

### Fixed-point UV encoding

`us0..us3` and `vs0..vs3` use 24-bit unsigned fixed point in the low 24 bits.
The conversion used by the renderer treats `0x400000` as `1.0`.
Values lie in the range `[0, 4)`.
Many values are one unit below an integer, such as `0x3FFFFF` for `1.0 - 1/4194304`. Treat `v / 4194304.0` as the float value.
**Verified** by comparison with the same fields in `.spg`, by the validation code that compares UVs against page bounds, and by visible tiling around `0..4`.

The four corner order is:

| Corner | `u` field | `v` field | Typical cell position |
|---:|---|---|---|
| 0 | `us0` | `vs0` | `(x, y)` |
| 1 | `us1` | `vs1` | `(x + 1, y)` |
| 2 | `us2` | `vs2` | `(x + 1, y + 1)` |
| 3 | `us3` | `vs3` | `(x, y + 1)` |

A standard flat cell has `us = [0, 1, 1, 0]`, `vs = [0, 0, 1, 1]`.
Adjacent flat cells often use shifted or mirrored UVs, such as `us = [1, 2, 2, 1]` or `us = [3, 2, 2, 3]`.
This pattern explains why flat areas still vary from cell to cell.

### Height interpolation

Function `0047a914` samples terrain height at a world position:

1. Clamp `X` and `Y` to the interior of the map, then compute cell `(cx, cy)` and fractional offsets `fx = X & 0xFF`, `fy = Y & 0xFF`.
2. If `cell.has_spt == 0`:
   - The four quad corner heights are `h(cx, cy)`, `h(cx+1, cy)`, `h(cx, cy+1)`, and `h(cx+1, cy+1)` from the height field at offset `0x24` of those cells.
   - If `(cell[0x29] & 2) == 0`, interpolate along one diagonal using `(cx, cy)` and `(cx+1, cy+1)`.
   - Otherwise interpolate along the other diagonal using `(cx+1, cy)` and `(cx, cy+1)`.
3. If `cell.has_spt != 0`, read record `cell.spt_id` from `.spt`:
   - The type byte is `.spt` offset `0x22` and ranges `0..9`.
   - Types `0` and `9` use a constant height `cell.h + spt.corner_dy[0]` for the whole cell.
   - Types `1..8` compare `fx` or `fy` with bounds at `.spt` offsets `0x24` and `0x26`. Inside the special region they use `cell.h + spt.corner_dy[0]`. Outside that region they fall back to the bilinear neighbor-cell formula.

The `.spt` record also contains `.spg` references that control the rendered geometry of special cells.
For walkability and collision in a first-pass world loader, the cell height, corner heights, `has_spt`, `spt_id`, and `.spt` type/bounds are enough.

### Concrete decoded samples

`tpalace/tpal.map`, cell `(0, 0)` (flat outside cell):

- `us = [0.0, 1.0, 1.0, 0.0]`, `vs = [0.0, 0.0, 1.0, 1.0]`
- `tpage = 0`, bytes `0x21..0x23 = 8A 47 00`
- `height = 1728`, `byte40 = 0`, `byte41 = 1`, `has_spt = 0`, `spt_id = 0`
- `object_head = -1`, `flags52 = 0`

`tpalace/tpal.map`, cell `(59, 109)` (obj at `X=15106, Y=27936`, `H=1728`):

- `us = [3.25, 3.984375, 3.984375, 3.25]`, `vs = [1.75, 1.75, 2.5, 2.5]`
- `tpage = 28`, `height = 1728`, `byte40 = 8`, `byte41 = 1`
- `has_spt = 246`, `spt_id = 516`
- `.spt[516]`: `type = 7`, `refs = [479, 480, 481, 482, 483, 484, 487, 488]`, `corner_dy = [144, 144, 144, 144]`, `bounds = [48, 32]`, bytes `0x18..0x1F` contain `144, 144`
- `object_head = 150`

`tpalace/tpal.map`, cell `(40, 49)` (special flat type 0 tile):

- `us = [0.0, 1.0, 1.0, 0.0]`, `vs = [0.0, 0.0, 1.0, 1.0]`
- `tpage = 7`, `height = 1728`, `byte40 = 136`, `byte41 = 0`
- `has_spt = 249`, `spt_id = 446`
- `.spt[446]`: `type = 0`, `refs = [364, 372, 0, 144, 157, 0, 0, 0]`, `corner_dy = [0, 0, 0, 0]`, `bounds = [128, 128]`

`eriv/EAST.map`, cell `(10, 10)` (standard outside cell):

- `us = [3.0, 3.984375, 3.984375, 3.0]`, `vs = [2.0, 2.0, 3.0, 3.0]`
- `tpage = 1`, `height = 1024`, `byte40 = 0`, `byte41 = 1`, `has_spt = 0`
- `object_head = -1`, `flags52 = 0`

`eriv/EAST.map`, cell `(2, 9)` (special tile):

- `us = [3.0, 3.984375, 3.984375, 3.0]`, `vs = [2.0, 2.0, 3.0, 3.0]`
- `tpage = 1`, `height = 1024`, `byte40 = 152`, `byte41 = 0`
- `has_spt = 249`, `spt_id = 142`
- `.spt[142]`: `type = 0`, `refs = [0, 14, 1, 0, 218, 0, 0, 0]`, `corner_dy = [0, 0, 0, 0]`, `bounds = [128, 128]`

## Per-level support files

All per-level files live in the same folder as `<code>.hed`. The stem `<code>` is the map name stem, not always the folder name. For example, `tpalace` uses `tpal.*`, and `eriv` uses `EAST.*`.

### `<code>.dat` object resource text

The main resource file is text with CRLF or LF line endings:

```
SJLRESOURCEFILEV1.0
MODELS=19
MODEL=parc.ob
MODEL=ddoor.ob
...
O=1,X=14848,Y=30334,H=1728,RX=0.000000,SX=1.000000,SY=1.000000,SZ=1.000000,DF=0,COL=2
O=0,X=14848,Y=30464,H=1728,RX=0.000000,SX=0.500000,SY=1.000000,SZ=1.000000,DF=0,COL=4
```

- `MODELS=<n>` gives the number of following `MODEL=` lines. The `O` field is the zero-based index into this list.
- Each `O=` line describes one object instance placed in the level.
- Fields:
  - `O`: model index.
  - `X`, `Y`: world position in map units. `cell_x = X // 256`, `cell_y = Y // 256`.
  - `H`: object base height in world units. Objects often sit close to the cell height.
  - `RX`: rotation around X in radians, observed values are multiples of `pi/4` and `pi/2`.
  - `SX`, `SY`, `SZ`: model scale.
  - `DF`: small integer. In `tpalace` all 159 objects have `DF == rom[cell]` for the `.rom` byte. Correlation is also high in `eriv`, `diamond`, and `stemple`. `DF` may be a room or draw flag copied from `.rom`.
  - `COL`: small integer collision or object class, observed values `0, 1, 2, 4`.
- The object index in file order matches the linked-list head stored in map cell offset `0x30`. The next-object link is maintained by the game at runtime.

### `<code>.rom` room byte grid

- Size is always 65,536 bytes.
- The first `W * H` bytes form one byte per map cell in row-major order.
- Values are in `0..5` across all maps. Most maps use only a subset such as `{0, 4, 1}` or `{0, 2}`.
- Bytes after the first `W * H` are not meaningful. They are usually zero, but at least one small map (`misc1`) contains stale nonzero bytes there.
- Strong evidence ties `.rom` to the editor's room number `0..5` and to the `DF` object field in `<code>.dat`. **Hypothesis:** it is a room or visibility-zone id used for culling, lighting, or sound. The exact runtime use is open.
- The file is loaded into a 65,536-byte buffer by `004c4d40`.

### `hcoll.dat` hard collision grid

- File size is always 65,536 bytes in every level.
- The first `W * H` bytes form one byte per map cell in row-major order.
- Values are only `0` or `1`.
- `0` means passable or no hard collision. `1` means blocked or hard collision.
- For actor movement, `hcoll == 0` is walkable except flat `.spt` shape type
  `0` cells (solid wall/roof geometry). Shape-9 special cells with
  `hcoll != 0` stay walkable as floor/pier platforms. Step-height rules reject
  upward changes above `256` world units (one cell height).
- Indexing is the same as the map: `hcoll[y * W + x]`. **Verified** in player height/collision logic and renderer logic (`0058f810`, `00612b5c`).
- Bytes after `W * H` are stale buffer content for maps smaller than 128x128 or 256x128. Ignore them. For example, `misc1` (`64x64`) has 746 nonzero bytes after offset 4096.
- Loader `004c2a00` reads the whole file into a fixed 64 KB buffer. On missing file, it zeroes the buffer.
- Editor debug commands `hcol on/off`, `floodcol on/off`, and `undofloodcol` edit this grid.

### `invis.dat` per-cell render override grid

- Optional. It exists in 32 of 58 levels. Missing file means "no overrides" (the game allocates a zeroed buffer).
- When present, its size is exactly `W * H * 4` bytes.
- Each cell has a 4-byte record at offset `cell * 4`:
  - byte 0: active or override flag. `0` means inactive. Nonzero (mostly `1`, sometimes `0x20` on cells 0 and 1 in some levels) means active.
  - byte 1: override tile shape type, clamped to `0..9` by the renderer.
  - byte 2: override bound A, clamped to at least `2` by the renderer.
  - byte 3: override bound B, clamped to at least `2` by the renderer.
- **Verified** by renderer function `0058f810`, which tests byte 0 and passes bytes 1, 2, and 3 to renderer vtable method `+0x24`.
- Important: bytes 1..3 are not initialized for inactive cells. They contain `0xCD`, zeros, or unrelated text fragments from reused memory. Always ignore bytes 1..3 when byte 0 is zero. `stemple/invis.dat` is a visible example of stale text in those bytes.
- Editor commands `invistile`, `invisible`, and `saveinvisible` relate to this data.
- Active cells are few in shipping maps (for example 42 cells in `tpalace`, 12 in `eriv`, 20 in `stemple`).

### `areas.dat` named trigger rectangles

- Size is always a multiple of 296 bytes. Record count is `size / 296`. Observed counts are 1 to 31 records.
- Record layout:

| Offset | Size | Type | Meaning |
|---:|---:|---|---|
| `0x000` | 256 | 32 x `{u16 x1, u16 y1, u16 x2, u16 y2}` | Up to 32 axis-aligned rectangles in world coordinates |
| `0x100` | 4 | u32 | Rectangle count `N`, range `0..32` |
| `0x104` | 4 | bytes | Zero padding |
| `0x108` | 32 | char[32] | NUL-terminated area name |

- Rectangles are in world units, the same units used by object `X`/`Y` and `cam.dat`.
- Names identify script or ambient regions such as `outside`, `int`, `fountain`, `fire`, `river1`, `cart1n`, `see-alice`, `dimine`, `NEAR_MORTAN`.
- Bytes after the first NUL in the name buffer can contain stale text from a previous name or `0xCC` fill. Stop at the first NUL.
- These records are script trigger or named regions. They are not a room connectivity graph.
- Exe strings `INAREA`, `OBJINAREA`, `CARTINAREA`, and `areas.dat` loaders confirm this use.

### `<code>.spg` static polygon UV records

- Size is always a multiple of 36 bytes. Record count is `size / 36`.
- Each record is 9 u32 values:
  - `u32[0..3]`: `us0..us3` in the same 24-bit fixed-point format as `.map` UVs.
  - `u32[4..7]`: `vs0..vs3`.
  - `u32[8]`: texture page id, observed values `0..28`.
- `.spt` records reference these records by index.
- Loader `004c3f30` reads `.spt` into a 40-byte record array and `.spg` into a 36-byte record array. Function `004bf3b0` compacts both arrays and rewrites indices.

### `<code>.spt` special tile records

- Size is always a multiple of 40 bytes. Record count is `size / 40`.
- A cell with `byte42 != 0` references one record through the u16 field at map offset `0x2C`.
- Every inspected map has at least one `.spt` record. The number of special cells is usually close to the `.spt` count, but some levels have fewer records than special cells (shared records) and some have slightly more (unused records). Always check `spt_id < record_count`.
- Record layout:

| Offset | Size | Type | Meaning |
|---:|---:|---|---|
| `0x00` | 16 | u16[8] | Indices into `.spg`. Types `0..4` use the first 5 entries in code path `004bf3b0`. Types `5..9` use all 8 entries |
| `0x10` | 8 | i16[4] | Four corner height offsets. Equal to each other in every inspected record. Code reads all four independently |
| `0x18` | 4 | u16[2] | Two extra height values. Equal to `corner_dy[0]` for types `5..9` in sampled maps and zero for types `0..4` |
| `0x1C` | 4 | u32 | Always zero in inspected maps |
| `0x20` | 2 | u16 | Secondary height value. Equals `corner_dy[0]` for types `0..4` and is zero for types `5..9` in sampled maps |
| `0x22` | 1 | u8 | Tile shape or height mode `0..9` |
| `0x23` | 1 | u8 | Always zero |
| `0x24` | 2 | u16 | Bound A, observed values such as 32, 48, 80, 96, 112, 128, 144, 160, 176 |
| `0x26` | 2 | u16 | Bound B, same observed value set |

Shape type meaning from function `0047a914` and renderer path `0058f810`:

- `0` and `9`: flat constant height `cell_h + corner_dy[0]`.
- `1..8`: partial-cell region defined by `fx`/`fy` and bounds A/B. Inside the region use `cell_h + corner_dy[0]`. Outside use the normal bilinear neighbor-cell height.
- The exact region predicate for each type is visible in `0047a914` and can be ported directly if full height parity is needed.

### `pathfind.tyy` and `pathfind.tyz`

These files are loaded by `data\ai.dll`, not by the main EXE. The main EXE does not contain `pathfind` filename strings. Partial format:

#### `pathfind.tyy`

- Header at offset 0 is 5 u32 values: `(a, b, c, W - 1, H - 1)`.
- `W - 1` and `H - 1` match the `.hed` dimensions in all 58 maps. **Verified**.
- The last `4 * W * H` bytes are a row-major `u32` grid with one value per map cell. Observed values range from `0` to `a`. `a` is the maximum value and appears as a repeated sentinel or boundary value. **Verified** across sampled levels.
- In sampled levels, `b` equals a count of 10-byte records that begin at offset 20. Each 10-byte record has a 2-byte header (`07` in most records plus a direction-like byte in `{0, 2, 4, 6}`) followed by four u16 coordinates. The coordinates behave like fixed-point or sub-cell world points. A `FF FF FF FF` marker follows the `b` records at offset `20 + b * 10`.
- After the marker there are 20 zero bytes and further record data with mixed record structures (including 48-byte repeating records in `tpalace`). The full meaning of `a`, `b`, `c`, and the middle section is open.
- The per-cell grid correlates with `hcoll` and map region structure, but it contains many region-like ids, not simple boolean walkability.

#### `pathfind.tyz`

- Header is two u32 values. Example for `tpalace`: `(588, 3256)`. Example for `obelisk`: `(63, 490)`.
- The rest is variable binary data with small u16-heavy records.
- Exact layout is open. Treat `pathfind.tyy` and `pathfind.tyz` as a precomputed AI navigation graph and do not use them as the primary walkability source until decoded.

### `<model>.col` object collision resources

- Optional ASCII collision files sit beside `.ob` models in the level folder.
  A placement model `smithdr.ob` resolves to `smithdr.col` case-insensitively.
- Sections are `AXIS_RECTS: <count>`, `POLYS: <count>`, and `CIRCLES: <count>`
  headers, then body blocks with the same names.
- `AXIS_RECTS` body has four integers per rectangle (`x1, y1, x2, y2`).
- `POLYS` body repeats a vertex count followed by `x,y` points.
- `CIRCLES` body repeats a radius line followed by a center `x,y` line.
- `FLAGS` contains `CAN_COLLIDE`, `IS_DOOR`, and sometimes `CAN_MOVE`.
  `CAN_COLLIDE` means the model blocks actors. `IS_DOOR` models are blocked
  only through live `doors.dat` door state and pose.
- Local coordinates use the `.ob` horizontal axes `x` (width) and `y`
  (depth). Placement rotation and horizontal scale follow the object model
  transform.
- The loader reads `.col` files best-effort. Missing or malformed files leave
  the object without a collider. See `docs/notes/collision-doors.md`.

### Text placement and marker files

These files use text lines. They are optional in the sense that some levels omit them or write a zero-byte file.

#### `cam.dat`

- Format: `%d,%d,%d,%d,%d,%d,%s`.
- Six integers and a camera name: `x1,y1,z1,x2,y2,z2,name`.
- Example: `15317,19416,1323,15160,17236,676,pos01`.
- Likely two 3D points: camera position and look target, or start and end. Present in 38 levels.

#### `doors.dat`

- Optional. 0 bytes means no doors. Present in many levels.
- Repeated blocks separated by a blank line. Block header line has 9 tokens:

```
DOOR <name> <n> <a> <b> <speed> <c> <d> <levelName>
```

- Example: `DOOR dtpal_3 4 1 0 0.03 1 0 tpalace`.
- The block always contains 4 entry lines, padded with zero lines. Each entry line has 9 fields:

```
<objectId> <x1> <y1> <z1> <x2> <y2> <z2> <rot1> <rot2>
```

- Example: `9 17668 1739 27703 17668 1739 27703 4.71189 3.14126`.
- `objectId` matches an object index in `<code>.dat`. `x1,y1,z1` is the closed-door center. `x2,y2,z2` is the open-door center. In most samples the two points are equal. The last two values are angles in radians.
- Runtime loader strings include `GregLoadDoors()`, `SaveDoors()`, `lostdoors.dat`, and `DOOR`.

#### `spos.dat`, `tele.dat`, `hexstone.dat`

- Three text lines per entry:

```
%d,%d,%f,%d,%d
<id1>
<id2>
```

- Example from `tpalace/tele.dat`:

```
15104,19200,3.141260,512,512
TP_MAIN_IN
m_TP_MAIN_OUT
```

- Fields are `X, Y, angleRadians, sizeA, sizeB`.
- `X`, `Y` are world coordinates. `angle` is a float angle in radians.
- `sizeA`, `sizeB` are observed rectangle sizes or radii such as `64,64`, `32,32`, `256,256`, `512,512`, `256,768`, `1792,256`.
- Line 2 is the primary id. Line 3 is a linked id or destination and can be `NULL`. Examples: `pCEREBELLA`, `i_MINE_ENTRANCE`, `m_TP_MAIN_OUT`.
- `spos.dat` holds named static positions or spawn points. `tele.dat` holds teleport sources and destinations. `hexstone.dat` holds hex-stone positions.
- Loader format string `%d,%d,%f,%d,%d` confirmed in the EXE for all three.

#### `rtr.dat`

- Three lines per entry:

```
%d,%d,%s
<secondaryModelOrNone>
<stateOrScript>;
```

- Example: `12266,21493,cratey1`, `none`, `c_r_crate2;`.
- Used for placed object appearance or removable-object state. Exact runtime semantics are open.

### Other per-level files not covered here

- `<code>.spg` and `<code>.spt` are decoded above.
- `gmats.dat` appears in most levels with sizes 2048, 32768, 65536, or 131072. It is a material or texture lookup table. Not decoded here.
- `bins.bin` is a 2.1 to 2.3 MB binary block. It appears to be a packed model or texture resource cache. Not decoded here.
- `*.ob` and `*.col` are model and collision resources referenced by `<code>.dat` model list and object visuals.
- `vssver.scc` is a source-control artifact and has no runtime meaning.
- `areas.dat` is decoded above.
- In `thard`, `ddoor.hed` is an extra version 3 header without a matching map file. Ignore it and use `thar.hed` / `thar.map`.

## Rust loader minimum viable path

1. Parse `<code>.hed` to get `W`, `H`, and the map file name.
2. Read `<map>` and assert `len == W * H * 56`.
3. Parse each cell as a 56-byte struct with the field table above. Store `height`, `byte41`, `byte42`, `spt_id`, `object_head`, and the UV fields.
4. Read `hcoll.dat` and require at least `W * H` bytes. Walkable = `hcoll[y * W + x] == 0`.
5. Read `<code>.rom` and require at least `W * H` bytes. Store the room byte per cell.
6. Read `areas.dat`, verify `len % 296 == 0`, and parse each record as 32 rectangles, a count, and a NUL-terminated name.
7. Parse `<code>.spg` and `<code>.spt` for special cell height and render geometry.
8. Read `invis.dat` only if present. Require `len == W * H * 4`. Apply overrides only when byte 0 is nonzero.
9. Parse `<code>.dat` text for object instances and `doors.dat`, `spos.dat`, `tele.dat`, `cam.dat`, `hexstone.dat`, `rtr.dat` as needed. Load optional sibling `<model>.col` files for `CAN_COLLIDE` collision shapes.
10. Leave `pathfind.tyy` / `pathfind.tyz` for a later pass until the full AI graph format is decoded.

## Open questions

- Exact meaning of map byte `0x28` (lighting or visibility value) and bit `0x01` of byte `0x29`.
- Meaning of map bytes `0x2E..0x2F` and bit values in cell flags at `0x34`.
- Whether `.rom` ids 0..5 drive culling, object draw state, sound regions, or all three.
- Full layout of the middle sections of `pathfind.tyy` and the full structure of `pathfind.tyz`.
- Exact purpose of `.spg`/`.spt` fields at offsets `0x18..0x21` beyond their use in special height modes.
- Exact layout of `gmats.dat` and `bins.bin`.
