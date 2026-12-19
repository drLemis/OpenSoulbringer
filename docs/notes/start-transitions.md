# Start, door exit, and transition input lock (P8.9.1 / #118, P8.9.3 / #120)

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

## Tests

- `tests/cases/core_data/collision_doors.rs`:
  `door_exit_teleport_steps_forward_clear_of_closed_leaf_and_restores_input`
  (synthetic closed door collider, forward offset, deterministic repeat,
  lock through transition then restored).
- `tests/cases/real_data/playable_traversal.rs` (ignored real-data):
  `exiting_allis_hut_through_closed_door_offsets_clear_and_restores_input`.
- `tests/cases/real_data/playable_core_real_data.rs` (ignored real-data):
  `new_game_starts_player_and_allis_on_the_boat_and_starts_ferry_cutscene`.

## Gaps

- The clearance search treats character bodies as non-blocking for teleport
  placement; only world walkability, static `.col` objects, and live door
  leaves are considered.
- `.col` polygon push-out uses edge-normal distance; complex concave door
  polygons may still fall back to the ring search.
