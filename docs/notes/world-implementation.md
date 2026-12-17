# World and map loading implementation (Phase 4.1)

Status: Phase 4.1 is implemented in `src/world/`, `src/session/`, and
`examples/render_world.rs`. This note records the public API, coordinate rules,
what is verified against the format notes and EXE research, what is simplified,
and the test and render evidence.

References:

- `docs/notes/map-format.md` for file layout evidence.
- `docs/notes/nwobj.md` for the original ASCII `NWOBJ.DAT` parser.
- `ghidra/notes/world-load.md` (commit `8ce3c2c`) for EXE loader behavior,
  the exact height formula, area containment, surface categories, NWOBJ field
  meanings, terrain draw path, and player start findings.
- `docs/notes/b16.md` for `.b16` container decoding.
- `docs/notes/renderer-implementation.md` and `docs/RENDERER_API.md` for the
  Phase 3 renderer contract.

## Module layout

| File | Responsibility |
|---|---|
| `src/world/mod.rs` | Module exports and coordinate summary |
| `src/world/error.rs` | `WorldError` typed errors |
| `src/world/maps.rs` | `maps.dat` table parser and case-insensitive level resolver |
| `src/world/hed.rs` | `.hed` parser, level folder resolution, `.hed` selection (`thard`/`ddoor.hed`), case-insensitive file lookup |
| `src/world/cells.rs` | 56-byte `MapCell` record and `.map` grid parser |
| `src/world/assets.rs` | `.rom`, `hcoll.dat`, optional `invis.dat`, `areas.dat`, `.spg`, `.spt` parsers |
| `src/world/objects.rs` | `<code>.dat` model/object parser, NWOBJ placement merge, optional text parsers (`cam.dat`, `doors.dat`, `spos.dat`, `tele.dat`) |
| `src/world/height.rs` | Exact integer height interpolation, `.spt` type predicates, UV helpers |
| `src/world/map.rs` | `WorldMap`, queries, surface categories, snapshots, player starts |
| `src/world/render.rs` | Snapshot renderer bridge, level `b16s.b16` page loading/upload, top-down draw calls, markers |
| `src/session/mod.rs` | `GameSession`, `SessionConfig`, `SessionError`, deterministic tick/RNG |
| `examples/render_world.rs` | Headless CLI renderer for one map |

## Coordinate rules

- World coordinates are the raw integer map units used by cell lookup:
  `cell_x = X >> 8`, `cell_y = Y >> 8`; each cell is `256 x 256` units and
  `frac = X & 0xFF`.
- NWOBJ `x` and `y` values are already in these world units. `<code>.dat`
  object `X`/`Y` use the same units. `areas.dat` rectangles use the same units.
- The grid is row-major: cell `(x, y)` has index `y * width + x`.
- `WorldMap::cell_at`, `walkable_at`, and `height_at` take world coordinates
  and apply the shift. `cell`, `room_at`, `hcoll_at`, `walkable`, and
  `surface_at` take cell coordinates.
- Heights are integer world units. `height_at` returns `None` outside
  `[0, width * 256) x [0, height * 256)`. Inside the map, it matches the EXE
  clamp to `[0, (width - 2) * 256]` x `[0, (height - 2) * 256]`; the last row
  and column are border cells.
- Cell corner UVs are fixed-point with `0x400000` = `1.0`; `uv_to_float` and
  `SnapshotCell::corner_uv` expose them. The renderer assumes one fixed-point
  unit is one quarter of a 256x256 page, so normalized page UV is
  `raw / (4 * 0x400000)`. The exact material-to-page mapping is still open in
  `ghidra/notes/world-load.md` section 7.

## Public API

### `opensoulbringer::world`

- `MapsTable::load(data_root)`, `parse_bytes(path, bytes)`, `entries()`,
  `resolve(identifier)`, `resolve_required(identifier)`.
  - Parses both 5-column rows (`code, level, optional subdir, map_file, entry`)
    and 4-column rows (`code, level, map_file, entry`). Values are trimmed.
  - Resolves identifiers case-insensitively by level name; the level folder is
    also located case-insensitively.
- `MapEntry { code, level, subdir, map_file, entry_point }`.
- `MapHeader::parse_file(path)`, `parse_text(path, text)`;
  `select_header(level_dir, expected_map_file)`.
  - Picks the `.hed` whose `MAP NAME` matches the map file and whose referenced
    map file exists, choosing the highest `VER` when several match. This skips
    `thard/ddoor.hed` (`VER:3`, no `ddoor.map`) and selects `thar.hed`.
- `MapCell { us, vs, tpage, reserved, height, lighting, flags, has_spt,
  padding, spt_id, unknown_u16, object_head, cell_flags }`.
- `parse_*` asset helpers and records: `InvisOverride`, `Area`, `AreaRect`,
  `SpgRecord`, `SptRecord`.
- `DatFile`, `ObjectPlacement`, `parse_dat_text`, `parse_dat_file`.
- `Placement { source_line, item_type, id, map, count, x, y, cell_x, cell_y,
  z_offset, initial_reveal, chance, contents }` and `PlacementItem`.
  - `z_offset` comes from NWOBJ `field6`: a Z offset above terrain height in
    world units, with `-1` as the ground-snap sentinel (`snaps_to_ground()`).
  - `initial_reveal` comes from `field7`: `true` spawns at level script load;
    `false` waits for a script `Reveal`.
  - `chance` is the 10..100 value that scales a runtime template field by
    `chance / 100` into object `+0x0e`.
  - Duplicate `(item_type, id)` rows are preserved in file order. Map names
    match case-insensitively, so `extras` and `EXTRAS` merge.
- `TextData { cam, doors, spos, tele }` with `CamSpot`, `Door`, `DoorEntry`,
  `NamedPoint`. Text parsing is best effort: missing or empty files yield
  empty lists and malformed lines are skipped.
- `WorldMap` (alias `World`):
  - Loading: `WorldMap::load(data_root, maps, identifier, nwobj)` and
    `WorldMap::load_identifier(data_root, identifier, nwobj)`.
  - Grid and cell queries: `width`, `height`, `dimensions`, `cell_count`,
    `in_bounds`, `cells`, `cell`, `cell_index`, `cell_at`, `cell_coords`.
  - Terrain and collision: `height_at`, `room_at`, `hcoll_at`, `walkable`,
    `walkable_at`, `surface_at`, `invis_at`, `invis_raw`, `has_invis`.
  - Tables: `spg`, `spt`, `spt_record`, `areas`, `areas_at`, `area_at`,
    `area_contains`, `rooms`, `models`, `objects`, `object`, `cell_objects`.
  - Placements: `placements`, `placements_by_id` (exact id),
    `placements_by_type` (exact type). Unresolved IDs/types remain represented.
  - Marker/start data: `text`, `player_start`, `entry_start`,
    `reference_issues`, `within_distance_tiles`.
  - `snapshot() -> WorldSnapshot`.
- `WorldSnapshot` is a stable, owned, `Clone + PartialEq` value containing:
  `map_id`, `code`, `level`, `map_file`, `entry_point`, `header_version`,
  dimensions and counts (`cell_count`, `room_count`, `walkable_count`,
  `blocked_count`, `special_cell_count`, `placement_count`,
  `object_placement_count`, `model_count`, `area_count`,
  `invisible_override_count`), full `cells` (`SnapshotCell`), up to eight
  `sample_cells`, full `placements`, up to eight `sample_placements`, full
  `object_placements`, `rooms`, `areas`, `player_start`, `entry_start`, and
  `reference_issues`.
- `SurfaceInfo { category, param_a, param_b }` mirrors the `FUN_0058f810`
  values passed to the AI world interface: `invis.dat` overrides first,
  flat cells map `hcoll != 0` to `0` and `hcoll == 0` to `9` with params `2/2`,
  slope cells use the `.spt` type and `max(2, bound)` params unless blocked by
  `hcoll`.
- Renderer bridge: `WorldTilePages`, `WorldRenderResources`, `WorldView`,
  `draw_world_snapshot`.

### `opensoulbringer::session`

- `SessionConfig { data_root, seed }` with `new(data_root)` and
  `with_seed(seed)`.
- `SessionError::{Io, MapsTable, NwObj, Map, NoMapLoaded}`.
- `GameSession::new(config)` loads `data/maps.dat` and `data/nwobj.dat`.
- `load_map(identifier)` validates the identifier through `maps.dat` and
  replaces the active world only on success.
- `map()` / `world()`, `map_snapshot()` / `snapshot()`, `maps()`, `nwobj()`,
  `config()`, `data_root()`, `seed()`.
- Deterministic replay-friendly state: session-owned `tick_count()`, `tick()`,
  `advance_ticks(count)`, `rng_state()`, `last_random()`,
  `next_random_u64()`. The RNG is a session-owned splitmix64 generator.
- `tick()` is a Phase 4.1 stub: it increments the tick counter and draws one
  deterministic random value. Entity, combat, script, and save integration
  arrive in later phases.

## Verified against original data and EXE research

- `maps.dat` 58 entries, variable 4/5 tab columns, level names trimmed
  (including trailing spaces in the retail file). Resolution by level name is
  case-insensitive.
- `.map` is `W * H * 56`; all 56-byte fields are decoded and preserved.
  `tpalace` cell `(0,0)` height `1728`; `tpalace` cell `(59,109)` `spt_id 516`,
  `object_head 150`; `eriv` cell `(10,10)` height `1024`, `tpage 1`.
- Flat height interpolation uses the exact integer formulas from
  `ghidra/notes/world-load.md` section 2.4, including the `fy < fx` branch and
  the alternate diagonal condition `fx + fy < 257`. `.spt` types `0`/`9` are
  flat; types `1..8` use the exact threshold predicates from the same section.
- `areas.dat` rectangle containment is inclusive on both edges, matching
  `0x00688f40`.
- `SurfaceInfo` follows the `FUN_0058f810` category/parameter mapping described
  in `ghidra/notes/world-load.md` section 3.1.
- NWOBJ field meanings follow section 4.2: `z_offset` (`field6`), initial
  reveal (`field7`), and chance scaling.
- New-game player start uses `spos.dat` `pP_START` when present (for example
  `eriv` `(20070, 4432)`, angle `0.785315`), matching `PlaceC P pP_START` in
  `eriv.s`. `entry_start` separately resolves the `maps.dat` entry point field
  through `tele.dat`/`spos.dat`; its runtime consumer in the EXE was not
  located.
- `within_distance_tiles` matches the `DISTFROM-` 32-world-unit quantization
  and Euclidean tile comparison from section 3.3.
- Object-head linkage: real cells with `object_head != -1` are validated. An
  out-of-range head is a load error (`InvalidReference`). A head that resolves
  to a different cell is recorded in `reference_issues` instead of failing the
  map; this occurs once in `efens` and 86 times in `manorint` in the retail
  data. `WorldMap::cell_objects` puts the valid head object first, then the
  remaining `.dat` objects in the same cell in file order because runtime next
  links are not stored in the files.

## Simplifications and open areas

- **Height lookup bounds:** `height_at` returns `None` outside the map
  rectangle and clamps inside the map exactly like the EXE. The EXE also
  clamps negative inputs; this API reports them as out of bounds.
- **Missing required files:** the EXE zero-fills a missing `hcoll.dat` buffer.
  Phase 4.1 treats missing `.hed`, `.map`, `.rom`, `hcoll.dat`, `areas.dat`,
  `.spg`, `.spt`, and `.dat` files as errors with clear diagnostics. `invis.dat`
  and `cam.dat` are optional; missing `doors.dat`, `spos.dat`, and `tele.dat`
  yield empty text lists.
- **Text files:** `cam.dat`, `doors.dat`, `spos.dat`, and `tele.dat` use
  best-effort parsers. Malformed lines are skipped. Door header fields that are
  still only partially understood are stored with neutral names.
- **`invis.dat`:** inactive cells have bytes 1..3 zeroed because the retail
  file leaves stale bytes there.
- **Pathfinding:** `pathfind.tyy` / `pathfind.tyz` belong to `ai.dll` and are
  not loaded in Phase 4.1.
- **Scripts index:** `GameSession` currently owns `maps.dat`, `nwobj.dat`, the
  active world, tick counter, and RNG. Script files are not parsed into an
  index yet; Phase 4 script integration can add it without changing the world
  API.
- **World renderer scope:** `draw_world_snapshot` is an orthographic top-down
  projection fitted to the output frame. It draws:
  - textured map cells using the level `b16s.b16` pages when the cell `tpage`
    is in range;
  - deterministic color-coded fallback cells from `tpage`, room byte, height,
    lighting, and `.spt` presence when textures are absent or the page is out
    of range;
  - `.dat` object markers (green), NWOBJ placement markers (gold when waiting
    for `Reveal`, red when initial reveal is set), faint area outlines, and the
    player-start marker.
  It does **not** implement the original oblique/isometric camera projection,
  distance-faded lighting, `.spg` special-tile geometry, model/sprite meshes,
  water/effects, HUD, fonts, or any Phase 5 pixel parity work. The exact
  material-slot to texture-page mapping is also open; Phase 4.1 concatenates
  the level's sorted `*/b16s.b16` pages and uses `tpage` as a page index.
  `tpalace` has 14 level pages while some cells use page ids up to 31, so those
  cells fall back to color-coded tiles; `eriv` has 36 pages (ER1 + ER2).

## World drawing usage

```rust
let pages = WorldTilePages::load_for_world(world)?; // optional
let mut resources = WorldRenderResources::upload(&mut renderer, &pages)?;
renderer.begin_frame()?;
renderer.clear(Color::rgb(12, 14, 20))?;
draw_world_snapshot(&mut renderer, &snapshot, Some(&resources))?;
let frame = renderer.end_frame()?;
```

The renderer never reads map files; only `WorldTilePages` reads `.b16`
containers, and callers can omit resources to use the deterministic color-coded
style.

## Sample renders

Commands (from the repository root):

```powershell
cargo run --example render_world -- 'E:\SteamLibrary\steamapps\common\Soulbringer' eriv captures/world/eriv.png
cargo run --example render_world -- 'E:\SteamLibrary\steamapps\common\Soulbringer' tpalace captures/world/tpalace.png
```

Produced samples:

- `captures/world/eriv.png` (640x480, 16384 cells, 36 texture pages)
- `captures/world/tpalace.png` (640x480, 16384 cells, 14 texture pages)

Both samples are top-down Phase 4.1 diagnostic views, not original-camera
screenshots. A rough comparison of `captures/world/eriv.png` against
`captures/original/map-eriv.png` with `python tools/frame_diff.py` reports:

```text
Dimensions: 640x480
Total pixels: 307200
Differing pixels: 298527 (97.1768%)
Result: no threshold
```

This is expected because the original capture uses the game's oblique camera,
sprites, HUD, fonts, lighting, and material mapping. No pixel parity is claimed
for Phase 4.1.

## Test results

Default tests run against a synthetic temp-dir fixture (`.hed`, `.map`, `.rom`,
`hcoll.dat`, `invis.dat`, `areas.dat`, `.spg`, `.spt`, `.dat`, `maps.dat`,
`nwobj.dat`, text files, and a synthetic `b16s.b16` container) and require no
original game data.

- `cargo test`: **178 passed, 0 failed, 9 ignored** across the workspace.
  - `world` integration tests: 10 passed
  - `session` integration tests: 4 passed
  - `world_render` integration tests: 3 passed
  - `src/world/height.rs` unit tests: 3 passed
  - Existing Phase 1-3 tests remain green.
- Ignored original-data tests (`tests/world_real_data.rs`, gated on
  `SOULBRINGER_GAME_DIR`):

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test world_real_data -- --ignored
```

Result: **4 passed, 0 failed**.

Original-data counts observed by those tests:

| Map | Map file | Dimensions | Cells | Walkable | Blocked | Rooms | Models | `.dat` objects | Areas | Invis overrides | Special cells | NWOBJ placements | `.spt` / `.spg` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `eriv` | `east.map` | 128x128 | 16384 | 5172 | 11212 | 3 | 37 | 110 | 17 | 12 | 243 | 12 | 243 / 345 |
| `tpalace` | `tpal.map` | 128x128 | 16384 | 1867 | 14517 | 3 | 19 | 159 | 4 | 42 | 518 | 11 | 518 / 493 |
| `stemptop` | `ttop.map` | 256x128 | 32768 | 12907 | 19861 | 5 | 28 | 322 | 23 | 0 | 1665 | 42 | 1664 / 2108 |

The original-data render test also writes
`%TEMP%\opensoulbringer_world_eriv.png` through the 640x480 headless renderer.
