# P6.2 P1 Script Closure (Wave 2)

Status: P1 script closure implemented on local branch `main` without a commit. The original game was not launched. All corpus reads and test runs used read-only original data under `SOULBRINGER_GAME_DIR`.

References: `docs/notes/script-closure.md`, `docs/notes/script-closure-implementation.md`, `ghidra/notes/save-serialization.md`, `ghidra/notes/dialogue.md`, `ghidra/notes/items.md`, `ghidra/notes/entities.md`, `ghidra/notes/world-load.md`, `ghidra/notes/vm-runtime.md`, and the 69 shipped `data/script/*.s` files.

## 1. Result summary

| Metric | Before P1 wave | After P1 wave |
|---|---:|---:|
| Corpus action commands routed to a real handler | 267 - 114 P1 - 28 P2 = 125 rows in section 4.2 plus P0 closures | 267 of 267 |
| P1 corpus commands with error or hook-only status | 114 | 0 |
| P2 corpus commands with error or partial status | 28 | 0 |
| Remaining unsupported action commands | 141 distinct error commands (3,965 uses) at audit time | 12 zero-use engine-only commands |
| All-map SETUP/EnteringMap/TempSetup audit (58 maps) | 9 distinct failing commands, 19 error records, 13 maps | 0 errors, 0 maps |
| `eriv` fresh load script errors | 0 after P0 | 0 |
| `save-1` untouched resave | byte-identical | byte-identical |

### 1.1 All-map runtime histogram

The ignored test `original_all_maps_load_audit_p1_histogram` loads all 58 `maps.dat` entries on a fresh session, runs SETUP, `EnteringMap`, and `TempSetup`, drives blocking waits, and records every `ScriptErrorRecord`.

Before this wave the histogram was:

```text
{"addcontrol": 1, "aggressivespider": 2, "filter": 6,
 "placebeehive": 1, "placebflys": 1, "placefflys": 2,
 "placefrog": 2, "placekraken": 1,
 "stealallplayersequipmentandplaceat": 1}
```

After this wave:

```text
unsupported/error histogram: {}
maps audited: 58
```

`attackdemo2` also became visible behind the closed `filter` path. Tortoise SETUP calls `AttackDemo2 FAY_GUARD_4` while `FAY_GUARD_4` is not placed. The session now records unresolved attack orders as `SessionEvent::ScriptCommand` and continues, matching the shipped script expectation. Other AI commands still reject missing actors explicitly.

### 1.2 Remaining unsupported engine-only commands

These 12 names exist in `ACTION_COMMANDS` and have zero corpus use. They return explicit `SessionError::UnsupportedCommand` errors if a future script calls them:

```text
captureinscriptstance, changeradiusnotlighting, clearpcmodel, hideworld,
makecorpse, memory, palset, postplayersetup, restoreradius, setfade,
setradius, updategame
```

`BookPanel`, `KeyPanel`, `MapPanel`, `SetLight*`, and `MoveObject` are not in `ACTION_COMMANDS`, the dispatch map, or the corpus. The VM rejects them as unknown commands before the session host.

## 2. Files changed

| File | Change |
|---|---|
| `src/session/script_state.rs` | New typed `MacroStore`, `HexStoneStore`, `HexCompassList`, `CharsetTable`, `ScriptMetaState`, and codecs for `CHAR_MACRO_MAN`, `HEX_STONE`, `HEXCOMPLIST`, `CHARSET`, and `QUESTLOG`. |
| `src/session/presentation.rs` | Added typed UI panel, message pump, HUD message, epilogue/credits, light radius, ambient prop, dove, inline filter, delayed control, controller stack, sight trigger, special control, theft, faction, level-set, capture timer, and cart position state. |
| `src/session/host.rs` | Added P1/P2 command handlers, predicate routes, typed capture timer, cart movement, sight trigger execution, message gating, profile registry updates, and entity context cart positions. |
| `src/session/mod.rs` | Added script metadata accessors, `rtr.dat` cart initialization, sight-trigger processing, module exports, and tick integration. |
| `src/session/ai_combat.rs` | Added EP progression mutation for `AwardEP`/`ChangeXP`, `AddControl` fallback for unresolved positions and wrapper commands, unresolved attack-order tolerance, and new session-owned command exclusions. |
| `src/session/persistence.rs` | Decodes and encodes typed `QUESTLOG`, `CHAR_MACRO_MAN`, `HEX_STONE`, `HEXCOMPLIST`, and `CHARSET` payloads. Untouched baseline payloads remain byte-identical. `RememberEP` header word `DAT_01E786A0` is restored and written. |
| `src/session/snapshot.rs` | Added `script_meta` and `remembered_ep` to `GameSnapshot`. Persistent normalization clears runtime-only `profile_flags`, `mcap_overrides`, and per-character AI runtime state. |
| `src/dialogue/profile.rs` | Added `Profile::identified` and `Profile::destiny` flags plus lookup and setter helpers. |
| `src/entity/character.rs`, `src/entity/store.rs`, `src/entity/mod.rs` | Added `Alignment`, `CharacterAiState::alignment`, `EntityStore::set_character_profile`, `EntityStore::reset_character_stats`, and `EntityStore::set_character_alignment`. |
| `tests/session_closure_p1.rs` | New 5-test synthetic suite. |
| `tests/session_closure_p1_real_data.rs` | New 4-test ignored original-data suite. |
| `tests/session_integration.rs`, `tests/session_ai_combat.rs` | Replaced stale `GameOver` and `SpiderAttack` explicit-unsupported expectations with `ClearPCModel` and removed the obsolete `SpiderAttack` error expectation. |

## 3. Closed command and predicate semantics

All handlers validate argument counts and numeric tokens. Malformed arguments return `SessionError::InvalidState` and do not panic.

### G1: quest, reward, profile, and message state

| Command or predicate | Implemented state and rule |
|---|---|
| `QLAdd`, `QLAddScroll`, `QLRemove`, `QLDelete` | Typed `QuestLog` entries with `id`, `title`, `body`, `field_a`, and `field_b`. `QLAdd`/`QLAddScroll` set `field_a = QUEST_ACTIVE = 1` with `field_b = 0`/`1`; duplicate ids update in place and reactivate. `QLRemove` calls `QuestLog::complete` and marks `field_a = QUEST_COMPLETED = 0` in place while preserving order, title, body, and `field_b`. `QLDelete` unlinks the entry. Save/load maps the `QUESTLOG` payload through `quest_log()` and persists both fields. Baseline bytes stay unchanged when state is unchanged. Legacy pre-#81 saves that wrote `field_a = 0` for active entries load as completed with no safe migration. |
| `AwardEP <flag-key>` | Adds the signed CFlags value to the player `P` `Character.ep` (`char+0x34`) in `SessionCombatWorld::on_award_ep`. The existing `RewardHook::AwardEp` pending event is still emitted. |
| `ChangeXP <target> <flag-key>` | Adds the signed CFlags value to `<target>` `Character.ep` in `on_change_xp`. The existing `RewardHook::ChangeXp` event is still emitted. The exact original XP field is open and documented below. |
| `RememberEP [char]` | Zero arguments default to `P`. Copies `Character.ep` into `remembered_ep`. The value writes to script header word `DAT_01E786A0` and restores from it on load. |
| `EPCHANGED` | True when `remembered_ep` differs from current player `Character.ep`. |
| `ResetStats <char>` | Resets the character definition defaults (full HP, zero EP, default flags, empty `profile_data`) and restores live HP and clears the damaged word when the character is active. Records a `ScriptCommand` event. |
| `ChangeProfile <char> <profile>` | Updates the definition profile, live character profile, and dialogue profile mapping. Creates a placeholder profile when absent. |
| `ChangeProfileToIdentified`, `ChangeProfileToNotIdentified` | Sets `Profile::identified` through the dialogue `ProfileRegistry` and mirrors the flag in `snapshot.script_meta.profile_flags`. Unknown profile ids receive a placeholder entry. |
| `ChangeProfileToDestiny`, `ChangeProfileToNotDestiny` | Sets `Profile::destiny` through the dialogue `ProfileRegistry` and mirrors `destiny:<id>` in `profile_flags`. |
| `Message <text> [duration]`, `MessageId` | Adds `HudMessage { text, duration, remaining_ticks }` and bounded history when `messages_enabled` is true. Duration uses 10 ticks per unit. Emits `SessionEvent::Message`. When disabled it increments `suppressed_message_count` and records a suppressed history row without an event. |
| `MessagesOff`, `MessagesOn` | Gate HUD message display and the session message event. |
| `ClearMessageQueue`, `PostMsg` | Existing dialogue queue behavior is unchanged. `ClearMessageQueue` stays routed through dialogue. |

### G2: macro, hex stone, charset, animation configuration

| Command or predicate | Implemented state and rule |
|---|---|
| `AddMacroEntry <name> <id>`, `AddMacroEntryLoop <name> <id>` | Builds typed `MacroEntry` rows in insertion order. `AddMacroEntryLoop` stores the loop start in `field_a`. Both append animation ids to the 15-dword array and track the count in `field_b`. The `CHAR_MACRO_MAN` section round-trips all fields including the fixed 15-dword, 15-byte, and 15-word arrays. |
| `AddHexStone <name> <element> <x> <y> <id> <position>` | Adds or replaces a typed `HexStoneEntry` with the `HEX_STONE` field order. |
| `ActivateHexStone <name>` | Sets `active_flag = 1`. `HSACTIVE-<name>` reads this flag. |
| `DoHexStone <name>` | Increments `state_u16` and records missing stones as a special control record. |
| `HexCompass <pos>` | Adds a unique typed entry to `HexCompassList` matching `HEXCOMPLIST`. |
| `DestroyHexCompass <pos>` | Removes matching `HEXCOMPLIST` entries and keeps `presentation.destroyed_hex_compass` plus a destruction count for existing tests and UI consumers. |
| `GainMP <char> <n>` | Adds the signed amount to `Character.secondary[0]` with saturating `i16` arithmetic. |
| `SetCharSet <key> <value>`, `Charset` | Updates typed `CharsetTable` pairs matching `CHARSET`. |
| `SetMCap <char> <anim> <n> <run\|freeze>` | Stores `McapOverride` per lowercase character in `snapshot.script_meta.mcap_overrides`. |
| `HSACTIVE-<name>` | True when the named hex stone has a nonzero `active_flag`. |

### G3 to G5: capture waits, presentation, camera, and audio

P0 handlers remain in place for `Capture`, `TDCapture`, `TCapture`, `SequenceLoops`, `SequenceRandomlySelects`, sword draw state, `DoAction`, `PlayChopCapture`, `UUDoorStill`, `UUCameraComplete`, `UUFade`, camera commands, photo/mouse/teleport toggles, and all script audio commands. This wave adds capture completion timers in `PresentationState::active_captures` so `CC-<char>` observes active capture duration.

`PalFade BLACK` and `PalFade RPG` accept the shipped one-argument form. Numeric or empty forms also work. P0 invalid-argument tests stay green.

### G6: UI panels, message pump, epilogue, credits, and game over

| Command | Implemented state and rule |
|---|---|
| `ShopPanel <shop> <a> <b> <keeper> <mode>` | Validates 5 arguments and integer factors. Stores typed `ShopPanelState` and keeps legacy `ui_panel`. |
| `SpellPanel [school] [args...]` | Stores typed `SpellPanelState { school, fields, active: true, request_count }` (0 to 4 arguments, first is school label) and legacy `ui_panel`. `take_spell_panel_request` returns the request once and sets `active = false` while preserving `request_count`. |
| `MessagePumpLongGreen`, `MessagePumpLongRed`, `MessagePumpShorGreen`, `MessagePumpShortRed` | Stores typed `MessagePumpState { kind, message_id, active, request_count }`. |
| `SglCredit <align> <duration> <key>`, `SglCreditClear` | Appends typed `CreditLineRecord` rows and clears them with counters. |
| `CreditsPause`, `CreditsUnpause`, `CreditSSpeed`, `CreditsReset` | Sets `epilogue.credits_paused` and `epilogue.credits_skip`. `CREDITSPAUSED` and `CREDITSSKIP` read these fields. |
| `EpiText`, `EpiTextHide`, `EpiAlignLeft`, `EpiAlignRight`, `EpiAlignCentre` | Stores epilogue `text_key`, `align`, and `align_left`. |
| `EpiShowLeft`, `EpiShowRight`, `EpiHideLeft`, `EpiHideRight`, `EpiLoadLeft`, `EpiLoadRight` | Stores visible flags and portrait names. |
| `EpiNextPortLeft`, `EpiNextPortRight`, `EpiResetMouseClick`, `UUEpi` | Records portrait-step and advance counts in `EpilogueState`. `UUEpi` is a recorded suspendable intent for the UI layer and does not block headless scripts. |
| `GameOver` | Sets `epilogue.game_over_requested` and `epilogue.active`. Records a `ScriptCommand` event. |
| `HASCRUCIBUSREPAIREDSOMETHING` | Reads `presentation.crucibus_repaired`, which stays false until a repair consumer sets it. |

### G7: world presentation

| Command group | Implemented state and rule |
|---|---|
| Weather, liquid, water, fire | Existing P0 typed `WeatherState`, `LiquidState`, `water_type`, `water_anim_speed`, and `FireRecord` state stay in `presentation`. |
| All `FX_*`, `SlaverStoneEffect`, `MinerEffect`, `FreeMinerEffect`, `DoCartEffects` | Bounded `EffectRecord { name, args }` list. Covers the P2 `FX_Skorn...` name and all remaining corpus and engine-only `FX_*` names. |
| `PlaceFrog`, `PlaceBFlys`, `PlaceFFlys`, `PlaceKraken`, `PlaceBeehive` | Typed `AmbientRecord { kind, name, position, args }` rows. |
| `PlaceDove`, `MoveDove`, `CircleDove`, `RemoveDove` | Typed `DoveState` keyed by lowercase name with `position`, `target_position`, `flying`, flight timer, circling radius, placement flag, and move count. `MoveDove` starts a 5-tick flight and promotes the target position at completion. `FLYING-<name>` reads the flag. |
| `SetInsideLightRadius`, `SetOutsideLightRadius`, `RestoreInsideLightRadius`, `RestoreOutsideLightRadius` | Typed `LightRadiusState` with values, modes, restore counts, and last restore modes. |
| `StealAllPlayersEquipmentAndPlaceAt <pos>` | Clears player held, mirror, left-hand, and equipment slots. Records `EquipmentTheftRecord { character: "P", position, item_ids, cleared }`. |
| `SwapModel`, `SwapObj` | Existing bounded `SwapRecord` list. |
| `SetLiquid`, `SetWaterType`, `SetWaterAnimSpeed`, `AddBigFire`, `Swap*` | P0 behavior unchanged. |

### G8: controller wrappers, filters, sight, and alignment

| Command or predicate | Implemented state and rule |
|---|---|
| `Filter <char> <kind> <action...>` | Parses `Timeout <n>` seconds as `n * 10` ticks, `CompletesOnDamaged`, `FailCompletes`, or another kind. Stores typed `InlineFilterRecord` with action subcommand and arguments. Timeouts and `CompletesOnDamaged` complete during tick processing. |
| `DelayControl <char> <a> <b>` | Stores typed `DelayedControlRecord`. |
| `PushControl <char>`, `PopControl <char>` | Moves pending control sequences into a typed `ControllerStackState` frame and restores the frame on pop. Tracks push and pop counts. |
| `SwitchOnSightOfPlayer <char> <action...>` | Stores typed `SightTriggerRecord`. On explicit `GiveSightOfPlayerTo`, `notify_sight_of_player`, or tick sight detection, fires once. `SetScriptFlagControl` queues the flag and `PopControl` pops the stack. Other actions stay recorded and marked unapplied for P6.4 execution. |
| `GiveSightOfPlayerTo <char>` | Adds the character to `presentation.sight_of_player` through `notify_sight_of_player`, completes sight filters, and fires sight triggers. |
| `SynchronizeWith`, `RunAwayFrom`, `SpiderAttack`, `SpiderOn`, `SpiderBite`, `NotificationControl`, `SwitchOnScriptFlag`, `ToScriptStanceControl`, `ToStanceControl` | Record typed `SpecialControlRecord` entries and counters instead of returning AI unsupported errors. |
| `AggressiveSpider <char>` | Adds the character to `presentation.aggressive_spiders` and records a special control entry. |
| `AddControl` | Supported AI subcommands still execute in `AiEngine`. Missing named positions, unknown targets, and wrapper subcommands fall back to recorded `ControlSpec` rows without aborting the script. `AddControl <char> FILTER ... SetScriptFlagControl <flag>` P0 behavior is unchanged. |
| `SetGoodBad <char> [good\|bad\|neutral]` | Default is `good` for the one-argument shipped form. Sets `CharacterAiState::alignment` when the character is live and `presentation.factions` keyed by lowercase name. Invalid modes return `InvalidState`. |
| `CC-<char>` | True when the character exists, is alive, has no active capture timer, and its linked AI actor is idle. |
| `Flying-`, `CanSee-`, `ISINVISIBLE-` | `FLYING-` reads dove flight state. `CANSEE-` reads the sight set. `ISINVISIBLE-` reads `!Character.visible`. |
| `INCOMBAT` and `INCOMBAT-<char>` | Bare `INCOMBAT` reads player AI combat state. Prefixed `INCOMBAT-` keeps combat/AI routing. |

### G9: world travel, carts, and predicate state

| Command or predicate | Implemented state and rule |
|---|---|
| `EnableTeleport`, `DisableTeleport`, `EnableMover` | Existing typed teleport and mover tables. |
| `MoveCart <id> <dir>` | Initializes cart positions from `levels/<level>/rtr.dat` (`x,y,model` / name / terminator). `cartN` maps to id `N`. `slaverstone` maps to id `0`. Each move advances one 256-unit map cell in the given direction and records direction and count. |
| `CARTINAREA-<id>-<area>` | `SessionEntityContext::cart_position` returns the typed cart position. `EntityStore` tests its area rectangles. |
| `CARTXPASTPOSID-`, `CARTYPASTPOSID-` | Compare the cart axis coordinate against a named position center. |
| `GOTORE-<n>` | Counts `diingot` units recursively in the player backpack and compares against `n`. The shipped `mine.s` path uses `GOTORE-100` and then deletes 100 `diingot` units. |
| `SetLevelSet <name> [on\|off\|value]` | Stores a typed boolean in `presentation.level_sets`. |
| `CREDITSPAUSED`, `CREDITSSKIP` | Read epilogue credit state. |
| `ISPLAYING-` | Existing audio slot predicate. |

### G10: timing, VIG replacement, and save-load hooks

Clock-based `Wait`, map-entry hook order, source-order VIG polling, duplicate VIG replacement, `LoadScript`/`UnloadScript` VM index rebuild, and `RunS`/`TryRunS` behavior from P0 remain covered by `tests/session_closure.rs`.

Save-load hook behavior stays off for `load_from_path`. `ghidra/notes/vm-runtime.md` lists `FUN_005f46e0` callers `0x596d04` (level load) and `0x4c8ab0` (load/save logic), and `0x598190` has an inline `EnteringMap`/`TempSetup` sequence. That evidence is ambiguous about save restore. Re-running `SETUP`/hooks on save restore also risks changing saved flags and entities, and the untouched `save-1` test requires byte-identical resave. The remaining RE task is recorded below.

## 4. Save and snapshot wiring

Typed `s_script.sav` sections decode on `load_from_path`:

- `QUESTLOG` -> `GameSession::quest_log()` and `GameSnapshot.quest_log`.
- `CHAR_MACRO_MAN` -> `GameSnapshot.script_meta.macros`.
- `HEX_STONE` -> `GameSnapshot.script_meta.hex_stones`.
- `HEXCOMPLIST` -> `GameSnapshot.script_meta.hex_compass`.
- `CHARSET` -> `GameSnapshot.script_meta.charsets`.
- Header `unknown` word `DAT_01E786A0` -> `remembered_ep` when nonzero.

On save, each section encodes live typed state only when it differs from the decoded baseline payload. Untouched `save-1` resave remains byte-identical. Fresh saves emit valid typed payloads for `QUESTLOG`, `CHAR_MACRO_MAN`, `HEX_STONE`, `HEXCOMPLIST`, and `CHARSET`.

`GameSnapshot` adds `script_meta` and `remembered_ep`. `persistent_snapshot()` clears the runtime-only `profile_flags` and `mcap_overrides` maps and normalizes per-character `CharacterAiState` to default, matching the current save/load model. Typed persisted sections and `quest_log` remain in the persistent snapshot. Quest updates use the #81 completed-state semantics (`QUEST_ACTIVE=1`, `QUEST_COMPLETED=0`); the legacy `field_a=0` active-entry issue is documented in `docs/notes/journal-ui.md`.

## 5. Tests and results

### Synthetic tests

`tests/session_closure_p1.rs` adds 5 tests:

- `p1_g1_quest_progression_profiles_and_messages_are_typed`
- `p1_g2_macros_hex_charset_mcap_gainmp_and_save_sections`
- `p1_g6_ui_panels_message_pump_epilogue_and_credits_state`
- `p1_g7_world_props_doves_lights_effects_and_theft_state`
- `p1_g8_g9_filters_sight_controls_cart_and_special_predicates`

Targeted command:

```text
cargo test --test session --test session_integration --test session_ai_combat --test session_closure --test session_closure_p1 --test session_hardening
```

Result: 33 passed, 0 failed, 2 ignored.

Full default run:

```text
cargo test --lib --tests --no-fail-fast
```

Result: 56 test binaries, 507 passed, 0 failed, 42 ignored.

Formatting:

```text
cargo fmt -- --check
```

Result: clean.

### Original-data ignored tests

All ignored tests use `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`.

`tests/session_closure_p1_real_data.rs` (4 passed):

- `original_all_maps_load_audit_p1_histogram` — 58 maps, zero script errors, empty error histogram.
- `original_eriv_global_setup_typed_state_and_diamond_cart_predicates` — 47 macro entries, 15 hex stones, 131 hex compass entries, 21 mcap overrides, `charset` table populated, `HSACTIVE-` state, `diamond` `rtr.dat` cart positions, `CARTINAREA-` before and after `MoveCart`.
- `original_typed_script_sections_roundtrip_after_mutation` — loads `save-1`, mutates quest, compass, charset, hex stone, and macro state, saves, reloads, and verifies decoded typed state.
- `original_eriv_ferryman_and_save1_still_behave_after_p1_closure` — fresh `eriv` load, ferryman wait flow, quest `ql001`/`ql002`, and `save-1` round-trip persistent snapshot equality.

Existing ignored suites also pass:

```text
cargo test --test session_closure_p1_real_data --test session_closure_real_data --test session_real_data --test session_ai_combat -- --ignored
```

Result: 14 passed, 0 failed (4 + 6 + 2 + 2). `session_real_data` still reports byte-identical `s_main.sav`, `s_script.sav`, and `s_ai.sav` for untouched `save-1`.

## 6. Remaining P2 items and open semantics

1. **Save-load `EnteringMap`/`TempSetup` call path.** `FUN_005f46e0` caller `0x4c8ab0` and inline `0x598190` need focused disassembly to decide whether save restore runs map hooks. Save restore currently keeps hooks off to preserve byte-identical untouched saves.
2. **Profile and mcap persistence.** `profile_flags` and `mcap_overrides` live in typed runtime state only. The opaque `CHAR_PROFMAN` and `CHARINFO` payloads remain untouched. A typed codec is needed for save/load continuity.
3. **UI and cutscene consumers.** `ShopPanel` and `SpellPanel` requests are consumed by the shop (#77) and spell (#76) screens. `MessagePump*`, epilogue text/portrait/credits, `GameOver`, and HUD message duration still need final UI consumers. Remaining typed presentation intent stays in the session state.
4. **AI execution of wrappers.** `Filter` actions, `SwitchOnSightOfPlayer` non-flag actions, `RunAwayFrom`, `Spider*`, `DelayControl` timing, and `SynchronizeWith` are recorded state. Full controller execution belongs to P6.4.
5. **World presentation consumers.** Doves, ambient props, light radii, FX records, `StealAll...` item placement, and water/weather state need P6.3 renderer and gameplay consumers.
6. **Open field assumptions.** `AwardEP`/`ChangeXP` use `Character.ep` (`+0x34`). `GainMP` uses `Character.secondary[0]`. `ResetStats` resets definition defaults and live HP/EP. `SetGoodBad` does not feed combat damage relation yet. `HASCRUCIBUSREPAIREDSOMETHING` stays false until a repair workflow sets it. `GOTORE-<n>` counts `diingot`. `MoveCart` uses a one-cell step and `rtr.dat` positions. `Capture` uses parsed duration milliseconds or a one-tick default for completion waits.
7. **Zero-use command rejects.** The 12 engine-only action commands in section 1.2 keep explicit unsupported errors. No corpus path reaches them.
8. **Not present in the dispatch map.** `BookPanel`, `KeyPanel`, `MapPanel`, `SetLight*`, and `MoveObject` have no `ACTION_COMMANDS` entry or corpus call site. The VM rejects them as unknown commands unless a future registry change adds them.
