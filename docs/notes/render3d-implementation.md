# Render parity P6.3 wave 1: camera and terrain implementation

Date: 2026-12-17. Implementation note for `src/render3d/`. This wave covers the
original world camera, world-to-screen projection, `tpageNN.bin` texture
decoding, normal terrain cells, shading/fade, and `.spt` geometry for `eriv`.
Objects (`.ob`), character sprites (`.ty7`), effects/snow, the bucket-2 order
table, and HUD composition are wave 2 work.

Sources used: `docs/notes/render-parity.md`, `docs/notes/map-format.md`,
`ghidra/notes/world-load.md`, the retail files under
`E:\SteamLibrary\steamapps\common\Soulbringer`, and
`captures/original/map-eriv.png`.

## Module layout

| File | Responsibility |
|---|---|
| `src/render3d/mod.rs` | Error type `Render3dError` and public re-exports |
| `src/render3d/camera.rs` | `Camera`, `ScreenMapping`, `Projection`, default camera, `cam.dat` presets, save `CAM` parsing, inverse ray|
| `src/render3d/pages.rs` | `RPG.PAL` decode, `tpageNN.bin` 8-bit pages, RGBA upload cache |
| `src/render3d/terrain.rs` | Visible bounds, corner projection table, normal and special terrain mesh, fade/shade, winding cull, headless render |
| `examples/render3d_terrain.rs` | Terrain-only CLI renderer with camera selection and calibration flags |
| `tests/render3d.rs` | Default synthetic tests (no original data) |
| `tests/render3d_real_data.rs` | Ignored original-data tests and measured diffs |

## Camera and projection

`ScreenMapping::for_size(W, H)` implements `0x004dc540`:

- `centerX = (W >> 1) - (W / 12)` (integer division): `640x480 -> 267`
- `centerY = H/2 - H/16`: `480 -> 210`
- `zoom = W` (`640`)
- `scaleX = 0.8`
- `scaleY = (4H / (3W)) * 0.8 * -1`: `480/640 -> -0.8`
- `int_zoom = -zoom = -640`

`Projection::new(camera, mapping)` builds the view basis from `0x0067c920`.
With ground/Y convention `eye = (ex, ey, ez)`, `target = (tx, ty, tz)`:

```text
dx = tx - ex; dy = ty - ey; dz = tz - ez
hlen = max(hypot(dx, dy), 1)
len  = sqrt(hlen^2 + dz^2)
A = dx / hlen; B = dy / hlen; C = hlen / len; S = dz / len

right = ( B,      0,  -A    )
up    = (-S*A,    C,  -B*S  )
fwd   = ( A*C,    S,   B*C  )      // basis (X, Zheight, Y)
```

For a point `(X, Y, Zheight)` with `d = (X-ex, Zheight-ez, Y-ey)`:

```text
vr = right . d
vu = up . d
w  = fwd . d
```

`w < 10.0` is clipped (`0x03688528`). Roll (if non-zero) rotates the scaled
2D screen components `(scaleX*vr, scaleY*vu)` before the projection divide.

```text
sx    = centerX + rx * (-zoom) / w
sy_up = centerY + ry * (-zoom) / w
screenY = H - sy_up
z     = w * 1.526e-5
rhw   = 1 / w
```

Verified landmarks with `save/save-1/s_main.sav` (`CAM` triples
`eye=(20102,6512,1340)`, `target=(20102,4464,340)`, roll `0`):

| Point | Implemented projection | Research expectation |
|---|---:|---:|
| target `(20102,4464,340)` | `(267.00, 270.00)`, `w=2279.10` | `(267.00, 270.00)`, `w=2279.1` |
| same XY at `z=240` | `(267.00, 289.81)`, `w=2322.98` | `(267.00, 289.81)`, `w=2323.0` |
| `pP_START (20070,4432,240)` | `(260.03, 286.51)`, `w=2351.73` | `(260.03, 286.51)`, `w=2351.7` |
| `ER_JETTY (19200,4352,128)` | `(80.24, 299.27)`, `w=2472.76` | `(80.24, 299.27)`, `w=2472.8` |

Other camera constructors:

- `default_camera(world)`: `target = (W*128, H*128, height_at(center))`,
  `eye = target + (0, +2048, +2048)`, roll `0`, zoom `640`.
  For `eriv` this is `target=(16384,16384,1024)`, `eye=(16384,18432,3072)`.
- `cam_dat_camera(level_dir, name)` / `cam_dat_cameras(level_dir)` parse
  `cam.dat` lines `x1,y1,z1,x2,y2,z2,name` as eye/target with roll `0`.
- `save_camera_from_slot(data_root, -1)` reads the shipped
  `data/save/save-1/s_main.sav` (`save-1` is numeric slot `-1` in the save
  API) and maps `CAM` triples `[0]`/`[2]` to eye/target and tail bytes
  `[0..4]` to roll.
- `save_camera_from_file(path)` parses an explicit `s_main.sav`.
- `Projection::invert_on_height_plane(sx, sy, z)` inverts a screen pixel back
  to world `(X,Y)` on a horizontal plane for landmark and calibration probes.

## Texture pages and palette

`data/tpageNN.bin` pages are 65,536 bytes = 256x256 8-bit palette indices.
`pages.rs` decodes `data/RPG.PAL` (768 bytes, 6-bit components) the same way
as `0x00511c60`:

1. `scaled = min(255, pal_component * 4)` (the original clamps at 256; the
   largest 6-bit value `63*4 = 252` never reaches the clamp).
2. `v5 = scaled >> 3`.
3. Expand 5 bits with bit replication: `(v5 << 3) | (v5 >> 2)`.
4. Alpha is forced to `255` (`0x8000` alpha bit in the A1R5G5B5 words), so
   palette pages are opaque.

**Row order (corrected diagnosis):** raw `.bin` rows are top-down. The D3D7
sampler's `v = 0` addresses file row 0 directly, so the decoder uploads rows
without a flip. The earlier bottom-up/DIB-flip assumption made save-1 terrain
render almost entirely black (about 26k non-black pixels): the UVs stayed in
place while the sampled rows moved, so most triangles sampled mismatched
texture regions. With top-down decode and `flip_page_v: false`, the save-1
frame covers about 211k non-black pixels. `TexturePage::parse(..., flip_v)` and
`TerrainRenderOptions::flip_page_v` remain available only as calibration
probes; the default path does not flip.

Sampling is nearest (`FilterMode::Nearest`, bucket-0 point state). The Phase 3
renderer's sampler uses clamp-to-edge, while D3D7 defaults to wrap; authored
terrain UVs stay inside the page, so this is noted as an adapter gap rather
than changed here.

## Terrain mesh

`build_terrain(world, camera, (W,H), options)` produces page-sorted triangle
batches and `TerrainRenderStats`.

### Visible bounds and corner table

- `visible_bounds`: target tile `(target.x >> 8, target.y >> 8)` plus/minus
  `16`, clamped to `[0, width-1]` x `[0, height-1]` (`0x00510110`,
  `DAT_006b8140 = 16`). For save-1 on `eriv`: `x=62..94, y=1..33`
  (`33*33 = 1089` cells considered).
- Each grid corner `(x,y)` is projected once from
  `(x*256, y*256, cell(x,y).height)`, with `(sx, sy_up, w)` and a signed shade
  value, equivalent to the original `0x02f33f4c` stride-`0x18` table.

### Normal cells

For cell `(x,y)` the quad corners are the neighboring cell entries:

```text
0 = (x, y)        1 = (x+1, y)
3 = (x, y+1)      2 = (x+1, y+1)
```

- Triangles are fixed as `(0,1,2)` and `(0,2,3)`: diagonal `0-2`.
  (`0x0043b470`/`0x0050ecf0` emit the same order for both `flags & 1` paths.
  `flags & 2` selects the alternate diagonal only in the height/height-lookup
  formula, not the terrain mesh.)
- UVs come from the cell record in corner order
  `0=(us0,vs0) 1=(us1,vs1) 2=(us2,vs2) 3=(us3,vs3)` with
  `u = ((us >> 16) & 0xffff) / 256`, `v = ((vs >> 16) & 0xffff) / 256`
  (`0x0050ecf0`, constants `1/256` at `0x03688470/78`).
- Material page is `cell.tpage` (byte `+0x20`).
- `cell.unknown_u16 >> 8 != 0` (byte `+0x2f`) skips the cell.
- A cell whose `.spt` type is `0` skips the normal quad. Other special types
  keep their normal quad; type `9` draws both normal quad and special top
  quad, matching `0x0050cf60`.
- Border cells whose `(x+1,y+1)` entry is outside the map are skipped in
  wave 1 (`cells_skipped_border`).
- Winding cull uses the original `sy_up` test:
  `(v0.x-v2.x)*(v0.y-v1.y) < (v0.x-v1.x)*(v0.y-v2.y)`.

### `.spt` special cells (types 0..9)

The type dispatch in `0x004fb4fc` is reconstructed for all ten shape types.
Types 1..8 keep their normal terrain quad underneath and add clipped special
geometry over it; only type 0 suppresses the normal quad.

- **Type 9** (`0x50545d` branch) draws one full top quad using
  `.spg[refs[4]]` and corner heights `cell.height + corner_dy[0..3]`, corners
  `0=(x,y) 1=(x+1,y) 2=(x+1,y+1) 3=(x,y+1)`.
- **Type 0** draws the same top quad from `.spg[refs[4]]` plus up to four
  side walls selected by bits `0..3` of the `has_spt` byte (`+0x2a`, values
  `0xF0..0xFF`, so bit 4 always enables the top):
  - bit `0x01` (`refs[0]`): north wall `top NE, top NW, base NW, base NE`
  - bit `0x02` (`refs[1]`): east wall `top SE, top NE, base NE, base SE`
  - bit `0x04` (`refs[2]`): south wall `top SW, top SE, base SE, base SW`
  - bit `0x08` (`refs[3]`): west wall `top NW, top SW, base SW, base NW`
  - Base corners use the normal corner projection entries (neighbor cell
    base heights); wall UVs are the four corners of the selected `.spg`
    record in that vertex order; material is the `.spg` tpage low byte.
- **Types 1..4** are clipped strips. The top uses the four clipped top
  vertices with `refs[4]` (bit `0x10`); `refs[0..3]` are the clipped outer
  walls selected by bits `0x01..0x08`. Type 1 clips `y < Y0+A`, type 2
  `x > X1-B`, type 3 `y > Y1-A`, and type 4 `x < X0+B`. Boundary base
  vertices use `.spt` height offsets at `0x18/0x1a`; full outer corners use
  the neighbor-cell projection entries.
- **Types 5..8** are L-shaped corner regions. The six top boundary points
  split into two top quads using `refs[6]` and `refs[7]` (bits `0x40` and
  `0x80`). `refs[0..5]` (bits `0x01..0x20`) are the four clipped outer walls
  plus two inner cliff walls. Top/boundary heights use signed `.spt` offsets
  at `0x10..0x1b` and base cliff heights use offsets `0x1c`, `0x1e`, `0x20`.
  The EXE branches map type 5 to `y < Y0+A || x < X0+B`, type 6 to
  `y < Y0+A || x > X1-B`, type 7 to `y > Y1-A || x > X1-B`, and type 8 to
  `y > Y1-A || x < X0+B`. (The shape 7/8 `fx` direction in
  `ghidra/notes/world-load.md` is swapped relative to both the renderer
  branch `0x50273f`/`0x503dc6` and the height lookup `0x5d6e1c` branches.)
- Top/wall vertex shades use the corresponding normal corner entry shade.
  The original blocks copy the `+0x14` shade dwords from the corner
  projection table into each polygon vertex record (including the interior
  boundary vertices).
- `eriv` arrival road tiles (`spt 204..207`, type 9) resolve `.spg[refs[4]]`:
  for `(77,17)` `refs=(0,14,1,0,2)`, so the top uses `spg[2]` (`tpage 0`),
  not `refs[0]`. Allis's hut wall cells (`60..64, 11..14`) use type `0`
  refs such as `spg[139/130]` (`tpage 15`, window/plank region) for walls.

### Shade and distance fade

Per-corner shade uses the cell's lighting byte `+0x28` and the distance from
the camera target `(target.x, target.y)` to the corner world `(X,Y)`:

```text
s = int8(raw_byte)
if fade and dist >= 3328:
    if dist > 3840: s = -128
    else: s = s - round((s + 128) * (dist - 3328) / 512)
    s = ((s + 128) & 0xff) - 128       // signed 8-bit wrap
index = (s + 128) & 0xff
ramp  = index if index <= 128 else min(255, (index * 3) / 2)
```

`0xff808080` neutral diffuse maps to index `128`; with the measured
`MODULATE2X`-style vertex path the vertex color is
`min(255, 2 * ramp)`. This makes neutral full-brightness (`2*128` clamps to
255) and maps `0xCC`/`0xFF` to white; plain `ramp` is available through
`ShadeOptions { double_modulate: false }`. Exact D3D7 fixed-function rounding
remains open; this is the candidate formula from `render-parity.md` section
2.2.

`ShadeOptions::disabled()` (`--no-shade`) forces white vertex colors and
disables fade. `ShadeOptions::no_fade()` keeps the ramp without the distance
fade. Options and `TerrainRenderOptions::page_remap` exist for calibration.

### Depth and drawing

- Vertex depth is `w * 1.526e-5`, clamped to `[0,1]` for the Phase 3 renderer
  validation limit; terrain uses `DrawState::WORLD` (`LessEqual`, depth write,
  straight alpha).
- Batches are sorted by texture page and drawn with nearest sampling.
- Alpha and alpha-test state are not emulated separately in wave 1 because
  decoded palette pages are fully opaque; cutouts belong to wave 2 `.ty7`
  pages and bucket-state calibration.

## Measurements against `captures/original/map-eriv.png`

The original reference is a composite frame: terrain, house/roof, crates,
barrel, player, snow particles, cursor, and HUD. Terrain-only renders cannot
reach the full-frame gate. The original frame also does **not** align with the
save-1 terrain location under a single camera:

- The house window in the reference is on the `data/tpage15.bin` wall
  `.spg` region (`u 0..0.25, v 0..0.5`). This is the Allis-hut scene
  (`hamrof.ob` roof plus `.spt` type-0 wall cells around tiles `(60..64,
  11..14)` and cobblestone page 4 / snow-grass page 13 terrain).
- `save-1` `CAM` projects the research landmarks exactly, but points at the
  jetty/boat area (`target tile (78,17)`), where the map uses page 10
  subtiles and different neighbour cells. Its terrain-only frame now fills
  the frame, but it is a different location from the reference.
- The calibrated capture camera searches terrain correlation against the
  reference and lands near the Allis-hut view (eye `(13324.2, 4653.3, 1598.0)`,
  target `(15336.0, 4526.6, 410.5)`). It gives a closer composition, not an
  exact pose: the texture-correlation residual remains substantial, and a
  page-0 patterned strip appears on the far right where the reference shows
  snow/grass.

Coverage and diagnosis probes on save-1 (640x480, `TerrainRenderOptions`
defaults unless noted):

| Render | Non-black pixels | Notes |
|---|---:|---|
| Before row-order fix (old flip default) | ~26k | Mostly black; sampled rows shifted under fixed UVs |
| `eriv_save1_camera.png` | 211,172 | 1,736 triangles; bbox `(0,103)-(639,479)` |
| save-1 `--no-shade` | 228,348 | Same coverage as `--no-winding-cull` |
| save-1 `--no-fade` | 228,347 | Fade accounts for ~18k rim pixels only |
| save-1 `--no-winding-cull` | 228,348 | Cull removes 22 triangles, not the bulk terrain |

The save-1 projection landmarks match the research values exactly, and the
mesh emits 838 normal cells, 22 special top quads, 9 special walls (1,736
triangles; 22 culled). The old black frame was therefore the texture row-order
bug, not projection, winding, or fade.

Rendered samples (640x480, `captures/parity_render3d/`):

| Sample | Camera | Stats (cells / normal / top / walls / triangles / culled / pages) |
|---|---|---|
| `eriv_save1_camera.png` | shipped `save-1` `CAM` | 1089 / 838 / 22 / 9 / 1736 / 22 / `[0,1,2,4,6,7,9,10,13,14,15,23]` |
| `eriv_default_camera.png` | `default_camera` | 1089 / 1079 / 0 / 0 / 2144 / 34 / `[0,1,2,4,5,6,7,8,9,10]` |
| `eriv_capture_camera.png` | calibrated hut-scene eye `(13324.2,4653.3,1598.0)` target `(15336.0,4526.6,410.5)` | 1089 / 670 / 21 / 15 / 1364 / 394 / `[0,1,2,3,4,6,7,8,9,10,13,14,15,23,26]` |
| `eriv_capture_camera_unshaded.png` | same camera, `--no-shade` | same geometry, white vertex colors |

Measured pixel metrics against `captures/original/map-eriv.png` at RGB
tolerance 2 (full frame, world `(0,0)-(536,420)`, and terrain-masked world
excluding HUD strips `x>=536`, `y>=420` and documented object boxes for the
hut/house, crates, barrel, tree, player, and cursor):

| Sample | Full diff | World rect diff | Terrain-masked diff |
|---|---:|---:|---:|
| `eriv_save1_camera.png` | 80.37% | 76.41% | 80.31% |
| `eriv_default_camera.png` | 87.32% | 86.08% | 87.76% |
| `eriv_capture_camera.png` | 82.28% | 76.67% | 80.28% |
| `eriv_capture_camera_unshaded.png` | 82.32% | 76.73% | 80.37% |

Interpretation:

- No parity gate is passed; these are honest terrain-only measurements.
- `save-1` and `default` cams are the verified research poses; their metrics
  differ mainly because the reference world is the Allis-hut view, not the
  save-1 jetty view.
- The calibrated capture camera improves world/terrain composition relative
  to the raw save-1 camera but still has a large residual because the
  reference includes objects, effects, HUD, and slightly different terrain
  texture mapping/palette behavior.
- Remaining mismatch causes: missing `.ob` house/roof/crates/barrel/player
  models, missing `.ty7` sprites and snow particles, HUD/cursor, type `1..8`
  special polygons, exact type-0 wall UV orientation/lighting, page-10
  palette-index red dots and page-0 right-edge terrain mapping (possible
  colorkey/page lookup/adapter check; not changed without evidence), and the
  unresolved exact capture pose.

## Commands

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'

cargo run --example render3d_terrain -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_save1_camera.png --camera save

cargo run --example render3d_terrain -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_default_camera.png --camera default

cargo run --example render3d_terrain -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_capture_camera.png `
  --camera cam 13324.2 4653.3 1598.0 15336.0 4526.6 410.5

cargo run --example render3d_terrain -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_capture_camera_unshaded.png `
  --camera cam 13324.2 4653.3 1598.0 15336.0 4526.6 410.5 --no-shade

cargo test render3d
cargo test --test render3d
cargo test --test render3d_real_data -- --ignored --nocapture
```

`--camera saved <path>` reads an explicit `s_main.sav`; `--camera camdat
<name>` selects a `cam.dat` preset. `--width/--height` change the output
target (the screen mapping recomputes from the formulas above).

## Test results

- `cargo test --test render3d`: 11 passed, 0 failed. Covers pure projection
  math, roll, inverse projection, UV high-word conversion, default camera,
  `cam.dat` parsing, synthetic `s_main.sav` `CAM` round-trip, terrain
  counts/diagonal/special top quads, no-shade behavior, shade/fade formulas,
  top-down page palette decode and optional flip probe, deterministic
  byte-identical frames, and invalid config/data errors.
- `cargo test --test render3d_real_data -- --ignored --nocapture`: 2 passed,
  0 failed. Covers `eriv` default/save camera landmarks, save-1 visible
  terrain bbox and non-black coverage, expected cell / triangle / wall / page
  counts, rendered samples, and printed metrics.

## Next steps (P6.3 wave 2)

1. **Reference camera residual:** tighten the hut-scene camera with actual
   `.ob` objects (or scripted camera commands) and pin which save/state the
   original capture represents. Re-run landmark alignment against the house
   wall, road/snow boundary, barrel, and crates.
2. **Objects (`.ob`):** ASCII parser with internal `(x,z,y)` order, planar UV
   layout `(u0..un, v0..vn)` (verified on `hamrof.ob` and `jetham.ob`), cell
   object lists, world transforms, bucket-2 depth sort by average `w`, and
   object shade. Render `hamrof.ob` roof, hut crates, barrel, `boat.ob`, and
   `tree.ob`.
3. **Sprites (`.ty7`) and characters:** profile/part loading (`ER1` slots
   `34..50`), actor frame selection, sprite quads into bucket 2, and player
   placement.
4. **Effects:** `CueSnow`/particle determinism for the arrival frame.
5. **HUD/cursor:** state fixes, slot `0x52` cursor, compass angle, `CUT LOW`
   colour, and static tile alignment.
6. **Renderer/adapter calibration:** bucket-0 alpha/cutout state (needed for
   page-10/unused subtiles and `.ty7`), D3D7 wrap vs clamp addressing, exact
   `MODULATE2X`/diffuse math, and `.spt` types `1..8` clipped polygons.
