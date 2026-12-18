# Traversal Wiring Notes (P8.5.2 / Issue #80)

Scope: wire map traversal into windowed play, add the map-arrival lifecycle,
and expose door/cart interaction state. Rendering ownership stays with the
parallel tasks: P8.1.3 (#61) owns door/cart/weather presentation and P8.2.2
(#65) owns the fade overlay.

## Map arrival lifecycle

- `GameSession` stores transient `arrival_sequence: u64` and
  `last_arrival: Option<MapArrival>` outside `GameSnapshot`.
- `MapArrival` contains `sequence`, `from_map`, `to_map`, `entry`,
  `player_position`, `tick`, and `fade_started`.
- `MapArrival::status_message()` produces the window feedback line:
  `Entered <map> (<entry>)` or `Moved to <entry>` for same-map teleports.
- `load_map` records an arrival without a fade.
- `travel_to_map` records the post-placement arrival and starts the transition
  fade hook. `apply_same_map_named_teleport` does the same for player teleports.
- `apply_save_data` records a load arrival without a fade.
- `start_transition_fade()` sets `presentation.fade` to `100` and starts a
  fade to `0` over `MAP_ARRIVAL_FADE_TICKS` (4). The session ticks the fade
  state. The renderer does not draw the overlay in this task.
- `travel_to_map` suppresses an immediate bounce by recording the destination
  teleport rectangle in `last_tele_rect` and setting
  `tele_tracker_initialized = true`. Save loads reset both fields so the first
  tick records the loaded position.
- `check_teleport_transitions` suppresses cross-map `t_` travel while a script
  job is pending and the player has an active scripted movement controller.
  Original blocking script pumps (`Say`, `Wait`, `UUComplete`) run with pause
  mode 2, which disables `t_` travel (`0x6804d0` checks `DAT_035767e4 == 0`).
  This keeps cutscene movement such as `ErivFerryVig` across `ER_JETTY` on the
  current map without blocking player movement during timer-only waits.
- `travel_to_map` preserves player/party inventories, gold, and shops across
  map changes. It merges previous inventory entries over the freshly created
  map defaults and syncs gold to entities.
- Map-entry hooks run once per travel. `load_map` already runs `EnteringMap`
  and `TempSetup` when level setup is enabled. `travel_to_map` runs them only
  when `presentation.map_hook_runs` is still empty.

## Window transition model

- `src/app/play_model.rs` adds `WindowMapModel` and `WindowMapObservation`.
- `WindowMapModel::sync` re-baselines the active map and arrival sequence after
  start, load, and quickload.
- `WindowMapModel::observe` runs after `session.tick()`. It reports:
  - `map_changed` / `needs_world_refresh()`: rebuild terrain and world
    resources.
  - `needs_camera_sync()`: same-map teleport without a map id change.
  - `arrival` and `status`: arrival feedback for the status line.
- `GameWindowApp` calls `refresh_world_resources` on a map change, syncs the
  camera otherwise, and shows the arrival status line.

## Doors and controls

- `E` (`InputAction::Interact`) reuses #79 `interact_nearest_world` for talk,
  containers, loose items, doors, and now carts.
- Door lock/unlock, open, and close use the #79 `set_door_state` path, which
  updates both `state` and `closed_ratio`.
- `toggle_nearest_door` and `open_nearest_door` now update `closed_ratio`
  consistently with the new state.
- `Q` (`UseKey`) still unlocks the nearest locked door with a held key.
- Door state persists through `s_main.sav`; opening a door, traveling, saving,
  loading, and re-entering a map keeps the saved door state.

## Carts and riding

- `init_cart_positions_for_map` loads `levels/<level>/rtr.dat` positions.
- `WorldTarget::Cart` joins nearest-target selection with kind priority after
  character and door and before objects/world items. Carts use the name
  `cart<id>`.
- `interact_with_world_target` boards or leaves a cart through
  `interact_with_cart`. New outcomes: `CartBoarded` and `CartLeft`.
- `GameSession::riding_cart()` exposes the ridden cart id.
- `move_player` moves the ridden cart by the same raw delta while riding. The
  cart records direction and move count.
- `MoveCart` script commands move the cart and sync the player to the new cart
  position when that cart is ridden.
- Map load, travel, and save load clear the riding state.
- `cart_positions()` reports `CartView { id, name: Some("cart<id>"), position }`.
- The existing target marker draws the selected cart because carts are world
  targets. Full cart art and collision belong to P8.1.3.

## Integration note for #85

`enter_game` preview-start precedence (`pP_TALK` on `eriv` loads) was NOT
changed in this task. `#85` owns the fresh-New-Game-only gating for
`place_windowed_preview_start`. `enter_game` now also calls
`map_model.sync(&session)` after the preview placement and world target
refresh. Keep that call order when #85 changes the precedence.

## Boundaries with parallel tasks

- #61 (P8.1.3) owns door/cart sprite rendering, weather gating, and collision.
- #65 (P8.2.2) owns the fade overlay pixels and transition sequencing in the
  renderer. The session exposes `presentation.fade` and starts the arrival fade
  hook only.
- #85 (P8.6.2) owns loaded-save position precedence, typed AI save state, and
  the full windowed save/load round trip.

## Tests

- `tests/traversal_wiring.rs` (new, no original data required):
  - deterministic `demo -> thard -> demo` route through a teleport rectangle
    and named teleport, with inventory/gold preservation, fade hook, door open,
    save/load position/map/inventory/door restore, and no bounce on reload;
  - synthetic `rtr.dat` cart target, boarding, script `MoveCart` carry,
    movement-key riding, and leaving;
  - #79 door open/close interaction plus traversal door APIs with coherent
    `closed_ratio`, and window input binding checks;
  - `WindowMapModel` cross-map arrival feedback and same-map teleport camera
    sync.
- Existing `tests/playable_traversal.rs` and `tests/world_interaction.rs`
  real-data tests remain the original-data checks.

## Limitations

- Real-data `eriv` has no `rtr.dat` carts per `tests/playable_traversal.rs`. The
  cart riding path is covered with a synthetic fixture; `diamond` cart positions
  stay covered by existing P1 tests.
- Cart state still resets from `rtr.dat` on save load; cart persistence is not
  part of this task.
- Closed and locked doors block movement through their `.col` leaf shapes.
  `move_player` checks closed doors with the shared collision sweep.
- Movement now rejects wall/roof cells (shape-0 `.spt` cells and excessive
  step-ups) and static `.col` objects. See `docs/notes/collision-doors.md`.
- `MoveCart` keeps its existing cart riding behavior; cart collision uses the
  existing circle fallback.
