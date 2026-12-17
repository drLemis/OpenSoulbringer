# Entity module implementation (Phase 4.2)

Status: Phase 4.2 implementation. Source: `src/entity/**`, `tests/entity.rs`,
`tests/entity_save.rs`. The module does not write files and does not depend on
`crate::world` or `crate::session`.

Evidence labels for behavior:

- **Verified**: follows `ghidra/notes/entities.md`, `ghidra/notes/world-load.md`,
  `docs/notes/save.md`, or the retail `s_main.sav` P record.
- **Simplified**: a deliberate model boundary for later phases.
- **Open**: the original behavior is not resolved.

## 1. Files and module layout

| File | Contents |
|---|---|
| `src/entity/mod.rs` | Public re-exports and module summary |
| `src/entity/ids.rs` | `CharacterId`, `ObjectId`, `DoorId`, `EntityRef`, `WorldPosition`, `PlacementKey`, `CellKey` |
| `src/entity/error.rs` | `EntityError` and `Display` |
| `src/entity/bytes.rs` | Little-endian raw record helpers (private) |
| `src/entity/character.rs` | Character, definition, pending template, spawn, actor/AI state |
| `src/entity/object.rs` | Object, object spawn, placements, `NWOBJ` placement conversion |
| `src/entity/door.rs` | Door, component slot, state enum, transitions |
| `src/entity/context.rs` | `EntityContext`, `NamedPosition`, `EntityMessage` |
| `src/entity/store.rs` | `EntityStore`, spawn/lookup/despawn, cells, tick, save index |
| `src/entity/snapshot.rs` | Read-only snapshot types and stable builders |
| `src/entity/script.rs` | `handle_command`, `handle_predicate`, value adapter, command results |
| `src/entity/save.rs` | Save record types, `SaveIndex`, record size constants |

## 2. Public API

### 2.1 Identifiers and coordinates

- `CharacterId(pub u32)`, `ObjectId(pub u32)`, `DoorId(pub u32)` are monotonic
  session IDs. They start at `1` and are never reused after despawn. **Verified
  model choice.**
- `EntityRef` is `Character`, `Object`, or `Door`. `EntityKind` is its tag.
- `WorldPosition { x: u16, y: u16, z: i32 }` stores X/Y in raw 24.8 fixed-point
  units and Z in integer world units. `x >> 8` and `y >> 8` give tile
  coordinates. **Verified.**
- `PlacementKey { layer: u8, index: u16 }` is the `(layer, index)` object
  identity. Layers are `0..8`. **Verified.**
- `CellKey` stores a case-folded map tag and cell coordinates.

### 2.2 Character model

`Character` carries these fields:

- Identity and presentation: `id`, `script_id` (case-insensitive lookup),
  `profile`, `model_index`, `position`, `facing`, `actor_model`,
  `actor_handle`.
- Save fields: `hp`, `max_hp`, `secondary: [i16; 2]`, `ep`, `gold`, `flags`,
  `stats: [u16; 10]`, `unknown_3c`, `profile_floats: [f32; 25]`,
  `unknown_a8`, `raw_tail_b4: [u8; 0x4C]`, `inventory_capacity`,
  `raw_unknown_165: [u8; 15]`, `serial_id`.
- References: `backpack: [Option<ObjectId>; 25]`, `held: [Option<ObjectId>; 3]`,
  `extra_refs: [Option<ObjectId>; 19]`. All references use object IDs, not raw
  pointers.
- State: `alive`, `visible`, `mcap`, `ai: CharacterAiState`.
- `raw_record` template (`0x1D0` bytes) with a read-only `raw_bytes()` accessor.

`ActorModelState` models the `0x44`-byte actor record: unknown prefix, owner
index, scale, three bounds, profile name/count, template zero/one arrays,
random value, and word at `+0x40`. **Verified storage.**
`CharacterAiState` holds `behavior`, `frozen`, `can_be_hit`, `locked`,
`walk_mode`, `target`, `movement_target`, and `animation`. These are Phase 4.3
and 4.4 hooks. **Simplified.**

`Character` methods: `raw_bytes`, `is_dead`, `is_alive`, `set_hp`, `heal`,
`find_free_backpack_slot`, `references_object`, `clear_object_refs`,
`clear_ai_target`, `extra_save_block`, `save_body`, `save_record`, `stat`,
`raw_u16`, `raw_u32`.

`CharacterDefinition { script_id, profile, model_index, profile_data,
default_max_hp, default_hp, default_ep, default_flags }` is the `AddCharacter`
definition node. `CharacterSpawn` builds an active character. `PendingCharacter`
is the template that `PlaceC` consumes when no active character has the name.
**Simplified.**

### 2.3 Object and placement model

`Object` carries:

- Identity/type: `id`, `name` (`+0x18`), `item_type`, `map` (`+0x38`).
- Coordinates: `x` (`+0x00`), `z` (`+0x02`), `y` (`+0x04`), `unknown_06`.
- Definition and placement: `definition_index` (`+0x08`), `orientation`
  (`+0x0C`), `placement_value` (`+0x0E`), `placement: Option<PlacementKey>`
  (`+0x10`, `+0x12`).
- Cell chain: `cell_next: Option<ObjectId>` (`+0x14`).
- Group/flags/quantity: `sub_slot` (`+0x48`), `flags` (`+0x49`; bit 0 active,
  bit 1 identified), `stack_count` (`+0x4A`).
- Container: `children: [Option<ObjectId>; 25]` (`+0x4C`),
  `child_slot_count` (`+0xB0`), `raw_tail_b1: [u8; 15]`.
- `raw_record` template (`0xC0` bytes) with `raw_bytes()`.

`PlacementTable` has 8 layers. `register_placement` appends a `PlacementDef` and
returns its key. `find_by_name` scans layers `0..8` and then indices in order
with case-insensitive comparison. `PlacementDef { name, item_type, value,
orientation, flags }` maps placement fields `+0x00`, `+0x44`, `+0x6C`, and
`+0x70`. **Verified.**

`ObjectPlacementDef` is one top-level `NWOBJ.DAT` placement with runtime
`visible` (`+0x24`) and `placed` (`+0x28`) flags, `z_offset` (field 6), initial
visibility (field 7), chance, and child templates. `from_nwobj` converts
`crate::data::nwobj::WorldObject`. **Verified field mapping.**

`ObjectSpawn` builds an object. `Object` methods include `raw_bytes`,
`is_identified`, `cell_key`, `child_ids`, `find_free_child_slot`,
`references_child`, `clear_child_refs`, `save_body`, `save_record`, `clamp_z`,
and `raw_u32`.

### 2.4 Door model

`Door` carries `id`, `name` (`+0x94`), `map` (`+0xBD`), `component_count`
(`+0x90`), `components: [DoorComponent; 4]`, `state` (`+0x91`), `flags`
(`+0x92`), `speed` (`+0xB4`), `closed_ratio` (`+0xB8`), `keys`, and a raw
`0xE0` template.

`DoorState` has `Open` (`0`), `Closed` (`1`), `Locked` (`2`), `Closing` (`4`),
`Opening` (`8`), and `Locking` (`0x10`). **Verified state bytes.**
Helper methods: `from_raw`, `raw`, `is_open_predicate` (`0` or `8`),
`is_transitional` (`4`, `8`, or `0x10`), `is_still`, `final_state`.

`DoorComponent` stores `object_index`, closed and open 24.8 raw position triples,
and two angles. Helpers return floating world positions and presence.

`Door` operations:

| Operation | State | Closed ratio |
|---|---|---|
| `open_direct` | `Open` | `0.0` |
| `close_direct` | `Closed` | `1.0` |
| `lock_direct` | `Locked` | `1.0` |
| `open_remote` | `Opening` | unchanged |
| `close_remote` | `Closing` | unchanged |
| `lock_remote` | `Locking` | unchanged |

`tick_transition` moves `closed_ratio` toward `0.0` or `1.0` by `speed` each
tick. A speed of zero or less snaps to the target in one tick. **Simplified
cadence:** the exact update loop inside `0x5EDBD4` is open. The state byte
semantics are verified.

`DoorSpawn` builds a door. `Door` save helpers are `save_body` and
`save_record`.

### 2.5 `EntityStore`

`EntityStore` owns characters, definitions, pending templates, objects, doors,
placements, object placements, cell-chain heads, ID counters, serial counter,
and the tick counter. All maps are ordered maps, so iteration is stable.

Spawn and lookup:

- `spawn_character`, `spawn_character_from_definition`, `define_character`,
  `clear_char_list`, `definition`, `definitions`.
- `add_pending_character`, `pending_character`, `pending_character_count`,
  `remove_pending_character`.
- `spawn_object`, `attach_child`, `add_to_backpack`, `add_object_placement`,
  `spawn_visible_map_objects`, `register_placement`.
- `add_door`.
- `character`, `character_mut`, `character_by_name`, `character_by_name_mut`,
  `find_character_by_name`, `find_character`, `characters`, `character_count`.
- `object`, `object_mut`, `objects_named`, `objects_with_placement`, `objects`,
  `object_count`, `placements`, `object_placements`, `cell_head`, `cell_objects`.
- `door`, `door_mut`, `doors_named`, `door_by_map_name`,
  `door_by_map_name_mut`, `door_by_name`, `doors`, `door_count`.

Missing IDs return `EntityError::CharacterNotFound`, `ObjectNotFound`,
`DoorNotFound`, or `DoorNameNotFound`. Duplicate character names, definitions,
pending templates, and `(map, name)` door pairs return typed errors. A failed
spawn does not consume an ID.

Despawn:

- `despawn_character` removes the character, clears its name index, and clears
  AI targets that point to it.
- `despawn_object` removes the object and all child objects recursively. It
  unlinks each object from its cell chain and clears references in all
  characters and remaining containers.
- `despawn_door` removes the door and its name indexes.
- `despawn(EntityRef)` dispatches by kind.

Lookups after despawn return a typed error. **Verified cleanup behavior.**

Deterministic tick:

- `tick()` increments the tick counter, visits characters in ascending ID
  order, visits objects in ascending ID order, and advances doors in ascending
  ID order.
- `EntityTickReport` reports the tick, visited counts, and completed door
  transitions (`DoorTransition`).
- `advance_ticks(count)` calls `tick()` repeatedly.

Save support:

- `save_index()` builds `SaveIndex` with object and character record indices in
  ascending ID order.
- `save_data()` returns `EntitySaveData { characters, objects, doors,
  cell_heads }` without writing files.

### 2.6 Context and messages

`EntityContext` is the small trait that decouples the entity module from
`crate::world`. Default methods return `None`, `false`, or ignore the message.

- `current_map()` returns the active level name.
- `find_position(name)` returns a `NamedPosition` by case-insensitive name.
- `point_in_area(area, x, y)` tests inclusive area rectangles by
  case-insensitive area name.
- `cart_position(cart_id)` returns cart world coordinates.
- `terrain_height(x, y)` returns integer world height.
- `script_flag_value(name)` returns a CFlags value for `HPLESSTHAN-`.
- `message(EntityMessage)` receives notifications.

`NamedPosition` has `x`, `y`, `angle`, `size_a`, `size_b`, and `linked_id`.
`center()` returns `x + size_a / 2`, `y + size_b / 2`. **Verified spawn-center
rule.**

`EntityMessage` variants: `ItemAwarded`, `ObjectsDeleted`, `ObjectsRevealed`,
`CharacterPlaced`, `CharacterRemoved`, and `DoorChanged`.

`impl EntityContext for ()` exists for tests and commands that need no world.

### 2.7 Snapshots

Types: `CharacterSnapshot`, `ObjectSnapshot`, `DoorSnapshot`,
`EntitySnapshot`, `EntityStoreSnapshot`, `CellHeadSnapshot`.

- `EntityStore::snapshot()` returns `EntityStoreSnapshot`.
- `characters`, `objects`, and `doors` are sorted by ascending ID.
- `entities` contains characters, then objects, then doors, each in ID order.
- `definitions` and `pending_characters` are in case-folded order.
- `object_placements` is in registration order.
- `cell_heads` is in `(map, cell_x, cell_y)` order.
- `CharacterSnapshot` and `DoorSnapshot` expose predicate helpers and raw body
  bytes. `ObjectSnapshot` exposes child helpers and raw body bytes.

### 2.8 Errors

`EntityError` covers missing entities, unknown placement/position/definition,
duplicate IDs/names/doors, invalid placement layers, invalid component/child
counts, invalid record data, full backpack/container, dead character target,
wrong argument count, invalid argument, unsupported command, unsupported
predicate, malformed predicate, unknown reveal target, and ID exhaustion. All
errors implement `Display` and `std::error::Error`.

## 3. Script command mapping

Entry points:

- `EntityStore::handle_command(command, &[String], &mut dyn EntityContext)`
  returns `Result<CommandResult, EntityError>`.
- `EntityStore::handle_value_command(command, &[crate::script::Value], ...)`
  converts VM `Value` arguments and calls `handle_command`.
- `handles_command(name)` checks the lowercase `ENTITY_COMMANDS` list.
- Command names match case-insensitively.

| Command | Corpus arguments | Behavior |
|---|---|---|
| `AddCharacter` | `<script_id> <profile>` | Register definition. Duplicate returns error. |
| `ClearCharList` | none | Clear all character definitions. Pending templates stay. |
| `PlaceC` | `<char> <posid>` or `<char> <posid> mcap` | Resolve position center and angle. Move an active character, consume a pending template, or spawn from a definition. Emits `CharacterPlaced`. |
| `RemoveC` | `<char>` | Remove an active character, or remove a pending template. Missing returns `CharacterNameNotFound`. |
| `KillC` | `<char>` | Set HP to 0 and remove the active character. Emits `CharacterRemoved { killed: true }`. |
| `SetHP` | `<char> <hp>` | Require a living character. Write `i16` HP. Zero or negative HP marks the character dead. |
| `HealCharacter` | `<char>` | Require a living character. Set HP to maximum HP. |
| `Reveal` | `<item_type> <id>` | Mark matching object placements visible. Spawn visible, unplaced placements on the current map. Return error when no placement matches. |
| `DeleteObjectsInWorldWithID` | `<placement_id>` | Resolve the placement key. Remove matching active objects on the current map (all maps when no map is set). Emits `ObjectsDeleted`. |
| `DeleteObjectsInBackpackWithID` | `<char> <placement_id>` or `<char> <placement_id> <count>` | Scan backpack and child containers recursively. Without count, remove all matches. With count, subtract from stacks and remove empty stacks. |
| `AwardOb` | `<char> <placement_id> <name>` or `<char> <placement_id> <name> <count>` | If the placement is gold, add `count` to character gold. Otherwise create a backpack object with stack count `count`, placement key, orientation, scaled value, and flags. Emits `ItemAwarded`. |
| `IdentifyObject` | `<placement_id>` | Set flag bit 1 on all matching objects. |
| `IDoorOpen` / `RDoorOpen` | `<door>` | Direct open (`Open`, ratio `0`) or remote open (`Opening`). |
| `IDoorClosed` / `RDoorClosed` | `<door>` | Direct close (`Closed`, ratio `1`) or remote close (`Closing`). |
| `IDoorLocked` / `RDoorLocked` | `<door>` | Direct lock (`Locked`, ratio `1`) or remote lock (`Locking`). |
| `SetDoorSpeed` | `<door> <value>` | Set `speed = value * 0.0001`. |
| `SetDoorSpeedAll` | `<value>` | Set speed for all doors. |
| `AddDoorKey` | `<door> <key_id>` | Append a key ID to the door key list. |
| `NotADoor` | `<door>` or `<map> <door>` | Set door flag bit 0. |
| `MakeVisible` / `MakeInvisible` | `<char>` | Set `Character.visible`. |
| `FreezeC` / `UnFreezeC` | `<char>` | Set `Character.ai.frozen`. |
| `CanBeHit` / `CannotBeHit` | `<char>` | Set `Character.ai.can_be_hit`. |
| `Lock` / `UnLock` | `<char>` | Set `Character.ai.locked`. |
| `StopC` | `<char>` | Clear `movement_target` and set behavior to `Idle`. |
| `SetWalkType` | `<char> walk\|run` | Set `Character.ai.walk_mode`. |

Behavior notes:

- Wrong arity returns `WrongArgumentCount` with the expected range.
- Invalid numbers, zero `AwardOb` count, and unknown walk modes return
  `InvalidArgument`.
- Unknown or unimplemented commands return `UnsupportedCommand`, never a silent
  no-op.
- Door commands resolve a name by exact case-insensitive name match. When names
  repeat across maps, the current map selects the door. Without a current map,
  an ambiguous name returns `AmbiguousDoorName`.
- `Reveal` on an unknown target returns `UnknownRevealTarget`. A second
  `Reveal` for an already placed target returns an empty spawn list.
- `DeleteObjectsInWorldWithID` on a known placement with zero matches returns
  an empty result. An unknown placement returns `UnknownPlacement`.
- `DeleteObjectsInBackpackWithID` returns an error for a missing character or
  unknown placement. A count larger than the stack removes the whole stack.
- `AwardOb` creates one placeholder object with `stack_count = count`. It does
  not perform original multi-object stacking merges. **Simplified.**
- Gold detection uses placement `item_type == "gold"` or placement name
  `"gold"`. The original definition pair check is not present. **Simplified.**
- `PlaceC` uses `Position.center()` and `Position.angle`. Definition spawns
  use the definition default HP (synthetic default `100`). Pending templates
  keep their HP, stats, EP, gold, flags, and actor model. **Simplified.**
- `RemoveC` and `KillC` do not create a limbo archive and do not compact the
  original raw character array. They clear active-state references through the
  store despawn path. **Simplified.**
- `MoveC`, `MoveCDir`, `MakeHeld`, `LooseOb`, `Capture`, `Engage`, and other
  movement/combat/inventory commands are not handled here. **Open.**

## 4. Script predicate mapping

Entry point:
`EntityStore::handle_predicate(atom, &dyn EntityContext) -> Result<bool, EntityError>`.
`handles_predicate(atom)` checks the lowercase `ENTITY_PREDICATE_PREFIXES`
list. Unknown predicates return `UnsupportedPredicate`. Malformed argument
lists return `MalformedPredicate`.

| Predicate | Semantics |
|---|---|
| `POS-<char>-<object>` | True when the character exists, the object name resolves to a placement key, and the backpack or a recursive child container holds an object with that key. |
| `ISDEAD-<char>` | True when the character is absent or has `hp < 1` (or `alive == false`). |
| `DOOROPEN-<door>` | True only when the current-map door exists and state is `0` or `8`. |
| `DOORCLOSED-<door>` | True when the current-map door is absent or state is not `0` or `8`. |
| `DOORSTILL-<door>` | True when the current-map door is absent or state is not `4`, `8`, or `0x10`. |
| `INAREA-<char>-<area>` | True when the character exists and the context reports its X/Y inside the area. Hyphens stay in the area name. |
| `OBJINAREA-<object>-<area>` | Resolve the placement key. True when an active object with that key has map tag equal to the current map or `"new"` and its X/Y is inside the area. |
| `CARTINAREA-<cart#>-<area>` | Parse the cart number. True when the context returns a cart position inside the area. |
| `DISTFROM-<a>-<b>-<n>` | True when both characters exist and `sqrt(dx^2 + dy^2) * 32 <= n * 256`, with `dx = (ax >> 5) - (bx >> 5)` and `dy = (ay >> 5) - (by >> 5)`. |
| `ITHISLEVEL-<level>` / `THISLEVEL-<level>` | Case-insensitive compare with `context.current_map()`. |
| `ONMAP-<char>` | True when an active character with that name exists. |
| `HPLESSTHAN-<char>-<flag>` | True when the character exists and `hp < script_flag_value(flag)`. A missing flag reads as `0`. |

Door predicates resolve the door by current map and name, as in
`0x5F5AF4`. `DOORSTILL-` follows the verified state set `{4, 8, 16}`.
`DOOROPEN-` follows state set `{0, 8}`. `DOORCLOSED-` is the inverse of
`DOOROPEN-` for present doors.

## 5. Save-facing data

Record sizes and constants:

- `CHARACTER_RECORD_SIZE = 0x1D0`
- `ACTOR_MODEL_RECORD_SIZE = 0x44`
- `OBJECT_RECORD_SIZE = 0xC0`
- `DOOR_RECORD_SIZE = 0xE0`
- `BACKPACK_SLOT_COUNT = 25`, `CHILD_SLOT_COUNT = 25`,
  `HELD_SLOT_COUNT = 3`, `EXTRA_REF_COUNT = 19`,
  `DOOR_COMPONENT_SLOT_COUNT = 4`

### 5.1 Character P record

`Character::save_body(&SaveIndex)` starts from the raw `0x1D0` template and
patches every modeled field:

- `+0x00` `char[24]` script ID
- `+0x18` `u16[10]` stats, ending at `+0x2C`
- `+0x2C` `i16` HP, `+0x2E` `i16` maximum HP
- `+0x30` `i16[2]` secondary pair
- `+0x34` `u32` EP, `+0x38` `u32` flags, `+0x3C` unknown word
- `+0x40` `f32[25]` profile floats
- `+0xA4` `u32` gold, `+0xA8` unknown word
- `+0xB0` actor handle only when `actor_handle` is `Some`
- `+0xB4..+0x100` preserved unknown tail
- `+0x100[25]` backpack object indices or `-1`
- `+0x164` inventory slot count
- `+0x165..+0x174` preserved unknown bytes
- `+0x174[3]` held object indices or `-1`
- `+0x180[19]` extra object indices or `-1`
- `+0x1CC` serial ID

The stored `+0xAC` actor-model pointer stays as the raw template value. The
original game also saves this pointer raw and rebuilds the record on load.
**Verified.**

`Character::extra_save_block()` writes `u32 N`, `N` copies of the actor-model
`+0x38` array, the `+0x3C` random word, and the `+0x40` word.
`Character::save_record(&SaveIndex)` returns a `CharacterSaveRecord` with body,
array fields, and full `extra` bytes.

Correction to the note table: the retail save P record contains ten `u16`
stats from `+0x18` through `+0x2B`. Bytes `+0x28..+0x2B` are stat slots 8 and
9, not a separate padding block. The module models `stats: [u16; 10]` and does
not patch a separate `+0x28` field. Other unknown bytes stay in the raw
template.

### 5.2 Object I record

`Object::save_body(&SaveIndex)` starts from the raw `0xC0` template and
patches:

- `+0x00` `u16` X, `+0x02` `u16` Z, `+0x04` `u16` Y, `+0x06` unknown word
- `+0x08` `i32` definition index or `-1`
- `+0x0C` `u16` orientation, `+0x0E` `u16` placement value
- `+0x10` `u8` layer (`0xFF` when unplaced), `+0x12` `u16` placement index
- `+0x14` `i32` cell-next object index or `-1`
- `+0x18` `char[32]` name, `+0x38` `char[32]` map tag
- `+0x48` `u8` sub-slot, `+0x49` `u8` flags, `+0x4A` `u16` stack count
- `+0x4C[25]` child object indices or `-1`
- `+0xB0` `u8` child slot count
- `+0xB1..+0xC0` preserved unknown tail

### 5.3 Door D record

`Door::save_body()` starts from the raw `0xE0` template and patches the four
36-byte component slots, `+0x90` component count, `+0x91` state byte, `+0x92`
flags, `+0x94` name, `+0xB4` speed, `+0xB8` closed ratio, and `+0xBD` map name.
Bytes `+0x93`, `+0xBC`, and `+0xDD..+0xE0` stay from the raw template.

### 5.4 Record index rules

`SaveIndex` maps live IDs to zero-based indices in ascending ID order.
Null object references become `-1`. On load, `-1` becomes `None`, and an index
maps back to the entity ID. `EntitySaveData` contains the character records,
object records, door records, and cell-head entries with both live IDs and
object indices. Phase 4.7 builds the `IMID` grid from map dimensions and the
cell-head entries.

## 6. Verified and simplified behavior

Verified from code notes and retail data:

- Character record layout, pointer fields, variable P trailer, actor-model
  storage, `PlaceC` center formula, `SetHP` and `HealCharacter` behavior,
  `ISDEAD-` HP rule, `AddCharacter` definition list.
- Object record layout, placement identity, cell chain, child slot array,
  `Reveal` visibility/placed flags, NWOBJ Z offset and reveal flag, chance
  scaling, world delete behavior, `POS-` recursive scan.
- Door record layout, state bytes, remote transition states, speed scaling,
  closed ratio values, predicate state sets.
- Distance formula `DISTFROM-`, area rectangle membership contract, cart area
  query contract, level name comparison.

Simplified or open:

- Door update step count and exact timing inside `0x5EDBD4` are open. This
  module moves `closed_ratio` by `speed` per `tick()`.
- `RemoveC`/`KillC` do not keep a limbo layer or raw array compaction.
- `PlaceC` uses definitions and pending templates, not the original `0x278`
  template layout.
- Pending templates and character definitions use synthetic default stats when
  no explicit value is set.
- `AwardOb` creates one placeholder object or adds gold. Original notification
  and stacking helpers are represented by `EntityMessage`.
- `DeleteObjectsInBackpackWithID` with a count subtracts that quantity across
  matching stacks. The original helper decrements stack count and frees zero
  stacks. **Likely equivalent, count semantics inferred from the fourth token.**
- Character AI/hooks store simple state. Movement, animation, combat, and
  dialogue actions belong to later phases.
- Object cell chains include every active object keyed by its map tag and cell.
  Phase 4.7 selects the active map and builds `IMID`.
- Door commands prefer the current map when names repeat. This matches corpus
  use and avoids silent wrong-map changes.
- No original-data ignored tests were added because the in-progress
  `src/world` and `src/session` APIs were not used.

## 7. Integration notes for `GameSession`

1. Add an `EntityStore` field to `GameSession`.
2. Implement `EntityContext` on a small adapter that reads `WorldMap` for
   current map, named points, areas, cart positions, terrain height, and VM
   flags. Forward `message()` to a session message queue.
3. In the script host, check `handles_command(name)` and
   `handles_predicate(atom)`. Dispatch with `handle_value_command` or
   `handle_predicate`. Report `EntityError` as a VM error or a session log
   entry.
4. On startup, call `ClearCharList`, then `AddCharacter` for every definition.
   Register level placements and `NWOBJ` placements. On level load, call
   `spawn_visible_map_objects(map, &mut ctx)`.
5. Call `EntityStore::tick()` from `GameSession::tick()` and merge the tick
   report with later AI, combat, and timer updates.
6. Use `EntityStore::snapshot()` for renderer, scripts, AI, combat, inventory,
   and dialogue inputs. Use `save_data()` and `save_index()` for Phase 4.7.
7. On entity despawn, rely on store cleanup instead of manual reference fixes.
8. On level change, decide whether to keep all doors and definitions across
   maps. The store supports multiple maps in one instance.

## 8. Test results

Synthetic tests only. No original game data is needed.

- `tests/entity.rs`: 13 tests for spawn, lookup, lifecycle errors, duplicate
  names/doors, case-insensitive lookup, definitions, pending templates,
  `PlaceC` forms, HP/heal/kill/remove, actor hooks, despawn reference cleanup,
  door transitions and predicates, reveal, object delete, `AwardOb`, backpack
  delete, predicate formulas, snapshots, determinism, and NWOBJ conversion.
- `tests/entity_save.rs`: 5 tests for character/object/door save conversion,
  pointer index rules, extra P blocks, raw template preservation, invalid
  spawns, and component counts.
- `cargo test entity`: 18 passed, 0 failed.
- `cargo test`: 229 passed, 0 failed, 11 ignored (original-data tests from other
  modules).
- `rustfmt --edition 2024` was applied to all `src/entity/*.rs`,
  `tests/entity.rs`, and `tests/entity_save.rs`. `cargo fmt --check` reports
  diffs only in concurrently edited files outside this module (`src/save/**`).
