# Water and liquid surface rendering research (issue #94)

Date: 2026-12-18. Read-only research task. No source or game file was edited.
Evidence: `E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(image base `0x400000`), `levels\eriv\` (`EAST.map`, `EAST.spt`, `areas.dat`,
`bins.bin`), `data\RPG.PAL`, `data\TPAGE86.BIN`, `data\script\eriv.s`, and
`captures\original\dialogue-ferryman.png`. All VAs include the image base.
Labels: **Confirmed** = direct instruction/data evidence, **Likely** = strong
inference, **Open** = not resolved.

## 0. Answers in brief

1. `SetLiquid <area> <level> <depth> <anim>`. The first token is an **area
   name**, not a surface or material name. Every level gets a synthetic
   `"ALL"` area that covers the full map (`0x00688d60`). `<level>` is the base
   water height in world Z units. `<depth>` is the cosine wave amplitude in
   world units. `<anim>` is the wave phase speed factor (`value * 0.01` per
   second, wrapped at `6.2825196`). The maximum water height is
   `level + depth`.
2. The original renderer builds **per-tile world geometry** from the terrain
   grid. It does not draw a screen band, a map-wide quad, or `.spt`/`.spg`
   geometry. `SetLiquid` marks a per-cell water grid. The renderer visits cells
   in each `SetLiquid` area rectangle and draws a quad per marked cell. Each
   quad has per-corner height `level + depth * cos(cell_phase + record_phase)`.
   It uses texture slot `0x56` (per-level `bins.bin` override, else
   `data/tpage86.bin`), a 4x4 animation atlas of 64x64 frames, linear sampling,
   bucket 4 blend (`SRCALPHA/INVSRCALPHA`, no depth write, depth test
   `LESSEQUAL`), and vertex diffuse `0x80808080` (alpha 128).
3. Water is absent in the current Rust implementation because
   `src/session/host.rs` only stores `LiquidState`, and
   `src/app/presentation.rs::draw_liquid_overlay` draws a 2D bottom band in
   `TerrainView::draw_scene`. Nothing marks the tile grid or emits world
   triangles. The existing renderer can already draw depth-tested,
   alpha-blended textured triangles with a chosen `DrawState`, so no engine
   change is needed.
4. `eriv` validation is positive. `SetLiquid ALL 80 20 5` marks 2,448 cells
   in a vertical strip at tiles `x=73..93`, `y=1..125`. Around the pier
   `(78,17)`, tile base heights are `0..64` under the deck and the pier
   `.spt` type-9 surface is `240..256`. The water surface is `60..100` world
   units, so water is visible around and below the pier and is occluded by
   the higher pier deck.

## 1. Script command semantics

### 1.1 Handlers and globals

| Command | Handler VA | String VA | Evidence |
|---|---:|---|---|
| `SetLiquid` | `0x005bf061` | `0x03693df4` `"SetLiquid"` | **Confirmed** `0x005bf054..0x005bf31a` |
| `SetWaterType` | `0x005c1fc7` | `0x036935c8` `"SetWaterType"` | **Confirmed** stores `atoi(arg)` in `DAT_01fcdbb0` |
| `SetWaterAnimSpeed` | `0x005c2006` | `0x036935b4` `"SetWaterAnimSpeed"` | **Confirmed** stores `atoi(arg) * 0.01f` in `_DAT_006b86e0` |

Level activation `0x0058f810` resets `_DAT_006b86e0 = 0.5f`
(`0x3f000000`) and `DAT_01fcdbb0 = 0` on level load. The save load path
`0x00598190` does the same. Therefore the default liquid type is `0` and the
default animation rate is `0.5` frames per second until the script overrides
them. **Confirmed** (`0058f810.c` lines 475-476, `00598190.c` lines 199-200).

### 1.2 `SetLiquid` record layout

`0x005bf061` parses four tokens and looks up token 1 with `FUN_00688310`
(`0x00688310`), a case-insensitive compare against each area name in
`areas.dat`. If the name is not found the handler returns without storing a
record. **Confirmed**.

On success it appends one 0x14-byte record at `0x01fcd928`, indexed by
`DAT_01fcdba8`. The handler does not replace old records. Multiple calls
append records. **Confirmed**.

| Record offset | Type | Stored value | Script token | `eriv` value |
|---:|---|---|---|---|
| `+0x00` | `f32` | `depth` (amplitude) | arg 3 | `20` |
| `+0x04` | `f32` | current wave phase (starts `0`) | - | `0` |
| `+0x08` | `f32` | `anim * 0.01` (double `0x03693f88` = `0.01`) | arg 4 | `0.05` |
| `+0x0c` | `f32` | `level` (base height) | arg 2 | `80` |
| `+0x10` | `i32` | area index | arg 1 | `ALL` |

For each rectangle of the resolved area, the handler shifts both corner
coordinates right by 8 (`>> 8`, world units to tile indices) and calls
`FUN_00678560(x1, y1, x2, y2, level, depth, anim_scaled)`. The marking
function uses only `level + depth`; the animation value is stored in the
record and used by the renderer. **Confirmed** (`0x005bf0c9..0x005bf31a`).

### 1.3 Synthetic `"ALL"` area

`FUN_00688d60` loads `areas.dat` records (stride `0x128`, count
`DAT_03532c28`), then calls `FUN_006882b0` with string `0x036a9448` =
`"ALL"`. It appends one area whose rectangle is:
`x1=0, y1=0, x2 = width*256 - 1, y2 = height*256 - 1`. **Confirmed**
(`00688d60.c` lines 59-69). This is why `SetLiquid ALL 80 20 5` works in
`eriv` even though `levels\eriv\areas.dat` has no `ALL` row. The Rust
`WorldMap` area list currently lacks this synthetic area.

Examples of script calls (**Confirmed** data):

| Script | Call | Meaning |
|---|---|---|
| `eriv.s:183` | `SetLiquid ALL 80 20 5` | full-map region, base `80`, amplitude `20`, wave speed `0.05` |
| `constep.s:60` | `SetLiquid WATER 930 20 5` | area `WATER`, base `930`, amplitude `20` |
| `altomb4.s:29` | `SetLiquid ALL 1250 20 10` | full map, base `1250`, amplitude `20` |
| `barrowin.s:51` | `SetLiquid newlava 325 15 5` | area `newlava`, base `325`, amplitude `15` |

The first token is only an area selector. It has no color or material
meaning. The material and color come from `SetWaterType` and the level's
texture slot `0x56`.

### 1.4 `SetWaterType`

`SetWaterType <int>` stores `atoi(arg)` in `DAT_01fcdbb0`. `0` selects the
transparent bucket-4 water path `0x00677de0`. Any nonzero value selects the
alternate path `0x00677660` that uses the opaque terrain helper `0x0050ecf0`
in bucket `0`. All executed script occurrences in the retail corpus use
`SetWaterType 0`. **Confirmed** for the branch and script values. The exact
visual intent of nonzero types is **Open**.

### 1.5 Animation timing

Constants: double `0.01` at `0x03693f88` and `0x03694140`; phase wrap
`6.2825196` at `0x03686768` (duplicates `0x03686770`, `0x03686778`,
`0x03686858..68`); global frame wrap `16.0f` at `0x03686780..88`; spatial
phase scale `0.125f` at `0x036a84a0` with double `6.2825196` at
`0x036a84a8`. **Confirmed**.

Per-frame update `FUN_004dd420` (duplicate `0x004df200`) uses engine frame
delta `_DAT_006b80d0` and does:

```text
water_rate = water_anim_speed_arg * 0.01      // default 0.5 when not set
water_time = (water_time + dt * water_rate) mod 16.0
frame_index = floor(water_time)               // 0..15
frame_record = 0x01f4d6e4 + frame_index * 0x24
pointer 0x01f4d924 = frame_record

for each liquid record r:
    r.phase = (r.phase + dt * r.anim_scaled) mod 6.2825196
```

`0x0067b5e0` initializes the grid and builds the 16-entry frame table at
`0x01f4d6e4` (stride `0x24`). Each record stores three U fixed values, three
V fixed values, and material byte `0x56` at `+0x20`. The U/V values map a
4x4 atlas: for frame `f`, `col = f & 3`, `row = f >> 2`, with
`u0=col*0.25, u1=(col+1)*0.25, v0=row*0.25, v1=(row+1)*0.25`. **Confirmed**
from the table build and the two UV-array calls.

The grid initialization in `0x0067b5e0` is:

```text
for y in 0..height-1:
  for x in 0..width-1:
    c = y * width + x
    flags[c] = 0
    phase[c] = (x & 7) * 0.125 * 6.2825196
```

So the spatial wave phase advances by one eighth of a cycle every column,
with a period of 8 tiles. **Confirmed**. In this repo a session tick is
`TimerAtoms::TICK_MILLIS = 100 ms`. For a deterministic Rust port, advance
time from the session tick (or fixed-point accumulators) rather than from
wall time. At tick 100 with default rate `0.5`, `water_time = 5.0` and
`frame_index = 5`; with `anim=5`, `record_phase = 100 * 0.1 * 0.05 = 0.5 rad`.

## 2. Original water rendering

### 2.1 Water grid marking (`FUN_00678560`)

The grid is at `0x01f4d928`, stride 8 bytes per cell: flags byte at `+0`,
phase `f32` at `+4`. `flags[c]` is a bit mask. **Confirmed** for bits 1, 8
and the writes; bit 2/4 consumers are **Open** (likely used by clipping
helpers).

`FUN_00678560` clamps each endpoint to `[1, width-2]` and
`[1, height-2]`. It loops `y in y1..y2`, `x in x1..x2` (exclusive upper
bounds). For the synthetic `ALL` rectangle on a 128x128 map, `x2 = 127`
clamps to `126`, so the effective marked loop is `1..=125` in both axes.
**Confirmed**.

Pass 1, base mark:

```text
max_height = level + depth
if height[c] <= max_height or height[c+1] <= max_height
   or height[c+width] <= max_height or height[c+width+1] <= max_height:
       flags[c] = 1
```

`height[]` is the raw tile base height at tile offset `+0x24`
(`0x02bb3f70`, stride `0x38`). It is **not** the `.spt` surface height and
**not** `WorldMap::height_at`. The comparison uses tile heights at cells
`c`, `c+1`, `c+width`, `c+width+1`. **Confirmed**.

Pass 2, wave/edge mark over the same rectangle:

```text
if flags[c] != 0 or flags[c-1] != 0 or flags[c-width] != 0
   or flags[c-width-1] != 0:
       flags[c] |= 8
       if flags[c-1] != 0 and flags[c-width] != 0
          and flags[c-width-1] != 0:
              flags[c] |= 2
```

Pass 3, interior mark:

```text
if all 9 cells in the 3x3 neighborhood around c have bit 1 (value 2) set:
    flags[c] |= 4
```

The 3x3 neighborhood includes the cell above-left, above, above-right, left,
current, right, below-left, below, below-right. **Confirmed** from the
bitwise condition at `0x00678790..0x0067881c`.

### 2.2 Per-cell geometry (`0x00677de0`, type 0)

`0x004dcf20` calls `0x00677de0` for each liquid record and each area
rectangle when `DAT_01fcdbb0 == 0`. The function intersects the rectangle
with the visible tile bounds `DAT_035376ec..f8` and visits each cell. It
skips cells with `flags[c] == 0`. **Confirmed**.

For cell `c = y*width + x`, corner cells are:

| Corner | Cell index | World position |
|---|---|---|
| 0 | `c` | `(x*256, y*256)` |
| 1 | `c+1` | `((x+1)*256, y*256)` |
| 2 | `c+width+1` | `((x+1)*256, (y+1)*256)` |
| 3 | `c+width` | `(x*256, (y+1)*256)` |

Corner water height:

```text
if flags[corner_cell] & 8:
    H = level + depth * cos(phase[corner_cell] + record.phase)
else:
    H = level
```

This is the exact formula from `0x00677de0`/`0x00677660`. **Confirmed**.

Terrain corner heights are raw base tile heights:

```text
T0 = height[c]
T1 = height[c+1]
T2 = height[c+width+1]
T3 = height[c+width]
```

Decision:

- If no corner has `H < T` (all `H >= T`): draw the full quad through
  `0x0050f558` four times and `0x0048ec70` twice.
- If some `H < T` and some `T < H`: draw a clipped water polygon through
  `0x006430bc` or `0x00642b1c`, selected by tile flag `tile+0x29 & 2`. These
  helpers call `0x005ce3b0` (triangle clip) and `0x0048ec70`.
- If some `H < T` and no `T < H` (all `H <= T` with at least one strict
  inequality): draw nothing.

For a depth-buffered port, drawing the full quad for any cell with at least
one `H >= T` gives the same visible coverage. Terrain is already depth-written
from the earlier pass, so the depth test hides water fragments behind higher
terrain. The clipped-polygon helpers are a parity refinement for shoreline
pixels; they are not required for the basic world surface.

### 2.3 Type 0 vertex and blend state (`0x0048ec70`)

`0x0048ec70` emits one triangle at a time. It calls `AddTri` (`vtable+0xbc`)
with bucket **4**, material from frame record `+0x20` = `0x56`, count `1`,
then `CommitTri`. It uses:

- `z = w * 1.526e-5` (`0x0367e118`), the same depth scale as terrain.
- `screen_x = sx`, `screen_y = 480 - sy_up`, `rhw = 1 / w`.
- U/V from the 16-bit high word of the frame table fixed values multiplied
  by `1/256` (`0x0367e128` = `0.00390625`), which produces the 0.25 atlas
  steps.
- Vertex diffuse `DAT_034fa310 = 0x80808080` (RGB 128, alpha 128), set by
  `0x00597110` for the normal hardware path.
- No screen-space winding reject test (unlike terrain helper `0x0050ecf0`).

Bucket 4 setup from `0x00597110` (**Confirmed**): blend seed
`SRCALPHA/INVSRCALPHA`, state ID `0xb` sets `ZWRITEENABLE=0`, state ID `7`
sets `ALPHAREF=0`, stage count 1, default LINEAR filtering. Depth test stays
enabled with `LESSEQUAL`. So water is translucent, depth-tested, does not
write depth, and is drawn after terrain and objects.

The exact vertex diffuse is `0x80808080`. The repo's terrain path already
uses a measured 2x color ramp (`ShadeOptions::double_modulate`) to reconcile
the reference brightness with a `0x80` diffuse. For water, either pass
`Color::rgba(255,255,255,128)` (double-modulate RGB, keep alpha 128) or
`Color::rgba(128,128,128,128)` (literal D3D7 MODULATE). Start with
`rgba(255,255,255,128)` to match the terrain convention. Calibrate against
`captures/original/dialogue-ferryman.png` afterward.

### 2.4 Texture page `0x56`

Frame records store material byte `0x56` = 86 for all 16 frames
(**Confirmed** `0x0067b648`). The existing `TextureCache` already resolves
slot `86` correctly:

| Level | `bins.bin` slot 86 page | Content |
|---|---:|---|
| `eriv` | 33 | identical to `data/tpage86.bin` (SHA-256 prefix `9779ba9c616e9f9b`) |
| `altomb4`, `constep`, `efens`, `emoors`, `mine`, `nforest`, `rainbow`, `shdock`, `tortoise`, `thard`, `southsq` | level page | identical to `data/tpage86.bin` |
| `barrowin` | 28 | red lava texture (palette-decoded mean RGB roughly `110,0,1`) |
| `lilith` | `0xFF` | no override; falls back to global `data/tpage86.bin` |

`data/TPAGE86.BIN` is a 256x256 indexed page with 47 palette indices. Decoded
through `RPG.PAL` with the palette `*4` rule, it is a dark ripple pattern
that tiles as 4x4 64x64 animation frames. **Confirmed** data. The level
override behavior matches the current Rust `TextureCache::for_level` slot
resolution. The original loader for parent `bins.bin` was not traced in this
session; the data and existing `pages.rs` loader agree. **Likely**.

### 2.5 Alternate path (`0x00677660`, `water_type != 0`)

`0x00677660` uses the same grid, frame table, corner-height formula, and
material slot `0x56`, but writes triangles through the terrain helper
`0x0050ecf0` into bucket `0` (opaque, depth write on) and uses diffuse
`0xff808080` through that helper. Partial cells call `0x00643bdc` or
`0x0064363c`. This path is decoded but not visually calibrated. For issue
#94, implement type 0 and let nonzero types use the same world water path
with a deterministic fallback color or the same texture. **Confirmed** code
shape, **Open** visual behavior.

### 2.6 Non-water geometry checks

`FUN_004fb4fc` (`0x004fb4fc`) is `.spt` special shape geometry and has no
liquid link. `.spg` records are `.spt` shape UV/material data. Water does not
use `.spt` or `.spg`. **Confirmed**.

## 3. `eriv` pier validation

`eriv.s` lines 183-184 (`TempSetup`):

```text
SetLiquid ALL 80 20 5
SetWaterType 0
```

`eriv` has no `SetWaterAnimSpeed` call, so the rate stays at the default
`0.5`. With `SetLiquid ALL 80 20 5`:

- `level = 80`, `depth = 20`, maximum water height `100`, minimum `60`.
- Marked grid: **2,448 cells**, tiles `x = 73..93`, `y = 1..125`.
- Water is a north-south strip along the east side of the map, ending at
  the shoreline near `x = 73` (`18688` world units).
- `eriv` `EAST.map` base heights around the pier (raw `+0x24`):

```text
x:   68  69  70  71  72  73  74  75  76  77  78  79 ...
y=16 256 256 256 256 256 192  64  64   0   0   0   0
y=17 256 256 256 256 256 128 128 128   0   0   0   0
y=18 256 256 256 256 256 223  64  64   0   0   0   0
```

- Pier cells `(72..78, 16..17)` are `.spt` type 9. Their surface height is
  `base + dy`, giving `240..256`.
- Player start `pP_START` is `(20070, 4432)`, tile `(78,17)`. Its raw base
  height is `0`, slope flag is `255`, `.spt` plane `207` is type 9 with
  `dy = +240`, so the surface height is `240`.
- `jetham.ob` near `(19712,4096)` sits on type 9 surface `240`.
- `ER_JETTY` `(19200,4352)` is tile `(75,17)` with type 9 surface `256`.
- The boat `(20039,4357)` is tile `(78,17)` at surface `240`.

Conclusion: the scripted water surface is `60..100` world units. The pier
deck is `240..256`, so the deck is `140..180` units above the water. Water
cells exist around and under the pier footprint, and the pier's type-9
geometry occludes them through the depth test. The shoreline at `x=73` and
cells such as `(73,17)` are partial cells because their neighboring base
height is `64..128` near the `100` threshold. Water is visible around the
pier and boat, as shown in `captures/original/dialogue-ferryman.png`.
**Confirmed** data and geometry.

## 4. Current implementation gaps

1. `src/session/host.rs` `setliquid` inserts `LiquidState` keyed by the
   surface token and stores `(level, depth, anim)`. This keeps the script
   values but discards area resolution and grid marking.
2. `src/session/presentation.rs` `LiquidState` and `PresentationState` keep
   the state but do not reset water state on map change? `reset_for_map`
   resets the whole presentation state, but check level reset behavior when
   testing. `PresentationState` derives `Eq`, so adding floats directly
   would break `Eq`; compute time or use fixed-point integer fields.
3. `src/app/terrain.rs::draw_scene` calls `draw_liquid_overlay` after objects
   and before presentation markers. `src/app/presentation.rs::draw_liquid_overlay`
   draws a full-width translucent rectangle at the bottom of the screen. Its
   height and color come from placeholder formulas. This is the blue bar in
   the playtest screenshot.
4. `src/world` has `areas` (without synthetic `ALL`) and raw tile base
   heights via `MapCell.height`. It has no water grid, no page 86 use, and no
   water mesh pass. `WorldMap::height_at` includes `.spt` surface heights,
   so it is the wrong input for water marking and terrain comparison.
5. `src/render3d` has terrain, objects, sprites, HUD, pages, and compose
   modules, but no `water` module. The renderer supports the needed
   `DrawState` (blend, depth compare, depth write, alpha test) and
   `FilterMode::Linear`.

## 5. Recommended implementation spec

### 5.1 Data and state

Keep `LiquidState { surface, level, depth, anim }` for compatibility.
`surface` is the area name (case-insensitive lookup). Preserve script
insertion order if duplicate calls matter; the existing `BTreeMap<String,
LiquidState>` is acceptable for all retail maps where each area name is
called once. Do not treat `surface` as a color or material selector.

Add synthetic `ALL` area resolution in one helper. Either append it in
`WorldMap::load` after `parse_areas` (matching `0x00688d60`), or resolve it
inside the water module. Rectangle:
`x1=0, y1=0, x2=min(width*256-1, 65535), y2=min(height*256-1, 65535)`.
Lookup order: exact case-insensitive `areas` match first, then `ALL`.

For animation time, derive from `session.tick_count()` with tick length
`0.1 s` when possible:
`water_time = (tick * 0.1 * rate) mod 16`, where
`rate = presentation.water_anim_speed.map(|v| v as f32 * 0.01).unwrap_or(0.5)`.
`frame = floor(water_time) as usize % 16`.
For each liquid record, `phase = (tick * 0.1 * record.anim as f32 * 0.01)
mod 6.2825196`. If a script can call `SetLiquid` after tick 0 and exact
phase origin matters, add a `started_tick: u64` field with
`#[serde(default)]` to `LiquidState` and subtract it. All real `eriv` calls
occur in `TempSetup` at level load. Keep the session deterministic: no wall
clock in rendering.

### 5.2 New `src/render3d/water.rs`

Public API suggestion:

```rust
pub const WATER_PAGE: u8 = 0x56;
pub const WATER_FRAME_COUNT: usize = 16;
pub const WATER_PHASE_WRAP: f32 = 6.2825196;
pub const WATER_FRAME_WRAP: f32 = 16.0;

pub struct WaterGrid { pub flags: Vec<u8>, pub phase: Vec<f32>, width: u32, height: u32 }
pub struct WaterRecord { pub rects: Vec<AreaRect>, pub level: f32, pub depth: f32, pub phase: f32 }
pub struct WaterMesh { pub batches: Vec<WaterBatch>, pub stats: WaterRenderStats }
```

Steps:

1. `init_water_grid(width, height)`: allocate `flags = 0`, set
   `phase[c] = ((x & 7) as f32 * 0.125) * 6.2825196`.
2. Resolve each `LiquidState.surface` to rectangles. For every rectangle,
   convert to tile coordinates by `>> 8`, clamp endpoints to
   `[1, width-2]` / `[1, height-2]`, and run the marking passes from section
   2.1 with `max_height = level + depth` and raw `MapCell.height`. For
   `eriv` this yields 2,448 marked cells.
3. For each record and each rectangle, intersect with visible tile bounds
   (`target` tile ± 16, clamped to map) or iterate all marked cells for
   simplicity. Skip cells whose `flags[c] == 0`.
4. Compute four corner water heights with the formula in section 2.2 using
   the record's `level`, `depth`, `phase`, and each corner cell's
   `phase[corner]` and `flags[corner] & 8`.
5. Compute terrain corner heights from raw `MapCell.height` for
   `[c, c+1, c+width+1, c+width]`. Skip the cell when every `H < T`
   (invisible). For the first implementation, emit both triangles `(0,1,2)`
   and `(0,2,3)` for all other cells and let the depth buffer resolve partial
   cells. Do not use `height_at`.
6. Project corners with the existing `Projection::project(x, y, height)` at
   `world_x = x*256`, `world_y = y*256`. Skip a triangle if any corner is
   behind the near plane (`w < 10`). Build `Vertex` records:
   - `x = projected.sx`, `y = projected.sy`
   - `z = clamp_depth(projected.w * Z_SCALE)` (existing `1.526e-5`)
   - `u, v` from the frame atlas (`frame = floor(water_time) % 16`,
     `col = frame & 3`, `row = frame >> 2`; corner UVs
     `(u0,v0)`, `(u1,v0)`, `(u1,v1)`, `(u0,v1)`).
   - `color = Color::rgba(255,255,255,128)` initially. Calibrate versus
     `rgba(128,128,128,128)` using the original ferryman frame.
7. Return one batch with page `0x56` and `FilterMode::Linear`.

Empty state returns an empty mesh. A map with no liquid records draws no
water.

### 5.3 Rendering integration

In `TerrainView::draw_scene`, after the terrain batch pass and the object
mesh pass, build the water mesh from `session.map()`, `session.presentation()`,
the active camera, `self.size`, and `session.tick_count()`. Upload page
`0x56` through `self.cache.upload_page(renderer, &self.data_root, 0x56)` and
draw one `TriangleBatch` with:

```rust
let state = DrawState::new(
    BlendState::STRAIGHT_ALPHA,
    CompareFunction::LessEqual,
    false,                    // bucket 4: ZWRITEENABLE = 0
    AlphaTest::GREATER_ZERO,  // default alpha test, ref 0
);
renderer.draw_world_triangles_with_state(&triangles, state)?;
```

Use `FilterMode::Linear` on the batch. Draw water before characters, snow,
and HUD overlays. Remove the `draw_liquid_overlay` call and function. Do not
draw a full-width bottom band or any screen-space fallback.

Because `draw_scene` rebuilds from session state and tick, a static capture
at a fixed tick is deterministic. For performance, cache the water mesh by
`(camera, tick, liquid state, water_type, water_anim_speed)` if profiling
requires it. The `eriv` mesh is at most 2,448 cells, so a per-frame build is
small.

### 5.4 Fallback behavior

The world geometry fallback must stay deterministic and must not restore a
bottom band.

1. Unknown area name: resolve it as the full-map `ALL` rectangle. This keeps
   synthetic fixtures and incomplete level data visible.
2. Missing texture page `0x56` (for example a synthetic fixture without
   `data/tpage86.bin`): emit the same world triangles with `texture: None`
   and a fixed vertex color. Use `Color::rgba(42,112,196,128)` for water and
   `Color::rgba(220,84,28,128)` when `water_type == Some(2)` or the area
   name contains `lava`. Still use the same depth state and line/planar
   geometry.
3. `water_type != Some(0)`: use the same world path as type 0 for now. If
   the texture is present, use slot `0x56` (which is the lava page in
   `barrowin`). Document this as a Known simplification until type-nonzero
   parity is calibrated.
4. No map loaded or no liquid records: draw nothing.
5. Reset liquid state on map load through `reset_for_map` and ensure
   `water_type = None`, `water_anim_speed = None`, `liquids` empty, and
   water time resets to zero. Treat `water_type = None` as `0` and
   `water_anim_speed = None` as default `0.5`.

### 5.5 Files to change

| File | Change |
|---|---|
| `src/render3d/water.rs` (new) | Grid, marking, phase/time formulas, mesh builder, fallback colors |
| `src/render3d/mod.rs` | Export water module/types |
| `src/app/terrain.rs` | Replace `draw_liquid_overlay` call with water mesh draw pass |
| `src/app/presentation.rs` | Remove `draw_liquid_overlay` and `liquid_color` placeholder helpers |
| `src/world/assets.rs` or `src/world/map.rs` | Synthetic `ALL` area helper or append at load |
| `src/session/host.rs` | Keep `setliquid` parsing. Optionally record started tick if later calls need exact phase |
| `src/app/presentation.rs` | No liquid overlay helper remains |
| `tests/world_presentation.rs` | Update liquid test to world water and no-bottom-band assertions |
| `tests/render3d_real_data.rs` or `tests/water.rs` (new) | Add water formula, grid, fallback, and eriv pier tests |

## 6. Tests and acceptance

### 6.1 Unit tests (`src/render3d/water.rs` or `tests/water.rs`)

1. `water_arguments_map_to_script_values`: `SetLiquid ALL 80 20 5` stores
   `level=80, depth=20, anim=5`; grid marks with threshold `100`.
2. `water_mark_clamps_and_bits`: a small synthetic map with low/high tiles
   verifies clamp `[1, width-2]`, base bit `1`, wave bit `8`, interior bits
   `2`/`4`, and that a high tile stays unmarked.
3. `water_phase_formula_and_wrap`: phase at `(x,y)` equals
   `(x & 7) * 0.125 * 6.2825196`; record phase wrap equals `6.2825196`.
4. `water_frame_atlas_and_rate`: default rate `0.5`, `SetWaterAnimSpeed 0`
   gives frame 0, `tick=100` gives frame 5, frame UVs map the correct
   64x64 quadrant, and `frame=0..15` spans 4x4.
5. `water_fallback_unknown_area_and_missing_page`: unknown area resolves to
   `ALL`; a missing page produces a solid-color triangle batch with no
   screen-space band.

### 6.2 Real-data `eriv` tests (ignored unless `SOULBRINGER_GAME_DIR` is set)

1. `eriv_water_grid_matches_source`: load `eriv`, run `TempSetup` / assert
   `SetLiquid ALL` and `SetWaterType 0`, build the grid, and assert:
   - marked cell count is `2448`;
   - marked extent is `x = 73..93`, `y = 1..125`;
   - `(78,17)` is marked;
   - water corner heights for record `(80,20,5)` lie in `[60,100]`.
2. `eriv_pier_draws_world_water_not_bottom_band`: render the pier/save
   camera with water state. Assert the frame differs from the no-water
   baseline in the projected world region around tiles `x=73..93`. Assert
   the bottom rows change only where terrain/water geometry projects, not
   as a full-width band. Compare the shape of the diff mask against the
   no-water frame.
3. `eriv_pier_depth_occlusion`: verify that water triangles at tiles under
   the pier (`(77,17)`, `(78,17)`) have heights below the type-9 surface
   (`240`) and that rendered pixels on the pier deck equal the no-water
   baseline at sampled deck pixels. Water pixels adjacent to the pier are
   non-black and match the page-86 ripple palette better than the
   baseline.
4. `eriv_water_animation_changes_with_tick`: render at tick 0 and tick 20
   with default rate; frames differ in water pixels and remain deterministic
   for the same tick.
5. Optional visual calibration: compare `captures/original/dialogue-ferryman.png`
   water region against candidate vertex colors (`white/128` versus
   `128/128`) and report the winner in a note. Do not add a per-map color
   branch.

### 6.3 Acceptance mapping for issue #94

- Bottom-screen blue band is gone: `draw_liquid_overlay` is removed and the
  liquid test asserts no full-width bottom diff mask.
- `eriv` water renders as world geometry at `level=80` with amplitude `20`:
  real-data mesh test and pier render test pass.
- Correct texture/color/animation/depth: page `0x56` from level `bins.bin`
  (or global fallback), linear filter, bucket-4 blend and no depth write,
  frame atlas animation, and depth occlusion against type-9 pier geometry.
- Other liquid maps keep deterministic fallback: unknown area uses `ALL`,
  missing page uses fixed-color world triangles, and nonzero `water_type`
  uses the same deterministic world path until separately calibrated.

## 7. Open questions

1. **Exact nonzero `SetWaterType` look**: code path `0x00677660` / bucket 0
   is decoded, but no executed script uses a nonzero type and no capture
   evidence exists.
2. **`0x80808080` color brightness**: exact D3D7 adapter / driver modulation
   for water is not calibrated against a live frame. Choose between
   `white/128` and `128/128` using the original ferryman capture.
3. **Mid-level `SetLiquid` phase origin**: retail `TempSetup` calls occur at
   load. If scripts can call `SetLiquid` later, add a `started_tick` or
   fixed-point phase accumulator to match the original per-record phase.
4. **Partial shoreline clip helpers**: `0x006430bc` and `0x00642b1c` use
   `0x005ce3b0` clipping and tile flag bit `0x02`; depth-buffer full quads
   should match visible coverage, but shoreline samples may need the exact
   clip polygon for pixel parity.
5. **Parent `bins.bin` loader**: the slot-86 override data is confirmed and
   Rust `TextureCache` already resolves it. The original EXE function that
   loads parent `bins.bin` pages was not traced in this session.
