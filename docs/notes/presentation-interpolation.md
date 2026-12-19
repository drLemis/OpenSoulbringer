# Windowed Presentation Interpolation

Status: implemented for windowed play only. The fixed 100 ms simulation tick,
saves, RNG, replay checkpoints, headless frames, and `--parity` captures stay
unchanged. Interpolation lives in `src/app/interpolation.rs` and is consumed by
the additive terrain draw path.

## Architecture

- `capture_presentation_sample(session, camera, source)` copies a read-only
  visual snapshot at a tick boundary: characters (position, facing, animation
  snapshot, alive state, transient discontinuity serial), active-map doors
  (`closed_ratio`, state), carts (position), resolved camera/source, camera
  cut/centre counters, map key, and tick.
- `PresentationTimeline` stores `previous` and `current` samples plus `alpha`
  and snap flags. The window commits a tick pair in `advance_game_tick`:
  capture before input/tick, capture after tick/camera/world refresh, then
  commit. The camera come from the resolved `CameraArbiter` decision, so script
  pans and follow camera move smoothly even when the exact 128-unit follow mesh
  threshold has not rebuilt.
- `alpha = accumulated / 100 ms` clamped to `0..=1` while gameplay ticks are
  active. Paused/modal/console-paused/combo/transition/intro frames hold the
  live current sample with `alpha = 1`.
- `interpolate_sample(previous, current, alpha)` interpolates positions,
  shortest-angle facing/yaw/roll, camera eye/target/zoom, door ratios, and cart
  positions. At `alpha >= 1` it returns `current` exactly.
- `TerrainView::draw_scene_interpolated` is an additive window path. Existing
  `draw_scene`, `draw_scene_with_sparkle`, `apply_camera`, and the follow
  128-unit threshold stay unchanged for replay/headless/tests. The
  interpolated path applies the visual camera without that threshold, builds
  terrain/object meshes only when the camera actually differs from the cached
  camera, and reuses texture pages and profile/sprite caches.

## Window-only scope and tick-driven visuals

Simulation state (`GameSession`, `GameSnapshot`, saves, RNG, AI actors, doors,
camera state) is never changed by interpolation. These visuals stay tied to
the 100 ms tick in this pass:

- discrete character animation frame content (positions/facing are smooth);
- weather cues, rain/snow particles, water surfaces, fires, ambient/FX/dove
  markers, fade overlay, HUD, and dialogue/UI text.

## Snap rules and discontinuity serials

The session owns transient, read-only presentation discontinuity counters that
are not saved or included in snapshots/replay hashes:

- `GameSession::character_discontinuity_serial(CharacterId)` increments for
  `PlaceC`/character placement, same-map and travel teleport arrival,
  `place_player_at_named_point`, `MoveC_1tel`, spell Teleport, cart
  boarding/leaving sync, respawn, and map loads.
- `GameSession::presentation_discontinuity_serial()` increments on map
  load/reset. `capture_presentation_sample` reads these counters directly in
  O(1) per character instead of scanning event logs or teleport histories.

Per-item and global snap rules:

- Map key change or non-consecutive tick: whole sample snaps to current.
- Missing character/door/cart IDs: current-only values (spawns appear; removed
  IDs disappear without ghosting).
- Character: snaps on discontinuity serial change, alive/death change,
  animation dead change, non-finite pose/facing, or planar jump `>= 512` raw
  units (window movement max 72/tick, scripted `MoveC` max 250/tick). Snapped
  characters use current position and facing.
- Follow camera: snaps on source change, cut/centre counters, player
  discontinuity serial change, non-finite/non-positive zoom, eye/target jump
  `> 1024` raw units, yaw/pitch/roll change `> 1.5` rad, or relative zoom
  change `>= 50%`. Presentation camera yaw/roll use shortest-angle
  interpolation; the shared `camera::interpolate_camera` function stays
  unchanged for replay.
- Door: snaps on direct non-transitional state changes, direct changes from a
  transitional previous state (except natural `Opening -> Open`,
  `Closing -> Closed`, `Locking -> Locked` completion), non-finite ratio, or
  ratio delta `>= 0.5`. Normal transitions interpolate; `alpha = 0` keeps the
  previous state paired with the previous ratio.
- Cart: interpolates one `MoveCart` step (256 raw units); snaps on jumps
  `> 300` raw units, missing positions, or non-finite coordinates. Multi-step
  moves snap.
- `PresentationTimeline::snap` sets previous = current = sample and
  `alpha = 1`; `snap_persistent` is used for script game-over and survives
  subsequent tick commits until released by modal/current handling or respawn.
- Paused/modal frames refresh the live session and resolved camera instead of
  using a cached snapshot: modal actions, spell-panel teleports, door/cart
  interactions, console commands, and focus-loss zoom clears show immediately.
  Camera inputs also re-resolve the arbiter and update both timeline camera
  poses immediately without disturbing character interpolation.

## Console and pointer consistency

- Submitting a console command snaps only when the console is paused, a world
  refresh occurred, or the live sample changed. Read-only commands
  (`history`, `clear`, `status`, `pos`, `help`) while unpaused leave an active
  interpolation untouched. `step` snaps after running its ticks.
- Pointer hover/click and click-sparkle projection use the active visual sample
  (interpolated camera and character/door/cart positions) through
  `target_character_at_screen_position_with_visuals` and
  `world_hover_at_cursor_with_visuals`; exact/default APIs keep `None`
  behavior. Hit testing therefore matches rendered sprites within the same
  tick sample.

## Camera rebuild cost and optimization

Measured on release build with real `eriv` data at 640x480 (headless,
`playable_follow_real_data::real_data_follow_rebuild_cost_and_visible_characters`,
5 rebuilds):

- release: `timings_us = [1259, 2253, 1177, 1854, 1183]`, average ~`1.55 ms`
  (earlier run ~`1.57 ms`);
- debug: `timings_us = [8261, 18302, 8104, 7074, 8001]`, average ~`9.95 ms`.

Release per-frame rebuild is below the ~3-4 ms target, so windowed follow/script
interpolation rebuilds meshes on actual visual camera changes (idle/static
reuses cached meshes). To avoid double dynamic-object rebuilds when doors/carts
already carry interpolated placements, the camera rebuild builds the dynamic
placement object mesh directly in the same pass and records its placement key;
the old base+dynamic two-pass build is skipped on moving-camera frames.
Camera rebuild/upload failure falls back to the exact cached camera/meshes and
live session state for that frame instead of mixing old terrain with
interpolated characters/markers.

## Known limitations

- Previous-to-current interpolation adds one tick (100 ms) visual latency;
  there is no velocity extrapolation.
- Because release rebuild is acceptable, moving cameras still rebuild terrain
  at display rate on real maps; if a slower target is ever needed, add a
  camera-mesh cadence cache rather than degrading exact/replay paths.
- Terrain fallback (orthographic preview without render3d assets) stays exact.

## Verification

Focused tests live in `tests/cases/render_gpu/presentation_interpolation.rs` and
`src/app/interpolation.rs` unit tests: alpha clock/clamping, position/facing/yaw
wrap, door/cart snap thresholds, direct state changes, serial-driven short
teleports and cart boarding, camera `alpha = 0` snap, persistent game-over
snap, explicit `set_alpha`, live sample immutability of snapshots/RNG/tick,
pointer visual hit testing, read-only console sample equality, alpha=1
byte-equality with exact draw, midpoint projection/frame changes, and HUD
scale/contrast readability with default frames unchanged.
