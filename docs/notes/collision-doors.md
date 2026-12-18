# Collision, wall/roof blocking, and closed doors (P8.8.6 / issue #116)

Implemented in `src/world/col.rs`, `src/world/map.rs`, `src/world/mod.rs`,
`src/entity/door.rs`, `src/session/mod.rs`, `src/session/traversal.rs`,
`src/session/interaction.rs`, `src/session/ai_combat.rs`, `src/ai/nav.rs`, and
`src/ai/engine.rs`. No original game file was modified, and the original game
was not launched.

## Root causes

- Door component triples in `doors.dat` and `s_main.sav` use raw token order
  `(x, height, y)`. `DoorComponent::interpolated_position` returned that token
  order, and presentation, blocking, and targeting treated it as ground order
  `(x, y, height)`. On `eriv` the smithy door set `dhammer` (component object
  indices `96, 88, 95, 94`) moved the `smithdr.ob` leaves to wrong Y/Z
  coordinates. The leaves were not visible at the smithy and their collision
  circles were at the wrong place, so text said the door was closed while the
  player could enter.
- Door collision used only small component-center circles. There was no
  `.col` collision for static map objects and no oriented door-leaf span.
- `WorldMap::walkable_for_actor` accepted every `hcoll == 0` cell, including
  flat `.spt` shape type `0` solid wall/roof cells. Normal raised roof cells
  were accepted too, and `move_player` checked only the destination cell.
  It had no vertical step limit, no traversed-cell sweep, and no `.col`
  object blocking.
- AI `NavGrid` had no height data. Normal AI pathing could target raised roof
  cells, while scripted `MoveC`/`MoveCDir` traversal needed to keep crossing
  arbitrary steps during cutscenes.

## Implemented rules

- `DoorComponent` keeps the serialized token order in `closed_position` and
  `open_position`. `interpolated_position` returns ground order
  `(x, y, height)` in raw world units. `interpolated_angle` uses the shortest
  wrapped angular difference.
- `doors.dat` initial state now sets `closed_ratio` to `0.0` for `Open` and
  `Opening`, and to `1.0` for `Closed`, `Locking`, `Locked`, and `Closing`.
  Closed and locked doors therefore block even when the legacy `field_c` byte
  disagrees with the state byte.
- `WorldMap` parses optional `<model>.col` files with `AXIS_RECTS`, `POLYS`,
  `CIRCLES`, and `FLAGS`. Objects with `CAN_COLLIDE` become `ObjectCollider`
  entries. Static `CAN_COLLIDE` objects block movement and line of sight.
  `IS_DOOR` models are excluded from the static pass and use the live door
  state and pose instead.
- Closed or partly closed doors (`closed_ratio > 0.05`) block movement and
  line of sight with their oriented `.col` leaf shapes. If no `.col` shape is
  available, a 32-unit center fallback blocks crossing. Open doors do not
  block.
- `is_walkable_surface` rejects flat `.spt` shape type `0` cells when
  `hcoll == 0`. Shape-9 surfaces with `hcoll == 1` stay walkable for the
  `eriv` pier/ramp. Other special shapes keep their existing behavior.
- `WorldMap::MAX_ACTOR_STEP_HEIGHT = 256` is the maximum upward change for
  one step. Cell transitions compare representative cell heights. Normal cell
  interiors keep local slope movement. Special cells also compare sampled
  endpoint heights. Downward drops are allowed.
- `WorldMap::walkable_for_actor_segment` uses deterministic supercover cell
  traversal. It checks every traversed cell and each cell-to-cell step, so a
  long move cannot tunnel across a hard-collision wall cell.
- `GameSession::move_player` uses the segment sweep and shared collision
  blockers. Click/hold movement goes through `move_player` and inherits the
  same checks.
- `NavGrid` stores cell heights and checks step limits in A*, BFS, direct
  segment queries, and AI steering. Scripted `MoveC`/`MoveCDir` `MoveTo`
  controllers use step-ignoring path and steering variants so cutscene
  movement stays usable.
- Door targeting, proximity checks, and key use choose the nearest present
  component of a multi-component door (for example `dhammer` with four
  leaves).

## Tests

- `tests/cases/core_data/collision_doors.rs`:
  - shape-0 walls, normal raised roof cells, valid low steps, long-step wall
    tunneling, and shape-9 pier walkability;
  - `NavGrid` height inheritance and roof-step rejection;
  - `.col` static walls, closed/locked/open door movement, ground-order
    presentation placement, interpolation order, and shortest-wrap angles.
- `tests/cases/real_data/collision_doors_real_data.rs` (ignored, requires
  `SOULBRINGER_GAME_DIR`):
  - `eriv` `dhammer` has four `smithdr.ob` components at the real ground
    positions, matching colliders and visual state;
  - `dallis` uses `door1.ob` at `(15491, 3340, 384)`;
  - the closed smithy leaf blocks the doorway and `IDoorOpen` clears it;
  - smithy walls and roof cells block access while the pier stays walkable.
- Existing door/combat tests were updated to the serialized
  `(x, height, y)` fixture order.

## Limitations

- `.col` polygon padding is approximate. `.col` circles use the largest
  horizontal scale for collision radius.
- Door blocking uses the `.col` leaf rectangle and the fallback center circle.
  It does not solve full sliding contact response for every rotated corner.
- Door collision threshold is `closed_ratio > 0.05`. Transitional doors may
  block slightly after they are almost open.
- `MAX_ACTOR_STEP_HEIGHT = 256` allows one-cell natural terrain rises. Higher
  jumps such as the `eriv` smithy wall/roof (`~512` units) are rejected.
