# Session integration implementation (Phase 4.8)

Status: implemented in `src/session/**`, `tests/session*.rs`, and
`examples/session_smoke.rs`. The session layer binds the completed world,
entity, inventory, dialogue, save, and script VM modules into one headless
`GameSession`. No original game file was modified and the original game was
not launched.

References:

- `docs/notes/world-implementation.md` — map loading, placements, player start.
- `docs/notes/entity-implementation.md` — characters, objects, doors, script
  commands/predicates, save records.
- `docs/notes/inventory-implementation.md` — item database, pool, containers,
  equipment, shops, command processor.
- `docs/notes/dialogue-implementation.md` — dialogue state machine, commands,
  outcomes, views.
- `docs/notes/save-implementation.md` — `SaveData`/`SavePaths` parsing and
  serialization.
- `ghidra/notes/vm-runtime.md`, `ghidra/notes/world-load.md`,
  `ghidra/notes/entities.md`, `ghidra/notes/items.md`,
  `ghidra/notes/dialogue.md`, and `ghidra/notes/save-serialization.md`.

## 1. Module layout and ownership

| File | Responsibility |
|---|---|
| `src/session/mod.rs` | `GameSession`, `DeterministicRng`, map load/level setup, tick loop, dialogue input, accessors |
| `src/session/config.rs` | `SessionConfig`, `ScriptToggles` |
| `src/session/error.rs` | `SessionError`, `ScriptParseIssue` |
| `src/session/events.rs` | `SessionEvent`, `ScriptErrorRecord`, `TimerAtoms` |
| `src/session/state.rs` | Session inventory state, loaded scripts, VIG blocks, pending job/wait, script hook counters |
| `src/session/host.rs` | `SessionScriptHost` (`ScriptHost`), entity context, inventory host, command/predicate dispatch |
| `src/session/persistence.rs` | `SaveData` building, `save_to_path`/`load_from_path`, slot helpers, save record conversion |
| `src/session/snapshot.rs` | `GameSnapshot` and subsystem snapshot types |
| `src/script/host.rs` | Added default `predicate_with_variables` and `take_yield_request` host hooks |
| `src/script/vm.rs` | Added resumable `ScriptCursor`/`ScriptVM::resume`, `clear_variables`, `remove_variable` |
| `src/inventory/inventory.rs` | Added `Inventory::from_slots` for save restoration |
| `src/save/main_save.rs` | Made `CharacterRecord::base_bytes` public for session loading |

Ownership diagram:

```text
GameSession
├── config: SessionConfig (data_root, seed, ScriptToggles)
├── maps: MapsTable, nwobj: NwObjFile
├── world: Option<WorldMap>, active_map: Option<String>
├── entities: EntityStore
│   ├── characters / definitions / pending characters
│   ├── objects / placements / NWOBJ placement definitions / cell heads
│   └── doors
├── item_db: ItemDatabase
├── items: ItemPool
├── inventory: SessionInventoryState
│   ├── characters: Vec<InventoryCharacter { name, CharacterInventory }>
│   └── shops: Vec<Shop>
├── dialogue: Dialogue (dictionary, profiles, choices, message queue, flags)
├── vm: ScriptVM (variables = CFlags table)
│   └── scripts: Vec<LoadedScript>, vigs: Vec<VigBlock>
├── pending_job / pending_wait (resumable script cursor)
├── pending_events / event_log
├── timers: TimerAtoms, tick: u64, rng: DeterministicRng
├── baseline_save: Option<SaveData>, save_dat: SaveDat
└── last_teleport / release / slot bookkeeping
```

The entity module owns script characters, doors, world-placement objects, and
their save-facing raw records. The inventory module owns the global item pool,
per-character backpack/equipment records, item definitions, and shops. Their
save integration converges in `src/session/persistence.rs`: `I` records come
from `ItemPool`, `P` records use `EntityStore` character fields plus item-pool
indices from the session `CharacterInventory`, and `D` records come from
`EntityStore` doors.

## 2. Public API

### Configuration and errors

- `SessionConfig { data_root, seed, script: ScriptToggles }`
  - `SessionConfig::new(data_root)`, `.with_seed(seed)`,
    `.with_script_toggles(toggles)`, `.without_scripts()`.
- `ScriptToggles { enabled, run_global_setup, run_level_setup, poll_vigs,
  allow_parse_errors, max_steps, max_loop_iterations, max_call_depth }`.
- `SessionError` variants: `Io`, `MapsTable`, `NwObj`, `Map`, `NoMapLoaded`,
  `ItemDatabase`, `MissingScript`, `BadScript`, `Script`, `Entity`,
  `Inventory`, `Dialogue`, `Save`, `MissingEntity`, `MissingItem`,
  `UnsupportedCommand`, `MissingFile`, `Choice`, `InvalidState`.

### Session lifecycle and accessors

- `GameSession::new(config)` requires `data/maps.dat` and `data/nwobj.dat`.
  `data/obj.dat`/`data/iobjs.dat`, `data/script/*.s`, localization dictionary
  (`load_stage1_dictionary`), `data/cinfo.dat`, and `data/save.dat` load when
  present. A missing item database becomes an empty `ItemDatabase` and missing
  scripts/dialogue data are tolerated so map-only fixtures work.
- `load_map(identifier) -> Result<&WorldMap, SessionError>` validates first,
  resets per-level entities (keeping character definitions), loads the world,
  adds `doors.dat` doors, spawns visible NWOBJ objects, creates player `P` at
  the player start if absent, and runs the level script SETUP hook once per
  level.
- Accessors: `config`, `data_root`, `seed`, `maps`, `nwobj`, `world`/`map`,
  `map_snapshot`, legacy `snapshot` (world snapshot alias),
  `entities`/`entities_mut`, `item_db`, `items`/`items_mut`,
  `character_inventory`/`character_inventory_mut`, `shops`/`shops_mut`,
  `add_shop`, `equip_item`, `hold_item`, `dialogue`/`dialogue_mut`,
  `dialogue_view`, `vm`, `scripts`, `script_count`, `script_parse_issues`,
  `script_errors`, `clear_script_errors`, `pending_events`,
  `take_pending_events`, `events`, `timer_atoms`, `flags`, `flag`, `set_flag`,
  `remove_flag`, `tick_count`, `rng_state`, `last_random`, `next_random_u64`.
- Tick: `tick() -> u64`, `advance_ticks(count) -> u64`.
- Dialogue input: `post_message(topic)`, `choose_row(row)`,
  `choose_declared(index)`, `choose(row_or_index)` (row wins when the value is
  a valid row; otherwise declared byte), `skip_speech`, `cancel_choice`,
  `skip_dialogue`, `complete_control_action(char_id)`,
  `reset_dialogue_transient`.
- Script helpers: `load_script_source(file_name, source)`,
  `load_script_file(file_name)`, `run_vig_now(name)`,
  `try_run_vig_now(name)`, `execute_action(command, args)`,
  `execute_value_action(command, args)`.
- Save helpers: `build_save_data(slot)`, `save_to_path(dir)`,
  `load_from_path(dir)`, `save_slot(slot)`, `load_slot(slot)`,
  `save_slot_with_metadata(slot, name, level, timestamp)`, `slot_paths(slot)`,
  `save_dat()`, `slot_metadata(slot)`, `last_save_dir()`.
- Snapshot: `game_snapshot() -> GameSnapshot`. `GameSnapshot::persistent_snapshot()`
  normalizes clock/RNG/event/slot-bookkeeping fields for save/load comparison.

### Combined snapshot

`GameSnapshot` contains:

- `map: Option<MapSummary>` — id/code/level/map file, dimensions, counts,
  starts.
- `entities: EntityStoreSnapshot` — definitions, pending characters, object
  placements, cell heads, characters, objects, doors, tick.
- `inventory: SessionInventorySnapshot` — `ItemPoolSnapshot` (with optional
  error string), character backpack/equipment snapshots, shop snapshots.
- `dialogue: DialogueView`.
- `flags: BTreeMap<String, i16>` (VM `CFlags` variables).
- `tick`, `rng_state`, `last_random`, `timers`.
- `scripts: ScriptStateSnapshot` — counts, loaded files, current script,
  player model, setup flags, pending job/wait, recorded errors, script state
  flags.
- `save: SaveInfo` — loaded/last slot, baseline presence, area/world map,
  last teleport, item/character/door/shop/flag counts, `save.dat` records.
- `pending_events: Vec<SessionEvent>`.

## 3. Script host support

### Resumable execution

The original VM APIs remain synchronous and unchanged. The session uses the
new `ScriptCursor` plus `ScriptVM::resume`, which suspends at a host action
when the host sets `take_yield_request()`. The session host sets that request
for dialogue `Say`/`GetChoice`/`UUComplete` waits and for `Wait` ticks. On the
next tick where the wait is resolved, the same cursor resumes at the next
statement. Loop limits (`max_loop_iterations`, `max_steps`) and call depth
(`max_call_depth`) bound SETUP/VIG execution; loop truncation does not hang.

`Wait <n>` is simplified to `n` session ticks and yields instead of busy
waiting. SETUP and VIG errors (including unsupported commands) are recorded in
`ScriptErrorRecord` with script/block/line/command/message and abort the
current block only.

### Supported commands

VM/state commands (VM-owned): `set`, `add`, `addto`, `remove`, `removemany`,
`clearflags`, `rem`, `runs`, `trytoruns`, `runsetup` (bounded recursion).

Session/script control: `loadscript`, `unloadscript`, `logon`, `logoff`,
`pause`, `unpause`, `abort`, `cancelabort`, `stepmode`, `swbp`, `off`, `wait`.
`loadscript` validates against the loaded script table; `runs`/`trytoruns`/
`runsetup` targets not registered in the VM return a recorded error.

Dialogue (18 commands): `say`, `quicksay`, `unimportantsay`, `uusay`,
`resetchoice`, `setchoicetoexit`, `clearchoices`, `addchoice`, `getchoice`,
`widescreen`, `playercontrol`, `freezec`, `unfreezec`, `cacheportrait`,
`changeprofileportrait`, `postmsg`, `clearmessagequeue`, `uucomplete`.
`freezec`/`unfreezec` also mirror `Character.ai.frozen` in the entity store.

Inventory (CommandProcessor): `awardob`,
`awardobjtocontainerinbackpack`, `awardobjtocontainerinworld`, `gold+`,
`gold-`, `deleteobjectsinbackpackwithid`,
`deleteobjectinbackpackwithidanddebstr`, `deleteobjectsinworldwithid`,
`deleteobjectinworldwithidanddebstr`, `makeheld`, `getoutheldob`, `looseob`,
`setobjinlefthand`, `setnoobjinlefthand`, `identify`, `identifyobject`,
`damageiteminbackpackwithid`, `stock`, `restock`, `delstock`. `stock`/
`restock` lazily create a missing shop during SETUP. `awardob` resolves either
an item definition id or a registered placement name → `item_type`. Gold
changes are mirrored into `EntityStore` character `gold` for P save records.

Entity: all `ENTITY_COMMANDS` (`addcharacter`, `adddoorkey`, `canbehit`,
`cannotbehit`, `clearcharlist`, `healcharacter`, `idoorclosed`, `idoorlocked`,
`idooropen`, `killc`, `lock`, `makeinvisible`, `makevisible`, `notadoor`,
`placec`, `rdoorclosed`, `rdoorlocked`, `rdooropen`, `removec`, `reveal`,
`setdoorspeed`, `setdoorspeedall`, `sethp`, `setwalktype`, `stopc`, `unlock`,
plus overlapping item commands routed as above). Door commands targeting a
missing/ambiguous door and `removec`/`killc` on an absent character are
recorded as script commands rather than aborting long SETUP chains, matching
the tolerant script corpus usage. `pos-` predicates check both entity state
and session inventory backpacks.

Session state/recorded hooks: `setpcmodel`, `messagesoff`, `messageson`,
`message`, `messageid`, `clearmessage`, `changeprofile`,
`changeprofiletoidentified`, `changeprofiletonotidentified`,
`changeprofiletodestiny`, `changeprofiletonotdestiny`, `awardep`, `rememberep`,
`resetstats`, `addmacroentry`, `addmacroentryloop`, `addhexstone`,
`hexcompass`, `dohexstone`, `activatehexstone`, `qladd`, `qladdscroll`,
`qldelete`, `qlremove`, `setcharset`, `charset`, `addfilter`,
`addfiltercompleteonsightofplayer`, `addcontrol`, `delaycontrol`,
`pushcontrol`, `popcontrol`, `notificationcontrol`, `setscriptflagcontrol`,
`switchonscriptflag`, `switchonsightofplayer`, `givesightofplayerto`,
`toscriptstancecontrol`, `tostancecontrol`, `setlevelset`, `setgoodbad`,
`setmcap`, `waituntildamaged`. These record session hook counters/filter lists
or script-command events; they do not implement AI, quest-log, or presentation
effects yet.

Unsupported commands: any other action command in `script::commands` (audio,
music, camera, FX, rendering, UI panels, combat attacks/damage, AI movement
and animation, quest/hex UI, etc.) returns a clear `VmError` /
`SessionError::UnsupportedCommand` and is recorded in `script_errors`. Commands
absent from the VM dispatch map return the VM's `unknown command` error.

### Supported predicates

- Timers: `ONESEC`, `HALFSEC`, `TENTHSEC`, `TENSEC`, `FIVESEC`, `ONEMIN`.
- Dialogue: `SPEAKING`, `MENUEXIT`, `MSG-<id>`; `Choice` switch reads
  `Dialogue::last_choice()`.
- Entity: `POS-`, `ISDEAD-`, `DOOROPEN-`, `DOORCLOSED-`, `DOORSTILL-`,
  `INAREA-`, `OBJINAREA-`, `CARTINAREA-`, `DISTFROM-`, `HPLESSTHAN-` (VM
  variables snapshot is passed to the host), `ITHISLEVEL-`, `THISLEVEL-`,
  `ONMAP-`.
- Inventory: `AFFORD-`, `ISEQUIPED-`, `ISINSHOP-`, `ISEXAMINED-`.
- Session/extra: `LOCKED-`, `CANBEHIT-`, `ISFROZEN-`, `DAMAGED-` (simplified
  to `hp < max_hp`), `LANG-`; `INCOMBAT-`, `FLYING-`, `GOTORE-`, `CC-`,
  `HSACTIVE-`, `EPCHANGED`, credit predicates return `false` (hooks).
  Unknown atoms read as absent flags → `false`, matching the original default
  evaluator.

`random_below(upper)` draws from the session's splitmix64 RNG and returns
`raw % upper`; `last_choice` returns dialogue `last_choice`; `random` affects
RNG state deterministically.

## 4. Tick, script, dialogue, and timer loop

`GameSession::tick()` order:

1. Increment `tick`; draw one RNG `u64` into `last_random`; compute
   `TimerAtoms` for the new tick.
2. Tick dialogue (`Dialogue::tick`) — advances speech parts, choice/character
   wait timeouts; decrement pending `Wait` tick countdown.
3. If a script job is pending and its wait resolved (`!is_speaking`,
   `!menu_active`, character control completed/timed out, or countdown 0),
   resume the saved cursor. Without a pending job, stale resolved waits clear.
4. If no job is pending, scripts are enabled, VIG polling is enabled, and the
   script engine is not paused, poll VIGs in deterministic lowercase VIG name
   order. Conditions are evaluated against the VM and current flags. A true
   VIG runs its body through the resumable cursor; the first blocking command
   yields and stops further polling until a later tick. VM errors are recorded
   and polling continues with the next VIG.
5. Tick `EntityStore` (characters, objects, doors); completed door transitions
   become pending events.
6. Consume non-persistent message queue entries: queued topics not starting
   with `t_` or `m_` are removed; teleport/map notifications are kept.
7. Move pending events into the bounded event log.

Timers use 100 ms per simulation tick. `TENTHSEC` is true every tick,
`HALFSEC` every 5 ticks, `ONESEC` every 10, `FIVESEC` every 50, `TENSEC` every
100, and `ONEMIN` every 600 (threshold reached on that tick only).

SETUP rules:

- `GameSession::new` scans `data/script/*.s` sorted case-insensitively by file
  name, parses all scripts (strict `BadScript` failure unless
  `allow_parse_errors`), registers them with the VM in sorted order, and
  builds a deduplicated VIG table (lowercase name; last file definition wins).
- Non-level scripts (file stem not present in `maps.dat`) run their SETUP
  blocks once at session creation in sorted file/source order when
  `run_global_setup` is enabled.
- `load_map` loads the world, builds level doors, spawns visible NWOBJ objects,
  creates player `P` at the player start, then runs the active level script's
  SETUP blocks once per level when `run_level_setup` is enabled. `EnteringMap`
  and `TempSetup` VIGs are not auto-run on map load yet.
- Each SETUP block is bounded by VM step/loop/call limits; a blocking command
  suspends it as a pending job that the tick loop can resume.

Dialogue integration:

- `Say`/`GetChoice`/`UUComplete` outcomes `WaitSpeech`, `WaitChoice`, and `WaitCharacter` set
  `pending_wait` and yield the VM cursor. `QuickSay` starts a line without
  yielding; `UnimportantSay` drops while speaking; `UUSay` waits while
  speaking.
- `GetChoice` activates the menu and yields; `choose_row`, `choose_declared`,
  or `choose` writes the selection, and the next tick resumes `SWITCH Choice`.
  `skip_*`/`cancel_choice` resolve waits to the skip/abort result `0`.
- Dialogue transient state (current line, choices, message queue, cached
  portraits, dialogue tick) is not serialized in the original save format;
  `reset_dialogue_transient` clears it while retaining dictionary/profiles.

## 5. Save and load mapping

`build_save_data(slot)` starts from the retained `baseline_save` (or
`MainSave::empty`/`ScriptSave::empty`/`AiSave::minimal`) so unknown sections
and stale fixed-buffer bytes are preserved:

| Save section | Source / mapping |
|---|---|
| `HEADER` | Active world `entry.level` → `area`, `entry.map_file` → `world_map`; raw buffers preserved when unchanged |
| `LASTTELE` | Session `last_teleport` (loaded from save, default empty) |
| `*RELEASE*` | Session `release` block (baseline or default `*RELEASE*`) |
| `I` | One `ItemRecord` per `ItemPool` slot: `world_x/z/y` → `x/height/y`, `model_index`, charges, durability, `type_byte` → `layer`, `def_ref.index` → `placement_index`, `cell_next` → `next`, name/tag with raw buffers, slot index, flags, stack count, child pool indices (containers), capacity → child count, raw tail. Baseline raw child arrays/name/tag/stale bytes are kept when unchanged |
| `IMID` | Active map `width * height` grid; active pool items whose `tag` matches the active level write `cell_y * width + cell_x = pool index` |
| `P` | `EntityStore` characters in ID order: name, stats/HP/EP/flags/gold, profile floats, stale blocks, serial; `inventory_refs`/`held_refs`/`equipment_refs` mapped from the session `CharacterInventory`/`Equipment` pool indices; actor tail from `ActorModelState`; baseline raw buffers preserved |
| `D` | `EntityStore` doors in ID order: components, component count, state, flags, name, speed, closed ratio, map; baseline stale fields preserved |
| `SHOPS` | Session shops: id, fields, factors, stock pool indices in the first `item_count` slots; baseline tail preserved |
| `CAM`/`MISC`/`EM`/`L`/`MAC`/`MINE`/`LINTER`/`AD` | Preserved from baseline or `MainSave::empty` |
| `s_script.sav` header | Baseline header preserved; `current_script` set to active level script file when present |
| `s_script.sav` flags | VM variables; baseline flag order/name spelling preserved for existing flags, removed flags dropped, new flags appended sorted by lowercase name |
| `s_script.sav` script files | Baseline list preserved; fresh saves use scanned/loaded file names |
| `s_script.sav` opaque sections | Baseline payloads preserved byte-for-byte |
| `s_ai.sav` | Baseline raw image preserved; fresh saves use `AiSave::minimal()`; live AI state is in `s_live.json` schema 2 |

`load_from_path(dir)` / `load_slot(slot)` parse the three files, load the
active world from `HEADER.area`, reset live entities (keeping definitions),
replace the item pool, characters/inventories, doors, shops, VM variables
(flags), current script, last teleport, and release block, reset dialogue
transient state and clocks/RNG to the configured seed, then register visible
NWOBJ objects for the active map. Original save loading produces map `eriv`,
characters `P/ALLIS/ER_BRIG_2/ER_SPIDER_2`, 199 I slots, 182 doors, 128 flags,
20 shops, and LASTTELE `ER_JETTY`.

### Untouched round-trip and post-mutation limits

Loading `data/save/save-1` and immediately resaving produces byte-identical
`s_main.sav` (249,467 bytes), `s_script.sav` (112,050 bytes), and `s_ai.sav`
(256,318 bytes). Baseline raw records, fixed text buffers, stale bytes, and
opaque sections preserve this.

Fields that are not round-tripped after live mutation:

- Character world position, facing, profile/model index, visibility, mcap, AI
  state, and raw `P` template bytes outside modeled save fields (positions in
  the original format live in the opaque AI save).
- EntityStore character definitions (except defaults created for active loaded
  characters), pending character templates, and entity-side NWOBJ object
  runtime state (visible NWOBJ objects are respawned on load).
- Dialogue transient state (`DialogueView` line/choices/cache/message queue),
  pending script job/wait, script hook counters, timers, tick count, RNG state,
  and event queues.
- Newly created character/object stale raw text/child bytes follow the save
  module's zero/default conventions; existing baseline bytes are preserved
  unless the public field changed.
- `IMID` dimensions are inferred by the save parser from cell count; square
  maps and the shipped 128×128 save round-trip exactly.
- Deleted item pool slots lose their definition bucket in the original `I`
  record encoding; synthetic saves should avoid relying on snapshotting
  deleted-slot definitions.
- `s_ai.sav` body is opaque and only preserved from a loaded baseline; a fresh
  save writes the minimal synthetic image. Live AI actors, controllers, combat
  slots, script waits, and presentation state restore from `s_live.json`
  schema 2 (see `docs/notes/save-live-state.md`).

## 6. AI / combat extension hooks

The session does not import `crate::ai` or `crate::combat` yet. Clean hooks:

- `EntityStore` character `ai` state (`frozen`, `can_be_hit`, `locked`,
  `behavior`, `walk_mode`, `target`, `movement_target`, `animation`) and
  `EntityStore::tick()` are owned by the session and available through
  `entities()`/`entities_mut()`.
- `GameSession::tick()` calls `EntityStore::tick()` after script/VIG work and
  before event draining; AI/combat updates can be inserted there without
  changing the persisted API.
- `SessionEvent` is the notification channel for entity messages, door
  transitions, inventory command summaries, script messages, and recorded
  script commands; AI/combat can consume `pending_events` or extend the enum.
- Predicates `INCOMBAT-`, `DAMAGED-`, `LOCKED-`, `CANBEHIT-`, `ISFROZEN-`
  already route through session state; `DAMAGED-` is currently simplified to
  `hp < max_hp`.
- Recorded hook counters/state (`script_hooks`) and `SessionEvent::ScriptCommand`
  mark AI/world commands (`AddFilter`, `AddControl`, `WaitUntilDamaged`,
  movement/animation, etc.) accepted during SETUP chains; commands that truly
  need unimplemented combat/UI/presentation behavior still fail with
  `UnsupportedCommand` so nothing is a silent no-op.
- Inventory `Equipment::combat_lookup`, `EquipmentBonuses`, stats, and pool
  snapshots are exposed via `character_inventory`/`game_snapshot` for combat
  and renderer consumers.

## 7. Test results

Test files:

- `tests/session.rs` — existing Phase 4.1 world/session tests (kept green,
  4 passed).
- `tests/session_integration.rs` — 7 synthetic tests: SETUP, VIG message
  dispatch, blocking `Say` speech waits, choice loop with declared-index
  selection, ONESEC timer VIG, `AwardOb` + equipment, save/load persistent
  snapshot equality, determinism, slot metadata helpers, resumable VM cursor,
  and error cases (`MissingScript`, `BadScript`, `MissingItem`, entity
  errors, `UnsupportedCommand`, missing save, missing entity).
- `tests/session_real_data.rs` — 2 ignored original-data tests for 69 script
  parse/load, `eriv`/`tpalace` maps, entities, `save-1` coherence, and
  byte-identical untouched resave.

Commands and results:

- `cargo test --test session --test session_integration`: **11 passed,
  0 failed** (4 + 7).
- `cargo test session`: passed (no failures across matched test binaries).
- `cargo test`: **398 passed, 0 failed, 22 ignored** across the workspace
  (includes other agents' current AI/combat/renderer/text tests).
- Original-data ignored session tests with
  `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:
  `cargo test --test session_real_data -- --ignored` → **2 passed, 0 failed**.
  - `eriv` loads with 69 scripts, 0 parse issues, 0 setup errors; player `P`
    plus `ALLIS`, `ER_BRIG_2`, `ER_SPIDER_2`, 4 level doors, visible NWOBJ
    objects, 184 item slots (including shop stock/awards), 126 flags; `tpalace`
    loads next.
  - `data/save/save-1` loads map `eriv`, 4 characters (`P`, `ALLIS`,
    `ER_BRIG_2`, `ER_SPIDER_2`), 199 item slots (slot 0 `erh1n3` count 1,
    slot 198 `comoro-letter`), 182 doors, 128 flags, 20 shops, LASTTELE
    `ER_JETTY`; resaving untouched produces byte-identical `s_main.sav`
    (249,467 bytes), `s_script.sav` (112,050 bytes), and `s_ai.sav`
    (256,318 bytes).

`rustfmt --edition 2024` was applied to all files under `src/session/`,
`tests/session*.rs`, `examples/session_smoke.rs`, and the small integration
edits in `src/script/{host,vm,mod}.rs`, `src/inventory/inventory.rs`, and
`src/save/main_save.rs`.
