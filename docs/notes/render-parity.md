# Render parity research (Phase 6, P6.3)

Date: 2026-12-17. Read-only research note. No Rust or game files were edited. The original game was not launched.

Evidence sources: `SoulbringeVCnoeax.exe` (GOG/Steam 2000-04-20 build, image base `0x400000`), `data/`, `levels/eriv/`, `data/save/save-1/`, and the local captures `captures/original/map-eriv.png` (640x480), `captures/world/eriv.png`, and `captures/text/hud.png`. Ghidra 12.2 temporary projects were outside the repository. The helper `ghidra/scripts/render_parity_probe.py` reproduces the camera constants, save camera read, projection samples, and region diffs.

Confidence labels:

- **Confirmed**: direct code, data, or capture evidence in this session or a cited repository note.
- **Likely**: strong inference from code shape and data.
- **Open**: not resolved. Use the calibration procedure in section 1.5 before fixing a number.

All addresses are virtual addresses with the image base included.

## 1. Camera and projection

### 1.1 Screen constants and 640x480 mapping

`FUN_004dc540` computes the viewport globals on each mode change (`DAT_03575f48` zoom, `DAT_02a98704` center X, `DAT_02a98708` X scale, `DAT_02a9870c` center Y, `DAT_02a98710` Y scale). **Confirmed** from disassembly `0x004dc540..0x004dc6b5`.

For width `W = DAT_0367370c = 640` and height `H = DAT_03673708 = 480`:

| Value | Formula | 640x480 result |
|---|---|---:|
| `centerX` `0x02a98704` | `(W >> 1) - (W / 12)` (signed integer arithmetic) when `0x0357dba4 == 0` (widescreen off) and `0x02a98754 == 0` | `320 - 53 = 267` |
| `centerY` `0x02a9870c` | `H/2 - H/16` | `210.0` |
| `zoom` `0x03575f48` | `W * _006b83f4` (default 1.0) | `640.0` |
| `scaleX` `0x02a98708` | `0.8f * _006b83fc` (default 1.0) | `+0.8` |
| `scaleY` `0x02a98710` | `(4H/(3W)) * 0.8 * (-1.0f) * _006b83f8` (default 1.0) | `-0.8` |
| integer zoom `0x02b90cd8` | `(int)(-zoom)` in `FUN_0067c920` | `-640` |
| `z_scale` `0x03688460` | constant float `1.52600005e-5` (`0x3780029a`) | `w * 1.526e-5` |

The three factors `_006b83f4/f8/fc` default to `1.0` (`0x006b83f4`, `0x006b83f8`, `0x006b83fc`). The player camera keys modify them in `FUN_0058caa0` (zoom, height and scale controls). Default capture uses `1.0`.

Screen coordinates are 640x480 canvas pixels. The final Y is flipped: projection returns `sy_up`, and the vertex builders store `DAT_03673708 - sy_up`. The reference world area is `x 0..536`, `y 0..420` and the HUD occupies the remaining right and bottom strips.

### 1.2 Default new-level camera (`0x004547d0`)

**Confirmed** from `FUN_004547d0`:

- `target = (W*128, H*128, height_at(W*128, H*128))`
- `eye = target + (0, +2048, +2048)`
- `roll = 0` (BSS global `0x03575f7c`, not set by `0x4547d0`)
- `zoom = 640` for 640x480.

For `eriv` (`EAST.map`, 128x128), `height_at(16384, 16384) = 1024`. The default is therefore:

- `target = (16384, 16384, 1024)`
- `eye = (16384, 18432, 3072)`.

This is a 45-degree south-above view of the map center, not a player-follow camera. The normal gameplay camera uses the script or follow logic and the current `cam.dat` record.

### 1.3 Matrix construction (`0x0067c920`) and projection

`FUN_0067c310` calls `FUN_0067c920(eyeX, eyeZ, eyeY, targetX, targetZ, targetY, roll, zoom)` (parameter order swaps Z and Y because the matrix input basis is `(X, Zheight, Y)`). **Confirmed**.

Let `dx = targetX - eyeX`, `dy = targetY - eyeY`, `dz = targetZ - eyeZ` in ground/Y convention, `hlen = hypot(dx, dy)` (guarded to `>= 1`), `len = sqrt(hlen^2 + dz^2)`. Define:

- `A = dx / hlen`, `B = dy / hlen`
- `C = hlen / len`, `S = dz / len`

`0x0067c920` builds the view rotation `R` in row-major order over the input basis `(X, Zheight, Y, 1)`:

```text
right = ( B,     0, -A    )
up    = (-S*A,   C, -B*S  )
fwd   = ( A*C,   S,  B*C  )
```

The translation matrix `T` holds `(-eyeX, -eyeZ, -eyeY)` in `M03/M13/M23`. The function computes `M = Roll * S * R * T`, where `S = diag(scaleX, scaleY, 1, 1)` and `Roll` is the standard 2D roll matrix on X/Y. **Confirmed** by tracing the two matrix-multiply loops in `0x0067c920`.

For a world point `p = (X, Y, Zheight)`:

```text
v = R * (p - eye)
w = v.fwd
sx = centerX + (scaleX * v.right) * (-zoom) / w
sy_up = centerY + (scaleY * v.up) * (-zoom) / w
screen = (sx, 480 - sy_up)
z = w * 1.526e-5
rhw = 1 / w
```

At 640x480 with `eye = target`, the target projects to `(267, 270)`. Positive world X appears to screen right when the camera looks along `-Y`. Positive Y (south) moves a ground point down/left according to the view orientation. **Confirmed** by matrix signs and the reference-frame player fit.

`0x0050f710` evaluates the same matrix for terrain corners:

```text
w = M20*X + M21*Z + M22*Y + M23
sx = centerX + (M00*X + M01*Z + M02*Y + M03) * (int_zoom / w)
sy = centerY + (M10*X + M11*Z + M12*Y + M13) * (int_zoom / w)
```

`0x0050f710` discards a corner below depth `10.0` (`0x03688528 = 10.0`). **Confirmed**.

### 1.4 Save-1 camera and reference-frame check

`s_main.sav` has an 80-byte `CAM` payload, copied raw from globals `0x03575f4c..0x03575f98` (`0x59c140` writer, `0x59bff0` reader). **Confirmed**. `save-1` values:

| Field | Value |
|---|---|
| eye (triple 0 and 1) | `(20102.0, 6512.0, 1340.0)` |
| target (triple 2 and 3) | `(20102.0, 4464.0, 340.0)` |
| roll (`+0x30`) | `0.0` |
| tail dword at `+0x4c` | `1` |

Projection with this camera gives:

| Point | Screen `(x, y)` | `w` |
|---|---:|---:|
| camera target `(20102,4464,340)` | `(267.00, 270.00)` | `2279.1` |
| same XY at terrain `z=240` | `(267.00, 289.81)` | `2323.0` |
| `pP_START (20070,4432,240)` | `(260.03, 286.51)` | `2351.7` |
| `ER_JETTY (19200,4352,128)` | `(80.24, 299.27)` | `2472.8` |

The reference frame has the player centered near `(267, 288)` (feet at `z ≈ 240`). Its terrain is the `eriv` road around tile `(78,17)`. This agrees with the save camera for the immediate load state. **Confirmed** for load state. The capture was made after about 20 dialogue advances in `save-1`. `eriv.s` contains camera commands after the ferryman sequence (`camcut p 90`, `CamCentre P`, `camcut chat`, `camcut jetty04`). The player/camera may move or rotate before the capture. **Open** for the exact captured player XY and camera yaw. Do not hardcode the save `CAM` as the `eriv-arrival` capture camera without the fit below.

### 1.5 Camera calibration procedure for `eriv-arrival`

1. Read the `CAM` 80-byte payload after the expected dialogue tick in the reimplementation state. The original write path stores four `f32[3]` triples plus roll/tail. Compare with the save-1 values.
2. Verify the two camera landmarks in a candidate frame:
   - Row `y = 4464` and the `jetham.ob` wall at `(19712, 4096/4608)` must project to the left screen region (`x < 200`).
   - The road and snow-bank boundary must line up with the projected tile grid at `0.5`-tile resolution. Use tile corners `(x*256, y*256, height_at)`.
3. Run `python ghidra/scripts/render_parity_probe.py --regions` to print the baseline and region diffs. For a new candidate camera, render terrain only at 640x480 and compare the world rectangle `(0,0)-(536,420)` excluding characters and effects.
4. If no candidate camera matches both the house edge and the snow-bank edge within 1 pixel, fit `eye`, `target`, and `roll` from at least three ground landmarks. Use the formula in 1.3 with `scaleX=0.8`, `scaleY=-0.8`, `zoom=640`, `center=(267,210)`.
5. Fix the capture recipe or save state once the landmarks match. Do not add a map-specific camera exception.

### 1.6 Visible tile bounds and distance fade

- `FUN_00510110` computes visible tile bounds from the camera target and `DAT_006b8140`. Normal hardware initializes `DAT_006b8140 = 16` through `0x00543840(0x10)`, so the bound is target tile ±16, clamped to `[0, W-1]` and `[0, H-1]`. The software branch uses `0xb`. **Confirmed**.
- `0x00543840(param)` sets `fade_start = (param-3)*256` and `fade_end = (param-1)*256`. For `param=16`: start `3328` and end `3840` world units (13 and 15 tiles). `_01e46650 = 1.0 / (fade_end - fade_start) = 1/512`. **Confirmed**.
- `0x0050f62c` and the inline path in `0x0050f710` compute a distance fade around the **camera target** `(03575f64, 03575f68)`, not the eye:
  - `dist < 3328`: `shade = int8(tile+0x28)`
  - `dist > 3840`: `shade = -128`
  - else: `shade = int8(raw) - round((int8(raw) + 128) * (dist - start) / 512)`; the byte is truncated to signed 8-bit.
  This gives black beyond 15 tiles and gradual darkening. `0x005438d0` can smooth the fade range during camera moves. The capture is static at tick 100, so the settled values are expected. **Confirmed** formula, **Likely** settled at capture.

## 2. Terrain tiles

### 2.1 Cell record and normal-cell geometry

`EAST.map` is `128 * 128` records of `0x38` (56) bytes (`0x004c2a00` path). Fields used by rendering (`docs/notes/map-format.md`, `ghidra/notes/world-load.md`):

- `+0x00..0x1f`: `us0..us3` and `vs0..vs3` as `u32` 24-bit fixed point with `0x400000 = 1.0`.
- `+0x20`: material/texture slot byte (`tpage`). `eriv` observed values `0..27`.
- `+0x24`: signed `i32` cell base height.
- `+0x28`: signed/unsigned lighting byte (multiples of 8, `0..248`).
- `+0x29`: flags. Bit `0x02` chooses the alternate interpolation diagonal. Bit `0x01` selects the two-triangle batching path, not geometry.
- `+0x2a`: nonzero selects `.spt` special geometry. `+0x2c`: `u16` `.spt` plane index.
- `+0x2f`: skip normal terrain triangles when nonzero.
- `+0x30`: cell object-list head index.
- `+0x34`: cell flags (`0x08` is used by `invistile`).

`0x0050f710` projects one **grid corner entry per cell** at `0x02f33f4c`, stride `0x18`:

| Offset | Field |
|---:|---|
| `+0x00` | `sx` (`float`) |
| `+0x04` | `sy_up` (`float`) |
| `+0x08` | `w` (`float`) |
| `+0x0c`, `+0x10` | unused/padding in observed code |
| `+0x14` | signed shade integer before palette lookup |

Every cell corner uses world `(x*256, y*256, cell.height)` and the camera transform. A flat cell `(x,y)` draws the quad from four corner entries: `(x,y)`, `(x+1,y)`, `(x+1,y+1)`, `(x,y+1)`. The diagonal is **corner 0 to corner 2**. **Confirmed** by `0x0050cf60`, `0x0043b470`, and `0x0050e870`.

For each triangle, `0x0050ecf0`, `0x0050ef80`, `0x0043b470`, and `0x0050e870` write 32-byte `D3d7Vertex` records:

- `x = sx`, `y = 480 - sy_up`
- `z = w * 1.526e-5`
- `rhw = 1.0 / w`
- `u = (u16)(us_i >> 16) * (1/256)` and `v = (u16)(vs_i >> 16) * (1/256)`. Thus normalized page UV is `us_i / 0x1000000 = (us_i >> 16) / 256` because `0x400000` represents `1.0` in 0..4 map units (`0x400000 / 0x1000000 = 0.25`). **Confirmed** from `0x0050ecf0` high-word loads and the `1/256` double constants.
- material passed to `AddTri` is `tile+0x20` (`tpage`).
- bucket is `0` (terrain immediate bucket) with `AddTri` / `CommitTri` (`vtable+0xbc`/`+0xdc`).

Flat-cell paths in `0x0050cf60`:

- `tile+0x29 & 1 == 0`: call `0x0050ecf0` twice when all four corner shade values are zero, or `0x0050ef80` twice otherwise. Each call draws one triangle and applies a screen-space winding cull test.
- `tile+0x29 & 1 != 0`: call `0x0043b470` once when all four corner shades are zero, or `0x0050e870` once otherwise. These emit two triangles in one `AddTri(..., count=2)` call. Geometry and UV order match the two-call path: triangle 1 = corners `(0,1,2)`, triangle 2 = corners `(0,2,3)`. **Confirmed**.
- `0x0050ecf0` and `0x0043b470` use constant diffuse `DAT_034fa30c = 0xff808080` for zero-shade tiles. `0x0050ef80` and `0x0050e870` fetch per-vertex diffuse from `0x034fa31c[(shade + 0x80) & 0xff]`. `0x0050f710` also stores a per-corner diffuse DWORD into `0x021fd804` from the same table. **Confirmed** addresses.

Corner UV order comes from the map record: `0=(x,y) us0/vs0`, `1=(x+1,y) us1/vs1`, `2=(x+1,y+1) us2/vs2`, `3=(x,y+1) us3/vs3`. **Confirmed** from `0x0043b470` and map-format sample data.

Culling and vertex order:

- Skip a cell when the sum of its four signed corner shades is `<= -507` (`0xfffffe05`). This is the off-screen/darkness cull in `0x0050cf60`. **Confirmed**.
- `0x0050ecf0`/`0x0050ef80` skip a triangle with a negative screen-space area test (`(v0.x-v2.x)*(v0.y-v1.y) < (v0.x-v1.x)*(v0.y-v2.y)`). **Confirmed**.
- `0x0050cf60` skips cells when `tile+0x2f != 0`. Special cells with `.spt` type `0` and flat cells follow separate branches. **Confirmed**.

### 2.2 Lighting/shade byte and palette

The shade byte `tile+0x28` is used as a **signed** value `-128..127`:

- `int8(raw)` is stored as the corner shade before fade.
- The ramp index is `(int8(raw) + 128) & 255`. For unsigned byte `raw`, this is `raw + 128` when `raw < 128` and `raw - 128` when `raw >= 128`. So byte `0` maps to neutral index `128`, positive bytes `1..127` brighten, and bytes `128..255` darken (signed values `-128..-1`).
- `0x00597110` fills the 256-entry DWORD table at `0x034fa31c`. Entries `0..128` map to grayscale `v` (`0xffvvvvvv`). Entries `129..255` map to `gray(min(255, int(v * 1.5)))` using the double at `0x03690410` (value `1.5` in the retail data). **Likely**: the decompiled loop has an unusual break path, so verify the ramp curve with the calibration in section 5.
- In default hardware mode `0x00597110` sets `DAT_034fa30c = DAT_034fa300 = 0xff808080` and the table is used as vertex diffuse. **Confirmed** constants.

The reference capture shows HUD pixels close to the source `.b16` texel brightness, for example `tpage73.b16` texel `(207,106)` = `[247,214,123]` against original `(600,100)` = `[255,219,123]`, while the HUD sprite diffuse is `0xff808080`. This does not fit a plain `texture * diffuse/255` half-brightness path. The measured reference behavior is **at least** full source brightness, and some channels are slightly higher. Candidate explanations are a 2x vertex-color stage, `MODULATE2X`, or an expansion/rounding difference. **Open**. Calibrate the vertex-color path with an unoccluded terrain patch before locking shading. One candidate formula is `color = min(255, 2 * diffuse * texel / 255)`. It maps `0x80` to about `1.0`. The final shader must reproduce the measured source-vs-frame ratios, not the nominal `0xff808080` literal.

### 2.3 `.spt` special cells and `.spg` records

`.spt` records are 40 bytes (`0x03343f60`, count `DAT_0336b060`). `.spg` records are 36 bytes (`0x0336b068`, count `DAT_0338e2e8`). **Confirmed** layouts from `ghidra/notes/map-format.md` and `0x004fb4fc`:

| `.spt` offset | Type | Meaning |
|---:|---|---|
| `+0x00` | `u16[8]` | `.spg` indices for shapes/sub-polygons |
| `+0x10` | `i16[4]` | corner height offsets `dy[0..3]` relative to cell height |
| `+0x18` | `u16[2]` | extra height values |
| `+0x20` | `u16` | secondary height value |
| `+0x22` | `u8` | shape type `0..9` |
| `+0x24` | `u16` | bound A |
| `+0x26` | `u16` | bound B |

`.spg` record: `us0..us3` (`u32[4]` at `+0x00`), `vs0..vs3` (`u32[4]` at `+0x10`), `tpage` (`u32` at `+0x20`, low byte read). UV conversion is the same high-word `* 1/256` as terrain. **Confirmed** from call arguments at `0x004fb...` and `0x0050e870`.

Height semantics (`0x005d6e1c`, `0x004c7a3c`) and special renderer (`0x004fb4fc`):

| Type | Height predicate (cell fractions `fx,fy` in 0..255) | Height inside predicate |
|---:|---|---|
| 0, 9 | whole cell | `cell.height + dy[0]` |
| 1 | `fy < A` | `cell.height + dy[0]` |
| 2 | `fx > 256 - B` | `cell.height + dy[0]` |
| 3 | `fy > 256 - A` | `cell.height + dy[0]` |
| 4 | `fx < B` | `cell.height + dy[0]` |
| 5 | `fy < A` or `fx < B` | `cell.height + dy[0]` |
| 6 | `fy < A` or `fx > 256 - B` | `cell.height + dy[0]` |
| 7 | `fy > 256 - A` or `fx < B` | `cell.height + dy[0]` |
| 8 | `fy > 256 - A` or `fx > 256 - B` | `cell.height + dy[0]` |

Outside the predicate, the code falls back to the flat-cell bilinear formula using neighbor cell base heights and the `tile+0x29 & 2` diagonal rule. **Confirmed**.

`0x004fb4fc` builds the visible special polygons in cell-local coordinates `(X, height, Y)`:

- Types `0` and `9` generate the full quad with corners `(X0,Y0)`, `(X1,Y0)`, `(X1,Y1)`, `(X0,Y1)` and heights `cell.height + dy[0..3]`. **Confirmed** from the decompiled assignments and projection loop.
- Types `1..8` build clipped polygons at the A/B bounds. The vertex lists are present in `0x004fb4fc` (the function repeats a case block for each type). The exact vertex order and `.spg` ref index used by each case are **Open** and belong to a focused spike. Use the predicates above as the acceptance oracle for height and shape.
- `0x004fb4fc` calls `0x0050e870` with the polygon vertices and `.spg` UV pointers, then `CommitTri` with count 2 for a quad. Special geometry uses `.spg` material and UVs, not `tile+0x20` and `us/vs`. **Confirmed** for the call shape.
- In `0x0050cf60`, special cells with plane type `0` skip the normal quad. Other special cells draw the normal quad and the special polygon. Normal cells with `tile+0x2a != 0` and plane type nonzero therefore need both passes. **Confirmed** condition; exact overlap order follows the `0x0050cf60` order (normal path before `0x004fb4fc`).

`eriv` `EAST.spt` has 243 records: types `0:197, 4:18, 9:14, 2:9, 3:4, 1:1`. `EAST.map` has 243 special cells. The arrival area near tiles `(72..79, 15..18)` uses type `9` planes `204..207` with `dy ≈ 240`, and types such as `166..173` with `dy 64..256`. A type-9 plane gives the road surface height `240` at the player. **Confirmed** data.

### 2.4 Texture page and slot mapping

Texture slots are global 0..255. **Confirmed** from `0x004c40d4`, `0x004c45c0`, `0x00492868`, `0x00687da0`, and the retail files.

| Slot group | Source | Loader / notes |
|---|---|---|
| `0x00..0x1c` | `data/tpageNN.bin` (8-bit 256x256, 65,536 bytes) | `0x004c45c0(0,0x70)` at startup. Terrain `eriv` uses slots `0..27`. |
| `0x1c..0x3b` | format table `0x0347ce7c` marks palette pages (`0x10`) | `0x004c45c0` tries `tpageNN.b16` first, then `.bin` with palette. |
| `0x22..0x32` | `levels/eriv/ER1/b16s.b16` pages 0..16 | `0x004c40d4(0x60)` overwrites slots from the container header. |
| `0x41..0x4d` | `data/tpage65..77.b16` and `.bin` | HUD pages `tpage73.b16`..`tpage77.b16` are slots `0x49`..`0x4D`. |
| `0x4e..0x51` | `data/tpage78.bin`..`tpage81.bin` | Font pages, palette `RPG.PAL`. |
| `0x52` | `data/tpage82.bin` | Cursor sprite page. |
| `0x59` | `data/tpage89.b16` | Compass. |
| `0x6d..0x6f` | `data/ports/*.bin` | Cached dialogue portraits. |
| `0x66..0x6b` | `fe*` main-menu tiles | Six full-screen `u` tiles. |

Level override selection:

- `0x00672f10` inserts one pair into the list at `0x01e4ef7c`: key `"Eriv"` → value `"ER1"` (`0x006012a0`). **Confirmed**.
- `0x0047ded4` resolves the level-name key and returns `"ER1"`. `0x004c40d4` maps `levels/eriv/ER1/b16s.b16`.
- The `ER1` container has 17 pages. The header slot table at file offsets `1..128` uses slots `34..50` for pages `0..16` (all contiguous). `ER2` has 19 pages in slots `34..52` but is not selected by the default list. **Confirmed**. `ER1` pages are character body-part art for `.ty7` sprites, not `eriv` terrain.
- `0x004c40d4` uploads the `ER1` pages directly as A1R5G5B5. It enters the palette path only if every slot in the checked range has format `0x10`. The retail format table has non-`0x10` slots `0..27`, so the `bVar11` branch is true and pages go through `OverWriteTexture` directly. **Confirmed**.
- Global 8-bit pages are decoded with the 768-byte `data/RPG.PAL` transformed by `0x00511c60`. `0x00511c60` reads `rpg.pal` (`0x03688638`) into `0x02bb3c38`, multiplies each component by `4.0f` (`0x3688640`), clamps at `256`, and builds the A1R5G5B5 palette at `0x02b91e00` plus 8-bit tables. **Confirmed** loader/palette source; the exact GPU expansion of 5-bit channels is the Open item in section 2.2.

`eriv` `EAST.map` terrain page histogram: `0:7806`, `1:2218`, `2:270`, `3:79`, `4:1348`, `5:91`, `6:393`, `7:453`, `8:135`, `9:100`, `10:3324`, `13:28`, `15:13`, `16:57`, `20:14`, `21:11`, `22:4`, `23:22`, `26:5`, `27:13` (sum 16,384). Every terrain tile therefore reads a global `data/tpageNN` page, and no `eriv` terrain tile reads `ER1` slots `34..50`. **Confirmed** by histogram and data. Pages `26,27` etc can use slot `26,27` because level slots start at `34`.

### 2.5 Terrain draw order, depth, and material state

- Terrain uses immediate bucket `0` (`AddTri`/`CommitTri` with material `tpage`). `RenderAllBuffers` (`+0x48`) flushes buckets before the second cell/object pass. **Confirmed** from `0x0050cf60`.
- `0x004dcf20` runs `0x0050f710` (projection corner pass), clears per-frame visibility, then `0x0050cf60` (terrain and object pass). **Confirmed**.
- Texture sampling for bucket `0` is point sampling (`0x00597110` sets state `0x6e/0x6f` to `1`). **Confirmed** from constants and `text-ui.md`.
- Alpha blend, alpha test, Z test, Z write, and stage ops are in the bucket state seeds and `RenderStateSet` calls in `0x00597110`. The exact bucket-0 state that affects grass/snow cutouts and the 1-bit alpha of `.b16` texels needs a capture check. **Open**: verify `ALPHATEST`/`ALPHABLEND`/`MODULATE` behavior against terrain edges and sprite cutouts.

## 3. Objects, sprites, and models

### 3.1 `.ob` level models (ASCII `SJLOBFILEV1.0`)

`0x0055e4e4` parses each `.ob` referenced by the level `.dat` model list. `0x005410d4` parses item `.ob` files from `iobjs.dat`. **Confirmed**. Format observed in every `eriv/*.ob` file and parser:

```text
SJLOBFILEV1.0
VTXS <n>
OBJS <n>
POLY4 <n>
POLY3 <n>
FACE4 <n>
VTXS
<x,y,z> per line          (integers, world units)
OBJS
<8 comma-separated ints>  (per object)
POLY3
<v0,v1,v2>
<u0,v0,u1,v1,u2,v2>       (integers, pixel coordinates 0..255)
<tpage>
<flags>
POLY4
<v0,v1,v2,v3>
<8 UV integers>
<tpage>
<flags>
FACE4
...
```

Parser facts (`0x0055e4e4`):

- Vertex `x,y,z` is stored internally as `(x, z, y)` in the float pool `0x020a8400`. Projection treats internal `[0]` as X, `[1]` as height, `[2]` as Y. **Confirmed**.
- OBJS fields: vertex start/count, polygon counts, vertex pointer at record `+0x04`, name at `+0x20` (up to `.`), and per-object flags from `0x0055f554`. The first field of the OBJS line is the vertex count (`def+2` byte), the second is the polygon count (`def+3` byte), and the last is the vertex offset (`u16` at `def+0`). **Confirmed** for `jetham.ob`, `cratey.ob`, `tree.ob`, and `boat.ob`.
- `POLY3` draws with vertex indices at record `+0x00..+0x08`, six UV ints at `+0x0c..+0x20`, `tpage` byte at `+0x24`, flags byte at `+0x25`. `POLY4` has a 4-index list, eight UV ints, and the same material/flags tail. **Confirmed** by address offsets in `0x0055e4e4` and `0x00557384`.
- `0x006865e0` post-process shifts all `.ob` UV ints left by 16 (`value << 16`). The renderer therefore reads the high 16 bits as the original pixel coordinate and multiplies by `1/256` (`0x368c9b8` etc are `0.00390625`). So `.ob` UV is `pixel / 256`. **Confirmed**.
- `0x006865e0` also builds the per-cell object linked list `0x0357e1cc` from object world X/Y and marks far objects with flag bit `4` (`0x0357e1f0`). **Confirmed**.

Model transform (`0x0067d120` called from `0x00557384`):

- Per-object state table `0x0357e1b8`, stride `0x44`:
  - `+0x00`: world X
  - `+0x04`: world height Z
  - `+0x08`: world Y
  - `+0x0c`: rotation `RX`
  - `+0x10`: model pointer / instance
  - `+0x14`: next object in cell chain (`-1` end)
  - `+0x18`: scale X (`SX`)
  - `+0x1c`: vertical scale (`SY` in `.dat` order)
  - `+0x20`: depth scale (`SZ` in `.dat` order)
  - `+0x25`: byte `DF`
  - `+0x38`: `COL`
  This mapping is **Confirmed** by the editor writer `0x004dba48` format `O,X,Y,H,RX,SX,SY,SZ,DF,COL` and the `0x0067d120` call in `0x00557384`.
- For local vertex `(x, z, y)` (internal order), with rotation `r`:
  - `worldX = objX + y * SZ * sin(r) + x * SX * cos(r)`
  - `worldY = objY + y * SZ * cos(r) - x * SX * sin(r)`
  - `worldZ = objZ + z * SY`
  - **Confirmed** from `0x0067d120` algebra.
- The global `.dat` `H` field maps to `state+0x04` directly (`0x004dba48` writes it as `H`). The runtime object base height relative to terrain still needs a check: `jetham.ob` at `(19712,4096)` has `H=0`, while fitting the house top/roof to the capture suggests a base near `z ≈ 384`. `height_at(19712,4096) = 240`. Resolve whether the loader adds terrain height, a model offset, or a cell base height. **Open**.
- `0x00557384` draws each `POLY3` via `AddTriToOrderTable(2, material, 1, z)` (`vtable+0xcc`) and `CommitTriToOrderTable` (`+0xec`). Bucket `2` is the depth-sorted sprite/object bucket. **Confirmed**.
- Per-vertex diffuse for `.ob` triangles uses `0x034fa31c[(shade + 0x80) & 0xff]`. The shade value is computed by `0x0041e028` from the transformed vertex; the exact light/fade inputs are **Open** and can be calibrated with the house/crate crops.
- `0x00557384` computes `z` from the average projected `w` of the three vertices: `z = (w0+w1+w2) * (1/3) * (1/1526...)`; verify exact constant with a depth-sort test. `rhw = 1/w` and `z_vertex = w * 1.526e-5` still apply to each vertex.

`eriv` arrival model set (`east.dat`):

- `jetham.ob`: 70 vertices, 87 `POLY3` faces, all `tpage=14`; local bounds `x -1794..64`, `y -9..20`, `z -1..745`. Placed at `(19712, 4608, H=0)` and `(19712, 4096, H=0)` (each duplicated in the file). This is the house wall/facade (lit 4-pane window and wall art on `tpage14`). **Confirmed** data.
- `tree.ob`: 29 vertices, 13 `POLY4` faces, `tpage=31` (10) and `32` (3); leafless tree sprite/shell. Local bounds include height up to `1321`. Placements are all over `east.dat` (for example `(17619,5412)`, `(17368,1772)`, `(15203,7013)`). **Confirmed** data.
- `cratey.ob`: 8 vertices, 10 `POLY3` faces, `tpage=11`; boxes. **Confirmed** data.
- `boat.ob`: 243 vertices, 377 `POLY3` faces, `tpage=24/25`; near `(20039,4357)`. **Confirmed** data.
- `pine.ob`: `tpage=29`. **Confirmed** data.

### 3.2 Item/ground objects (`iobjs.dat` and `0x02142740` definitions)

`0x00540e40` reads `data/iobjs.dat` (`MODELS=122`) and calls `0x005410d4` for each `.ob`. Vertices go to `0x02142728`, `POLY3` to `0x02142730` (stride `0x28`), `POLY4` to `0x02142738` (stride `0x34`), and object definitions to `0x02142740` (stride `0x2c`, count `0x02142744`). **Confirmed** from `0x00540e40`/`0x005410d4`.

Runtime ground/inventory object record `0x0359f52c`, stride `0xC0` (`ghidra/notes/entities.md` section 3):

- `+0x00 u16` world X, `+0x02 u16` height candidate, `+0x04 u16` world Y.
- `+0x08` definition pointer. `+0x14` next cell object. `+0x18` name, `+0x38` map name, `+0x48` sub-slot, `+0x49` flags, `+0x4A` stack count.

`0x00505fa8` renders these objects:

- Reads `in_EAX[0..2]` as `(X, height, Y)`, and the definition at `in_EAX+4`.
- Projects the model vertices from `0x02142728` starting at `def+0` for `def+2` vertices, applying scale/rotation state in `0x0067d120`.
- Draws object faces through `AddTri`/`AddTriToOrderTable` bucket `2` with the definition material.
- `def+4` and `def+0xc` are the `POLY3` and `POLY4` pool offsets. **Confirmed** from decompiled offsets and `iobjs.dat` OBJS lines.
- This path is used for dropped/held/inventory objects. The `eriv` arrival frame's placed crates are `east.dat` `cratey.ob` entries and use the `0x00557384` path. **Likely** for crates; verify object list on the frozen frame.

### 3.3 `.col` files

`.col` files are ASCII collision descriptions (`SJLRESOURCE`-like headers with `AXIS_RECTS`, `POLYS`, `CIRCLES`, `FLAGS`, `CAN_COLLIDE`). `eriv` `pine.col` and `cratey.col` show the format. They are not loaded by the visual renderer in the paths traced here. Treat `.col` as collision-only. **Confirmed** from file contents and absence of `.col` references in the draw functions.

### 3.4 `.ty7` character sprites and actor models

`0x00595410` loads actor profiles. It reads `type.dat` (first byte at `0x006901c8`), optional `skirt.ty9` and `wing.ty9`, then enumerates model components through the AI/render interface (`DAT_0357e1b4` methods `+0x260`, `+0x268`, `+0x26c`, `+0x270`, `+0x274`). For each ordinary body part it allocates `0x38` bytes, appends a `.ty7` suffix (`0x0369019c`), and calls `0x00595b00`. **Confirmed** code shape.

`.ty7` text format (`0x00595b00`, `0x00595f20`):

```text
renders=<count>
flags=<hex>
repeated <count> times:
rotation=<f32>
elevation=<f32>
tpage=<int>
u,v=<u0,v0,u1,v1,u2,v2,u3,v3>
originalu,originalv=<8 ints>
ratio=<f32>
```

Each record is stored in a `0x5c`-byte slot. The loader allocates `(renders-1)*0x5c` pages after the first record. `0x0055205c` shifts the UV arrays left by 16 bits and stores them in the record. `0x00552640` calls a four-step preprocess (`0x005528dc` / `0x00552960`). `0x00595f20` is the alternate loader used for `skirt.ty9`/`wing.ty9`/variant frame sets. **Confirmed** format and loader VAs.

`eriv` data: `levels/eriv/ER1/{AllisHam,Brigand1,FarmerM,Hammer,Spider}` contain part files such as `HEAD.ty7`, `BODY.ty7`, `LARM.ty7`, `RARM.ty7`, `LLEG.ty7`, `RLEG.ty7`, `FOOT.ty7`, plus `proportions.dat` and `scaling.dat`. `ER2` has additional profiles (`BKCredo`, `Candice5`, `LaenChant`, etc.). `BODY.ty7` has `renders=0066` (`66` blocks), `tpage=34/35/40`, `ratio=3.744034`. `tpage` values are texture slots: `34` is `ER1` page 0, `40` is `ER1` page 6, and so on. **Confirmed** data.

Sprite draw path:

- `0x00552c50` batches global sprite instances into `AddTriToOrderTable(2, material, count*2, z)` for material slots `0x1c..0x3b`, using two triangles per sprite, and commits them in descending slot order.
- The record layout around `0x006cd818` has stride `0x8c` and count `0x006ce880`. `0x00552c50` reads projected sprite vertices, `tpage` at `+0x80`, and shade records at `+0x84`. UVs are `short` values in the `0x0213cc40` tables and are multiplied by `1/256` constants (`_0368c580` etc).
- The caller that assembles actor parts into that list sits around `0x004f98xx` and obtains the actor handle from character `+0xb0`. **Likely**; the exact function entry, part ordering, rotation/elevation frame selection, animation pose, and `proportions.dat`/`scaling.dat` application are **Open**.

The reference `map-eriv.png` shows one visible humanoid near the center on the road. It is the player `P`. No ferryman/portrait is visible in the captured frame once dialogue has closed. The player profile (likely `Hammer`) and animation frame must come from the save/session actor state, not a constant. **Open** for exact profile/pose and remaining character parts.

### 3.5 Effects, weather, and snow

`eriv.s` contains `CueSnow 4 50` before the arrival cutscene. The reference frame has scattered white snow specks over the world and black sky. `0x00558da8` is the effects renderer (`AddTri` at `0x00559508`, `AddTriToOrderTable` at `0x005595ed..`). The snow particle producer and tick determinism are not traced here. The specks cover only a small pixel fraction, but the final 2% gate includes them. Add a pinned-tick snow determinism check or document the particle count/position source. **Open**.

## 4. HUD and UI composition

### 4.1 Asset map

From `text-ui.md`, `0x00597110`, and the texture-slot loader:

| Slot | File | Role |
|---:|---|---|
| `0x49` | `data/tpage73.b16` | Right action column top piece, baked icons and arrow/pill art. |
| `0x4A` | `data/tpage74.b16` | Bottom bar thirds and orb top caps. |
| `0x4B` | `data/tpage75.b16` | Column dim/weapon-box selector piece. |
| `0x4C` | `data/tpage76.b16` | Bar strip alternate. |
| `0x4D` | `data/tpage77.b16` | Gauge fills, black panel, letterbox/solid black. |
| `0x59` | `data/tpage89.b16` | Compass orb sprite. |
| `0x4E..0x51` | `tpage78..81.bin` + `RPG.PAL` | Font pages. |
| `0x52` | `tpage82.bin` | Cursor sprite page. |
| `0x6D..0x6F` | `data/ports/*.bin` | Portrait caches. |

The original HUD drawing callers are `0x004b686a` (bucket 0 tiles), `0x004a912c` (bucket 2 sprites; material at `+0x20`, UV shorts at `+2/+6/+10/+0xe` and `+0x12/+0x16/+0x1a/+0x1e`, diffuse `DAT_034fa300`), `0x00426b0c` / `0x0042b024` (bucket 3 glyph batches), and bucket 4 UI 3D models. **Confirmed** VAs and field offsets.

Rect/UV tables from `text-ui.md` section 3.3 are implemented in `src/text/ui.rs`. Current `src/text/render.rs` loads `0x49/0x4A/0x4B/0x4D/0x59` plus fonts and portraits. `HudView` draws the tile rectangles, compass, orbs, gauge fills, and three labels.

### 4.2 Measured gaps against `captures/original/map-eriv.png`

Baseline with the regional probe (`--regions`):

| Image | World `(0,0)-(536,420)` | Right column `536..640,0..420` | Bottom bar `0..640,420..480` | Full |
|---|---:|---:|---:|---:|
| `captures/world/eriv.png` vs original | 96.95% | 98.63% | 96.68% | **97.16%** |
| `captures/text/hud.png` vs original | 100.00% | 59.07% | 73.27% | 90.84% |

The HUD mock is not a mostly-matching HUD. Its geometry/state differs enough to fail tolerance 2 in both strips.

Concrete gaps:

1. **HUD state values**: interior fill extents in the reference frame are health `x=165..284` (120 px, full) and mana `x=165..284` (120 px, full). The enemy fill interior `x=358..478` is empty. The mock has health 120 px, mana 82 px, and enemy 64 px. Set the arrival `HudView` to full health, full mana, zero enemy health, and no message.
2. **Demo message box**: `captures/text/hud.png` draws `"Empty."` at `(298,390)-(346,412)` from the text demo. The reference has no message box. Remove it from the arrival checkpoint.
3. **`CUT LOW` colour**: reference pixels in the `CUT LOW` row average `[107,148,132]` with bright cyan/teal highlights (`[255,219,173]` max). The mock average is `[173,118,87]` (warm grey). The label must use the original state colour, likely a `16xY` cyan/selected colour from the EXE text builder. `CUT` and `COMBO` are close in yellow and still need exact colour verification.
4. **Empty-slot dots**: the reference right-column lower slots show small yellow dots in each slot. The mock has none. Find their source (likely a small `numg`/`16xY` dot glyph or HUD sprite) and add them to empty slots only.
5. **Weapon box model**: the top right weapon box shows a dark diagonal sword in the reference. The mock box is empty. This is a UI 3D model (bucket 4) drawn from the item/weapon model path (`0x0048ea4b` and nearby) and must be rendered or matched from the saved equipment state.
6. **Orb icons**: confirm whether the inventory orb (`x≈94..144`) and character orb (`x≈497..548`) interiors come from the baked `0x4A` page or from dynamic sprites/models. The reference inventory orb shows a brown bag/portrait-like icon, while the mock orb interior differs. Trace `0x004a912c` call records for those orb positions. **Open**.
7. **Compass state**: the reference compass needle orientation differs from the mock. The compass sprite uses material `0x59` but the source UV/angle likely depends on facing or camera state. Match the reference needle angle for this checkpoint. **Open**.
8. **Cursor**: the reference has an arrow cursor at approximately `(313,90)`. Its sprite page is slot `0x52` (`data/tpage82.bin`). The mock does not draw the cursor. Add cursor rendering from the recorded pointer position and slot `0x52`.
9. **Static-art pixel mismatch**: even after state fixes, the right column and bottom bar differ by 59% and 73% at tolerance 2. The art is mostly the same pages, so the likely causes are 1-pixel destination/UV endpoint rounding, inclusive-vs-exclusive UV conversion, subpixel sampling (`nearest` vs bucket filter), level of vertex-color scaling, and missing dynamic overlays. Calibrate one tile at a time with a local patch diff before changing the layout table. **Open**.
10. **World/sky background**: the mock clear colour is `rgb(12,14,20)` and the world is a top-down preview. The reference uses black beyond the terrain fade radius and a full 640x480 world/HUD composite. Use a black clear colour for parity and hide the preview debug markers.

## 5. Staged implementation plan and acceptance

### 5.1 Stage 0: pin the capture state and baseline

1. Freeze the save/replay state for `eriv-arrival`. Confirm which dialogue advances end the arrival dialogue with test replay logs, and record the player XY, facing, equipment profile, camera globals (`CAM`), health/mana, enemy target, cursor position, and weather tick.
2. Capture the original reference as the 640x480 client crop. Stage it under the local parity directory. Record `meta.json` with `profile="default"`, `parity_affecting=[]`, seed 0, tick 100.
3. Verify the `eriv-arrival` baseline on every run with:
   `python tools/frame_diff.py <original> <reimpl> --threshold 2 --tolerance 2 --json`.
   Current preview baseline is `97.1595%` (298,474 differences). Keep the number in `docs/BUGS.md` (`P6-BUG-001`).
4. Add no code outside P6.3 before the camera fit. Use `python ghidra/scripts/render_parity_probe.py --regions` for the region split.

### 5.2 Stage 1: camera, projection, terrain, and world fill

1. Replace the orthographic preview transform with the P6.3 camera struct:
   - `eye`/`target`/`roll` from the active camera and `CAM` save state.
   - `centerX=267`, `centerY=210`, `zoom=640`, `scaleX=0.8`, `scaleY=-0.8`, `z_scale=1.526e-5` for 640x480.
   - visible tile bounds ±16, fade start/end 13/15 tiles, shade byte signed mapping.
2. Implement normal-cell terrain:
   - project one corner per cell into a `0x02f33f4c`-style table (`sx, sy_up, w, shade`) or an equivalent Rust array.
   - build the two triangles with diagonal `0-2`, corner order `0,1,2` and `0,2,3`, high-word UV `us/vs >> 16` times `1/256`, material `tile+0x20`.
   - use global `data/tpageNN.bin` pages decoded with the `RPG.PAL` 6-bit expansion. Keep `ER1/b16s.b16` pages in slots `34..50` for later `.ty7` use.
   - apply the shade/fade ramp and the measured vertex-color path. Start with the exact table and calibrate the `2x`/`MODULATE2X` hypothesis against an unoccluded tile patch.
3. Implement `.spt` special cells:
   - types `0` and `9` full quads from `dy[0..3]`.
   - type `1..8` clip polygons from the predicate table, then resolve their exact vertex lists in `0x004fb4fc` and `.spg` UV selection.
   - draw special polygons with `.spg` UVs and `tpage`.
4. Acceptance for Stage 1:
   - Camera landmarks: projected target `(267,270)`, player ground target `(267,289.8)` for the fitted capture camera, house edge and snow-bank boundary within 1 pixel of the reference.
   - Terrain-only region diff (mask sprites, characters, cursor, HUD, snow) below `2%` at tolerance 2 before moving to objects. If terrain alone cannot reach 2%, tune the source texture expansion, UV rule, and shading against the measured crop.
   - All visible `eriv` type-9 cells and at least one type-0/1/4 cell match their projected height boundaries on screen.

### 5.3 Stage 2: `.ob` models, `.ty7` characters, and effects

1. Implement the `.ob` ASCII loader (`SJLOBFILEV1.0`) with internal `(x,z,y)` vertex order, `POLY3`/`POLY4` UV pixel conversion, `tpage`, and OBJS definitions. Apply `0x0067d120`-equivalent transforms and `0x00700844`-equivalent projected vertex arrays.
2. Implement the object pass:
   - `east.dat` objects into `0x0357e1b8`-equivalent state (resolve the base `Z` / terrain-height offset with the house alignment).
   - world-space triangle projection, bucket `2` order-table sort by average `w`, UV `/256`, material slots from `.ob`, shade lookup.
   - `jetham.ob` house, `tree.ob` tree, `cratey.ob` crates, `boat.ob`, and any nearby visible objects.
3. Implement character part loading:
   - profile directory selection (`ER1`), `HEAD/BODY/LARM/RARM/LLEG/RLEG/FOOT.ty7`, `proportions.dat`, `scaling.dat`.
   - pick the frame by actor rotation/elevation and animation state from the session state, build the four-corner sprite quad, push to the bucket-2 sprite batch, and sort by depth.
   - verify the single visible player in `map-eriv.png` and confirm whether any NPC is in view.
4. Add/verify effects and weather:
   - reproduce snow particle positions at the pinned tick or show that they cover less than the gate budget with a deterministic tick-100 source. This is not an excuse to mask the region.
5. Acceptance for Stage 2:
   - Local masked crop diagnostics: house, tree, crates, and player each align within 1 pixel and pass a 2% region diff at tolerance 2 against the reference crop.
   - Full world region `(0,0)-(536,420)` below `2%` with HUD region excluded only for diagnosis. Then continue to Stage 3 before claiming the gate.

### 5.4 Stage 3: HUD, text, cursor, and final `eriv-arrival`

1. Match HUD state from the pinned checkpoint: `health=1.0`, `mana=1.0`, `enemy=0.0`, no demo message, correct `CUT LOW` colour, empty-slot dots, weapon-box sword model, orb icons, and compass needle.
2. Load and draw the cursor at the recorded pointer position from slot `0x52` (`tpage82.bin`). If the checkpoint pins the cursor outside the world area or the original hides it, record that in the capture recipe instead of adding a permanent exception.
3. Fix static HUD sampling and placement:
   - compare each tile source page against the reference at one-to-one pixel coordinates.
   - align destination rectangles and UV endpoints to the original D3D7 canvas math. Check point vs linear sampling per bucket, inclusive UV texel mapping, and vertex-color scaling.
4. Add the HUD/text parity test for 640x480. Keep the default clear colour black and no debug markers.
5. Acceptance for `eriv-arrival`:
   - `python tools/frame_diff.py captures/original/map-eriv.png <reimpl-frame> --threshold 2 --tolerance 2 --json` exits 0 with fewer than 6,144 differing pixels.
   - `python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json` exits 0. Repeat the replay twice and require byte-identical frames.
   - Region report: world, right column, bottom bar, text, and cursor each trend to zero. Record any residual in `docs/BUGS.md`.

### 5.5 Stage 4: next checkpoints

Once `eriv-arrival` passes, run the same pipeline on `hud-static`, `dialogue-ferryman`, `main-menu`, `inventory-open`, `options-menu`, `journal-open`, `tpalace-preview`, and `combat-basic`. Each new checkpoint must use the same camera, texture, shading, bucket, and font code. Do not add per-map renderer branches.

## 6. Open questions and evidence needed

1. **Capture camera after dialogue advances**: the save `CAM` is the initial load state. Determine the `CAM`/player state after the exact number of dialogue advances that produces `map-eriv.png`. Calibrate with the landmark procedure in section 1.5.
2. **Lighting/diffuse factor**: `0xff808080` diffuse does not match the reference at half brightness. Determine whether D3D7 uses a 2x scale, `MODULATE2X`, or a covering vertex-color conversion. Verify the `0x00597110` ramp entries `129..255` and the exact 5-to-8-bit `.b16` expansion. Calibrate against unoccluded terrain and HUD crops.
3. **Special-cell polygons**: finish the `0x004fb4fc` per-type vertex/UV tables for types `1..8` (bounds and `.spg` ref indices). Confirm the normal-before-special overlap and which cells are visible from the arrival camera.
4. **Object base height**: resolve how the `.dat` `H` field combines with terrain height and model offsets (`jetham.ob` appears near `z≈384` while `H=0`). Check the `.dat` loader that fills `0x0357e1b8` and `0x0357e1cc`.
5. **Object shading**: decode `0x0041e028` and the per-vertex diffuse for `0x00557384`. Confirm whether fixed brightening, shade table index, and order-table depth use the average `w` or a single vertex `w`.
6. **Character assembly**: identify the entry point around `0x004f98xx`, the profile part order, frame selection by `rotation`/`elevation`, animation state, proportions/scaling offsets, and the draw path to `0x00552c50`. Verify the player's profile and pose in save-1 and whether the ferryman is visible in the captured frame.
7. **HUD dynamic art**: trace bucket-4 UI models for the weapon-box sword and the two orb interior icons, the `CUT LOW` text colour/state, the empty-slot dot glyph, and the compass needle angle.
8. **Cursor and snow**: pin the cursor position/page for the checkpoint. Decode the snow particle producer (`CueSnow`) and its deterministic state at tick 100.
9. **Adapter behavior**: verify bucket-2 sampling (linear vs point), alpha test/blend, `D3d7Vertex` diffuse handling, and order-table sort tie-breaking against the original. These affect every terrain and HUD pixel even after geometry matches.
