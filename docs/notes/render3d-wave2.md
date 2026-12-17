# Render parity P6.3 wave 2: level pages, objects, sprites, HUD, and color fixes

Date: 2026-12-17. Wave 2 work on `src/render3d/`, `tests/render3d*.rs`, and
`examples/render3d_scene.rs`. This note records the formats implemented,
formulas, measured frame diffs, and remaining gaps. No parity gate is claimed
(full-frame diff is still far above 2% at tolerance 2).

## Major discovery: level page container overrides global pages

Wave 1 decoded every terrain/object texture slot from `data/tpageNN.bin` with
`data/RPG.PAL`. For `eriv`, the level directory has `levels/eriv/bins.bin`, a
129-byte-header container with 35 8-bit palette pages (same `RPG.PAL`). Its
slot table bytes at offsets `1 + slot` map slots `0..=33` to a permuted set of
pages (plus slot `86` -> page 33 containing the `EMPTY` hand-written page).

Using the level container instead of the global pages fixes both wave-1 color
anomalies at the source:

- The red palette-index dots were index `105` `(49, 0, 0)` in global
  `tpage10.bin` (and a few other global pages). The level slot-10 page has no
  such pixels.
- The blue/green speckles were index `202` in global pages. Level pages do not
  use that palette entry in the terrain art.
- The page-0 ornamental patterned strip was global `tpage0.bin`. Level slot-0
  is the snow/grass page used by the reference frame.
- `.ob` texture pages (for example `hamrof.ob` tpage `15`) also resolve through
  the level slot table; `15` maps to level page `7` (the snowy roof art).

`LevelPageTable` in `pages.rs` parses this container. `TextureCache::for_level`
resolves a slot from the level container first and falls back to
`data/tpageNN.bin` when the slot is absent (synthetic fixtures keep using
global pages). `Palette::parse` itself was not changed; the palette expansion
`(v5 << 3) | (v5 >> 2)` already matched reference colors.

The reference capture is a 16-bit RGB565 output surface. `render_terrain` and
`render_full_frame` now optionally apply RGB565 truncation/expansion to the
final RGBA frame (`r5 = r >> 3`, `g6 = g >> 2`, `b5 = b >> 3`, expanded by bit
replication; default enabled). This makes full-brightness palette texels match
reference values exactly (for example level texel `(74, 74, 57)` becomes the
reference `(74, 73, 57)`).

## Camera refinement

Wave 1 camera (terrain-only, global pages): eye `(13324.2, 4653.3, 1598.0)`,
target `(15336.0, 4526.6, 410.5)`. It was fitted when the global page errors
and missing `.ob` walls/roof distorted the objective.

Wave 2 fitted camera against the level pages plus `.ob` roof/crate/barrel
landmarks: eye `(12102.3, 4545.9, 1485.0)`, target `(14883.8, 4525.7, 128.7)`,
roll `0`, zoom `640` (`camera::capture_camera()`). It is a local optimum of a
half-resolution mean-absolute grayscale objective; small residuals remain
(best half-res loss `8.06`, versus `14.36` before level pages).

The verified `save-1` `CAM` (eye `(20102, 6512, 1340)`, target
`(20102, 4464, 340)`) and default camera are unchanged. The reference frame is
the Allis-hut view; save-1 points at the jetty/boat view.

## `.ob` objects (`objects.rs`)

Implemented:

- ASCII `SJLOBFILEV1.0` parser: header counts `VTXS/OBJS/POLY4/POLY3/FACE4`,
  vertex lines `x,y,z` (file `z` is height), `OBJS` placement definitions,
  `POLY3`/`POLY4` four-line blocks (indices, planar UV list `u0..un-1, v0..vn-1`,
  `tpage`, `flags`). Input errors report path and message.
- UV conversion: normalized `pixel / 256` (original `0x006865e0` shift by 16
  and renderer `1/256` read).
- World transform from `0x0067d120` for placement
  `(X, Y, H, RX, SX, SY, SZ)` and local file vertex `(x, y, z)`:
  `worldX = X + y*SZ*sin(RX) + x*SX*cos(RX)`,
  `worldY = Y + y*SZ*cos(RX) - x*SX*sin(RX)`,
  `worldZ = H + z*SY`. `H` is used directly as the base height; in `eriv`
  placements it already equals the base/terrain height (for example
  `hamrof.ob` at `H=298` plus local `z=518..939` sits at `z=816..1237` on the
  hut top).
- Triangulation: `POLY3` as one triangle, `POLY4` as fan `(0,1,2)`,
  `(0,2,3)`. Faces with any vertex behind `w < 10` are skipped
  (`faces_skipped_clipped`).
- Optional backface culling via signed screen area (`cull_backfaces`, default
  `false` because D3D7 cull mode default is `NONE`).
- Per-vertex object shade reuses the terrain fade/ramp formula from cell
  lighting at the placement cell (`0x0041e028` inputs remain open).
- Bucket-2 behaviour: triangles are grouped by `tpage`, sorted far-to-near by
  average projected `w` within each page (order-table depth order), sampled
  with `FilterMode::Linear` (bucket-2 default) and drawn through the Phase 3
  depth buffer. `jetham.ob`, `hamrof.ob`, `cratey.ob`, `barrel.ob`, `tree.ob`,
  `boat.ob` and the other `eriv` models parse and render.

## `.ty7` sprites and profiles (`sprites.rs`)

Implemented:

- `.ty7` text parser (`renders`, `flags`, per-record `rotation`, `elevation`,
  `tpage`, `u,v` 4 corners, `originalu,originalv`, `ratio`).
- Frame selection by nearest `(rotation, elevation)` with wrapped rotation
  distance.
- Profile loader (`HEAD/BODY/arm/leg` `.ty7` parts case-insensitively),
  `proportions.dat` / `scaling.dat` parameter parsing.
- `b16s.b16` container parsing (`slots -> page indices`) with the RGB565 b16
  decoder and an alpha-tested (`GREATER`, ref 0) straight-alpha sprite cache.
- Sprite placement helper: `sprite_quad_for_part` for one selected record and
  `compose_character_sprites` for a documented upright part stack
  (`anchor` feet position, `height_px`, per-part layout fractions).

Evidence and gaps: the exact skeleton/part transforms around `0x004f98xx`,
animation frame state, and the reference player's profile/pose are not
resolved. The reference player is a hooded/armored figure with colours not
present in the decoded `ER1`/`ER2` page sets under the current decode, so the
sample uses the `ER1/Brigand1` profile stack with the documented layout and a
dim tint as a visible placeholder. The sprite is drawn after the world and
does not depth-test against terrain/objects.

## HUD, cursor, and snow (`hud.rs`, `compose.rs`)

Implemented:

- Loads `tpage73..75.b16`, `tpage77.b16`, `tpage89.b16` with the measured
  RGB565 b16 decode; fonts/glyph pages through the existing `crate::text`
  public API (no `text` module edits).
- Draws the right action column (top/lower tiles, dim selector), bottom bar
  thirds, orb top caps, gauge fills (`0x4D`: full health and mana, no enemy
  bar), three labels (`CUT`, `CUT LOW`, `COMBO`; `CUT LOW` uses the blue
  `5pxb`/InterfaceSelected font state), ten empty-slot dots at measured
  `(585, y)` 3x2 pixel positions in `(239, 182, 0)`, and a procedural weapon-box
  sword silhouette.
- Cursor: `data/tpage82.bin` decoded with `RPG.PAL` (index 0 transparent);
  source pixels `(2,130)..(19,147)` drawn at `(310,93)` 18x18 with alpha test.
- The `0x59` compass overlay from `ui.rs` (uv `12..51`, stretched to 46x61)
  did not match reference pixels; it is not drawn. The reference compass orb
  matches the baked `tpage74.b16` orb art, with any dynamic needle overlay
  still open.
- Empirical +1 pixel vertical adjustments for the right column tiles and +1
  pixel for bottom bar/fill placement reduce reference misalignment from
  wgpu nearest sampling versus the `text-ui.md` fractional rectangles.
- Snow: deterministic screen-space specks generated from `(seed, tick, count)`
  (`SnowOptions` default seed 0, tick 100, 140 particles). Positions do not
  reproduce the original `CueSnow` RNG state.

`render_full_frame` composes terrain, objects, character sprites, snow, HUD,
and cursor, then applies RGB565 output quantization. It returns a
`FullFrameStats` summary.

## Measured diffs (`--threshold 2 --tolerance 2`)

Reference: `captures/original/map-eriv.png` (640x480). World rectangle is
`x < 536, y < 420`; right column `x >= 536, y < 420`; bottom bar `y >= 420`.
Terrain-masked excludes the documented object/player/cursor/HUD boxes.

| Sample | Full | World | Right col | Bottom | Terrain-masked |
|---|---:|---:|---:|---:|---:|
| Wave 1 `eriv_save1_camera.png` | 80.37% | 76.41% | - | - | 80.31% |
| Wave 1 `eriv_capture_camera.png` | 82.28% | 76.67% | - | - | 80.28% |
| Wave 2 terrain-only `eriv_save1_camera.png` | 80.16% | 76.39% | 82.90% | 99.17% | 80.30% |
| Wave 2 terrain-only `eriv_default_camera.png` | 87.30% | 86.21% | 81.73% | 99.96% | 87.70% |
| Wave 2 terrain-only `eriv_capture_camera.png` | 78.01% | 70.76% | 96.14% | 99.89% | 72.76% |
| Wave 2 terrain-only unshaded | 78.29% | 71.15% | 96.14% | 99.89% | 73.27% |
| **Wave 2 full `eriv_full_capture_camera.png`** | **68.17%** | **71.45%** | **51.71%** | **67.64%** | **73.11%** |
| Wave 2 full `eriv_full_save1_camera.png` | 71.95% | 76.60% | 51.74% | 67.69% | 80.33% |

Diagnostic component runs at capture camera (full-frame diff): terrain only
(no objects/HUD/sprites/snow) 78.01%, world MAE 12.47; terrain + objects
78.47% full / world 71.39% / world MAE 9.89; + character 78.48%; + HUD 68.12%
without snow. Objects reduce world mean error but slightly raise the strict
tolerance-2 pixel count because per-pixel shading/filter differences touch
more pixels.

Sample PNGs under `captures/parity_render3d/`:

- `eriv_full_capture_camera.png`
- `eriv_full_save1_camera.png`
- `eriv_save1_camera.png`, `eriv_default_camera.png`,
  `eriv_capture_camera.png`, `eriv_capture_camera_unshaded.png` (terrain-only)

## Tests and commands

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'

cargo test --test render3d
cargo test --test render3d_real_data -- --ignored --nocapture
cargo run --example render3d_scene -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_full_capture_camera.png --camera capture
cargo run --example render3d_scene -- `
  'E:\SteamLibrary\steamapps\common\Soulbringer' eriv `
  captures/parity_render3d/eriv_full_save1_camera.png --camera save
```

- `cargo test --test render3d`: **18 passed, 0 failed**. Adds synthetic tests
  for `.ob` parsing (vertices, planar UVs, counts, errors), transforms and
  culling helper, object build from the demo fixture `demo.dat`, `.ty7`
  parsing/frame selection/parameter parsing/profile layout, b16 RGB565
  decode/quantization, level `bins.bin` slot override, HUD helper state,
  deterministic snow, and deterministic HUD-less full-frame rendering.
- `cargo test --test render3d_real_data -- --ignored --nocapture`: **3 passed,
  0 failed**. Checks verified cameras, terrain-only renders/stats, full-frame
  objects/HUD/sprites/snow render determinism, and prints region metrics.
- `examples/render3d_scene.rs` renders full frames with camera presets and
  flags for objects/HUD/snow/character/RGB565 calibration.

## Remaining gaps

1. **Exact capture camera/state**: fitted pose is a local optimum; strict
   tolerance-2 coverage on high-frequency cobble/snow textures still differs
   from sub-pixel/texel sampling mismatch. The reference state's scripted
   camera source is not pinned.
2. **`.spt` types `1..8`** continue to use the normal-quad fallback (11 skipped
   cells on the default camera; none in the capture view).
3. **Object pass**: bucket-2 order-table tie-breaking, exact object lighting
   `0x0041e028`, and whether objects use linear filtering/alpha state in the
   original are not verified; z-buffer replaces painter sorting; culling is
   optional and off.
4. **Characters**: `.ty7` part assembly transforms, animation pose, profile
   selection for `P`, and per-part shading are open; the sample player is a
   tall `Brigand1` part-stack placeholder, not the reference sprites.
5. **HUD**: static tile sampling still differs (sub-pixel/nearest mapping,
   per-tile empirical shifts); the weapon-box sword is procedural; compass
   needle/orb dynamic state, exact label font selection/baselines/colours, and
   whether `tpage82` cursor alpha/colour needs RGB565 page expansion are not
   fully calibrated.
6. **Snow**: deterministic generator does not match original `CueSnow`
   positions/counts.
7. **Level container scope**: `LevelPageTable` currently handles the level
   parent `bins.bin`; code-directory overrides (`ER1/b16s.b16`, `ER1/bins.bin`)
   are loaded separately for sprites, and per-level precedence for other maps
   is not generalized beyond falling back to global `tpageNN.bin`.
