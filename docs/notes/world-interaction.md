# World Interaction Notes (P8.5.1 / Issue #79)

Scope: deterministic world targeting, pickup/drop/examine, container
open/search/take/take-all/loot, door use, and key-to-door unlock. No renderer
pixel-parity work was done beyond a minimal selection marker.

## Session model

`src/session/interaction.rs` adds the world interaction layer.

### Targeting

- `WORLD_INTERACT_RANGE = 1200.0` raw 24.8 world units.
- `WorldTarget` variants: `Character`, `Object`, `WorldItem`, `Door`.
- `WorldTargetKind`: `Character`, `Object`, `Container`, `WorldItem`, `Door`.
- Candidate enumeration checks:
  - living non-player characters,
  - entity objects on the active map (top-level NWOBJ objects),
  - item-pool world items tagged to the active map and not referenced by a
    character inventory or another container,
  - doors on the active map with a populated component.
- Sorting key is exact integer squared X/Y distance, then kind priority
  (`Character`, `Door`, `Cart`, `Object`, `WorldItem`), then stable numeric ID.
- Carts with `rtr.dat`/`MoveCart` positions are `WorldTarget::Cart` candidates
  with their `cart<id>` name. See `docs/notes/traversal-wiring.md` for riding
  and map-transition wiring.
- `refresh_world_target()` stores the nearest target for rendering and tests;
  `world_target()` exposes it. `open_container()` exposes the currently
  searched container view. Both are transient and clear on map/save load.

### Actions and outcomes

- `interact_nearest_world()` and `interact_with_world_target(&target)` dispatch:
  - character talk (`interact_with`, posting `i<CHAR>`),
  - entity/object container search (`open_container_object`),
  - entity/object loose item pickup (`pickup_object`),
  - world item container search (`open_container_world_item`),
  - world item pickup (`pickup_world_item`),
  - door open/close/unlock (`interact_with_door`).
- `examine_nearest_world()`, `examine_world_target`, `examine_object`,
  `examine_world_item`, and `examine_inventory_item` return `Examined`
  outcomes and set the identified/examined flags where the model supports them.
- `drop_inventory_item`, `drop_first_inventory_item`, and `drop_item_id` remove
  an item from a character backpack/equipment and tag it to the active map at
  the character position as a world item-pool item.
- Containers use `ContainerRef` (`EntityObject` or `WorldItem`) and
  `ContainerView`/`ContainerItemView` snapshots. Methods:
  - `container_view`, `take_container_index`, `take_container_item`,
    `take_all_from_container`, and `loot_container`.
  - Entity container children are converted recursively to item-pool
    instances (containers keep child items) before entering the player
    backpack. World container children keep their pool instances.
- `WorldInteractionOutcome::message()` produces the window status line text.

### Doors and keys

- Door component triples use the serialized raw order `(x, height, y)` and
  ground order `(x, y, height)` via `DoorComponent::interpolated_position`.
- Interaction and key range checks use the present component nearest to the
  player. This handles multi-component doors such as the four-leaf `eriv`
  smithy door `dhammer`.
- Locked door interaction and `use_key_on_nearest_door()` find a matching key
  in the player backpack/equipment (`door.keys` from `AddDoorKey`/saved
  `DOORKEY` entries), then set the door open and emit `DoorTransition`.
- Closed and locked doors block movement and line of sight with their oriented
  `.col` leaf shape. Open doors do not block.
- `use_item` handles the `KeyDoorHook` path: using a key item from the player
  backpack unlocks and opens the nearest matching locked door in range.
- `unlock_door_with_key(door_id, key_object_id)` is the explicit backend API.
- See `docs/notes/collision-doors.md` for the collision and placement fix.

## Persistence

- Player inventory and dropped/contained item-pool instances are saved in the
  existing `s_main.sav` item and character sections.
- Door state and keys already persist through `s_main.sav` door records and
  `s_script.sav` `DOORKEY`.
- Removed NWOBJ entity objects (picked-up loose items, picked-up containers,
  and children taken from containers) are recorded in `s_live.json` as
  `LiveWorldState.removed_objects` (`map`, `name`, `item_type`, `x`, `y`, and
  optional direct `parent`). Empty world state is omitted, so untouched saves
  keep their previous sidecar layout and byte-identical three-file resave.
- On map load/save restore, session object spawning includes hidden NWOBJ
  placements (`EntityStore::spawn_all_map_objects`), then reapplies recorded
  removals. This makes ferryman-house `erfish`/`erstone` interactable without
  needing an unavailable script `Reveal`.

## Window controls

- `E` (`Interact`): unified nearest-target interaction, including cart
  boarding and leaving.
- `X` (`Examine`): examine nearest target.
- `G` (`TakeAll`): take all from the searched container.
- `Q` (`UseKey`): unlock nearest locked door with a held key.
- `B` (`Drop`): drop first backpack item.
- The follow scene and orthographic preview draw a small selection marker for
  `session.world_target()` in normal gameplay. The marker, hover/selection
  brackets, fallback character markers, and fallback door/cart markers are
  hidden while a cutscene, dialogue, `PlayerControl off`, or scripted player
  control owns presentation (`world_markers_visible_from_session`).
- Light-radius commands (`SetInsideLightRadius`, `SetOutsideLightRadius`,
  `RestoreInsideLightRadius`, `RestoreOutsideLightRadius`) update
  session/predicate state only and draw no overlay. Both `skip_cutscene` and
  `retry_after_game_over` clear `presentation.light_radii` so cutscene and
  game-over state does not leak.
- Replay refreshes the transient world target each tick like the windowed loop
  so follow-camera replay frames exercise the same marker visibility rules.

## Tests

- `tests/world_interaction.rs` non-ignored tests cover targeting tie-breaks,
  pickup/drop/examine, container search/take/take-all, door unlock through E,
  Q, and `use_item`, sidecar save/load persistence, and input bindings.
- Ignored real-data test
  `real_data_ferryman_house_search_fish_key_and_door_unlock` uses `eriv`:
  picks up `erfish`, searches `erstone` and takes one/take-all `big_stone`,
  awards `allis_key`, locks/unlocks `dallis`, and verifies persistence.

## Limitations / follow-ups

- Window container interaction is nearest-target status feedback; there is no
  container list screen or mouse-hover target selection.
- The selection marker is minimal and not part of pixel-parity work.
- Script-driven `Reveal`/`DeleteObjectsInWorldWithID` state changes are not
  recorded in the interaction sidecar; only player interaction removals are.
- Hidden NWOBJ placements are spawned eagerly as session objects; gameplay
  reveal timing is not changed in the entity module itself.
