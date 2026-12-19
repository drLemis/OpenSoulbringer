# Start, door exit, and transition input lock (P8.9.1 / #118, P8.9.3 / #120, #131)

Implemented in `src/session/traversal.rs`, `src/session/mod.rs`,
`src/session/persistence.rs`, `src/world/col.rs`, and `src/app/window.rs`.

## Door exit placement (#118)

- Same-map door pairs in `tele.dat` (`linked_id` values starting `m_`, for
  example `ER_ALLIS_HUT_OUT <-> m_ER_ALLIS_HUT_IN`) land on the destination
  record center. Several original centers lie inside the closed door leaf
  `.col` rectangle, so placing the actor there embedded the player in the
  door collider.
- `ObjectCollider::push_out_direction_with_pose` computes a deterministic
  shortest local push-out direction for an overridden collider pose (rect,
  polygon, and circle shapes). `closed_door_contact` samples active-map door
  components in their closed pose to find the side the destination center
  lies on. This gives exterior/interior side selection without relying on
  player facing.
- `resolve_clear_position` steps `DOOR_EXIT_FORWARD_OFFSET = 48` world units
  (one player walk tick) along the push/facing direction for door-pair
  landings. If blocked by a closed door, static `.col` object, or
  non-walkable cell, it searches the nearest clear walkable point on a
  deterministic 32-direction ring (16-unit increments to 512, then 64-unit
  increments to 2048), preferring the forward angle.
- `travel_to_map` and `apply_same_map_named_teleport` both use the placement
  helper. Non-door teleport points keep their exact center when unblocked.
  Save/load positions are not modified.
- Same-map player teleport and map travel set a transient
  `TRANSITION_INPUT_LOCK_TICKS = MAP_ARRIVAL_FADE_TICKS` (`4`) lock.
  `player_input_locked` includes the lock, `move_player` rejects player
  movement while it is active, and the lock decrements on each session tick
  and restores control when the arrival fade completes.

## New Game boat start (#120)

- Removed `place_windowed_preview_start` and `GameEntryOrigin` from
  `src/app/window.rs`. Windowed New Game now leaves the scripted `eriv.s`
  SETUP placement intact: `P` starts at `pP_START` `(20102, 4464, 240)` on
  the boat and `ALLIS` at `pALLIS_START` `(20097, 4185, 240)`.
- The first `session.tick()` starts `ErivFerryVig` (`gd_PLAYED_INTRO`,
  widescreen cutscene, pending script job).
- Slot/directory load, `--load`, and quickload behavior are unchanged and
  keep saved/live positions.

## Cross-map building exits (#131)

- Reproduced on original data without scripts enabled: walking out of the
  `faith1` interior via `FI_ALPH` (`t_FS_ALPH`) changes to `faith` and lands
  on `FS_ALPH` `(11008, 20224)`, size `512x256`, center `(11264, 20352)`.
  That center is inside the closed `dalph` `door1.ob` leaf
  (`faith/door1.col` rect `-9..249 x -11..11` at `(11136, 20352)`). Before
  this fix the placement ring chose `(11264, 20320)`, still inside the
  movement door-proxy radius, so movement succeeded only north (three of four
  walk directions rejected).
- Other reproduced cross-map cases with the same root cause:
  `market1` `PB_BACK -> t_MM_BACK` (`market` `MM_BACK`, closed `dinn2`
  `door1.ob` leaf), `newshad` `NS_INN_OUT -> t_SG_INN_IN` (`shadow1`
  `SG_INN_IN`, closed `dcurt` `door1.ob` polygon leaf), and other
  interior/exterior links (`faith`/`faith1`, `market`/`market1`).
- Root causes:
  1. `travel_to_map` placed cross-map arrivals at the destination rectangle
     center (`NamedPosition::center`). Original EXE `FUN_00549c8c` (called
     from `FUN_0058f810`/`FUN_00598bf0` after map activation and from
     `FUN_005487c8`/`FUN_0054817c` for same-map `m_` teleports) places the
     arriving actor at one quarter of the destination rectangle selected by
     the record angle. The thresholds are `0.78531495`, `2.35594485`,
     `3.92657475`, and `5.49720465` radians: angle `0` selects the south
     quarter (`x + width/2, y + 3*height/4`), `PI/2` east
     (`x + 3*width/4, y + height/2`), `PI` north (`x + width/2,
     y + height/4`), and `3*PI/2` west (`x + width/4, y + height/2`).
     `FUN_0058f810` calls `FUN_005c9640` with that `(x, y)` and the record
     angle; `FUN_0054c694`/`FUN_0058bcf8` copy the `t_` link's destination
     name (without the `t_` prefix) into the shared `DAT_0213f364` arrival
     name. `PlaceC` (`FUN_005f625c`) still uses the rectangle center, so
     `resolve_named_position`, debug `goto`, save/load, and direct map loads
     stay center-based.
  2. `is_door_pair_destination` only recognized `m_` return links, so
     cross-map `t_` door destinations never enabled the forward door push.
  3. `WorldMap` polygon collision (`segment_intersects_polygon`) tested
     padding only against polygon vertices, not the distance from the
     segment to each polygon edge. A point in the padded band along the
     middle of a long `door1.col` edge (for example `shadow1` `dcurt`
     `door1.ob` polygon) was reported clear even though movement's padded
     door proxy circles blocked it. Ring search could also choose a point on
     the exact padded rectangle boundary that was still inside the movement
     proxy-circle approximation.
- Fix:
  - `teleport_arrival_coordinates` implements the `FUN_00549c8c` arrival
    quarter for cross-map `tele.dat` destinations (`linked_id` starts `t_`).
    `travel_to_map` uses that point when the destination center is near a
    closed door, then runs the existing snap and clear-position search.
    Non-door map travel keeps the existing center placement; same-map
    `m_` door exits keep #118 center-plus-forward-step behavior.
  - `placement_blocked_at` now also rejects points inside the same movement
    proxy circles used by `combat_blockers` (`proxy_circles` /
    `proxy_circles_with_pose` with `CHARACTER_COLLISION_RADIUS`, including
    the 32-unit fallback door center).
  - `segment_intersects_polygon` now checks the full segment-to-edge
    distance for padded polygons.
  - Facing, teleport-rectangle suppression (`last_tele_rect` /
    `tele_tracker_initialized`), arrival fade, transition input lock,
    `last_teleport`, world-target/interaction cleanup, AI sync, and WSFX
    sync continue through the existing `travel_to_map` path.

## Tests

- `tests/cases/core_data/collision_doors.rs`:
  `door_exit_teleport_steps_forward_clear_of_closed_leaf_and_restores_input`
  (synthetic closed door collider, forward offset, deterministic repeat,
  lock through transition then restored) and
  `cross_map_door_exit_uses_arrival_offset_clear_of_closed_polygon_leaf`
  (synthetic `demo -> thard` `t_` link whose destination center is inside a
  closed polygon door leaf; asserts quarter-offset arrival clear of exact
  and proxy door colliders, lock restore, movement, no bounce, and repeated
  deterministic state).
- `tests/cases/real_data/playable_traversal.rs` (ignored real-data):
  `exiting_allis_hut_through_closed_door_offsets_clear_and_restores_input`
  (same-map #118) and
  `exiting_faith1_alph_cross_map_lands_clear_of_closed_door_and_restores_input`
  (real `faith1 -> faith` cross-map building exit, exact parity landing,
  clear of closed `dalph` and static colliders, lock restore, movement and
  no bounce, deterministic repeat).
- `tests/cases/real_data/playable_core_real_data.rs` (ignored real-data):
  `new_game_starts_player_and_allis_on_the_boat_and_starts_ferry_cutscene`.
- `src/world/col.rs`: `padded_polygon_blocks_point_and_segment_near_edge_midpoint`.

## Gaps

- The clearance search treats character bodies and dynamic world objects as
  non-blocking for teleport placement; only world walkability, static `.col`
  objects, and live door leaves/proxies are considered.
- `.col` polygon collision uses padded segment distance; complex concave
  polygons may still fall back to the ring search.
- Same-map #118 door exits intentionally keep their existing center plus
  48-unit forward-step placement rather than the original quarter offset;
  cross-map door destinations use the parity quarter offset.
