# Combat targeting and shared hit geometry (P8.3.1 / issue #69)

Status: implemented in `src/combat/spatial.rs`, `src/session/ai_combat.rs`,
`src/session/mod.rs`, `src/app/input.rs`, `src/app/window.rs`, and
`src/app/terrain.rs`. Synthetic coverage lives in `tests/combat_targeting.rs`
and `src/combat/spatial.rs`. No original game file was modified, and the
original game was not launched.

## 1. Target selection state and controls

`GameSession` owns a transient `CombatTargetState` (`selected: Option<CharacterId>`).
The state is not saved and is not part of `GameSnapshot`, so replay and
persistent snapshot output stay unchanged. Map load and save load clear it.

Session API (`src/session/ai_combat.rs`, re-exported from `src/session`):

- `combat_target()` returns the alive selected character id.
- `combat_target_info()` returns `CombatTargetInfo` with name, HP, position,
  distance, range state, line-of-sight state, and arc state.
- `target_select(name)` and `target_select_id(id)` select a living non-player
  character. Dead, missing, and player targets return explicit outcomes.
- `target_nearest()` selects the nearest living non-player character.
  Tie-break is distance then character id.
- `target_next()`, `target_left()`, `target_right()`, and `target_cycle(delta)`
  cycle in angular order around the player. With no current target,
  left/right selects the nearest living enemy.
- `target_cancel()` clears the target.
- `character_at_world_point(point, max_distance)` supports pointer hit tests
  with distance then id tie-break.
- `player_attack_current()` attacks the selected target, or auto-selects the
  nearest living character within reach when no target is selected.
  `player_attack_nearest()` is an alias. `player_attack(name)` attacks an
  explicit name.

Manual keys and policies (`src/app/input.rs` and `src/app/window.rs`):

- `TargetArrowPolicy::DEFAULT` is `TargetArrowPolicy::ShortcutTable`
  (page 12: Up cancels, Down selects nearest, Left/Right cycle). The manual
  quick-start route also says to press Down Arrow to target the first brigand.
- `BindingMap::original()` keeps target arrows unbound so existing callers and
  tests remain compatible. The window applies `TargetArrowPolicy::DEFAULT` at
  startup with `apply_target_arrow_policy`.
- Arrow keys route to target commands when a target is selected, the player
  has a busy combat slot, or a living enemy is within `TARGET_CONTEXT_RANGE`
  (1200 world units). Otherwise arrow keys keep moving the player.
- Pointer hover projects living non-player characters and highlights the
  nearest character inside `TARGET_SCREEN_RADIUS`. A left click selects the
  hovered character and starts an attack.
- The window draws a red corner bracket around the selected target and a gold
  bracket around the hovered target during normal gameplay. Both brackets and
  the world-target selection marker are suppressed while cutscenes, dialogue,
  `PlayerControl off`, or scripted player control lock presentation, and
  return when normal gameplay resumes. The status line shows the target name,
  HP, and range or blocker state.

## 2. Unified melee range, arc, and line of sight

Evidence:

- The AI attack controller uses `AiConfig::attack_range = 70.0` and emits that
  value in `ai::AttackRequest::range`.
- `ATTACK_WRAPPER_ATTACK_DISTANCE = 1200.0` is the outer wrapper field `+0x10`
  from `FUN_1002b550`. The wrapper destroys the inner controller when actor
  distance is less than 1200, so it is an approach/cooldown exit threshold,
  not melee hit reach.
- The old player constant reused `ATTACK_WRAPPER_ATTACK_DISTANCE`, which
  allowed hits at 1200 units while AI hits used 70 units.

`src/combat/spatial.rs` now exports one shared reach constant:

- `MELEE_ATTACK_REACH = 70.0` is used by `PLAYER_ATTACK_RANGE` and compared
  with the AI request range.
- `melee_contact_reach(reach)` adds `MELEE_CONTACT_REACH_MARGIN = 40.0`
  (`2 * CHARACTER_COLLISION_RADIUS + 8`) so melee acceptance uses up to `110`
  center units (#124). Whole-step movement rejection can leave the player
  `80` units away walking or up to `104` units running; the margin covers those
  collision residues without approaching the `1200` wrapper distance. Player
  selection, target HUD in-range state, legacy attacks, and action-profile
  melee validation use the same helper; ranged profiles use their decoded
  range unchanged.
- `MELEE_ATTACK_HALF_ARC = PI / 3` gives a 120-degree total swing cone.
- `check_attack_range_and_arc` checks world-space distance and facing arc.
- `line_of_sight_clear` uses `ai::direct_segment_hit` with `CollisionProxy`
  narrow-phase box and circle shapes.
- `check_attack_geometry` combines range, arc, and line of sight.

Hover/click hostility now also treats actors with attack-on-sight, provoked,
damaged, engaging, or attacking AI state as attackable (`character_is_attackable`),
not only `Alignment::Bad` or the current selected target.

Player attacks check current player facing, range, and line of sight before
they start a combat slot or apply damage. A miss returns `TargetOutOfRange`,
`TargetOutOfArc`, or `TargetOutOfLineOfSight`. The target takes no damage and
the player does not enter cooldown. On a valid attack the player turns toward
the target before installing the attack controller.

AI attack requests (`forward_ai_attack_request`) use the request facing, range,
and target position with the same shared checks. A blocked, out-of-range, or
out-of-arc request applies no hit.

## 3. Collision blockers for movement and attacks

`GameSession::combat_blockers` builds deterministic proxies near the tested
segment. Proxy ids start at 1, and id 0 is reserved for the acting character.

- Map cells: cells that fail `WorldMap::walkable_for_actor` near the segment
  bounding box become AABB proxies. Shape-9 pier ramp cells stay passable.
  Shape-0 `.spt` cells with `hcoll == 0` are solid wall/roof cells.
- Static `.dat` objects: sibling `.col` files with `CAN_COLLIDE` provide
  oriented rect, polygon, and circle blockers. `IS_DOOR` objects use live door
  state and pose instead.
- Characters: living characters other than the excluded attacker/target become
  circle proxies.
- Map objects: entity objects on the active level become circle proxies.
- Doors: non-`NotADoor` doors on the active level with `closed_ratio > 0.05`
  become proxies along their interpolated `.col` leaf, or a 32-unit center
  fallback.
- Carts: `PresentationState::carts` positions become circle proxies.

`move_player` applies the walkability/step-height segment sweep and the shared
segment collision check with player-radius padding. Diagonal movement keeps the
existing X-only then Y-only wall slide order. Segment traversal checks every
supercover cell, so a long step cannot tunnel across a wall cell.

## 4. Missing or approximate data

- `.col` files are parsed in `src/world/col.rs` for `AXIS_RECTS`, `POLYS`,
  `CIRCLES`, and `CAN_COLLIDE`/`IS_DOOR` flags. Object blocking uses `.col`
  shapes with the placement transform; missing `.col` files leave the object
  non-colliding.
- Character collision extents are not decoded. Characters use a 16-unit
  fallback circle.
- The original per-class narrow-phase `+0x50` shape math and the melee swing
  cone are open (`ghidra/notes/gameplay-gaps.md` section 2.5.2). The shared
  helper uses AABB and circle shapes and a 120-degree cone.
- Door extents come from `.col` (`door1.col`, `smithdr.col`, `gate1.col`).
  A 32-unit center fallback is used when a `.col` shape is absent. Closed and
  locked doors use oriented leaf shapes.
- Cart extents and collision flags are not decoded. Carts use a 32-unit
  fallback circle at the `rtr.dat`/`MoveCart` position.
- Target-key context, screen-relative left/right ordering, and pointer hit
  shapes are approximations. The original executable target-key context rule
  is still open.

## 5. Tests

`tests/combat_targeting.rs` covers:

- explicit default target-arrow policy and preserved arrow movement bindings
- target select, nearest tie-break, left/right cycle, cancel, dead/unknown
  outcomes, and HUD target info
- range mismatch regression: a 418-unit target was inside the old 1200-unit
  heuristic but is outside the melee contact reach and stays unharmed
- exact-reach hit, blocked line-of-sight miss, and player arc miss
- adjacent contact-range behavior and full combat-loop coverage live in
  `tests/cases/core_data/combat_loop.rs` (#124)
- attack line of sight blocked by characters, objects, doors, and carts, plus
  open-door clearing
- movement blocked by characters, objects, closed doors, and carts, plus
  clearing when a door opens or a blocker despawns
- selected target overriding the nearest target and AI melee using the same
  line-of-sight rule
- deterministic target tie-break, cycle, attack outcome, RNG, and snapshot
- pointer hover helper with living-only filtering

Spatial unit tests in `src/combat/spatial.rs` cover range/arc and line-of-sight
helpers directly.
