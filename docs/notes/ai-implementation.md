# AI module implementation (Phase 4.3)

Status: Phase 4.3 implementation in `src/ai/**` with default-run tests in
`tests/ai_engine.rs`, `tests/ai_nav.rs`, and `tests/ai_script.rs`. The module
does not depend on `crate::entity`, `crate::session`, `crate::world`,
`crate::script`, or `crate::combat`; it defines plain data types and hooks so
the main agent can integrate it without touching evolving modules.

References:

- `ghidra/notes/ai-combat.md` for `ai.dll` interface, tick, map setup,
  controller stack, script dispatch, and combat hook evidence.
- `ghidra/notes/world-load.md` for world coordinates, surface categories,
  `hcoll.dat`/`invis.dat`, and `pathfind.tyy`/`pathfind.tyz` ownership.
- `docs/notes/map-format.md` for the partial `pathfind.tyy`/`pathfind.tyz`
  layout.
- `ghidra/notes/entities.md` for character fields (`char+0xac`, `char+0xb0`),
  actor record (`0x1e0` bytes), and script command handlers.
- `data/script/*.s` and `src/script/commands.rs` for script command shapes.

## 1. Files and module layout

| File | Responsibility |
|---|---|
| `src/ai/mod.rs` | Public docs and re-exports |
| `src/ai/geometry.rs` | `WorldPoint`/`Vec2`, `GridCoord`, `WorldRect`, angle helpers; 256-unit cell math |
| `src/ai/error.rs` | `AiError` with command, predicate, nav, and pathfind variants |
| `src/ai/actor.rs` | `ActorId`, `CharacterRef`, `ActorKind`, `WalkMode`, `AiActor`, `ActorSpawn`, controller-stack helpers |
| `src/ai/controller.rs` | `Controller`, `ControllerKind`, `ControllerLabel`, `MovementState`, engage/wander/follow/attack/move/look-at states and `AttackStyle` |
| `src/ai/engine.rs` | `AiConfig`, `SubstepPlan`, `plan_substeps`, `AiClock`, `AiRng`, `AttackRequest`, `CombatRequestHook`, `AiEngine` tick/actor loop/hooks |
| `src/ai/nav.rs` | `AiSurface`, `AiMapSource`, `NavCell`, `NavGrid`, `Path`, `PathProvider`, `PathError`, deterministic A*/BFS |
| `src/ai/pathfind.rs` | `PathfindTyy`, `PathfindTyz`, header validation, opaque middle/tail preservation, file read helpers |
| `src/ai/script.rs` | `ScriptWorld`, `NamedPositions`, `CommandOutcome`, command handler, predicates |
| `src/ai/snapshot.rs` | `AiSnapshot`, `ActorSnapshot`, `ControllerStackSnapshot` |

## 2. Public API summary

### 2.1 Engine and configuration (`ai::engine`, re-exported from `ai`)

- `AiConfig` fields:
  - `seed: u64` (deterministic wander PRNG), `forced_dt: Option<f32>`
    (`DAT_10085b4c`/`DAT_10085b50` debug override).
  - `context_0x24: f32` (default `24.0`; approximation of the open
    `context+0x24` field), `max_outer_substeps: u32` (`16`),
    `max_inner_substeps: u32` (`64`).
  - `walk_speed: f32 = 480.0`, `run_speed: f32 = 600.0`,
    `scripted_walk_speed: f32 = 2000.0`, `scripted_run_speed: f32 = 2500.0`,
    `speed_scale: f32 = 1.0` (source speed factors
    `0x1007d974`/`0x1007d978` are `2000`/`2500`; issue #112 calibrated ambient
    controllers by `0.24` to `480`/`600` units/s = `48`/`60` units per 100 ms
    tick, while issue #122 keeps scripted `MoveC`/`MoveCDir` at the source
    `2000`/`2500` units/s = `200`/`250` units per tick;
    `[DAT_100a5c00+0x1c]` remains modeled as `speed_scale`).
  - `arrival_radius: f32 = 70.0` (`0x42700000` observed in controller
    update), `default_engage_radius: f32 = 500.0`,
    `default_follow_distance: f32 = 500.0` (`AI+0x144` passes `500.0f`),
    `default_wander_radius: f32 = 512.0` (2 tiles), `wander_pause_seconds = 0.5`.
  - `attack_windup_seconds = 0.4`, `attack_cooldown_seconds = 1.2`,
    `static_attack_cooldown_seconds = 2.5` (attack setup stores 1200 ms and
    2500 ms constants), `attack_range = 70.0`, `sight_range = 1500.0`,
    `path_replan_distance = 64.0`.
- `plan_substeps(dt, context_0x24, max_outer_substeps, max_inner_substeps)
  -> SubstepPlan { outer_substeps, outer_step, inner_substeps, inner_step }`.
- `AiClock` fields: `total_time: f64` (`context+0x10` double timer),
  `total_simulation_time: f64`, `frame_index: u64`, `last_frame_dt: f32`,
  `last_outer_step`, `last_inner_step`, `last_outer_substeps`,
  `last_inner_substeps`, `total_outer_substeps`, `total_inner_substeps`,
  `last_update_order: Vec<ActorId>`.
- `AiRng`: splitmix64; `new(seed)`, `state()`, `set_state()`, `next_u64()`.
- `AiEngine`:
  - Lifecycle/config: `new(config)`, `with_default_config()`,
    `from_map_source(config, &dyn AiMapSource)`, `config()`,
    `config_mut()`, `clock()`, `rng_state()`, `set_nav_grid(NavGrid)`,
    `set_path_provider(Box<dyn PathProvider>)`, `clear_nav()`, `nav()`.
  - Actors: `spawn_actor(ActorSpawn) -> Result<ActorId, AiError>`,
    `restore_actor(ActorId, ActorSpawn)`, `remove_actor(ActorId)`,
    `actor_count()`, `actors()` (ascending `ActorId`),
    `actor(id)`, `actor_mut(id)`, `actor_required(id)`,
    `actor_required_mut(id)`, `find_actor_by_name(&str)`,
    `actor_by_name(&str)` (case-insensitive linear scan).
  - Controllers: `push_controller` (new active, previous suspended behind),
    `schedule_controller` (append after the existing execution order),
    `replace_controller` (clear + single active), `pop_controller`
    (`AI+0x1cc`), `clear_controllers`.
  - Events/hooks: `set_target(id, Option<ActorId>)`,
    `notify_provoked(id, source)`, `set_busy_guard(id, bool)`,
    `notify_damaged(id, amount)`, `notify_death(id, code)`,
    `set_combat_hook(Box<dyn CombatRequestHook>)`,
    `attack_requests()`, `take_attack_requests()`,
    `clear_attack_requests()`.
  - Save passthrough: `save_passthrough()`, `set_save_passthrough(Vec<u8>)`.
  - Tick/snapshot: `tick(dt)`, `run_frames(dt, frames)`, `snapshot()`.
- `AttackRequest` fields: `attacker: ActorId`, `character: CharacterRef`,
  `actor_kind: ActorKind`, `style: AttackStyle`, `target: Option<ActorId>`,
  `target_point: Option<WorldPoint>`, `origin: WorldPoint`, `facing: f32`,
  `range: f32`, `swing_index: u32`, `frame: u64`.
- `CombatRequestHook::on_attack_request(&mut self, &AttackRequest)`;
  `()` implements a no-op hook. Requests are also queued and drained with
  `take_attack_requests()`.

### 2.2 Actors (`ai::actor`)

- `ActorId(pub u32)` monotonic handle starting at `1` (the original uses heap
  pointers; a monotonic ID is replay-friendly).
- `CharacterRef(pub u32)` opaque reference to the entity character record.
- `ActorKind(pub u32)` preserves `actor+0x13c` / `AI+0x25c`; constants
  `NORMAL = 0`, `SCRIPT_FX = 2`, `COMBAT_CALLBACK = 4`, with
  `is_combat_callback()` and `is_script_fx()`.
- `WalkMode::{Walk, Run, Other(u32)}` with `parse("walk"|"run")`.
- `ActorAnimation { pose: Option<String>, hurt_requested: bool, hurt_code: u8 }`.
- `AiActor` fields: `id`, `character`, `script_name`, `kind`, `position`,
  `facing`, `velocity`, `alive`, `frozen`, `can_be_hit`, `locked`,
  `busy_guard`, `provoked`, `damaged`, `walk_mode`, `flags: u32`,
  `tags: BTreeSet<String>`, `target: Option<ActorId>`, `animation`,
  `controllers: Vec<Controller>`.
- `AiActor` methods: `is_idle()` (`controllers.is_empty()`, matching
  `AI+0x1c8`/`0x100083d0`), `active_controller()`, `active_label()`,
  `push_controller`, `schedule_controller`, `replace_controller`,
  `pop_controller`, `clear_controllers`, `in_combat()` (approximation:
  `provoked` or active Attack/Engage), `face_point`, `set_tag`, `has_tag`,
  `clear_tag`.
- `ActorSpawn::new(character, script_name, position)` plus builder helpers
  `with_facing`, `with_kind`, `with_walk_mode`, `with_flags`, `with_tag`.

### 2.3 Controllers (`ai::controller`)

`Controller { kind: ControllerKind, created_frame: u64, elapsed: f32 }`.
The stack is execution-ordered: `controllers[0]` is active. `push` inserts at
index 0 (previous active stays suspended at index 1 and resumes when the front
controller completes). `schedule` appends at the end so it runs after the
current sequence. Empty stack is idle.

`ControllerKind`:

- `Idle`: implicit idle marker; an explicitly pushed Idle controller completes
  on the next tick.
- `Engage(EngageController)`: `EngageTarget::{Actor { actor, last_known },
  Point}`, `radius`, `face_on_arrival`, `movement`.
- `Wander(WanderController)`: `home`, `bounds: WorldRect`, `restricted`,
  `return_home`, `pause_seconds`, `attack_on_sight`,
  `attack_if_provoked_only`, `phase: WanderPhase::{MovingToTarget,
  WaitingAtTarget, ReturningHome, WaitingAtHome, Blocked}`, `cycle`,
  `destination`, `wait_remaining`, `movement`.
- `Follow(FollowController)`: `target: ActorId`, `stop_distance`, `movement`.
- `Attack(AttackController)`: `style: AttackStyle`, `target`,
  `if_provoked_only`, `phase: AttackPhase::{Approach, Windup, Recover}`,
  `timer`, `swing_index`, `movement`.
- `MoveTo(MoveToController)`: `destination`, `mode: Option<String>`,
  `force_run: Option<bool>`, `movement`.
- `LookAt(LookAtController)`: `target: LookAtTarget::{Actor, Point}`,
  `follow: bool`, `turn: bool`.

`AttackStyle` variants: `AttackDemo`, `AttackDemo2`, `StaticAttack`,
`MeleeAttack`, `StaticMeleeAttack`, `MeleeAttackBlands`,
`StaticMeleeAttackBlands`; helpers `script_name()`, `is_static()`, `loops()`.
`ControllerLabel` is `{Idle, Engage, Wander, Follow, Attack, MoveTo, LookAt}`.
`MovementState { path, goal, next_waypoint, path_failed }` with `reset()` and
`path()`.

### 2.4 Navigation and pathfind files (`ai::nav`, `ai::pathfind`)

- `AiSurface { category, param_a, param_b }`; `AiSurface::new` clamps category
  to `0..=9` and parameters to `>= 2`. Constants `PASSABLE_FLAT` (9,2,2) and
  `HARD_COLLISION_FLAT` (0,2,2).
- `AiMapSource` trait: `width()`, `height()`, `surface_at(x, y)`,
  `passable_at(x, y)`.
- `NavGrid`: `from_cells`, `from_walkable`, `from_walkable_fn`,
  `from_map_source(&dyn AiMapSource)`, `from_hcoll_invis(width, height,
  hcoll, Option<&[[u8;4]]>)`; accessors `width`, `height`, `cell_count`,
  `in_bounds`, `cell`, `cell_at`, `surface_at`, `surface_at_coord`,
  `walkable`, `walkable_coord`, `walkable_count`, `nearest_walkable`;
  `find_path_astar`, `find_path_bfs`; implements `PathProvider`.
- `Path { cells: Vec<GridCoord>, waypoints: Vec<WorldPoint> }`. `cells`
  includes start and goal cells; `waypoints` contains cell centers for
  `cells[1..]` (start center omitted).
- `PathProvider` trait: required `find_path(&WorldPoint, &WorldPoint) ->
  Result<Path, PathError>`; optional `is_walkable_cell`,
  `nearest_walkable_cell`, `grid_bounds`. `DirectPathProvider` is a small
  open-grid helper.
- `PathError`: `InvalidGrid`, `InvalidCoordinate`, `OutOfBounds { end }`,
  `BlockedCell { end, cell }`, `Unreachable { from, to }`; `PathEnd::{Start,
  Goal}`.
- `PathfindTyy::parse(&[u8])` / `read(&Path)`: validates 20-byte header
  `(a, b, c, W-1, H-1)`, checks overflow and `>= 20 + 4*W*H` length,
  preserves `middle` bytes (from offset 20 to the trailing grid), and exposes
  `grid: Vec<u32>` (last `4*W*H` bytes, row-major). Helpers `grid_value`,
  `grid_row`, `middle_len`, `total_len`.
- `PathfindTyz::parse` / `read`: validates 8-byte header `(first, second)`
  and preserves `data` bytes after the header. `PathfindError::{Io,
  TruncatedHeader, InvalidHeader, TruncatedGrid, SizeOverflow}`.

### 2.5 Script handler and predicates (`ai::script`)

- `ScriptWorld` trait: `resolve_position(&str) -> Option<WorldPoint>` with
  `()` empty impl. `NamedPositions` is a case-insensitive `BTreeMap` helper
  with `insert`, `with`, `get`, `len`, `is_empty`.
- `CommandOutcome::{Applied, Rejected(CommandRejectReason)}`;
  `CommandRejectReason::{BusyGuard, ActorDead}`.
- Free functions `handle_script_command(engine, command, args, &world)`,
  `handle_script_command_without_world`, `handle_script_predicate`,
  `is_ai_command`, `is_ai_predicate`. Equivalent methods exist on
  `AiEngine` (`handle_script_command`, `handle_script_predicate`).
- `args` excludes the command name and starts with the actor name.
- Error behavior: `UnsupportedCommand { command, reason }` for known but
  unmodeled AI commands, `UnknownCommand` for non-AI names,
  `InvalidCommandArguments` for bad counts/numbers/modes,
  `UnknownActorName`/`UnknownTargetName`/`UnknownPosition` for lookup
  failures, `UnknownPredicate` for unknown predicate prefixes.

### 2.6 Snapshots (`ai::snapshot`)

- `ActorSnapshot` mirrors all actor fields plus `controllers` (execution order,
  index 0 active), `active_controller: ControllerLabel`, `idle`,
  `in_combat`, `tags: Vec<String>` (sorted), animation, target, flags.
- `AiSnapshot { clock: AiClock, rng_state, next_actor_id, actors:
  Vec<ActorSnapshot> (ascending ID), queued_attack_requests: Vec<AttackRequest>,
  save_passthrough: Vec<u8> }` with `actor(id)`, `controller_stack(id)`,
  `idle_actor_count()`.
- Controller paths live in each controller's `movement.path`. Targets live on
  the actor (`target`) and in engage/attack/look-at controllers. Clock and
  substep counters are in `clock`.

## 3. Verified behavior vs approximations

### Verified from `ghidra/notes/ai-combat.md`, `world-load.md`, `entities.md`

| Area | Verified behavior modeled |
|---|---|
| AI boundary | `ai.dll` single export `exchangeinterfaces`, vtable `0x1007c108`; engine callbacks are hooks in this module; no direct DLL dependency. |
| Tick entry | `AI+0x10(ai, mapHandle, dt)` adds dt to double timer `context+0x10`; optional fixed-dt override; chooses outer substeps from `dt`, `context+0x24`, `2 * step * 120.0f`, and `0.1` double; inner substeps call `FUN_1001a4b0` with `step2`. Implemented in `AiEngine::tick` / `plan_substeps`. |
| Actor record | `0x1e0` bytes; character ref maps `char+0xb0`, physics/move ref `char+0xac`; actor kind `+0x13c` queried by `AI+0x25c`; hurt request `+0x120=1` and code `+0x124`; active controller at `+0x130`. Fields modeled in `AiActor` and `ActorSnapshot`. |
| Actor kinds | Engine contact response `+0xc8` branches on kind `4` (damage base 50) and kind `2` (script/FX `HR`/`EF` branch). `ActorKind` preserves raw values and exposes `COMBAT_CALLBACK`/`SCRIPT_FX`. |
| Controller stack basics | Idle is `actor+0x130 == 0` (`AI+0x1c8`); pop `AI+0x1cc` returns active and clears; push/wrappers `AI+0x1d0/+0x1d8`. `AiActor` stack implements active-at-front push/pop and an explicit `AddControl` append behavior. |
| Controllers | Engage constructor `0x10020890` (approach/arrival), Wander `0x100210d0` with rectangle wrapper `AI+0x1b8`, Follow `0x10022fa0`/`AI+0x144` with 500 unit distance, attack commands share busy guard `AI+0xb4`, clear current controller, install attack controller; attack setup cooldown/capture constants 1200/2500 ms; movement thresholds `70.0f`, speed factors 2000/2500. |
| Busy guard | Attack/engage/follow/wander commands reject when `AI+0xb4` is nonzero. Modeled as actor `busy_guard`; rejected commands return `Rejected(BusyGuard)` without state change. |
| Damage/death hooks | `AI+0xa4` damage notification interrupts controller and clears target string to "nobody"; `AI+0xa8` death/hurt stores `+0x120=1`, `+0x124=code` and clears controllers **unless actor kind == 4**. Implemented and tested. |
| Map/heading | World coordinates are 24.8 fixed with 256 units per cell; cell `= y*width+x`; `x>>8`, `y>>8`. Surface categories/params come from `invis` override first, then flat `hcoll` mapping (blocked 0, passable 9) or `.spt` plane type/params clamped category `<= 9`, params `>= 2`. `AiMapSource` + `from_map_source` model this boundary; `from_hcoll_invis` models flat cells. |
| `pathfind.tyy` | Header 5 u32 `(a,b,c,W-1,H-1)`; trailing `4*W*H` bytes are a row-major u32 grid (observed values `0..=a`); middle section from offset 20 is open. Parser validates header/length and exposes grid plus opaque middle. |
| `pathfind.tyz` | 2-u32 header; rest unknown. Parser validates header length and preserves data. |
| Script commands | `Engage` 3/4 tokens -> actor target name + radius; `EngageAndFace`; `EngagePoint` -> named position; `Wander`/`WanderNotFar` with optional rectangle args; `Follow` target + 500 default; seven attack wrappers; `FreezeC`/`UnFreezeC`; `StopC`; `SetWalkType` walk/run; `CanBeHit`/`CannotBeHit`; `Lock`/`UnLock`; `Face`; `LookAt*`; `MoveC`/`MoveCDir`; `AddControl` sequence pattern. |
| Predicates | `CANBEHIT-`, `ISFROZEN-`, `LOCKED-` (`AI+0xf0`), plus `ISDEAD-` (absent char true), `DAMAGED-`, `INCOMBAT-` (approximation for open field). |

### Approximations labeled in code docs

| Area | Approximation and reason |
|---|---|
| Outer substep test | `context+0x24` meaning is open. Default `24.0` makes the verified threshold stop at `0.1 s` (`2*0.1*120 = 24`); comparison uses `1e-5` tolerance to avoid f32 rounding at the boundary. Inner count increments while `step/inner > 0.1` up to a safety cap. |
| Actor update order | Original `map+0x3c` list order is open; model uses ascending `ActorId` in a `BTreeMap` and snapshots positions at the start of each inner substep. |
| Actor/controller internals | Exact virtual method bodies for Engage/Wander/Follow/attack controllers, filter wrappers, and slots are open. High-level state machines (approach, stand/face, wander within bounds, follow leader, attack with range/cooldown) are documented approximations. |
| Wander | Original fields `+0x80..+0x90` and RNG use are open. Model picks deterministic cell-center targets inside bounds with an engine splitmix64 PRNG, pauses, returns home (`return_home`), and repeats. `WanderNotFar` args `a b` are modeled as half extents `a*256`, `b*256` around home; default radius is 512 (2 tiles). |
| Busy guard criteria | Original `0x100046e0` criteria are open. Model uses an explicit actor `busy_guard` flag and rejects dead actors; frozen actors keep commands but pause updates. |
| Attack controller | Per-variant animation frame lists and attack state bodies are open. Model emits `AttackRequest` after windup, chooses static vs approaching by style, loops non-single styles after cooldown, and emits at facing when no target exists. Single variants finish to idle and clear actor target. |
| Target/sight wrappers | Sight cone/range and "provoked" field are open. `WanderButAttackOnSight`/`...IfProvoked`/`Restricted...`/`BrigandControl6` transition to `AttackDemo2` when `actor.target` is alive within `sight_range` (and `provoked` for IfProvoked); session/combat sets targets and provocation. `SwitchOnSightOfPlayer` / `GiveSightOfPlayerTo` remain session/script G7 triggers and return `UnsupportedCommand` here. |
| `AddControl` / filters / sequences | Original wrapper/filter bodies are open. `AddControl` parses actor + subcommand and appends a supported controller behind the active stack; `Filter`, `AddFilter`, `PushControl`, `PopControl`, `SequenceLoops`, `SequenceRandomlySelects`, `DelayControl`, `Capture`, etc. return explicit `UnsupportedCommand` reasons. |
| Move/LookAt/Face | Both `MoveC` (`AI+0xf4`) and `MoveCDir` (`AI+0xf8`) install the Engage-style approach path controller with optional run/march/back mode. `MoveCDir` also carries the named point record angle as arrival facing (`+0x68/+0x6c`). Look-at sets actor facing (no separate head-look state); non-follow completes after one update, follow tracks. `Face` turns immediately. |
| Fallback pathfinding | Original `FUN_1002c630`/`FUN_10062030` algorithm and surface category meaning are open. Model uses deterministic 4-connected A* (Manhattan) and BFS over the 256-unit cell grid; `hcoll == 0` is passability; surface categories are carried for future rules. Surface categories currently do not block movement beyond `passable_at`; `.spt` special-cell collision is represented through the supplied `AiMapSource` values. |
| Pathfinding failure | A failed Engage/Wander/MoveTo path query completes/clears the controller like the original failure flags instead of looping in a blocked state; movement error state remains visible in the controller snapshot while active. |
| Damage notification | Original controller `vtable+0x34` body is open; model clears all controllers and target and sets `damaged`. Death kind-4 exception is verified and kept. |
| `INCOMBAT-` | Original helper field is open; approximation is `provoked || active Attack/Engage controller`. |
| `Wander`/`Follow` exact stop | Model stops when within radius/distance; a movement step may finish slightly inside the requested radius (deterministic float step). |

## 4. Script command mapping

### Supported commands (`handle_script_command`)

| Script command | Arguments after command | Effect |
|---|---|---|
| `Engage` | `<actor> <targetChar> [radius]` | Replace stack with Engage; target actor tracked; dead target falls back to its last position as point; default radius 500. |
| `EngageAndFace` | `<actor> <targetChar> [radius]` | Same as Engage with `face_on_arrival = true`; does not block the script thread (session can wait for idle). |
| `EngagePoint` | `<actor> <posName> [radius]` | Engage point via `ScriptWorld::resolve_position`; clears actor target. |
| `Wander` / `WanderNotFar` | `<actor> [<a> <b>]` | Replace with Wander around actor home; optional `a,b` tile half extents `a*256,b*256`; default 512 radius; clears target. `WanderNotFar` sets `restricted`. |
| `WanderInRectangle` | `<actor> <pos1> <pos2>` | Wander bounds from two named positions; home is rectangle center. |
| `WanderButAttackOnSight`, `WanderButAttackIfProvoked`, `RestrictedWanderButAttackOnSight`, `RestrictedWanderButAttackIfProvoked`, `BrigandControl6` | `<actor>` | Wander with attack-on-sight flags; transitions to `AttackDemo2` when target alive/in sight, respecting `IfProvoked`; `Restricted`/Brigand sets restricted. |
| `Follow` | `<actor> <targetChar> [distance]` | Replace with Follow targeting actor; default distance 500; sets actor target. |
| `AttackDemo`, `AttackDemo2`, `AttackDemoIfProvoked`, `StaticAttack`, `MeleeAttack`, `StaticMeleeAttack`, `MeleeAttackBLands`, `StaticMeleeAttackBLands` | `<actor> [targetChar]` | Replace with Attack controller style; optional target resolves and sets actor target; `AttackDemoIfProvoked` sets `if_provoked_only`. Emits `AttackRequest` on windup completion. |
| `MoveC`, `MoveCDir` | `<actor> <posName> [mode]` | Replace with MoveTo; mode `run` forces run, `walk`/`march`/`back` forces walk, other tokens preserved; clears target. Uses the source approach-controller speeds `scripted_walk_speed`/`scripted_run_speed` `2000`/`2500` units/s (issue #122) while ambient controllers stay at the calibrated `480`/`600` units/s. `MoveCDir` applies the named point angle on arrival; `MoveC_1tel` unsupported (session teleport). |
| `Face` | `<actor> <targetCharOrPos>` | Turn actor facing immediately; target can be actor name or named position. |
| `LookAt`, `LookAtFollow`, `LookAtTurn`, `LookAtTurnFollow` | `<actor> <targetCharOrPos>` | Replace with LookAt controller; `Follow` variants track target each tick; non-follow completes after one update. |
| `FreezeC` / `UnFreezeC` | `<actor>` | Set/clear `frozen`; freezing zeroes velocity. |
| `StopC` | `<actor>` | Clear controllers and target, zero velocity (`AI+0x1a8`/renderer `+0x1a8` analogue). |
| `SetWalkType` | `<actor> <walk\|run>` | Set `WalkMode`; unknown mode returns `InvalidCommandArguments`. |
| `CanBeHit` / `CannotBeHit` | `<actor>` | Set `can_be_hit`. |
| `Lock` / `UnLock` | `<actor>` | Set `locked`. |
| `AddControl` | `<actor> <subcommand> [args...]` | Execute supported controller command in Scheduled placement (appended after current stack). Unsupported subcommands return `UnsupportedCommand`. |

### Explicitly unsupported (clear `UnsupportedCommand` reason)

`Capture`, `TCapture`, `TDCapture`, `DelayControl`, `SequenceLoops`,
`SequenceRandomlySelects`, `PushControl`, `PopControl`, `Filter`, `AddFilter`,
`WaitUntilDamaged`, `RunAwayFrom`, `SwitchOnSightOfPlayer`,
`GiveSightOfPlayerTo`, `MoveC_1tel`, `KillC`, `RemoveC`, `PlaceC`,
`SetScriptFlagControl`, `SynchronizeWith`, and spider helpers
(`SpiderAttack`, `SpiderOn`, `SpiderBite`, `AggressiveSpider`). These belong
to session/entity/combat layers or are unmodeled control wrappers.

### Predicates (`handle_script_predicate`)

| Atom | Model |
|---|---|
| `CANBEHIT-<char>` | `actor.can_be_hit`; false if missing. |
| `ISFROZEN-<char>` | `actor.frozen`; false if missing. |
| `LOCKED-<char>` | `actor.locked` (`AI+0xf0` query); false if missing. |
| `ISDEAD-<char>` | `true` if missing or `!actor.alive` (absent-char truth verified). |
| `DAMAGED-<char>` | `actor.damaged`; false if missing. |
| `INCOMBAT-<char>` | `actor.in_combat()` approximation; false if missing. |

`is_ai_predicate(atom)` checks `AI_PREDICATE_PREFIXES` before routing.
`ClearDamaged` remains in the entity/combat layer; the session can clear
`actor.damaged` directly or call an adapter when that command runs.

## 5. Determinism

- `AiEngine` stores actors in `BTreeMap<ActorId, AiActor>`, updates in
  ascending ID order, and records `clock.last_update_order` for tests.
- Each inner substep snapshots target views before updating actors, so target
  visibility is stable within a substep.
- Wander target selection uses `AiRng` splitmix64 seeded by `AiConfig.seed`;
  snapshot includes `rng_state`.
- Movement uses fixed arithmetic, deterministic A*/BFS neighbor order
  (north/east/south/west) and deterministic heap/came-from tracking. No
  wall-clock, filesystem, or thread nondeterminism is used.
- `AiSnapshot` clones all state needed to compare runs (including queued
  attack requests, clock/substep counters, controller paths, and save
  passthrough bytes).

## 6. Integration notes for `GameSession`

1. **Construct engine per level/session**:
   - Build `NavGrid` from the loaded `WorldMap` by implementing
     `AiMapSource` in `src/session` (allowed to depend on `crate::world`):
     - `width/height` -> `WorldMap::width/height`.
     - `surface_at(x,y)` -> `WorldMap::surface_at(x,y)` mapped to
       `AiSurface::new(info.category, info.param_a, info.param_b)`.
     - `passable_at(x,y)` -> `WorldMap::walkable_for_actor(x,y)` (allows
       `hcoll == 0` and shape-9 `.spt` floor/pier cells; `invis.dat` already
       participates in `surface_at`).
   - Call `AiEngine::from_map_source` or `engine.set_nav_grid(grid)`.
   - Alternatively, after loading `pathfind.tyy`/`pathfind.tyz` with
     `PathfindTyy::read` / `PathfindTyz::read`, keep the parsed grid/middle
     for future path graph replacement; the fallback grid remains active until
     the original path layout is decoded.
2. **Character/actor bridge**:
   - When `PlaceC`/load creates a character and its `0x44` movement object,
     spawn an `AiEngine` actor with `ActorSpawn::new(CharacterRef(id),
     script_id, position)` and map `char+0xb0` actor handle <-> `ActorId`.
     Set `ActorKind` from the entity/character profile category used by the
     engine contact response (kind 4 for combat callback, kind 2 for script/FX
     branch). Store actor `flags`/`tags` for script/entity state.
   - On `KillC`/`RemoveC`/despawn, call `remove_actor`.
   - On `PlaceC`/teleport/movement updates, update actor `position`/`facing`
     from the entity physics object (`char+0xac`/entity position), or let the
     AI controller drive entity position from actor position each tick.
3. **Tick integration**:
   - In the session frame update, call `engine.tick(dt)` once per frame; use
     `AiConfig::forced_dt` for debug fixed step (`0.5`/`0.04` paths in notes).
   - `AiEngine::tick` already splits outer/inner substeps; no extra timer
     accumulation is needed in `GameSession`.
4. **Combat bridge**:
   - Install a `CombatRequestHook` implementation (or drain
     `take_attack_requests()`) that converts each `AttackRequest` into the
     entity/combat attack animation and hit detection. Mapping fields:
     `target`/`target_point`/`origin`/`facing`/`range`/`style`/`swing_index`
     plus `actor_kind` (kind 4 -> engine `+0xc8` base damage 50 response; kind
     2 -> `HR`/`EF` script branch; kind other -> generic collision path `+0x198`
     base damage 30).
   - On entity damage: call `engine.notify_damaged(actor_id, amount)` (sets
     `DAMAGED-`, interrupts controllers/target). On HP reaching 0: call
     `engine.notify_death(actor_id, code)` with the selected death/hurt code.
   - When combat acquires target/aggro: `set_target`/`notify_provoked`; call
     `set_busy_guard` when the engine/script guard wrapper is active. Session
     integration (#124) feeds `attack_on_sight` wander actors the player target
     on sight, executes `SwitchOnSightOfPlayer` attack subcommands, and
     reinstalls a looping `AttackDemo2` controller for hostile actors left idle
     after `notify_damaged` clears controllers. See
     `docs/notes/close-range-combat.md`.
5. **Script VM bridge**:
   - Convert `crate::script::host::Value` args to string slices (words and
     integers). Builder `NamedPositions` from `spos.dat`, `tele.dat`, and
     `hexstone.dat` (or implement `ScriptWorld` on the session context).
   - Route `is_ai_command(command)` names to `engine.handle_script_command`
     before other handlers; route `is_ai_predicate(atom)` atoms to
     `engine.handle_script_predicate`. Unsupported commands return
     `AiError::UnsupportedCommand` with a reason the script host can log or
     forward to session/entity handlers. For blocking `EngageAndFace`,
     `WaitUntilDamaged`, `Capture`, etc., the session can poll
     `actor.is_idle()`/snapshot state to emulate the original blocking loops.
   - `AddControl` scheduling supports the common
     `Engage`/`EngagePoint` + `AddControl Attack*` / `LookAt*` script pattern.
     `SwitchOnSightOfPlayer` remains a G7 session trigger that should call
     `notify_provoked` or `set_target` on the actor and then issue the wrapped
     command.
6. **Save/restore**:
   - Preserve `s_ai.sav` bytes with `set_save_passthrough` (or keep the
     existing `crate::save::ai_save::AiSave` raw image alongside the snapshot);
     typed AI state is not yet mapped to the original polymorphic body.
   - Use `restore_actor(ActorId, ActorSpawn)` when restoring IDs and
     `clock`/snapshot fields for deterministic continuation if needed. The
     opaque passthrough concept is exposed in `AiSnapshot.save_passthrough`.
7. **Renderer/debug**:
   - Consume `AiSnapshot` (never live mutable actors): actors, active
     controllers, targets, paths (`controller.movement.path`), attack queue,
     and clock/substep counters are stable owned values.

## 7. Test results

Command run: `cargo test ai` (with `rustfmt --edition 2024` applied to all
AI files and tests; other agents' unrelated files were not formatted).

Default-run synthetic tests:

- `tests/ai_engine.rs`: **14 passed**. Covers substep splitting/clock
  accumulation/fixed dt, stable ascending update order, snapshot determinism,
  controller push/pop and idle reveal, idle -> engage -> attack -> idle,
  wander bounds/home return, follow distance and target death, busy guard/dead
  actor rejection, attack request queue + `CombatRequestHook` + actor kind 4,
  `AttackDemoIfProvoked`, damage/death hooks and kind-4 controller exception,
  target loss during attack, freeze/unfreeze pause, helper assertions.
- `tests/ai_nav.rs`: **10 passed, 2 ignored** (ignored tests require
  `SOULBRINGER_GAME_DIR`). Covers NavGrid query/clamp validation, hcoll/invis
  fallback mapping, `AiMapSource` adapter grid, deterministic A*/BFS shortest
  route around a wall, same-cell/identical path behavior, unreachable/
  blocked/out-of-bounds/invalid-coordinate errors, `PathProvider` trait object,
  `pathfind.tyy` header/middle/grid parse and malformed inputs,
  `pathfind.tyz` header/opaque data parse and I/O errors.
- `tests/ai_script.rs`: **10 passed**. Covers Engage/EngagePoint/
  EngageAndFace (including dead-target fallback), Wander/WanderNotFar/
  WanderInRectangle/wrapper flags and sight/provoked transition, Follow,
  all seven attack command styles, attack optional target, MoveC/MoveCDir
  modes, Face/LookAtFollow/LookAt, Freeze/UnFreeze/StopC/SetWalkType/
  CanBeHit/CannotBeHit/Lock/UnLock, AddControl scheduling and attack request,
  unsupported/invalid/unknown error diagnostics, busy guard via script,
  predicates, snapshot fields (paths/targets/clock/queue/passthrough), and
  deterministic scripted snapshot runs.

Game-data validation (local, ignored by default):

- `ai_real_pathfind_files_parse` passed with all **58** level `pathfind.tyy`
  and **58** `pathfind.tyz` files under the retail game root: every `tyy`
  header/grid parsed with `grid.len() == width * height` and grid values
  `<= header.a`; every `tyz` header/data parsed.
- `ai_real_world_map_builds_nav_grid` passed using a local `AiMapSource`
  adapter for `WorldMap` loaded from `eriv`: `128x128` grid and
  `walkable_count() == 5172`, matching `WorldMap`'s hcoll-derived passability.

Notes:

- `cargo fmt -- --check` on the shared tree reports unrelated formatting in
  another agent's `src/d3d7/mod.rs`; only `src/ai/**` and `tests/ai*.rs` were
  formatted by this task.
- The shared tree currently compiles and `cargo test ai` is green; other
  agents' concurrent files were not modified.

## 8. Open items / future work

- Decode the middle section of `pathfind.tyy` and full `pathfind.tyz` records,
  then replace `NavGrid` fallback queries with the original path graph.
- Map `s_ai.sav` polymorphic body to typed actor/controller/snapshot state;
  currently preserved as opaque passthrough.
- Confirm `context+0x24` meaning for exact outer substep parity, original actor
  list order, exact controller virtual bodies/arrival thresholds, busy guard
  criteria, filter/control-sequence semantics, sight cone/LOS/faction rules,
  and attack animation frame/timing tables.
- Wire combat hit collision/damage formulas in Phase 4.4 through the
  `CombatRequestHook` boundary; this module emits requests only.
