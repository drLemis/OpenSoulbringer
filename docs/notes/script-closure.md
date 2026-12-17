# P6.2 Script Command and Predicate Closure Audit

Status: closure audit, 2026-12-17. This audit changes no Rust code, makes no commit, and does not launch the original game. All corpus reads are read-only.

Inputs: `docs/SCRIPT_LANG.md`, `src/script/commands.rs`, `src/script/parser.rs`, `src/script/vm.rs`, `src/script/host.rs`, `src/session/**`, `src/entity/script.rs`, `src/inventory/commands.rs`, `src/dialogue/dialogue.rs`, `src/ai/script.rs`, `src/combat/mod.rs`, `src/audio/commands.rs`, `docs/notes/session-implementation.md`, `docs/notes/session-ai-combat.md`, `docs/notes/stage-6-plan.md`, and `ghidra/notes/*`.

Audit tool: `ghidra/scripts/script_audit_corpus.py`. Run it with:

```text
python ghidra/scripts/script_audit_corpus.py E:\SteamLibrary\steamapps\common\Soulbringer out.json
```

The tool parses all 69 `data/script/*.s` files, counts command and predicate use, maps commands to the current `GameSession` routing tables, and emits the JSON used to build the matrices below. The counts are static corpus counts, not runtime traces. Runtime reachability of individual VIG branches still needs scenario tests.

## 1. Audit Summary

| Metric | Value |
|---|---:|
| Shipped scripts (`*.s`) | 69 |
| `maps.dat` entries | 58 |
| NWOBJ map names | 50 |
| Map scripts (script stem in `maps.dat`) | 58 |
| Global or helper scripts | 11 (`chars`, `common`, `demo`, `doors`, `hcompass`, `hexstns`, `macros`, `mirespit`, `setup`, `shops`, `xp`) |
| Corpus command uses | 20,734 |
| Distinct corpus first-token commands | 267 |
| - In `ACTION_COMMANDS` | 262 |
| - Builtins used as first tokens | 5 (`loadscript`, `logoff`, `logon`, `runs`, `trytoruns`) |
| All `BUILTIN_COMMANDS` | 14 |
| Control keywords (`CONTROL_KEYWORDS`) | 9 |
| Block keywords (`SETUP`, `VIG`, `END`) | 3 |
| Distinct `ACTION_COMMANDS` total | 340 (78 have zero corpus use) |
| Distinct condition atoms | 2,001 |
| Condition atom uses | 4,066 |
| Deferred-false predicate atoms / uses | 59 / 67 |

### 1.1 Command status counts

| Current status in `GameSession` | Distinct | Uses | Meaning |
|---|---:|---:|---|
| `vm` | 7 | 2,636 | Owned by `ScriptVM`: `Set`, `Add`, `AddTo`, `Remove`, `ClearFlags`, `RunS`, `TryToRunS` |
| `session_control` | 3 | 30 | `LoadScript`, `LogOn`, `LogOff`. partial session state only |
| `session_implemented` | 10 | 1,195 | Accepted state or event, but partial (see open matrix) |
| `session_hook` | 18 | 2,711 | Accepted placeholder counters/lists with no gameplay effect |
| `dialogue` | 17 | 3,711 | `Dialogue::handle_command`. voice/choice/message/profile state |
| `inventory` | 15 | 680 | `CommandProcessor`. item/gold/shop state |
| `entity` | 25 | 3,725 | `EntityStore`. characters, doors, reveal, world objects |
| `ai` | 20 | 1,810 | `AiEngine::handle_script_command`. controllers |
| `combat` | 11 | 271 | `CombatState::handle_command`. damage, damaged bit, reward hooks |
| `audio_unrouted` | 12 | 456 | Module exists in `src/audio/commands.rs`. session host returns `UnsupportedCommand` |
| `ai_unsupported_error` | 7 | 927 | Routed to `AiEngine`, which returns `AiError::UnsupportedCommand` |
| `unsupported_error` | 122 | 2,582 | Session host returns `SessionError::UnsupportedCommand` |

Error-returning commands total 141 distinct commands and 3,965 uses (19.1% of corpus command uses). Placeholder hooks total 18 distinct commands and 2,711 uses (13.1%). Partial session state totals 13 commands and 1,225 uses, including `LoadScript`, `LogOn`, and `LogOff`.

### 1.2 Predicate status counts

| Status | Distinct atoms | Uses |
|---|---:|---:|
| `vm` (variable/flag presence and comparisons) | 725 | 1,650 |
| `constant` (`FALSE`) | 1 | 358 |
| `implemented` (timers, dialogue, inventory, entity, AI, combat predicates) | 1,216 | 1,991 |
| `deferred_false` | 59 | 67 |

Deferred-false predicate forms:

| Form | Uses | Atoms | Scripts | Evidence |
|---|---:|---:|---|---|
| `CC-<char>` | 39 | 35 | ash, blands, blood, emoors, eriv, faith, moon, newhex, nforest, thard, wsoul1 | Session has no `cc-` prefix route. Exact `cc-` arm does not match prefixed atoms. Handler `0x5f1060` not traced. |
| `HSACTIVE-<stone>` | 16 | 15 | hexstns, lilith | Session has no `hsactive-` prefix route. Handler `0x5f2cb0`. hex stone state missing. |
| `CARTINAREA-<id>-<area>` | 4 | 4 | diamond | Entity prefix matches, but `EntityContext::cart_position` has no session implementation, so the predicate returns false. |
| `FLYING-<dove>` | 3 | 1 | emoors, obelisk | No session route. Handler `0x5f12b0`. |
| `EPCHANGED` | 2 | 1 | newhex | Session returns false. Handler `0x5f2ac0`. |
| `CREDITSPAUSED`, `CREDITSSKIP` | 2 | 2 | wsoul | Session returns false. Handlers `0x5f1500`, `0x5f1540`. |
| `GOTORE-<n>` | 1 | 1 | mine | Session exact arm `gotore` does not match `GOTORE-100`. Handler `0x5f1bc0`. |

Registered original predicates with zero corpus use and no session route: `ISPLAYING-`, `ISINVISIBLE-`, `CARTXPASTPOSID-`, `CARTYPASTPOSID-`, `HASCRUCIBUSREPAIREDSOMETHING`. `ISPLAYING-` has a working module handler in `src/audio/commands.rs` but the session does not route it.

## 2. Current Session Routing and Observed Gaps

`GameSession::dispatch_action_strings` (`src/session/host.rs`) uses this order:

1. `dispatch_ai_combat_action`: `ai::is_ai_command` first, then `AddControl` AI attempt, then `combat::handles_command`.
2. Session explicit match: `Wait`, `LoadScript`, `UnloadScript`, `RunS`/`TryToRunS`/`RunSetup`, `LogOn`/`LogOff`, `Pause`/`UnPause`, `Abort`/`CancelAbort`, debug controls, `SetPCModel`, macro/hex/quest hooks, `SetCharSet`, filters and control hooks, messages, profiles, `RememberEP`, `ResetStats`.
3. `dialogue::handles_command`.
4. Inventory command list (`is_inventory_command`).
5. `entity::handles_command`.
6. `Err(SessionError::UnsupportedCommand)`.

`GameSession::predicate_with_variables` (`src/session/host.rs`) handles timers and `Speaking`/`MenuExit`, then `MSG-`, `LANG-`, combat prefixes (`DAMAGED-`, `ISDEAD-`, `INCOMBAT-`), AI prefixes (`LOCKED-`, `CANBEHIT-`, `ISFROZEN-`), inventory prefixes (`AFFORD-`, `ISEQUIPED-`, `ISINSHOP-`, `ISEXAMINED-`), `POS-` (entity then inventory), and `entity::handles_predicate`. Unknown atoms return `false`, which matches the original default handler for absent CFlags entries.

Observed gaps that block closure even when no error is returned:

- `GameSession` never invokes `AudioEngine::handle_command_tokens`. All 12 corpus audio commands outside the dialogue overlap return `UnsupportedCommand`. `AudioRuntime` in `src/app/common.rs` routes only dialogue voice lines.
- `Wait` converts its numeric argument to session ticks. The original handler computes a deadline with clock `0x00709bf0` and multiplier `0.0015`, then pumps `0x5edbd4` until the deadline, skip flag `0x0355910c`, or `FUN_00689ba0`. The exact clock unit and skip predicate need RE.
- `EnteringMap` and `TempSetup` are not invoked after map load. Original `FUN_005f46e0` runs the SETUP block, then VIG `EnteringMap`, then VIG `TempSetup`.
- Bookkeeping hooks `AddMacroEntry`, `AddMacroEntryLoop`, `AddHexStone`, `DoHexStone`, `ActivateHexStone`, `HexCompass`, `QLAdd`, `QLRemove`, and `QLDelete` only increment counters. Save sections `CHAR_MACRO_MAN`, `HEX_STONE`, `HEXCOMPLIST`, and `QUESTLOG` remain opaque.
- `SetGoodBad`, `SetMCap`, `GiveSightOfPlayerTo`, `SwitchOnSightOfPlayer`, `DelayControl`, `PushControl`, `AddFilter`, `AddControl` fallback subcommands, and `WaitUntilDamaged` only record counters or tuples.
- `AwardEP` and `ChangeXP` emit `RewardHook` entries. They do not update EP or XP state. `RememberEP` checks `args.first()` but corpus calls it with zero arguments, so it does nothing.
- `ResetStats` records a `ScriptCommand` event only. It does not reset the character definition stats.
- `SetCharSet` stores a `map -> charset` pair in `script_hooks.charsets`. No consumer reads it, and it is not saved in a typed section.
- `AddControl` calls the AI engine first. Supported subcommands schedule an AI controller. Unsupported wrapper subcommands fall back to the hook counter. Subcommand counts across the corpus: `Capture` 742, `MoveCDir` 130, `DelayControl` 112, `MoveC` 99, `MeleeAttackBLands` 70, `AttackDemo2` 61, `LookAtTurn` 44, `MeleeAttack` 41, `LookAtTurnFollow` 28, `Filter` 26, `EngagePoint` 26, `TDCapture` 25, `SetScriptFlagControl` 23, `Engage` 15, `StaticMeleeAttackBLands` 9, `SynchronizeWith` 6, `Wander` 4, `PopControl` 3, `RestrictedWanderButAttackOnSight` 1, `MoveC_1tel` 1, `LookAt` 1, `WanderNotFar` 1, `WanderInRectangle` 1, `LookAtFollow` 1.
- `SwitchOnSightOfPlayer` subcommands: `AttackDemo2` 217, `LookAtTurnFollow` 33, `RunAwayFrom` 19, `SetScriptFlagControl` 16, `AttackDemo` 16, `MeleeAttackBLands` 14, `PopControl` 10, `SpiderAttack` 2, `LookAtFollow` 1.
- `AddFilter` kinds: `DontGoFarFrom` 44, `FilterToStart` 33, `KeepPositionD` 29, `CompletesOnDamaged` 23, `Timeout` 11, `CompletesOnSightOfPlayer` 1.
- `Filter` kinds: `Timeout` 33, `CompletesOnDamaged` 21, `FailCompletes` 4.
- `Capture` argument forms: 497 two-argument uses, 4 ten-argument `Notifies` uses, 1 five-argument `notify` use. `TDCapture` forms: 8 six-argument uses, 4 thirteen-argument uses.
- `EngageAndFace` is routed to the AI engine, but the original handler blocks until the target is dead, close, or timed out before `Face`. The current handler installs an engage controller and returns.
- `LoadScript` only updates `loaded_script_files` and `current_script`. All scripts are parsed and registered at session startup. `UnloadScript` removes the file name from the set only. Exact on-demand load, replacement, and unload behavior from `0x4d9ec4`/`0x603840`/`0x5c9b24` is not modeled.

## 3. Closure Groups and Required Semantics

The groups below group commands by shared state and engine layer. Unknown behavior is marked as needing RE. Do not guess formulas, timings, or field meanings.

### G1 Quest, reward, profile, and message state

Commands: `QLAdd`, `QLAddScroll`, `QLRemove`, `QLDelete`, `AwardEP`, `ChangeXP`, `RememberEP`, `EPCHANGED`, `ResetStats`, `Message`, `MessageId`, `MessagesOff`, `MessagesOn`, `ChangeProfileToIdentified`, `ChangeProfileToNotDestiny`, and related engine-only profile commands.

Required state and semantics:

- Add a typed `QuestLog` store with entries matching the `QUESTLOG` save section: three counted strings plus two `u32` values (`ghidra/notes/save-serialization.md` section 4.2.9). `QLAdd` uses `qlNNN qltNNN qlbNNN`. `QLRemove` and `QLDelete` take one quest id. Handler VAs: `QLAdd` `0x5eb1b0`, `QLAddScroll` `0x5eb189`, `QLRemove` `0x5eb0d6`, `QLDelete` `0x5eb04f` (`dispatch-map.tsv`). Duplicate id policy and the two `u32` fields need RE.
- Extend `Character` progression state for `AwardEP` (`0x5eb2c5`), `ChangeXP` (`0x5eaf08`), and `RememberEP` (`0x5f68d0`). `RememberEP` copies player `char+0x34` into `DAT_01e786a0` per `ghidra/notes/entities.md`. The exact character field for `ChangeXP` remains open in `ghidra/notes/ai-combat.md` section 5.6. Decode `EPCHANGED` (`0x5f2ac0`) with that stored value.
- Give `ResetStats` (`0x5f6894`) a definition/stat reset path. The note marks `definition_node+0x14` clearing as likely.
- Profile commands `ChangeProfileToIdentified` (`0x5eaf88`) and `ChangeProfileToNotDestiny` (`0x5eafba`) must update the `ProfileRegistry` used by dialogue and portraits, not only a session map. The corpus pairs them with profile names such as `Mcitizen_AllisHam`.
- `Message` (`0x5e9d03`/`0x5e9ca6`) and `MessageId` need a HUD message event consumer with duration. `MessagesOff` and `MessagesOn` gate message display. Verify the exact suppression scope in the original.

### G2 Macro, hex stone, character set, and animation configuration

Commands: `AddMacroEntry`, `AddMacroEntryLoop`, `AddHexStone`, `DoHexStone`, `ActivateHexStone`, `HexCompass`, `DestroyHexCompass`, `GainMP`, `SetCharSet`, `SetMCap`, and predicate `HSACTIVE-`.

Required state and semantics:

- Add a typed macro store matching `CHAR_MACRO_MAN`: count plus entries with optional counted string, two `u32` values, 15 dwords, 15 bytes, and 15 words (`ghidra/notes/save-serialization.md` section 4.2.8). `macros.s` builds 47 macro entries. Handler VAs are in `dispatch-map.tsv` (`0x5eb3a1`, `0x5eb33e`, `0x5eb36f`, `0x5eb30d`). Field meanings need RE.
- Add typed hex stone and hex compass state matching `HEX_STONE` and `HEXCOMPLIST`: 15 six-field entries for stones, 131 strings for compass entries in the reference save. Use handler VAs `0x5edadd` (`AddHexStone`), `0x5eda80` (`DoHexStone`), `0x5edab8` (`ActivateHexStone`), `0x5e9a3a` (`HexCompass`), and `0x5e9a21` (`DestroyHexCompass`). `HSACTIVE-` (`0x5f2cb0`) reads this state. `GainMP P 1000` (`0x5c054c`) is called once per reached hex in `hexstns.s`. Its exact MP field needs RE.
- `SetCharSet` stores 234 pairs from `chars.s`, `common.s`, and other scripts. Save section `CHARSET` has 58 pairs. Identify the runtime consumer and save/load mapping. The handler path needs RE from `0x5eaf..` region.
- `SetMCap` (`0x5eb3d3`, 21 uses in `chars.s`) configures mocap/action overrides. Decode `0x673c90` and expose the state to the animation layer.

### G3 Dialogue animation, capture, sequence, sword, and door wait

Commands: `Capture`, `TDCapture`, `SequenceLoops`, `SequenceRandomlySelects`, `MoveC_1tel`, `DrawSword`, `DrawSwordRemember`, `UndrawSword`, `UndrawSwordRemember`, `UUDoorStill`, `DoAction`, `PlayChopCapture`.

Required state and semantics:

- `Capture` (`0x5ed2b7` -> `0x5f6328`) is a blocking animation/capture command with two-, five-, and ten-argument forms. The notify forms queue named VIG calls after millisecond offsets. Model capture playback as a resumable animation state with scheduled VIG notifications. The animation timing and `special` semantics need RE. `Capture` has 30 uses in `hexstns.s` and 13 in `emoors.s` SETUP.
- `TDCapture` shares handler block `0x5c5e57` in G7 and takes 6 or 13 arguments (`dontplay`, `notify`, or `notifies`). It adds a position id and timed notifications. It needs the same animation and notification scheduler.
- `SequenceLoops` and `SequenceRandomlySelects` are G7 handlers that modify a character animation sequence mode. Store loop/random sequence state on the character/actor and drive the animation layer. Exact selection order and RNG source need RE.
- `MoveC_1tel` resolves a teleport/animation identifier through tables `0x02183784`/`0x0218378c` and a destination posid, then calls renderer vtable `+0xfc` (`0x5ca430`, `ghidra/notes/entities.md` section 8.1). It is called in `eriv` intro and dialogue. The exact transition and animation behavior needs RE.
- `DrawSword`, `UndrawSword`, `DrawSwordRemember`, and `UndrawSwordRemember` change drawn-weapon state and restore or remember it. `UndrawSwordRemember` is the first command in `eriv` `TalkToAllis`.
- `UUDoorStill` blocks while the door state is in `{4, 8, 16}` (`0x5ec9d4` -> `0x5f5af4`, `ghidra/notes/entities.md` section 8.3). Implement it as a resumable wait on door state.
- `DoAction` (`0x5c2058`, 4 uses in `faith` and `gthor`) and `PlayChopCapture` (1 use in `lilith`) need handler research before implementation.

### G4 Camera, fade, and cutscene presentation

Commands: `CamCut`, `CamPan`, `CamCentre`, `FreeCam`, `NormalCam`, `CamNLock`, `SetCamMoveConstant`, `SetCamMoveNormal`, `UUCameraComplete`, `Fade`, `UUFade`, `PalFade`, `PleaseSteveDontMessWithTheLightingAfterThisVignette`, `PhotoOn`, `PhotoOff`, `HideMouse`, `ShowMouse`, `ShowTeleportNames`, `HideTeleportNames`.

Required state and semantics:

- Add a session camera model driven by `cam.dat` records (eye and target each 3 world integers, plus name. `ghidra/notes/world-load.md` section 5.1). G5 handlers are `0x5f0990`: `CamCut` (three forms), `CamPan` (three forms), `CamCentre`, `FreeCam`, `NormalCam`, `CamNLock`, `SetCamMoveConstant`, and `SetCamMoveNormal` (`dispatch-map.tsv`). Record camera presets, interpolation targets, movement mode, and cut/pan state as events for the P6.3 camera.
- `UUCameraComplete` (`0x5c10dd`) blocks until camera interpolation completes. Implement it as a resumable wait on camera state.
- `Fade` and `UUFade` need overlay fade state and a blocking completion wait. `PalFade` (`demo.s` only) changes palette fade state. `PleaseSteve...` restores lighting/camera state after vignette effects. Exact curves and units need RE.
- `PhotoOn`/`PhotoOff` (19 uses each, 13 maps), `HideMouse`/`ShowMouse`, and `ShowTeleportNames`/`HideTeleportNames` are presentation/UI state. Route them to P6.1 UI or P6.3 renderer overlays.

### G5 Audio script routing

Commands: all 12 `audio_unrouted` corpus commands (`PlaySFX`, `PlaySFXPerson`, `PlaySFXPosid`, `PlayMusic`, `PlayLoopedMusic`, `PlayLoopSFXArea`, `PlayLoopSFXPerson`, `PlayLoopSFXPosid`, `AttachLoopSFXArea`, `StopSFX`, `SamplesOn`, `SamplesOff`) and `ISPLAYING-<wav>`. Engine-only audio names are listed in the non-corpus table.

Required state and semantics:

- `src/audio/commands.rs` already implements `PlaySFX*`, `PlayLoopSFX*`, `AttachSFX*`, `AttachLoopSFX*`, `StopSFX`, `FadeSFX`, `NextAreaSFXRandom`, `SamplesOn/Off`, `PlayMusic`, `PlayLoopedMusic`, and `ISPLAYING-`. Command semantics are documented in `ghidra/notes/audio-bink.md` section 5.
- Route script audio commands from `GameSession` to an audio command sink or queue. Connect that queue to `AudioEngine` and the app audio runtime. Do not route `Say`, `QuickSay`, `UnimportantSay`, or `UUSay` twice: `Dialogue` already owns them and the app routes voice lines from the dialogue view.
- `SamplesOff` blocks new game SFX only. It does not block music or voice (`ghidra/notes/audio-bink.md` section 5.4).
- `PlayMusic STOP!` and `PlayMusic 0` stop current music by failed open. Missing files do not crash.
- Route `ISPLAYING-<wav>` to the active SFX slot state.

### G6 UI panels, message pump, epilogue, and game over

Commands: `ShopPanel`, `SpellPanel`, `MessagePumpLongGreen`, `GameOver`, `SglCredit`, `SglCreditClear`, `CreditsReset`, `CreditsUnpause`, `EpiText`, `EpiAlignLeft`, `EpiAlignRight`, `EpiShowLeft`, `EpiShowRight`, `EpiHideLeft`, `EpiHideRight`, `EpiLoadLeft`, `EpiLoadRight`, `EpiNextPortLeft`, `EpiNextPortRight`, `EpiResetMouseClick`, `EpiTextHide`, `UUEpi`.

Required state and semantics:

- `ShopPanel <shop> <a> <b> <keeper> <mode>` passes shop id, keeper, mode (`BUYSELL`, `REPAIR`, `IDENTIFY`), and two integer factors to `0x5a8200` (`ghidra/notes/items.md` section 5.1 and section 6). Add a shop-panel request state for P6.1 UI. The price formula is still open in `ghidra/notes/items.md` section 6.
- `SpellPanel` has 14 uses in `newhex` and `nforest`. Handler research is needed.
- `MessagePumpLongGreen` has 3 uses in `moon`, `nforest`, and `talen`. Other message pump variants are engine-only. Model a suspendable message-pump state for UI.
- `GameOver` (`0x5eac3e`, `newhex` and `wsoul`), `SglCredit`, `CreditsReset`, `CreditsUnpause`, and the `Epi*` / `UUEpi` commands belong to the `wsoul` epilogue and ending. Route them to P6.1 UI state and cutscene flow. Exact argument handling needs RE from the G3 handlers.

### G7 World presentation: weather, water, fire, effects, props, light, models

Commands: `CueHail`, `CueMist`, `CueRain`, `CueSand`, `CueSnow`, `CueWind`, `SetWeather`, `UpdateWeather`, `SetLiquid`, `SetWaterType`, `SetWaterAnimSpeed`, `AddBigFire`, all `FX_*` commands in the corpus, `SlaverStoneEffect`, `MineEffect`, `FreeMinerEffect`, `DocartEffects`, `PlaceKraken`, `PlaceBeehive`, `PlaceFrog`, `PlaceBFlys`, `PlaceFFlys`, `PlaceDove`, `MoveDove`, `CircleDove`, `RemoveDove`, `SetInsideLightRadius`, `SetOutsideLightRadius`, `RestoreInsideLightRadius`, `RestoreOutsideLightRadius`, `SwapModel`, `SwapObj`, `StealAllPlayersEquipmentAndPlaceAt`.

Required state and semantics:

- Add a typed world-presentation state per map: weather cue values and active weather, liquid surface parameters and water type/animation speed, fire/effect instances with coordinates/targets, placed ambient creatures/props, light radius overrides, and model/object swap records. Emit events and keep deterministic state so replay and save checks stay stable.
- `Cue*` and `UpdateWeather` are called from `common.s` `CueWeather`, which is called from `eriv` `TempSetup`. All five cue handlers and `UpdateWeather` (`0x5bebc2`) must run without error on `eriv` map load.
- `SetWeather` uses 8 arguments (`0x5becaf`, token count 9). It is called in 29 scripts, usually in `TempSetup`. Decode the G6 handler before assigning field meanings.
- `SetLiquid`, `SetWaterType`, and `SetWaterAnimSpeed` are G6 handlers (`0x5bf061`, `0x5c1fc7`, `0x5c2006`). `eriv` `TempSetup` calls `SetLiquid` and `SetWaterType`. Store parameters for P6.3 rendering.
- `AddBigFire` and the `FX_*` family are G6 handlers with positions or target ids. They need effect instance state and renderer support. `FX_PuzzleBurn`, `FX_PuzzleFreeze`, and `FX_PuzzleManifest` are used 152 times in `stemptop` and `diamond`. `FX_Torch` has 176 uses in 10 maps, including several `TempSetup` blocks. Every distinct `FX_*` name needs handler decoding before implementation.
- `SwapModel` has 374 uses, but 363 are inside `common.s` `CheckChars` with condition `FALSE`. The remaining 11 uses are in `faith`, `gthor`, `guild`, `msewer`, and `wsoul` `TempSetup` or story VIGs.
- `PlaceFrog`, `PlaceBFlys`, `PlaceKraken`, and `PlaceBeehive` block `TempSetup` or `SETUP` in `efens`, `tortoise`, `dune`, and `voc1`. They need prop/creature spawn state even if the visual is simple.

### G8 Controller stack, filters, sight, timing wrappers, faction, and animation control

Commands: `AddControl`, `DelayControl`, `PushControl`, `PopControl`, `NotificationControl`, `Filter`, `AddFilter`, `SwitchOnSightOfPlayer`, `GiveSightOfPlayerTo`, `SwitchOnScriptFlag`, `SetScriptFlagControl`, `SynchronizeWith`, `RunAwayFrom`, `SpiderAttack`, `SpiderOn`, `SpiderBite`, `AggressiveSpider`, `WaitUntilDamaged`, `SetGoodBad`, `SetMCap`, and the AI controller commands whose fidelity depends on P6.4 (`EngageAndFace`, filter behavior, attack wrappers).

Required state and semantics:

- Model the G7 controller stack and filters in `AiEngine`: push/pop, delay control, inline filter with timeout/completion/failure, filter kinds, and sight trigger wrappers. Handler family covers `0x5c6xxx..0x5c7xxx` and AI vtable methods `+0x174`, `+0x188`, `+0x1b8`, `+0x1cc`, `+0x1d8` (`ghidra/notes/ai-combat.md` section 4).
- `SetScriptFlagControl` sets a script flag when a control completes or a condition fires. `SynchronizeWith` synchronizes with another character action. `RunAwayFrom` and `SpiderAttack` are control actions used inside `SwitchOnSightOfPlayer` or `AddControl`. Their exact movement behavior needs RE.
- `WaitUntilDamaged` (`0x5c4ddf` -> `0x5c9a50`) is called in `eriv` SETUP before `AddFilter`. `ghidra/notes/ai-combat.md` calls it a controller/flag query. Do not assume it blocks. Decode its actual effect before implementing.
- Decode `SetGoodBad` (`0x5eaf2f`) for character faction or alignment state. It has 75 uses in `faith`, `guild`, `jake`, `thard`, `tortoise`, `tpalace`, and `well`.
- Decode `SetMCap` (`0x5eb3d3`) and `AggressiveSpider` (`9` uses in `hadesrim` and `msewer`).

### G9 World travel, carts, and predicate state

Commands and predicates: `EnableTeleport`, `DisableTeleport`, `EnableMover`, `MoveCart`, `SetLevelSet`, `CC-`, `CARTINAREA-`, `FLYING-`, `GOTORE-`, `HSACTIVE-`, `EPCHANGED`, `CREDITSPAUSED`, `CREDITSSKIP`, `ISPLAYING-`, `ISINVISIBLE-`, `CARTXPASTPOSID-`, `CARTYPASTPOSID-`, `HASCRUCIBUSREPAIREDSOMETHING`.

Required state and semantics:

- Add teleport/mover enable tables for `EnableTeleport` and `DisableTeleport` (`0x546304`/`0x546394` paths, `ghidra/notes/entities.md` section 8.3) and `EnableMover`. `TempSetup` calls `DisableTeleport` in 20 maps. Basic map travel depends on this state.
- Add cart records and cart positions for `MoveCart` and `CARTINAREA-` (`0x482cc8`). `diamond.s` drives `MoveCart` from `HALFSEC` VIG `cart-logic` and gates the mine sequence with four `CARTINAREA-` predicates. The current session context returns no cart position.
- Decode `CC-<char>` (`0x5f1060`, 39 uses in 11 scripts). `eriv` VIG `RemoveSpider` requires `CC-ER_SPIDER_2`. The meaning is not in the current notes.
- Route `HSACTIVE-` to hex stone state from G2.
- Decode `FLYING-` (`0x476da4`), `GOTORE-` (`0x5f1bc0`), `EPCHANGED` (`0x5f2ac0`), and credit predicates from the G1/G6 state.
- Route `ISPLAYING-` to audio slot state from G5. Add explicit typed handling for the four zero-use registered predicates or record them as explicit rejects with rationale.

### G10 VM timing, VIG/map hooks, script loading, and debug controls

Commands and keywords: `Wait`, `LoadScript`, `UnloadScript`, `RunS`, `TryToRunS`, `RunSetup`, `Pause`, `UnPause`, `Abort`, `CancelAbort`, `StepMode`, `SWBP`, `LogOn`, `LogOff`, `StartRecord`, `StopRecord`, plus all control keywords and VIG conditions.

Required state and semantics:

- Implement exact timer atom and `Wait` timing from `ghidra/notes/vm-runtime.md` section 9. See section 6 below.
- Auto-run `EnteringMap` and `TempSetup` at the original points. See section 6 below.
- Fix `LoadScript` and `UnloadScript` to modify VM block tables on demand, match duplicate VIG replacement rules, and keep the script file list for `s_script.sav`. `RunS` and `TryToRunS` should resolve blocks case-insensitively with `TryToRunS` evaluating the VIG condition. `RunS` to missing `DR_GENERIC_FAIL` occurs 5 times in `faith`, `msewer`, `nforest`, and `wsoul1`. Verify original missing-target behavior before choosing error or no-op.
- `StartRecord` and `StopRecord` have no compare site in `SoulbringeVCnoeax.exe` (`ghidra/notes/vm-dispatch.md` section Coverage). `0x5c9b24` returns 0 and `ProcessCmd` takes its unrecognized-command path. They occur in normal script VIGs in 10 maps, including `stemple` `BishopMortanAttacks`. Confirm whether the original continues execution after the diagnostic. Then expose a typed debug no-op or explicit reject with evidence.

## 4. Closure Matrices

### 4.1 Open and partial commands (172)

These commands currently return an error or only maintain placeholder/partial state. `S` marks a command inside a script `SETUP` block. `T` marks a command inside `TempSetup` in the per-map tables. Priority follows section 5.

| Command | Uses | Scripts (file stems) | Current status | Group | P | Observed gap / closure action |
|---|---:|---|---|---|---|---|
| `addcontrol` | 1470 | altomb4, ash, barrowex, barrowin, blands, blood, constep, dhex2, diamond, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hexstns, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, rainbow, ravcar, ravint1, revcamp, rockpass, shadow, shadow1, shadpass, shdock, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, voc1, well, wsoul, wsoul1 | session_hook | G8 control/AI | P0 | AI executes supported subcommands. Capture/DelayControl/Filter/TDCapture/SetScriptFlagControl/SynchronizeWith/PopControl/MoveC_1tel fall back to a counter |
| `wait` | 546 | altomb4, ash, barrowin, blands, blood, common, dhex2, diamond, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, monex, moon, msewer, newhex, newshad, nforest, rainbow, ravint1, revcamp, rockpass, shadow1, shadpass, shdock, stemple, stemptop, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | session_implemented | G10 VM/timing | P0 | uses n session ticks. original uses blocking deadline n*0.0015 and pumps 0x5edbd4. decode clock unit and skip predicate (needs RE) |
| `capture` | 502 | altomb4, ash, barrowin, blands, blood, common, dhex2, diamond, efens, emoors, eriv, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, market, market1, mine, misc1, monex, moon, msewer, newhex, nforest, obelisk, ravint1, revcamp, rockpass, shadow1, shadpass, shdock, southsq, stemple, talen, tert1, thard, tortoise, tpalace, well, wsoul, wsoul1 | ai_unsupported_error | G3 dialogue/sequence | P0 | AI rejects unsupported error. blocking animation capture not modeled. 497 2-arg, 4 10-arg Notifies, 1 5-arg notify uses. notify/Notifies require timed script notifications. 30 in hexstns and 13 in emoors SETUP |
| `camcut` | 218 | altomb4, ash, barrowin, blands, blood, dhex2, diamond, dune, efens, emoors, eriv, extras, faith, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mires2, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, shadow1, shadpass, stemptop, talen, thard, tortoise, tpalace, wsoul, wsoul1 | unsupported_error | G4 camera/presentation | P0 | unsupported error. G5 camera preset/position cut. 218 uses 44 scripts. eriv intro. UUCameraComplete wait |
| `cuewind` | 160 | common | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue. 160 uses common WeatherControl |
| `addfilter` | 141 | blands, diamond, emoors, eriv, faith, hexstns, market, mine, moon, newshad, rockpass, shdock, southsq, talen | session_hook | G8 control/AI | P0 | records (char, kind) tuple only. no AI filter controller behavior (kinds: DontGoFarFrom 44, FilterToStart 33, KeepPositionD 29, CompletesOnDamaged 23, Timeout 11, CompletesOnSightOfPlayer 1) |
| `campan` | 134 | altomb4, ash, barrowin, blands, blood, diamond, dune, efens, emoors, eriv, faith, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, misc1, monex, moon, newhex, newshad, nforest, rainbow, ravcar, ravint1, revcamp, rockpass, shadow1, shadpass, stemple, talen, tortoise, tpalace, wsoul, wsoul1 | unsupported_error | G4 camera/presentation | P0 | unsupported error. camera pan interpolation. 134 uses 39 scripts. eriv intro |
| `qladd` | 101 | ash, blood, common, eriv, extras, faith, faith1, hadesrim, jake, lilith, market1, mine, moon, msewer, newhex, nforest, ravint1, shdock, southsq, talen, thard, tortoise, well, wsoul1 | session_hook | G1 quest/reward | P0 | increments quest_log_entries. no typed QUESTLOG entries |
| `setcammoveconstant` | 79 | altomb4, ash, barrowin, blood, diamond, dune, efens, emoors, eriv, faith, gthor, guild, hadesrim, jake, lilith, manorext, market, market1, monex, moon, newhex, newshad, nforest, rainbow, ravcar, ravint1, revcamp, shadow1, shadpass, talen, tortoise, tpalace, wsoul, wsoul1 | unsupported_error | G4 camera/presentation | P0 | unsupported error. camera move constant speed. 79 uses 34 scripts. eriv intro |
| `addbigfire` | 63 | ash, dhex1, emoors, eriv, extras, gthor, manorint, market1, moon, nforest, revcamp, shadow, shdock, southsq, stemptop, tortoise, tpalace, well | unsupported_error | G7 world presentation | P0 | unsupported error. world fire prop at x,y. 63 uses 18 maps. eriv TempSetup |
| `qlremove` | 60 | ash, blood, efens, eriv, faith, faith1, hadesrim, jake, lilith, manorint, mine, moon, newhex, newshad, nforest, ravint1, shdock, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, wsoul, wsoul1 | session_hook | G1 quest/reward | P0 | increments quest_log_entries. does not remove quest entry |
| `undrawswordremember` | 55 | altomb4, ash, diamond, efens, eriv, faith, faith1, hadesrim, jake, market1, mine, moon, newhex, newshad, nforest, rainbow, shadow1, shdock, southsq, thard, tortoise, tpalace, well, wsoul1 | unsupported_error | G3 dialogue/sequence | P0 | unsupported error. sword draw state save/restore. eriv TalkToAllis first line. 55 uses in 24 maps |
| `setcammovenormal` | 46 | altomb4, ash, barrowin, blands, blood, efens, emoors, eriv, faith, gthor, guild, jake, manorext, market1, monex, moon, newhex, newshad, nforest, ravint1, revcamp, shadow1, shadpass, talen, thard, tpalace | unsupported_error | G4 camera/presentation | P0 | unsupported error. normal camera move. 46 uses 26 scripts. eriv intro |
| `playmusic` | 42 | altomb4, barrowex, barrowin, blood, emerald, eriv, faith, gthor, guild, jake, market, market1, mires2, misc1, newshad, nforest, ravcar, ravint1, southsq, stemple, stemptop, talen, thard, voc1, well, wsoul, wsoul1 | audio_unrouted | G5 audio | P0 | session host does not route audio module. playmusic returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `movec_1tel` | 37 | barrowin, blood, diamond, eriv, faith, jake, market, shadow1, thard | ai_unsupported_error | G3 dialogue/sequence | P0 | AI rejects unsupported error. resolves teleport/anim id and moves via renderer +0xfc (0x5ca430). 37 uses across 9 maps. eriv intro talks |
| `cuesnow` | 19 | common, eriv, nforest | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue. 19 uses common/eriv/nforest |
| `setliquid` | 19 | altomb4, barrowin, constep, efens, emoors, eriv, mine, nforest, rainbow, shdock, southsq, thard, tortoise | unsupported_error | G7 world presentation | P0 | unsupported error. liquid surface params ALL percent/depth/anim. 19 uses 13 maps. eriv TempSetup |
| `cuemist` | 17 | common | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue. 17 uses common |
| `cuerain` | 17 | common | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue. 17 uses common |
| `setwatertype` | 12 | altomb4, constep, efens, emoors, eriv, mine, nforest, rainbow, shdock, southsq, thard, tortoise | unsupported_error | G7 world presentation | P0 | unsupported error. water type index. 12 uses 12 maps. eriv TempSetup |
| `loadscript` | 10 | eriv, setup | session_control | G10 VM/timing | P0 | updates loaded-file set only. all 69 scripts register at startup. no on-demand block load/replace and no unload from VM (verify 0x4d9ec4/0x603840 semantics) |
| `uudoorstill` | 8 | blood, eriv, manorint, mine | unsupported_error | G3 dialogue/sequence | P0 | unsupported error. blocking wait while door state in {4,8,16}. eriv intro. 8 uses in 4 maps |
| `fade` | 7 | common, eriv, lilith, wsoul | unsupported_error | G4 camera/presentation | P0 | unsupported error. screen fade state/event. 7 uses (common/eriv/lilith/wsoul) |
| `uufade` | 7 | common, faith, lilith, nforest, talen, wsoul | unsupported_error | G4 camera/presentation | P0 | unsupported error. blocking fade completion. 7 uses |
| `setpcmodel` | 5 | eriv, lilith, shadpass, thard, tpalace | session_implemented | G7 world presentation | P0 | stores model string only. no entity/renderer model change |
| `cuesand` | 2 | common | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue. 2 uses common |
| `camcentre` | 1 | eriv | unsupported_error | G4 camera/presentation | P0 | unsupported error. centre camera on target. 1 use eriv intro |
| `cuehail` | 1 | common | unsupported_error | G7 world presentation | P0 | unsupported error. weather cue (amount,dir). 1 use common CueWeather |
| `updateweather` | 1 | common | unsupported_error | G7 world presentation | P0 | unsupported error. rebuild weather from cue state. 1 use common CueWeather |
| `waituntildamaged` | 1 | eriv | session_hook | G8 control/AI | P0 | increments a counter. eriv SETUP calls it before AddFilter. decode 0x5c4ddf/0x5c9a50 blocking or wrapper semantics (needs RE) |
| `swapmodel` | 374 | common, faith, gthor, guild, msewer, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. model/object swap (handler G6). needs state update/Renderer |
| `switchonsightofplayer` | 328 | barrowex, barrowin, dhex1, diamond, dune, efens, emerald, emoors, faith, guild, hadesrim, jake, lilith, manorext, manorint, market, mine, mires2, monex, moon, nforest, rainbow, ravcar, ravint1, revcamp, rockpass, shdock, southsq, stemptop, talen, thard, tortoise, tpalace, voc1, well | session_hook | G8 control/AI | P1 | increments controls. no sight-triggered control switch |
| `playsfxperson` | 287 | altomb4, barrowin, blands, blood, constep, dhex2, diamond, eriv, gthor, guild, jake, mine, mires2, monex, moon, newhex, nforest, ravcar, revcamp, stemptop, wsoul, wsoul1 | audio_unrouted | G5 audio | P1 | session host does not route audio module. playsfxperson returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `setcharset` | 234 | chars, common, demo, faith, newhex, stemple, talen, tpalace | session_implemented | G2 macro/hex/bookkeeping | P1 | stores map->charset pair only. no consumer. CHARSET save section typed state missing |
| `sequencerandomlyselects` | 225 | barrowin, constep, diamond, efens, emoors, eriv, faith, faith1, guild, jake, manorext, manorint, market, market1, mine, moon, newhex, newshad, nforest, rainbow, ravcar, ravint1, rockpass, shadow1, shdock, southsq, stemptop, talen, thard, tpalace, voc1, wsoul1 | ai_unsupported_error | G3 dialogue/sequence | P1 | AI rejects unsupported error. random sequence selection. 27 uses in diamond SETUP, 5 in tpalace SETUP, etc |
| `fx_torch` | 176 | dhex1, dhex2, gthor, hadesrim, manorint, moon, newhex, stemptop, wsoul, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `givesightofplayerto` | 141 | barrowin, blands, blood, dhex1, dhex2, diamond, efens, emoors, faith, gthor, guild, hadesrim, lilith, manorint, market1, mine, nforest, rainbow, ravcar, revcamp, rockpass, shdock, stemple, talen, tortoise, tpalace, well, wsoul1 | session_hook | G8 control/AI | P1 | increments controls. no AI sight visibility handoff |
| `hexcompass` | 131 | hcompass | session_hook | G2 macro/hex/bookkeeping | P1 | increments hex_compass_entries. no HEXCOMPLIST entry |
| `message` | 120 | blands, blood, common, demo, dhex2, faith, gthor | session_implemented | G6 UI/epilogue | P1 | emits SessionEvent::Message. HUD/message display consumer pending |
| `fx_greenfire` | 109 | altomb4, ash, blands, blood, dhex2, efens, faith, jake, lilith, misc1, monex, msewer, newhex, stemple, talen, tpalace, well, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `addmacroentry` | 92 | macros | session_hook | G2 macro/hex/bookkeeping | P1 | increments macro_entries. no CHAR_MACRO_MAN entries |
| `resetstats` | 88 | barrowin, blands, blood, dhex2, diamond, faith, hadesrim, lilith, msewer, ravcar, wsoul1 | session_implemented | G1 quest/reward | P1 | records ScriptCommand event only. original clears definition_node+0x14 (0x5f6894) |
| `sequenceloops` | 84 | barrowex, barrowin, blood, diamond, efens, emoors, faith, gthor, newshad, rainbow, ravcar, ravint1, revcamp, rockpass, shadow, shadow1, stemptop, thard, voc1, well, wsoul, wsoul1 | ai_unsupported_error | G3 dialogue/sequence | P1 | AI rejects unsupported error. alive character animation sequence loop state. 24 SETUP block uses across diamond, ravcar, barrowex, etc |
| `changeprofiletoidentified` | 75 | altomb4, ash, barrowin, constep, demo, dhex2, efens, eriv, faith1, guild, hadesrim, jake, manorext, manorint, market1, mine, moon, msewer, newhex, nforest, ravint1, revcamp, shadow, shadow1, shdock, southsq, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | session_implemented | G1 quest/reward | P1 | sets session profile_flags map. no profile/dialogue consumer yet |
| `setgoodbad` | 75 | faith, guild, jake, thard, tortoise, tpalace, well | session_hook | G8 control/AI | P1 | increments controls. no faction/good-bad state on characters (handler 0x5eaf2f) |
| `filter` | 58 | blands, efens, emoors, faith, faith1, monex, nforest, shadow, tortoise, wsoul1 | ai_unsupported_error | G8 control/AI | P1 | AI rejects unsupported error. no inline filter+action wrapper |
| `messagesoff` | 58 | common, demo, eriv, faith, faith1, market, market1, newhex, nforest, shadow1, shdock, southsq, thard, well | session_implemented | G6 UI/epilogue | P1 | sets messages_enabled bool. verify consumers and original suppression scope |
| `messageson` | 58 | common, demo, eriv, faith, faith1, market, market1, newhex, nforest, shadow1, shdock, southsq, thard, well | session_implemented | G6 UI/epilogue | P1 | sets messages_enabled bool. verify consumers and original suppression scope |
| `uucameracomplete` | 58 | barrowin, blood, diamond, dune, efens, gthor, guild, hadesrim, jake, lilith, market, newshad, rainbow, ravcar, revcamp, shadpass, talen, tortoise, wsoul1 | unsupported_error | G4 camera/presentation | P1 | unsupported error. blocking camera completion wait. 58 uses 19 scripts |
| `fx_burnperson` | 57 | altomb4, barrowin, dhex2, guild, hadesrim, lilith, monex, msewer, newhex, stemptop, talen | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_puzzleburn` | 56 | barrowin, stemptop | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `freecam` | 54 | altomb4, ash, barrowin, blood, diamond, dune, efens, emoors, faith, gthor, hadesrim, jake, lilith, manorint, market, market1, monex, moon, newshad, nforest, rainbow, ravcar, ravint1, shadow1, talen, thard, tpalace, wsoul, wsoul1 | unsupported_error | G4 camera/presentation | P1 | unsupported error. free camera mode. 54 uses 29 scripts |
| `playsfxposid` | 53 | ash, blood, common, diamond, dune, emoors, eriv, mine | audio_unrouted | G5 audio | P1 | session host does not route audio module. playsfxposid returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `fx_puzzlefreeze` | 52 | barrowin, stemptop | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `addmacroentryloop` | 48 | macros | session_hook | G2 macro/hex/bookkeeping | P1 | increments macro_entries. no CHAR_MACRO_MAN entries |
| `shoppanel` | 47 | eriv, faith1, market, market1, newhex, shadow1, shdock, southsq, thard | unsupported_error | G6 UI/epilogue | P1 | unsupported error. opens shop UI with shop/keeper/mode/factors (0x5a8200). 47 uses 9 maps incl eriv trade/repair/identify |
| `fx_puzzlemanifest` | 44 | barrowin, stemptop | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_sprinkle` | 44 | blood, efens, faith, guild, jake, mine, newhex, nforest, stemple, tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `disableteleport` | 36 | barrowin, dhex2, efens, emerald, faith, gthor, hadesrim, lilith, mine, mires2, newhex, newshad, obelisk, rainbow, ravcar, stemple, stemptop, talen, thard, tortoise, well, wsoul1 | unsupported_error | G9 world state | P1 | unsupported error. teleport/mover enable state arrays (0x546304/0x546394) |
| `activatehexstone` | 35 | hexstns, lilith, talen | session_hook | G2 macro/hex/bookkeeping | P1 | increments hex_compass_entries. no hexstone action |
| `swapobj` | 34 | newhex, stemple | unsupported_error | G7 world presentation | P1 | unsupported error. model/object swap (handler G6). needs state update/Renderer |
| `normalcam` | 32 | altomb4, ash, barrowin, blood, efens, emoors, faith, gthor, jake, manorint, market1, monex, moon, newshad, nforest, ravint1, shadow1, talen, thard, tpalace, wsoul | unsupported_error | G4 camera/presentation | P1 | unsupported error. normal follow camera. 32 uses 21 scripts |
| `fx_whitefireglow` | 30 | altomb4, barrowin, faith, hadesrim, lilith, stemple, stemptop, tpalace, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_yellowfire` | 29 | barrowin, efens, eriv, hadesrim, stemptop, talen, tortoise, well, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `setweather` | 29 | altomb4, ash, barrowin, dhex1, dhex2, diamond, extras, faith1, gthor, guild, manorint, market1, mine, misc1, moon, msewer, newhex, ravint1, shadow, shadow1, stemple, stemptop, tert1, thard, tpalace, voc1, well, wsoul, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. 8-arg weather parameter setter. 29 uses across 29 scripts (mostly TempSetup) |
| `fx_invisible` | 27 | altomb4, barrowin, common, hexstns, manorint, ravint1, stemple, stemptop | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_lava` | 26 | barrowin | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `delaycontrol` | 23 | blands, emoors, lilith, manorext, manorint, mires2, msewer, newshad | session_hook | G8 control/AI | P1 | increments controls. no scheduled control delay |
| `playsfx` | 23 | common, efens, hexstns, thard, wsoul1 | audio_unrouted | G5 audio | P1 | session host does not route audio module. playsfx returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `setmcap` | 21 | chars | session_hook | G8 control/AI | P1 | increments controls. no character animation/mcap state (handler 0x5eb3d3) |
| `placefrog` | 20 | efens, tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `camnlock` | 19 | altomb4, blands, blood, emoors, faith, guild, lilith, newshad, stemple, wsoul1 | unsupported_error | G4 camera/presentation | P1 | unsupported error. camera lock state. 19 uses 10 scripts |
| `photooff` | 19 | barrowin, diamond, dune, efens, gthor, hadesrim, jake, lilith, market, rainbow, ravcar, talen, wsoul1 | unsupported_error | G4 camera/presentation | P1 | unsupported error. presentation/photo mode off. 19 uses 13 scripts |
| `photoon` | 19 | barrowin, diamond, dune, efens, gthor, hadesrim, jake, lilith, market, rainbow, ravcar, talen, wsoul1 | unsupported_error | G4 camera/presentation | P1 | unsupported error. presentation/photo mode on. 19 uses 13 scripts |
| `movecart` | 16 | demo, diamond | unsupported_error | G9 world state | P1 | unsupported error. special cart/mine world effect |
| `addhexstone` | 15 | hexstns | session_hook | G2 macro/hex/bookkeeping | P1 | increments hex_stones. no HEX_STONE entry |
| `dohexstone` | 15 | hexstns | session_hook | G2 macro/hex/bookkeeping | P1 | increments hex_compass_entries. no hexstone action |
| `gainmp` | 15 | hexstns | unsupported_error | G2 macro/hex/bookkeeping | P1 | returns unsupported error. decodes? GainMP P 1000 in hexstns.s (0x5c0543) |
| `fx_bluefireglow` | 14 | lilith, stemptop, tpalace, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `spellpanel` | 14 | newhex, nforest | unsupported_error | G6 UI/epilogue | P1 | unsupported error. spell/scroll panel? 14 uses newhex/nforest |
| `movedove` | 12 | emoors, obelisk | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `playloopedmusic` | 12 | blands, blood, dhex2, gthor, hadesrim, newhex, wsoul | audio_unrouted | G5 audio | P1 | session host does not route audio module. playloopedmusic returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `tdcapture` | 12 | eriv, faith | ai_unsupported_error | G3 dialogue/sequence | P1 | AI rejects unsupported error. 6-arg/13-arg forms with posid/timing/notify. 12 direct + 25 embedded uses |
| `samplesoff` | 11 | barrowin, blood, constep, manorint, ravcar, ravint1, rockpass | audio_unrouted | G5 audio | P1 | session host does not route audio module. samplesoff returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `sampleson` | 11 | barrowin, blood, constep, manorint, ravcar, ravint1, rockpass | audio_unrouted | G5 audio | P1 | session host does not route audio module. sampleson returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `changeprofiletonotdestiny` | 10 | blood, faith, gthor, jake, market1, msewer, nforest, shadow, tortoise | session_implemented | G1 quest/reward | P1 | sets session profile_flags map. no profile/dialogue consumer yet |
| `drawswordremember` | 10 | altomb4, ash, diamond, efens, jake, moon, thard, tortoise, well, wsoul1 | unsupported_error | G3 dialogue/sequence | P1 | unsupported error. sword draw + remember. 10 uses |
| `fx_redfireglow` | 10 | dhex2, lilith, newhex, stemptop, tpalace | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_visible` | 10 | barrowin, hexstns, manorint, rainbow, ravint1, stemple, stemptop, talen | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `aggressivespider` | 9 | hadesrim, msewer | ai_unsupported_error | G8 control/AI | P1 | AI rejects unsupported error (special spider behavior. 9 uses in hadesrim/msewer) |
| `attachloopsfxarea` | 9 | emoors, manorint, nforest, revcamp, southsq | audio_unrouted | G5 audio | P1 | session host does not route audio module. attachloopsfxarea returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `pushcontrol` | 9 | emoors, nforest, ravcar | session_hook | G8 control/AI | P1 | increments controls. no controller stack push |
| `freeminereffect` | 8 | diamond | unsupported_error | G7 world presentation | P1 | unsupported error. special cart/mine world effect |
| `minereffect` | 8 | diamond | unsupported_error | G7 world presentation | P1 | unsupported error. special cart/mine world effect |
| `placekraken` | 8 | dune | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `enableteleport` | 6 | dhex2, stemptop, wsoul1 | unsupported_error | G9 world state | P1 | unsupported error. teleport/mover enable state arrays (0x546304/0x546394) |
| `fx_revspirittoperson` | 6 | hadesrim, lilith, talen, tpalace, well | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `removedove` | 6 | emoors, obelisk | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `destroyhexcompass` | 5 | barrowin, diamond, guild, stemple, stemptop | unsupported_error | G2 macro/hex/bookkeeping | P1 | returns unsupported error. no HEXCOMPLIST clear |
| `fx_bluefire` | 5 | barrowin | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_hexstake` | 5 | extras, faith, msewer, nforest, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_teleport` | 5 | efens, gthor, talen, wsoul1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `placebflys` | 5 | tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `qldelete` | 5 | faith, faith1, market1, nforest | session_hook | G1 quest/reward | P1 | increments quest_log_entries. does not delete quest entry |
| `setwateranimspeed` | 5 | altomb4, barrowin, efens, emoors, tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. water animation speed. 5 uses |
| `stopsfx` | 5 | diamond, guild, nforest | audio_unrouted | G5 audio | P1 | session host does not route audio module. stopsfx returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `doaction` | 4 | faith, gthor | unsupported_error | G3 dialogue/sequence | P1 | unsupported error. G6 handler 0x5c2058 (token count 4). action/animation semantics open |
| `fx_circeffect` | 4 | barrowin | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_lockdoor` | 4 | barrowin, blood | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `pleasestevedontmesswiththelightingafterthisvignette` | 4 | common, faith, hexstns | unsupported_error | G4 camera/presentation | P1 | unsupported error. lighting restore hook (4 uses common/faith/hexstns) |
| `setinsidelightradius` | 4 | demo, faith, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. light radius state (G6) |
| `setoutsidelightradius` | 4 | demo, faith, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. light radius state (G6) |
| `fx_upgradesword` | 3 | lilith, well, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `messagepumplonggreen` | 3 | moon, nforest, talen | unsupported_error | G6 UI/epilogue | P1 | unsupported error. green message pump UI. 3 uses moon/nforest/talen |
| `placedove` | 3 | emoors, obelisk | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `restoreinsidelightradius` | 3 | faith, newhex, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. light radius state (G6) |
| `restoreoutsidelightradius` | 3 | faith, newhex, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. light radius state (G6) |
| `fx_bombexplodes` | 2 | diamond, thard | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_hexstone` | 2 | diamond, faith | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_wellofsouls` | 2 | talen, wsoul | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `placefflys` | 2 | faith, nforest | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `undrawsword` | 2 | faith, jake | unsupported_error | G3 dialogue/sequence | P1 | unsupported error. sword hide. 2 uses |
| `circledove` | 1 | obelisk | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `docarteffects` | 1 | diamond | unsupported_error | G7 world presentation | P1 | unsupported error. special cart/mine world effect |
| `drawsword` | 1 | lilith | unsupported_error | G3 dialogue/sequence | P1 | unsupported error. sword draw animation/state. 1 use lilith |
| `enablemover` | 1 | barrowin | unsupported_error | G9 world state | P1 | unsupported error. teleport/mover enable state arrays (0x546304/0x546394) |
| `fx_carran_head_appears` | 1 | jake | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_carran_head_explodes` | 1 | jake | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_dustsnow` | 1 | market1 | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_obelisk` | 1 | obelisk | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_prettyorb` | 1 | tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_rainbeetles` | 1 | well | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_revspirittoposid` | 1 | barrowin | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_smellyorb` | 1 | tortoise | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `fx_waterfountain` | 1 | tpalace | unsupported_error | G7 world presentation | P1 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `hideteleportnames` | 1 | faith | unsupported_error | G4 camera/presentation | P1 | unsupported error. teleport name overlay. faith |
| `placebeehive` | 1 | voc1 | unsupported_error | G7 world presentation | P1 | unsupported error. scripted prop/creature placement or movement |
| `playchopcapture` | 1 | lilith | unsupported_error | G3 dialogue/sequence | P1 | unsupported error. 1 use lilith. capture/animation semantics open |
| `playloopsfxarea` | 1 | diamond | audio_unrouted | G5 audio | P1 | session host does not route audio module. playloopsfxarea returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `playloopsfxperson` | 1 | guild | audio_unrouted | G5 audio | P1 | session host does not route audio module. playloopsfxperson returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `playloopsfxposid` | 1 | faith | audio_unrouted | G5 audio | P1 | session host does not route audio module. playloopsfxposid returns UnsupportedCommand (handler exists in src/audio/commands.rs) |
| `showteleportnames` | 1 | newhex | unsupported_error | G4 camera/presentation | P1 | unsupported error. teleport name overlay. newhex |
| `slaverstoneeffect` | 1 | diamond | unsupported_error | G7 world presentation | P1 | unsupported error. special cart/mine world effect |
| `stealallplayersequipmentandplaceat` | 1 | lilith | unsupported_error | G7 world presentation | P1 | unsupported error. no session handler |
| `logoff` | 10 | barrowin, common, diamond, emoors, wsoul | session_control | G7 world presentation | P2 | sets script_logon false. logging flag only. verify effect |
| `logon` | 10 | barrowin, common, diamond, emoors, wsoul | session_control | G7 world presentation | P2 | sets script_logon true. logging flag only. verify effect |
| `startrecord` | 10 | blands, faith, market1, monex, nforest, ravint1, stemple, talen, thard, tortoise | unsupported_error | G10 debug | P2 | unsupported error. no original compare site in EXE (0x5c9b24 returns 0 -> ProcessCmd unrecognized path). accept as debug no-op or document reject |
| `stoprecord` | 10 | blands, faith, market1, monex, nforest, ravint1, stemple, talen, thard, tortoise | unsupported_error | G10 debug | P2 | unsupported error. no original compare site in EXE (0x5c9b24 returns 0 -> ProcessCmd unrecognized path). accept as debug no-op or document reject |
| `epitext` | 8 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epihideleft` | 6 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epihideright` | 6 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `uuepi` | 6 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. no session handler |
| `epiloadleft` | 5 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epiloadright` | 5 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epishowleft` | 5 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epishowright` | 5 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `sglcredit` | 3 | newhex, wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. credits/game-over flow (G3) |
| `gameover` | 2 | newhex, wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. credits/game-over flow (G3) |
| `creditsreset` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. credits/game-over flow (G3) |
| `creditsunpause` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. credits/game-over flow (G3) |
| `epialignleft` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epialignright` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epinextportleft` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epinextportright` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epiresetmouseclick` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `epitexthide` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. epilogue UI command (G3) |
| `fx_skorndiesinashowerofgoreandmulitcolouredspiritsandhissoulissuckedintotheheartforever` | 1 | wsoul | unsupported_error | G7 world presentation | P2 | unsupported error. script-driven FX/world effect (handler in G6). needs typed effect state and renderer/AI bridge |
| `hidemouse` | 1 | wsoul | unsupported_error | G4 camera/presentation | P2 | unsupported error. cursor hidden. wsoul only |
| `palfade` | 1 | demo | unsupported_error | G4 camera/presentation | P2 | unsupported error. palette fade. demo.s only |
| `rememberep` | 1 | newhex | session_implemented | G1 quest/reward | P2 | checks arg 0 but command has 0 args, so no-op. original copies player char+0x34 EP to 0x1e786a0 (0x5f68d0) |
| `sglcreditclear` | 1 | wsoul | unsupported_error | G6 UI/epilogue | P2 | unsupported error. credits/game-over flow (G3) |
| `showmouse` | 1 | wsoul | unsupported_error | G4 camera/presentation | P2 | unsupported error. cursor visible. wsoul only |

### 4.2 Routed and closed commands (95)

These commands have a real handler route in the current session. Controller and combat behavior fidelity remains owned by P6.4. Blocking waits inside AI commands still need the P6.4 timing rules.

| Command | Uses | Scripts (file stems) | Current status | Route / closed behavior |
|---|---:|---|---|---|
| `placec` | 1554 | altomb4, ash, barrowex, barrowin, blands, blood, common, constep, demo, dhex1, dhex2, diamond, dune, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, rainbow, ravcar, ravint1, revcamp, rockpass, shadow, shadow1, shadpass, shdock, southsq, stemple, stemptop, talen, tert1, thard, tortoise, tpalace, voc1, well, wsoul, wsoul1 | entity | EntityStore script command. closed |
| `add` | 1203 | altomb4, ash, barrowex, barrowin, blands, blood, chars, common, constep, demo, dhex1, dhex2, diamond, dune, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, setup, shadow, shadow1, shadpass, shdock, shops, southsq, stemple, stemptop, talen, tert1, thard, tortoise, tpalace, voc1, well, wsoul, wsoul1 | vm | VM state/flow (CFlags). closed |
| `say` | 1072 | altomb4, ash, barrowin, blands, blood, common, constep, dhex2, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mine, mires2, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravint1, revcamp, rockpass, shadow, shadow1, shadpass, shdock, southsq, stemple, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `addcharacter` | 897 | chars | entity | EntityStore script command. closed |
| `widescreen` | 532 | altomb4, ash, barrowin, blands, blood, constep, dhex2, diamond, dune, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, shadow, shadow1, shadpass, shdock, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `uucomplete` | 504 | altomb4, ash, barrowin, blands, blood, common, dhex2, diamond, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, misc1, monex, moon, msewer, newhex, newshad, nforest, obelisk, ravint1, revcamp, rockpass, shadow1, shadpass, shdock, southsq, stemple, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `remove` | 454 | altomb4, ash, barrowin, blands, blood, chars, common, constep, dhex1, dhex2, diamond, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, mires2, monex, moon, msewer, newhex, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, shadow1, shadpass, shdock, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | vm | VM state/flow (CFlags). closed |
| `addchoice` | 395 | ash, constep, efens, eriv, faith, faith1, jake, manorint, market1, mine, moon, newhex, nforest, rainbow, ravint1, shadow, shadow1, shdock, southsq, stemple, thard, tortoise, well | dialogue | dialogue state machine. closed |
| `runs` | 372 | ash, barrowex, barrowin, blands, blood, chars, common, constep, demo, dhex2, diamond, dune, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mine, mires2, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, revcamp, rockpass, setup, shadow1, shadpass, shdock, southsq, stemple, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | vm | VM state/flow (CFlags). closed |
| `removec` | 358 | barrowex, barrowin, blands, blood, constep, demo, dhex2, diamond, efens, emoors, eriv, faith, faith1, gthor, guild, hadesrim, lilith, manorext, manorint, market, market1, mires2, monex, moon, msewer, newhex, newshad, nforest, rainbow, ravcar, ravint1, revcamp, shadow1, shadpass, shdock, southsq, talen, thard, well, wsoul1 | entity | EntityStore script command. closed |
| `set` | 354 | altomb4, barrowex, barrowin, blands, blood, common, constep, demo, dhex2, diamond, dune, efens, emerald, emoors, eriv, faith, gthor, hadesrim, jake, lilith, manorext, market, market1, mine, mires2, monex, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, shadpass, shdock, southsq, stemptop, talen, thard, tortoise, tpalace, well, wsoul, xp | vm | VM state/flow (CFlags). closed |
| `killc` | 325 | altomb4, ash, blood, diamond, efens, emoors, eriv, faith, gthor, hadesrim, jake, market, market1, mine, monex, nforest, ravint1, revcamp, rockpass, southsq, talen, thard, tortoise, tpalace, well, wsoul1 | entity | EntityStore script command. closed |
| `movecdir` | 298 | altomb4, barrowin, blands, blood, constep, dhex2, diamond, efens, emoors, eriv, faith, faith1, gthor, guild, hexstns, jake, lilith, manorext, market1, mine, misc1, monex, moon, newhex, nforest, rainbow, ravint1, revcamp, shadow1, shadpass, shdock, southsq, talen, thard, tortoise, tpalace, well, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `stock` | 265 | demo, eriv, faith, market1, shadow1, shops | inventory | inventory CommandProcessor. closed |
| `movec` | 204 | altomb4, ash, barrowin, blands, blood, dhex2, emoors, eriv, faith, jake, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, newhex, newshad, nforest, ravcar, revcamp, shadow1, shadpass, talen, thard, well, wsoul, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `quicksay` | 198 | ash, barrowin, blands, blood, common, diamond, efens, emoors, eriv, faith, gthor, jake, lilith, manorext, manorint, market, market1, mine, mires2, monex, moon, newhex, nforest, ravint1, shadow1, shadpass, shdock, southsq, talen, thard, well, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `awardob` | 188 | altomb4, ash, common, demo, diamond, efens, emoors, eriv, extras, faith, hadesrim, jake, lilith, market1, mine, monex, moon, msewer, newhex, nforest, ravcar, shadow1, shdock, southsq, thard, tortoise, tpalace, well, wsoul1 | inventory | inventory CommandProcessor. closed |
| `freezec` | 186 | barrowin, diamond, emoors, guild, hadesrim, lilith, manorint, ravcar, rockpass, stemple, stemptop, talen, wsoul1 | dialogue | dialogue state machine. closed |
| `unfreezec` | 185 | barrowin, diamond, emoors, guild, hadesrim, lilith, manorint, ravcar, rockpass, stemple, stemptop, talen, wsoul1 | dialogue | dialogue state machine. closed |
| `wander` | 162 | dhex1, diamond, efens, emerald, emoors, eriv, faith, jake, lilith, manorint, market, mine, monex, nforest, rockpass, southsq, talen, thard, tortoise, voc1, well | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `lookatturn` | 158 | altomb4, ash, barrowin, blands, blood, efens, emoors, eriv, extras, faith, gthor, jake, manorext, market, market1, mine, monex, moon, newhex, nforest, ravint1, rockpass, shadow1, shadpass, shdock, southsq, stemple, thard, wsoul, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `awardep` | 154 | altomb4, ash, barrowin, blands, blood, constep, demo, diamond, efens, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorint, mine, monex, moon, msewer, newhex, nforest, obelisk, ravint1, shdock, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, well, wsoul, wsoul1 | combat | CombatState script command. closed (damage/death parity P6.4) |
| `attackdemo2` | 153 | ash, barrowin, blood, dhex2, diamond, efens, emoors, extras, faith, gthor, guild, hadesrim, jake, manorint, market1, mine, monex, nforest, rainbow, ravcar, ravint1, rockpass, shdock, stemple, talen, tert1, tortoise, tpalace, voc1, well, wsoul, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `engagepoint` | 148 | altomb4, blands, blood, diamond, efens, eriv, faith, guild, manorext, manorint, market1, shadow1, shdock, thard, tpalace, well | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `cacheportrait` | 144 | altomb4, ash, barrowin, blands, blood, constep, dhex2, diamond, efens, emoors, eriv, extras, faith1, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, market1, mine, mires2, monex, moon, msewer, newhex, nforest, obelisk, rainbow, ravint1, revcamp, shadow, shadow1, shadpass, shdock, southsq, stemple, talen, tortoise, tpalace, well, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `postmsg` | 144 | altomb4, barrowin, blands, blood, common, constep, demo, efens, eriv, faith, gthor, hexstns, lilith, mine, moon, rainbow, shdock, stemple, stemptop, tortoise | dialogue | dialogue state machine. closed |
| `addto` | 141 | barrowin, blands, common, diamond, emoors, faith, gthor, hadesrim, jake, lilith, market, market1, mine, obelisk, ravcar, ravint1, talen, tpalace, well, wsoul | vm | VM state/flow (CFlags). closed |
| `restrictedwanderbutattackonsight` | 129 | barrowex, barrowin, constep, diamond, efens, ravcar, ravint1, rockpass, stemptop | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `engageandface` | 125 | constep, efens, emoors, eriv, extras, faith, faith1, hadesrim, jake, manorint, market, market1, mine, mires2, moon, msewer, newhex, newshad, nforest, rainbow, shadow, shadow1, shdock, southsq, talen, thard, tortoise, tpalace, well, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `uusay` | 119 | ash, barrowin, blands, blood, diamond, efens, eriv, faith, gthor, jake, manorext, manorint, market, market1, mine, mires2, monex, moon, newhex, nforest, shadow1, shdock, talen, thard, wsoul, wsoul1 | dialogue | dialogue state machine. closed |
| `clearflags` | 106 | demo | vm | VM state/flow (CFlags). closed |
| `delstock` | 105 | demo, eriv, faith, newhex, shadow1, tortoise | inventory | inventory CommandProcessor. closed |
| `wandernotfar` | 104 | dune, efens, emoors, faith, hadesrim, market, mires2, moon, newhex, nforest, shdock, southsq, thard, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `sethp` | 88 | altomb4, blood, constep, dhex2, efens, faith, gthor, hadesrim, lilith, market1, msewer, nforest, ravcar, rockpass, talen, thard, tortoise, well, wsoul1 | entity | EntityStore script command. closed |
| `idoorclosed` | 86 | blands, blood, dhex1, diamond, doors, eriv, jake, manorext, msewer, shadpass, thard, wsoul1 | entity | EntityStore script command. closed |
| `idoorlocked` | 85 | blood, diamond, doors, eriv, faith, jake, manorext, mine, moon, newshad, nforest, rockpass, shadpass, thard | entity | EntityStore script command. closed |
| `engage` | 82 | ash, blands, blood, efens, faith, gthor, guild, lilith, manorext, manorint, mine, moon, newhex, newshad, nforest, revcamp, shadow1, stemple, thard, tortoise, tpalace, wsoul, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `lookatturnfollow` | 79 | ash, blood, efens, eriv, faith, gthor, hadesrim, manorext, manorint, market, market1, mine, monex, moon, newhex, rockpass, shadow1, shadpass, talen, thard, tortoise, tpalace, wsoul, wsoul1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `idooropen` | 70 | ash, barrowin, blood, demo, diamond, doors, eriv, faith, market1, moon, newshad, rockpass, shadpass, wsoul | entity | EntityStore script command. closed |
| `deleteobjectsinbackpackwithid` | 68 | altomb4, common, demo, emoors, eriv, extras, faith, jake, lilith, mine, moon, msewer, newhex, nforest, shdock, southsq, stemptop, tortoise, well, wsoul1 | inventory | inventory CommandProcessor. closed |
| `stopc` | 67 | barrowin, common, dhex2, diamond, efens, emoors, eriv, faith, gthor, manorext, market, misc1, newhex, nforest, obelisk, rockpass, shadow1, southsq, stemple, stemptop, talen, thard, tortoise, tpalace, wsoul | entity | EntityStore script command. closed |
| `clearchoices` | 65 | ash, constep, efens, eriv, faith, faith1, jake, manorint, market1, mine, moon, newhex, nforest, rainbow, ravint1, shadow, shadow1, shdock, southsq, stemple, thard, tortoise, well | dialogue | dialogue state machine. closed |
| `getchoice` | 65 | ash, constep, efens, eriv, faith, faith1, jake, manorint, market1, mine, moon, newhex, nforest, rainbow, ravint1, shadow, shadow1, shdock, southsq, stemple, thard, tortoise, well | dialogue | dialogue state machine. closed |
| `resetchoice` | 63 | ash, constep, efens, eriv, faith, faith1, jake, manorint, market1, mine, moon, newhex, nforest, rainbow, ravint1, shadow, shadow1, shdock, southsq, stemple, thard, tortoise, well | dialogue | dialogue state machine. closed |
| `meleeattackblands` | 59 | blands, blood, efens | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `setwalktype` | 55 | blands, dhex2, diamond, faith, gthor, manorext, manorint, moon, nforest, thard, wsoul1 | entity | EntityStore script command. closed |
| `meleeattack` | 40 | blood, efens, faith, gthor, manorint, market1, mires2, nforest, rockpass | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `firedamage` | 38 | altomb4, barrowin, stemptop, wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `lock` | 34 | diamond, emoors, hadesrim, newshad, rockpass, shdock, well | entity | EntityStore script command. closed |
| `normaldamagena` | 26 | blood, constep, faith, gthor, msewer, ravcar, rockpass, thard | combat | CombatState script command. closed (damage/death parity P6.4) |
| `unlock` | 23 | diamond, emoors, rockpass, well | entity | EntityStore script command. closed |
| `cleardamaged` | 20 | dhex2, emoors, eriv, lilith, nforest, rainbow, tortoise, wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `firedamagena` | 20 | hadesrim, lilith, thard | combat | CombatState script command. closed (damage/death parity P6.4) |
| `lookat` | 19 | market1, newshad, southsq | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `rdooropen` | 18 | barrowin, blands, blood, dhex1, diamond, emoors, jake, manorint, thard, wsoul1 | entity | EntityStore script command. closed |
| `setchoicetoexit` | 17 | ash, constep, eriv, jake, moon, nforest, rainbow, ravint1, shadow1, shdock, thard, tortoise, well | dialogue | dialogue state machine. closed |
| `reveal` | 16 | jake, newhex, nforest, tortoise | entity | EntityStore script command. closed |
| `staticmeleeattackblands` | 14 | blands, dhex1 | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `gold+` | 13 | demo, faith, faith1, southsq, thard | inventory | inventory CommandProcessor. closed |
| `awardobjtocontainerinbackpack` | 12 | demo, emoors | inventory | inventory CommandProcessor. closed |
| `playercontrol` | 12 | common, constep, diamond, eriv, faith, hexstns | dialogue | dialogue state machine. closed |
| `adddoorkey` | 11 | doors | entity | EntityStore script command. closed |
| `makeinvisible` | 11 | hadesrim, ravint1, talen, wsoul | entity | EntityStore script command. closed |
| `attackdemo` | 10 | emoors, well | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `follow` | 9 | manorext, shdock, talen | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `setdoorspeed` | 9 | barrowin, blood, dhex1, diamond, doors, guild, thard | entity | EntityStore script command. closed |
| `deleteobjectsinworldwithid` | 8 | blood, common, diamond, guild, jake, nforest, thard | inventory | inventory CommandProcessor. closed |
| `face` | 7 | manorext, manorint, market, market1, nforest, ravint1, revcamp | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `trytoruns` | 6 | newhex, tpalace, wsoul1 | vm | VM state/flow (CFlags). closed |
| `waterdamage` | 6 | barrowin, stemptop, wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `changeprofileportrait` | 5 | eriv, lilith, shadpass, thard, tpalace | dialogue | dialogue state machine. closed |
| `lookatfollow` | 5 | market1, newshad | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `setobjinlefthand` | 5 | demo, eriv, faith1, jake, mine | inventory | inventory CommandProcessor. closed |
| `unimportantsay` | 5 | common, eriv | dialogue | dialogue state machine. closed |
| `wanderinrectangle` | 5 | revcamp | ai | AI controller dispatch. closed (controller fidelity P6.4) |
| `rdoorclosed` | 4 | blood, eriv, mine, nforest | entity | EntityStore script command. closed |
| `rdoorlocked` | 4 | barrowin, blood | entity | EntityStore script command. closed |
| `restock` | 4 | eriv | inventory | inventory CommandProcessor. closed |
| `cannotbehit` | 3 | efens, gthor, talen | entity | EntityStore script command. closed |
| `gold-` | 3 | eriv, nforest | inventory | inventory CommandProcessor. closed |
| `makeheld` | 3 | faith, faith1, well | inventory | inventory CommandProcessor. closed |
| `canbehit` | 2 | efens, talen | entity | EntityStore script command. closed |
| `earthdamage` | 2 | stemptop, wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `healcharacter` | 2 | moon, nforest | entity | EntityStore script command. closed |
| `looseob` | 2 | hadesrim, shadow1 | inventory | inventory CommandProcessor. closed |
| `setnoobjinlefthand` | 2 | faith, jake | inventory | inventory CommandProcessor. closed |
| `spiritdamage` | 2 | stemptop, wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `airdamage` | 1 | wsoul | combat | CombatState script command. closed (damage/death parity P6.4) |
| `changexp` | 1 | dhex2 | combat | CombatState script command. closed (damage/death parity P6.4) |
| `clearcharlist` | 1 | chars | entity | EntityStore script command. closed |
| `identify` | 1 | tortoise | inventory | inventory CommandProcessor. closed |
| `identifyobject` | 1 | nforest | inventory | inventory CommandProcessor. closed |
| `makevisible` | 1 | talen | entity | EntityStore script command. closed |
| `setdoorspeedall` | 1 | doors | entity | EntityStore script command. closed |
| `waterdamagena` | 1 | gthor | combat | CombatState script command. closed (damage/death parity P6.4) |

### 4.3 Builtins, block keywords, and control keywords

| Builtin | Corpus uses | Current VM/session behavior |
|---|---:|---|
| `Abort` | 0 | Session sets `script_abort`. stops VIG polling and aborts cursor. verify block abort scope |
| `CancelAbort` | 0 | Clears `script_abort` |
| `LoadScript` | 10 | Session updates loaded-file set and current script. see G10 gap |
| `LogOff` | 10 | Sets `script_logon` flag only. verify effect |
| `LogOn` | 10 | Sets `script_logon` flag only. verify effect |
| `Pause` | 0 | Sets `script_paused`. suppresses VIG poll and pauses execution. verify active cursor behavior |
| `Rem` | 0 | Ignored comment line in parser |
| `RunS` | 372 | VM executes registered VIG body directly, case-insensitive. missing target forwards to host and errors |
| `RunSetup` | 0 | VM executes registered SETUP body. host fallback errors when no SETUP |
| `StepMode` | 0 | Session records command event only. stepping state not modeled |
| `SWBP` | 0 | Session records command event only. debug breakpoint not modeled |
| `TryToRunS` | 6 | VM evaluates VIG condition then runs body. targets: `UpdateLights` 3, `CrucibusAnvilReady` 2, `DoDeathEffectIncubah` 1 |
| `UnloadScript` | 0 | Session removes file name from loaded set. VM blocks remain |
| `UnPause` | 0 | Clears `script_paused` |

| Control keyword | Corpus lines | Handling |
|---|---:|---|
| `IF` | 1,708 | Parser and VM implement expression branches. Precedence of `&&` vs `||` is from parser assumption. confirmation open in `ghidra/notes/vm-runtime.md` item 3. |
| `ELSE` | 612 | Parser and VM implement. |
| `ENDIF` | 1,708 | Parser and VM implement. |
| `WHILE` | 95 | Parser and VM implement with loop limit. Dialogue choice loops yield through host calls. |
| `ENDWHILE` | 95 | Parser and VM implement. |
| `SWITCH` | 343 | Parser and VM implement `RAND-`, `Choice`, and `FLAG-` forms. |
| `CASE` | 1,426 | Cases stop at next `CASE`, `DEFAULT`, or `ENDSWITCH`. matches original likely no-fallthrough behavior. |
| `DEFAULT` | 16 | Parser and VM implement. |
| `ENDSWITCH` | 343 | Parser and VM implement. |

Block keywords: `SETUP` 58, `VIG` 1,035, `END` 1,093. `VIG` conditions: 358 `FALSE` routines, no active `TRUE`, and 677 blocks with timer or event predicates.

### 4.4 Predicate matrix

`variable/flag` atoms are resolved by the VM from the `CFlags` table. Bare atoms test entry presence, and `=`, `<`, `>` compare stored signed 16-bit values. A missing atom is false. This matches `0x675690`, `0x60bc14`, and `0x5f1590` in `ghidra/notes/vm-runtime.md`.

| Predicate form | Uses | Distinct atoms | Scripts | Current status |
|---|---:|---:|---|---|
| `variable/flag` | 1650 | 725 | altomb4, ash, barrowex, barrowin, blands, blood, chars, common, constep, demo, dhex1, dhex2, diamond, dune, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, setup, shadow, shadow1, shadpass, shdock, shops, southsq, stemple, stemptop, talen, tert1, thard, tortoise, tpalace, voc1, well, wsoul, wsoul1 | vm |
| `isdead-` | 474 | 294 | altomb4, barrowin, blands, blood, constep, dhex1, dhex2, diamond, dune, efens, emoors, eriv, faith, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market1, mires2, monex, moon, nforest, ravcar, ravint1, revcamp, rockpass, shadow, southsq, stemple, stemptop, talen, tortoise, tpalace, well, wsoul, wsoul1 | implemented |
| `constant` | 358 | 1 | altomb4, ash, barrowex, barrowin, blands, blood, chars, common, constep, demo, dhex1, dhex2, diamond, doors, dune, efens, emerald, emoors, eriv, extras, faith, faith1, gthor, guild, hadesrim, hcompass, hexstns, jake, lilith, macros, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, newhex, newshad, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, setup, shadow, shadow1, shadpass, shdock, shops, southsq, stemple, stemptop, talen, tert1, thard, tortoise, tpalace, voc1, well, wsoul, wsoul1, xp | constant |
| `msg-` | 311 | 253 | altomb4, ash, barrowin, blands, blood, common, constep, diamond, efens, emoors, eriv, extras, faith, faith1, hadesrim, hexstns, jake, lilith, manorext, manorint, market, market1, mine, mires2, moon, msewer, newhex, newshad, nforest, rainbow, ravint1, shadow, shadow1, shadpass, shdock, southsq, stemple, stemptop, thard, tortoise, tpalace, well, wsoul, wsoul1 | implemented |
| `inarea-` | 209 | 180 | altomb4, barrowin, blands, blood, constep, dhex2, diamond, efens, emoors, eriv, extras, faith, guild, jake, lilith, manorext, manorint, market, market1, mine, mires2, misc1, monex, moon, msewer, nforest, obelisk, rainbow, ravcar, revcamp, rockpass, shadow1, shdock, stemple, stemptop, talen, thard, well, wsoul, wsoul1 | implemented |
| `timer:onesec` | 137 | 1 | altomb4, barrowin, blood, common, constep, dhex2, diamond, dune, efens, emerald, emoors, eriv, extras, faith, gthor, guild, hadesrim, jake, lilith, manorext, manorint, market, mine, mires2, monex, moon, newhex, nforest, obelisk, rainbow, ravcar, ravint1, revcamp, rockpass, shadow, shadow1, shdock, southsq, stemple, stemptop, talen, tortoise, tpalace, well, wsoul, wsoul1 | implemented |
| `pos-` | 124 | 66 | altomb4, ash, barrowin, blands, common, demo, diamond, emoors, eriv, extras, faith, faith1, guild, jake, lilith, manorext, mine, moon, msewer, newhex, nforest, shadow1, shadpass, shdock, southsq, stemple, stemptop, thard, tortoise, wsoul1 | implemented |
| `damaged-` | 102 | 90 | dhex2, diamond, efens, emoors, eriv, faith, guild, lilith, manorext, manorint, market, mine, nforest, rainbow, ravcar, rockpass, shdock, stemple, tert1, tortoise, tpalace, well, wsoul, wsoul1 | implemented |
| `timer:fivesec` | 100 | 1 | barrowin, blands, blood, common, constep, dhex1, dhex2, diamond, efens, emoors, eriv, guild, hexstns, lilith, manorint, mine, mires2, moon, newhex, shadow1, stemple, stemptop, talen, thard, tpalace, well, wsoul1 | implemented |
| `isinshop-` | 85 | 68 | eriv, faith, faith1, shadow1, tortoise | implemented |
| `onmap-` | 83 | 78 | barrowin, constep, diamond, dune, eriv, faith1, guild, market, mires2, newshad, ravcar, southsq, stemptop, talen, wsoul1 | implemented |
| `incombat-` | 71 | 68 | constep, diamond, dune, emoors, guild, manorint, mires2, ravcar, stemptop, talen, wsoul1 | implemented |
| `menuexit` | 61 | 1 | ash, constep, eriv, faith, faith1, jake, manorint, market1, mine, moon, newhex, nforest, rainbow, ravint1, shadow, shadow1, shdock, southsq, stemple, thard, tortoise, well | implemented |
| `thislevel-` | 54 | 52 | common | implemented |
| `cc-` | 39 | 35 | ash, blands, blood, emoors, eriv, faith, moon, newhex, nforest, thard, wsoul1 | deferred_false |
| `distfrom-` | 38 | 34 | blood, diamond, efens, emoors, eriv, manorext, market, monex, newhex, nforest, ravcar, ravint1, rockpass, shadpass, stemple, talen, tert1, tortoise, tpalace, well | implemented |
| `lang-` | 32 | 4 | blands, blood, common, emoors, eriv, jake, market, shadpass, southsq | implemented |
| `timer:halfsec` | 32 | 1 | barrowin, blands, blood, diamond, manorext, manorint, market, nforest, obelisk, ravint1, shadow1, stemple, talen, tpalace | implemented |
| `timer:tensec` | 31 | 1 | blands, common, constep, diamond, emoors, faith, gthor, guild, hadesrim, jake, manorint, nforest, rainbow, stemple, tortoise | implemented |
| `hsactive-` | 16 | 15 | hexstns, lilith | deferred_false |
| `objinarea-` | 11 | 10 | stemptop, thard | implemented |
| `speaking` | 10 | 1 | lilith, manorint, newhex, wsoul1 | implemented |
| `isequiped-` | 6 | 3 | faith, manorext, shdock, well | implemented |
| `timer:onemin` | 6 | 1 | common, ravcar, talen, tortoise | implemented |
| `hplessthan-` | 5 | 4 | blood, dhex2, gthor, wsoul1 | implemented |
| `cartinarea-` | 4 | 4 | diamond | deferred_false |
| `timer:tenthsec` | 4 | 1 | altomb4, barrowin, diamond, stemptop | implemented |
| `doorstill-` | 3 | 2 | emoors, guild | implemented |
| `flying-` | 3 | 1 | emoors, obelisk | deferred_false |
| `afford-` | 2 | 2 | nforest | implemented |
| `epchanged` | 2 | 1 | newhex | deferred_false |
| `creditspaused` | 1 | 1 | wsoul | deferred_false |
| `creditsskip` | 1 | 1 | wsoul | deferred_false |
| `gotore-` | 1 | 1 | mine | deferred_false |

### 4.5 Engine-only `ACTION_COMMANDS` with zero corpus use (78)

These names exist in the original dispatch map and `src/script/commands.rs` but have no callsite in the 69 shipped scripts. They are not part of normal script closure. Keep typed errors for unsupported ones, or route the ones with existing module handlers when they become reachable from future data or tests.

| Current class | Count | Commands (corpus count 0) |
|---|---:|---|
| ai | 7 | `attackdemoifprovoked`, `brigandcontrol6`, `restrictedwanderbutattackifprovoked`, `staticattack`, `staticmeleeattack`, `wanderbutattackifprovoked`, `wanderbutattackonsight` |
| ai_unsupported_error | 6 | `runawayfrom`, `spiderattack`, `spiderbite`, `spideron`, `synchronizewith`, `tcapture` |
| audio_unrouted | 15 | `attachloopsfx`, `attachloopsfxobject`, `attachloopsfxperson`, `attachloopsfxposid`, `attachsfx`, `attachsfxarea`, `attachsfxobject`, `attachsfxperson`, `attachsfxposid`, `fadesfx`, `nextareasfxrandom`, `playloopsfx`, `playloopsfxobject`, `playsfxarea`, `playsfxobject` |
| combat | 5 | `airdamagena`, `earthdamagena`, `normaldamage`, `spiritdamagena`, `subtracthp` |
| dialogue | 1 | `clearmessagequeue` |
| entity | 1 | `notadoor` |
| inventory | 5 | `awardobjtocontainerinworld`, `damageiteminbackpackwithid`, `deleteobjectinbackpackwithidanddebstr`, `deleteobjectinworldwithidanddebstr`, `getoutheldob` |
| session_hook | 9 | `addfiltercompleteonsightofplayer`, `notificationcontrol`, `popcontrol`, `qladdscroll`, `setlevelset`, `setscriptflagcontrol`, `switchonscriptflag`, `toscriptstancecontrol`, `tostancecontrol` |
| session_implemented | 5 | `changeprofile`, `changeprofiletodestiny`, `changeprofiletonotidentified`, `clearmessage`, `messageid` |
| unsupported_error | 23 | `captureinscriptstance`, `changeradiusnotlighting`, `clearpcmodel`, `creditspause`, `creditsspeed`, `epialigncentre`, `fx_barrow`, `fx_blueburn`, `fx_greenburn`, `fx_stopbeetles`, `fx_yellowburn`, `hideworld`, `makecorpse`, `memory`, `messagepumplongred`, `messagepumpshorgreen`, `messagepumpshortred`, `palset`, `postplayersetup`, `restoreradius`, `setfade`, `setradius`, `updategame` |
| vm | 1 | `removemany` |

### 4.6 Per-map script audit (58 `maps.dat` entries)

`S` marks a command in the level script `SETUP` block. `T` marks a command in `TempSetup`. `EnteringMap` is defined once in `common.s` and uses only `Remove` and `DeleteObjectsInWorldWithID`, both routed. Maps absent from NWOBJ are `faith1`, `lilith`, `manorext`, `misc1`, `msewer`, `shadow1`, `shdock`, and `wsoul`.

| Map (code) | NWOBJ | Script | Error-returning commands (S = SETUP, T = TempSetup) | Deferred predicates | Hooks / partial commands |
|---|---|---|---|---|---|
| `altomb4` (A4) | yes | `altomb4.s` | camcut, camnlock, campan, drawswordremember, freecam, fx_burnperson, fx_greenfire, fx_invisible, fx_whitefireglow, normalcam, setcammoveconstant, setcammovenormal, setliquid (T), setwateranimspeed (T), setwatertype (T), setweather (T), undrawswordremember | - | addcontrol, changeprofiletoidentified, wait |
| `ash` (AS) | yes | `ash.s` | addbigfire (T), camcut, campan, drawswordremember, freecam, fx_greenfire, normalcam, setcammoveconstant, setcammovenormal, setweather (T), undrawswordremember | cc-ash | addcontrol, changeprofiletoidentified, qladd, qlremove, wait |
| `barrowex` (BX) | yes | `barrowex.s` | none | - | addcontrol, switchonsightofplayer |
| `barrowin` (BI) | yes | `barrowin.s` | camcut, campan, destroyhexcompass, disableteleport (T), enablemover, freecam, fx_bluefire, fx_burnperson, fx_circeffect, fx_invisible, fx_lava, fx_lockdoor, fx_puzzleburn, fx_puzzlefreeze, fx_puzzlemanifest, fx_revspirittoposid, fx_visible, fx_whitefireglow, fx_yellowfire, normalcam, photooff, photoon, setcammoveconstant, setcammovenormal, setliquid (T), setwateranimspeed (T), setweather (T), uucameracomplete | - | addcontrol, changeprofiletoidentified, givesightofplayerto, resetstats, switchonsightofplayer, wait |
| `blands` (BL) | yes | `blands.s` | camcut (S), camnlock, campan, fx_greenfire, setcammovenormal, startrecord, stoprecord | cc-bane | addcontrol, addfilter, delaycontrol, givesightofplayerto, message, resetstats, wait |
| `blood` (BD) | yes | `blood.s` | camcut (S), camnlock, campan, freecam, fx_greenfire, fx_lockdoor, fx_sprinkle, normalcam, setcammoveconstant, setcammovenormal, uucameracomplete, uudoorstill | cc-bane | addcontrol, changeprofiletonotdestiny, givesightofplayerto, message, qladd, qlremove, resetstats, wait |
| `constep` (CT) | yes | `constep.s` | setliquid (T), setwatertype (T) | - | addcontrol, changeprofiletoidentified |
| `dhex1` (D1) | yes | `dhex1.s` | addbigfire (T), fx_torch (T), setweather (T) | - | givesightofplayerto, switchonsightofplayer |
| `dhex2` (D2) | yes | `dhex2.s` | camcut, disableteleport (T), enableteleport, fx_burnperson, fx_greenfire, fx_redfireglow, fx_torch (T), setweather (T) | - | addcontrol, changeprofiletoidentified, givesightofplayerto, message, resetstats, wait |
| `diamond` (DI) | yes | `diamond.s` | camcut, campan, destroyhexcompass, docarteffects, drawswordremember, freecam, freeminereffect, fx_bombexplodes, fx_hexstone, minereffect, movecart, photooff, photoon, setcammoveconstant, setweather (T), slaverstoneeffect, undrawswordremember, uucameracomplete | cartinarea-0-slaver_stone, cartinarea-0-stone_smash, cartinarea-6-idol_camera, cartinarea-6-idol_door | addcontrol, addfilter, givesightofplayerto, resetstats, switchonsightofplayer, wait |
| `dune` (DU) | yes | `dune.s` | camcut, campan, freecam, photooff, photoon, placekraken (S), setcammoveconstant, uucameracomplete | - | switchonsightofplayer |
| `efens` (EF) | yes | `efens.s` | camcut, campan, disableteleport (T), drawswordremember, freecam, fx_greenfire, fx_sprinkle, fx_teleport, fx_yellowfire, normalcam, photooff, photoon, placefrog (ST), setcammoveconstant, setcammovenormal, setliquid (T), setwateranimspeed (T), setwatertype (T), undrawswordremember, uucameracomplete | - | addcontrol, changeprofiletoidentified, givesightofplayerto, qlremove, switchonsightofplayer, wait |
| `emerald` (EM) | yes | `emerald.s` | disableteleport (T) | - | switchonsightofplayer |
| `emoors` (WM) | yes | `emoors.s` | addbigfire (T), camcut, camnlock, campan, freecam, movedove, normalcam, placedove (S), removedove (S), setcammoveconstant, setcammovenormal, setliquid (T), setwateranimspeed (T), setwatertype (T) | cc-a_squad_grunt_1, cc-a_squad_grunt_2, cc-a_squad_guard, cc-aamon, cc-b_squad_grunt_1, cc-b_squad_grunt_2, cc-b_squad_guard, cc-berry, cc-bran, cc-dek, cc-liz, cc-lorna, cc-marge, cc-samantha, cc-wm_farmer_1, cc-wm_farmer_2, cc-wm_farmer_3, cc-wm_farmer_4, cc-wm_farmer_5, flying-dove | addcontrol, addfilter, delaycontrol, givesightofplayerto, pushcontrol, switchonsightofplayer, wait |
| `eriv` (ER) | yes | `eriv.s` | addbigfire (T), camcentre, camcut, campan, cuesnow, fade, fx_yellowfire, setcammoveconstant, setcammovenormal, setliquid (T), setwatertype (T), shoppanel, undrawswordremember, uudoorstill | cc-er_spider_2 | addcontrol, addfilter, changeprofiletoidentified, messagesoff, messageson, qladd, qlremove, setpcmodel, wait, waituntildamaged |
| `extras` (EX) | yes | `extras.s` | addbigfire (T), camcut, fx_hexstake, setweather (T) | - | addcontrol, qladd, wait |
| `faith` (FS) | yes | `faith.s` | camcut, camnlock, campan, disableteleport (T), doaction, freecam, fx_greenfire, fx_hexstake, fx_hexstone, fx_sprinkle, fx_whitefireglow, hideteleportnames, normalcam, placefflys (T), pleasestevedontmesswiththelightingafterthisvignette, restoreinsidelightradius, restoreoutsidelightradius, setcammoveconstant, setcammovenormal, setinsidelightradius, setoutsidelightradius, startrecord, stoprecord, swapmodel (T), undrawsword (S), undrawswordremember, uufade | cc-hammer, cc-mad_dragon_1, cc-mad_dragon_2, cc-mad_dragon_3, cc-mad_dragon_4, cc-mad_dragon_5, cc-mad_dragon_6, cc-p | addcontrol, addfilter, changeprofiletonotdestiny, givesightofplayerto, message, messagesoff, messageson, qladd, qldelete, qlremove, resetstats, setcharset, setgoodbad, switchonsightofplayer, wait |
| `faith1` (FI) | no | `faith1.s` | setweather (T), shoppanel, undrawswordremember | - | addcontrol, changeprofiletoidentified, messagesoff, messageson, qladd, qldelete, qlremove, wait |
| `gthor` (GT) | yes | `gthor.s` | addbigfire (T), camcut (S), campan, disableteleport (T), doaction, freecam, fx_teleport, fx_torch (T), normalcam, photooff, photoon, setcammoveconstant, setcammovenormal, setweather (T), swapmodel (T), uucameracomplete | - | addcontrol, changeprofiletonotdestiny, givesightofplayerto, message, wait |
| `guild` (GU) | yes | `guild.s` | camcut, camnlock, campan, destroyhexcompass, fx_burnperson, fx_sprinkle, setcammoveconstant, setcammovenormal, setweather (T), swapmodel (T), uucameracomplete | - | addcontrol, changeprofiletoidentified, givesightofplayerto, setgoodbad, switchonsightofplayer, wait |
| `hadesrim` (RH) | yes | `hadesrim.s` | camcut, campan, disableteleport (T), freecam, fx_burnperson, fx_revspirittoperson, fx_torch (T), fx_whitefireglow, fx_yellowfire, photooff, photoon, setcammoveconstant, undrawswordremember, uucameracomplete | - | changeprofiletoidentified, givesightofplayerto, qladd, qlremove, resetstats, switchonsightofplayer, wait |
| `jake` (JF) | yes | `jake.s` | camcut, campan, drawswordremember, freecam, fx_carran_head_appears, fx_carran_head_explodes, fx_greenfire, fx_sprinkle, normalcam, photooff, photoon, setcammoveconstant, setcammovenormal, undrawsword, undrawswordremember, uucameracomplete | - | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny, qladd, qlremove, setgoodbad, switchonsightofplayer, wait |
| `lilith` (LI) | no | `lilith.s` | camcut (S), camnlock, campan, disableteleport (T), drawsword, fade, freecam, fx_bluefireglow, fx_burnperson, fx_greenfire, fx_redfireglow, fx_revspirittoperson, fx_upgradesword, fx_whitefireglow, photooff, photoon, playchopcapture, setcammoveconstant, stealallplayersequipmentandplaceat (S), uucameracomplete, uufade | hsactive-mires2 | activatehexstone, addcontrol, delaycontrol, givesightofplayerto, qladd, qlremove, resetstats, setpcmodel, switchonsightofplayer, wait |
| `manorext` (ME) | no | `manorext.s` | camcut, campan, setcammoveconstant, setcammovenormal | - | addcontrol, changeprofiletoidentified, delaycontrol, switchonsightofplayer, wait |
| `manorint` (MA) | yes | `manorint.s` | addbigfire (T), camcut, campan, freecam, fx_invisible, fx_torch (T), fx_visible, normalcam, setweather (T), uudoorstill | - | addcontrol, changeprofiletoidentified, delaycontrol, givesightofplayerto, qlremove, switchonsightofplayer, wait |
| `market` (MM) | yes | `market.s` | camcut, campan, freecam, photooff, photoon, setcammoveconstant, shoppanel, uucameracomplete | - | addcontrol, addfilter, messagesoff, messageson, switchonsightofplayer, wait |
| `market1` (PB) | yes | `market1.s` | addbigfire (T), camcut, campan, freecam, fx_dustsnow, normalcam, setcammoveconstant, setcammovenormal, setweather (T), shoppanel, startrecord, stoprecord, undrawswordremember | - | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny, givesightofplayerto, messagesoff, messageson, qladd, qldelete, wait |
| `mine` (MI) | yes | `mine.s` | disableteleport (T), fx_sprinkle, setliquid (T), setwatertype (T), setweather (T), undrawswordremember, uudoorstill | gotore-100 | addcontrol, addfilter, changeprofiletoidentified, givesightofplayerto, qladd, qlremove, switchonsightofplayer, wait |
| `mires2` (MP) | yes | `mires2.s` | camcut (S), disableteleport (T) | - | addcontrol, delaycontrol, switchonsightofplayer |
| `misc1` (EC) | no | `misc1.s` | campan, fx_greenfire, setweather (T) | - | addcontrol |
| `monex` (MX) | yes | `monex.s` | camcut, campan, freecam, fx_burnperson, fx_greenfire, normalcam, setcammoveconstant, setcammovenormal, startrecord, stoprecord | - | addcontrol, switchonsightofplayer, wait |
| `moon` (MN) | yes | `moon.s` | addbigfire (T), camcut (S), campan, drawswordremember, freecam, fx_torch (T), messagepumplonggreen, normalcam, setcammoveconstant, setcammovenormal, setweather (T), undrawswordremember | cc-p | addcontrol, addfilter, changeprofiletoidentified, qladd, qlremove, switchonsightofplayer, wait |
| `msewer` (MS) | no | `msewer.s` | camcut, fx_burnperson, fx_greenfire, fx_hexstake, setweather (T), swapmodel (T) | - | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny, delaycontrol, qladd, resetstats, wait |
| `newhex` (NX) | yes | `newhex.s` | camcut, campan, disableteleport (T), fx_burnperson, fx_greenfire, fx_redfireglow, fx_sprinkle, fx_torch (T), gameover, restoreinsidelightradius, restoreoutsidelightradius, setcammoveconstant, setcammovenormal, setweather (T), sglcredit, shoppanel, showteleportnames, spellpanel, swapobj (T), undrawswordremember | cc-p, epchanged | addcontrol, changeprofiletoidentified, messagesoff, messageson, qladd, qlremove, rememberep, setcharset, wait |
| `newshad` (NS) | yes | `newshad.s` | camcut, camnlock, campan, disableteleport (T), freecam, normalcam, setcammoveconstant, setcammovenormal, undrawswordremember, uucameracomplete | - | addcontrol, addfilter, delaycontrol, qlremove, wait |
| `nforest` (NF) | yes | `nforest.s` | addbigfire (T), camcut, campan, cuesnow, freecam, fx_hexstake, fx_sprinkle, messagepumplonggreen, normalcam, placefflys (T), setcammoveconstant, setcammovenormal, setliquid (T), setwatertype (T), spellpanel, startrecord, stoprecord, undrawswordremember, uufade | cc-nf_brig_3, cc-raal | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny, givesightofplayerto, messagesoff, messageson, pushcontrol, qladd, qldelete, qlremove, switchonsightofplayer, wait |
| `obelisk` (HS) | yes | `obelisk.s` | camcut, circledove (S), disableteleport (T), fx_obelisk, movedove, placedove (S), removedove (S) | flying-dove | - |
| `rainbow` (RA) | yes | `rainbow.s` | camcut, campan, disableteleport (T), freecam, fx_visible, photooff, photoon, setcammoveconstant, setliquid (T), setwatertype (T), undrawswordremember, uucameracomplete | - | addcontrol, givesightofplayerto, switchonsightofplayer, wait |
| `ravcar` (RV) | yes | `ravcar.s` | camcut, campan, disableteleport (T), freecam, photooff, photoon, setcammoveconstant, uucameracomplete | - | addcontrol, givesightofplayerto, pushcontrol, resetstats, switchonsightofplayer |
| `ravint1` (RI) | yes | `ravint1.s` | camcut, campan, freecam, fx_invisible, fx_visible, normalcam, setcammoveconstant, setcammovenormal, setweather (T), startrecord, stoprecord | - | addcontrol, changeprofiletoidentified, qladd, qlremove, switchonsightofplayer, wait |
| `revcamp` (RE) | yes | `revcamp.s` | addbigfire (T), camcut, campan, setcammoveconstant, setcammovenormal, uucameracomplete | - | addcontrol, changeprofiletoidentified, givesightofplayerto, switchonsightofplayer, wait |
| `rockpass` (HR) | yes | `rockpass.s` | camcut, campan | - | addcontrol, addfilter, givesightofplayerto, switchonsightofplayer, wait |
| `shadow` (SW) | yes | `shadow.s` | addbigfire (T), setweather (T) | - | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny |
| `shadow1` (SG) | no | `shadow1.s` | camcut, campan, freecam, normalcam, setcammoveconstant, setcammovenormal, setweather (T), shoppanel, undrawswordremember | - | addcontrol, changeprofiletoidentified, messagesoff, messageson, wait |
| `shadpass` (SP) | yes | `shadpass.s` | camcut (S), campan, setcammoveconstant, setcammovenormal, uucameracomplete | - | addcontrol, setpcmodel, wait |
| `shdock` (SD) | no | `shdock.s` | addbigfire (T), setliquid (T), setwatertype (T), shoppanel, undrawswordremember | - | addcontrol, addfilter, changeprofiletoidentified, givesightofplayerto, messagesoff, messageson, qladd, qlremove, switchonsightofplayer, wait |
| `southsq` (SS) | yes | `southsq.s` | addbigfire (T), setliquid (T), setwatertype (T), shoppanel, undrawswordremember | - | addcontrol, addfilter, changeprofiletoidentified, messagesoff, messageson, qladd, qlremove, switchonsightofplayer |
| `stemple` (SB) | yes | `stemple.s` | camnlock, campan, destroyhexcompass, disableteleport (T), fx_greenfire, fx_invisible, fx_sprinkle, fx_visible, fx_whitefireglow, setweather (T), startrecord, stoprecord, swapobj (T) | - | addcontrol, givesightofplayerto, qlremove, setcharset, wait |
| `stemptop` (ST) | yes | `stemptop.s` | addbigfire (T), camcut, destroyhexcompass (S), disableteleport (T), enableteleport, fx_bluefireglow, fx_burnperson, fx_invisible, fx_puzzleburn, fx_puzzlefreeze, fx_puzzlemanifest, fx_redfireglow, fx_torch (T), fx_visible, fx_whitefireglow, fx_yellowfire, setweather (T) | - | addcontrol, qlremove, switchonsightofplayer, wait |
| `talen` (TA) | yes | `talen.s` | camcut (S), campan, disableteleport (T), freecam, fx_burnperson, fx_greenfire, fx_revspirittoperson, fx_teleport, fx_visible, fx_wellofsouls (T), fx_yellowfire, messagepumplonggreen, normalcam, photooff, photoon, setcammoveconstant, setcammovenormal, startrecord, stoprecord, uucameracomplete, uufade | - | activatehexstone, addcontrol, addfilter, changeprofiletoidentified, givesightofplayerto, qladd, qlremove, setcharset, switchonsightofplayer, wait |
| `tert1` (T1) | yes | `tert1.s` | setweather (T) | - | - |
| `thard` (TD) | yes | `thard.s` | camcut, disableteleport (T), drawswordremember, freecam, fx_bombexplodes, normalcam, setcammovenormal, setliquid (T), setwatertype (T), setweather (T), shoppanel, startrecord, stoprecord, undrawswordremember | cc-pinaeos | addcontrol, changeprofiletoidentified, messagesoff, messageson, qladd, qlremove, setgoodbad, setpcmodel, switchonsightofplayer, wait |
| `tortoise` (CS) | yes | `tortoise.s` | addbigfire (T), camcut, campan, disableteleport (T), drawswordremember, fx_prettyorb, fx_smellyorb, fx_sprinkle, fx_yellowfire, placebflys (T), placefrog (T), setcammoveconstant, setliquid (T), setwateranimspeed (T), setwatertype (T), startrecord, stoprecord, undrawswordremember, uucameracomplete | - | addcontrol, changeprofiletoidentified, changeprofiletonotdestiny, givesightofplayerto, qladd, qlremove, setgoodbad, switchonsightofplayer, wait |
| `tpalace` (TP) | yes | `tpalace.s` | addbigfire (T), camcut, campan, freecam, fx_bluefireglow, fx_greenfire, fx_redfireglow, fx_revspirittoperson, fx_waterfountain (T), fx_whitefireglow, normalcam, setcammoveconstant, setcammovenormal, setweather (T), undrawswordremember | - | addcontrol, changeprofiletoidentified, givesightofplayerto, qlremove, setcharset, setgoodbad, setpcmodel, switchonsightofplayer, wait |
| `voc1` (V1) | yes | `voc1.s` | placebeehive (T), setweather (T) | - | addcontrol, switchonsightofplayer |
| `well` (WL) | yes | `well.s` | addbigfire (T), disableteleport (T), drawswordremember, fx_greenfire, fx_rainbeetles, fx_revspirittoperson, fx_upgradesword, fx_yellowfire, setweather (T), undrawswordremember | - | addcontrol, changeprofiletoidentified, givesightofplayerto, messagesoff, messageson, qladd, setgoodbad, switchonsightofplayer, wait |
| `wsoul` (WS) | no | `wsoul.s` | camcut, campan, creditsreset, creditsunpause, epialignleft, epialignright, epihideleft, epihideright, epiloadleft, epiloadright, epinextportleft, epinextportright, epiresetmouseclick, epishowleft, epishowright, epitext, epitexthide, fade, freecam, fx_skorndiesinashowerofgoreandmulitcolouredspiritsandhissoulissuckedintotheheartforever, fx_torch (T), fx_upgradesword, fx_wellofsouls (T), gameover, hidemouse, normalcam, restoreinsidelightradius, restoreoutsidelightradius, setcammoveconstant, setinsidelightradius, setoutsidelightradius, setweather (T), sglcredit, sglcreditclear, showmouse, swapmodel (T), uuepi, uufade | creditspaused, creditsskip | addcontrol, changeprofiletoidentified, qlremove, wait |
| `wsoul1` (RW) | yes | `wsoul1.s` | camcut, camnlock, campan, disableteleport (T), drawswordremember, enableteleport, freecam, fx_bluefireglow, fx_greenfire, fx_hexstake, fx_teleport, fx_torch (T), fx_whitefireglow, fx_yellowfire, photooff, photoon, setcammoveconstant, setweather (T), undrawswordremember, uucameracomplete | cc-lordbane, cc-skorn | addcontrol, changeprofiletoidentified, givesightofplayerto, qladd, qlremove, resetstats, wait |

### 4.7 Global and helper script audit (11 scripts not mapped to `maps.dat`)

| Script | Errors | Deferred predicates | Hooks / partial commands |
|---|---|---|---|
| `chars.s` | none | - | setcharset, setmcap |
| `common.s` | cuehail, cuemist, cuerain, cuesand, cuesnow, cuewind, fade, fx_invisible, pleasestevedontmesswiththelightingafterthisvignette, swapmodel, updateweather, uufade | - | message, messagesoff, messageson, qladd, setcharset, wait |
| `demo.s` | movecart, palfade, setinsidelightradius, setoutsidelightradius | - | changeprofiletoidentified, message, messagesoff, messageson, setcharset |
| `doors.s` | none | - | - |
| `hcompass.s` | none | - | hexcompass |
| `hexstns.s` | fx_invisible, fx_visible, gainmp, pleasestevedontmesswiththelightingafterthisvignette | hsactive-chaos, hsactive-dhex, hsactive-faith, hsactive-fens, hsactive-hex, hsactive-jaard, hsactive-mine, hsactive-mires2, hsactive-obelisk, hsactive-rainbow, hsactive-ravenscar, hsactive-rim, hsactive-shadow, hsactive-talendrah, hsactive-well | activatehexstone, addcontrol, addfilter, addhexstone, dohexstone, wait |
| `macros.s` | none | - | addmacroentry, addmacroentryloop |
| `mirespit.s` | none | - | - |
| `setup.s` | none | - | - |
| `shops.s` | none | - | - |
| `xp.s` | none | - | - |

Loaded helper scripts during the `eriv` new-game chain are `setup.s`, `macros.s`, `chars.s`, `doors.s`, `shops.s`, `common.s`, `hexstns.s`, `xp.s`, and `hcompass.s`. `setup.s`, `macros.s`, `chars.s`, `doors.s`, `shops.s`, `xp.s`, and `hcompass.s` contain no error-returning commands. `common.s` and `hexstns.s` contain errors in VIG bodies, not in the direct `LoadScript` and `RunS` setup path. The setup path does execute placeholder hooks: `AddMacroEntry` and `AddMacroEntryLoop` 140 uses, `SetCharSet` 58 uses in `InitChars` plus `SetMCap` 21, `AddHexStone` 15, `DoHexStone` 15, and `HexCompass` 131.

### 4.8 High-impact playable slices

`eriv` new game and intro:

- `ErivFerryVig` condition `!gd_PLAYED_INTRO && gg_PLAY_INTRO` is true on the first poll after new-game SETUP. It sets `gd_PLAYED_INTRO`, sets `Widescreen TRUE`, then aborts at `Fade` line 364. Later lines include `CamCut` 366, `PlayMusic` 380, `CueSnow` 390, `Capture` 392, `SetCamMoveConstant` 422, `CamPan` 423, `MoveC_1tel` 547, `UUDoorStill` 552, and `QLAdd` 531/532. Nearby blocks `ReturnToMadrigal` and `RungAllisBell` call `MoveC_1tel` at lines 348, 626, 744, and 745.
- `eriv` `TempSetup` is not auto-run now. When enabled, it aborts at `AddBigFire` 181, `SetLiquid` 183, and `SetWaterType` 184, and calls `CueWeather` with `CueRain`, `CueHail`, `CueSnow`, `CueMist`, `CueSand`, and `UpdateWeather`.
- `eriv` `SETUP` executes placeholder hooks: `WaitUntilDamaged` 58, `AddFilter` 59, `AddControl FILTER ... SetScriptFlagControl gg_BrigSeesPlayer` 61, and `SetPCModel` 21 (stored only).
- `TalkToAllis` aborts at `UnDrawSwordRemember` 654, then `Capture` 673/674, `MoveC_1tel` 626/744/745, `PalFadeBLACK` (`Fade` and `UUFade`), `QLRemove` 668, and `QLAdd` are hooks or errors. `TalkToHammer` has `Capture`, `ShopPanel` 1063/1075/1214, `TDCapture` 1130/1134, `PlaySFXPosid` 848/857, and `SequenceRandomlySelects` 873. `ErivRingAllisBell` has `TDCapture` 611 and `PlaySFXPerson` 603.
- Predicates: `CC-ER_SPIDER_2` in `RemoveSpider` line 591 is deferred false.

`tpalace`:

- `SETUP` line 5 contains `SequenceRandomlySelects`, which currently aborts setup with `AiError::UnsupportedCommand`.
- `TempSetup` line 35 has `AddBigFire`, `FX_WaterFountain`, and `SetWeather`.
- `EngageIncubah` and `IncubahDead` use `Capture`, camera commands, and `FX_*` glow effects. `GrabTome` uses `DestroyHexCompass` and `SwapObj`. `QLAdd`/`QLRemove` hook calls affect quest state. `SetGoodBad` hook affects faction.

`stemple`:

- `SETUP` line 5 has `PlayMusic` and aborts because audio is unrouted.
- `TempSetup` has `DisableTeleport`, `SetWeather`, and `SwapObj`.
- `BishopMortanAttacks` has `StartRecord`, `StopRecord`, `Capture`, `CamNLock`, `CamPan`, `FX_GreenFire`, `FX_Sprinkle`, and `PlayMusic`. `GrabTome` has `DestroyHexCompass` and `SwapObj`. `TeleportEffect` has `FX_WhiteFireGlow`. `Teleport` VIGs use `FX_Visible`/`FX_Invisible`.

`tortoise`:

- `TempSetup` aborts at `AddBigFire`, `DisableTeleport`, `PlaceBFlys`, `PlaceFrog`, `SetLiquid`, `SetWaterAnimSpeed`, and `SetWaterType`.
- `FayHostile` uses `Filter`. `TalkToRafaela` and `TalkToQueen` use `Capture`, sword remembers, and effects. `FlyBy` uses camera commands, recording, and `UUCameraComplete`.
- `SetGoodBad` is used in SETUP. `Capture` and `FX_*` appear in dialogue.

`diamond`:

- `SETUP` has `SequenceLoops` and `SequenceRandomlySelects` and aborts before setup completes. `TempSetup` has `SetWeather`.
- `cart-logic` (`HALFSEC`) uses `MoveCart`. Four `CARTINAREA-` predicates are deferred false, so the cart gates never open. `CARTEFFECTS` uses `DocartEffects`, `MineEffect`, and `SlaverStoneEffect`. `SmashTheStone` uses `Capture`, `MoveC_1tel`, `CamCut`, `DestroyHexCompass`, `PlaySFXPerson`, `PlaySFXPosid`, and `StopSFX`. `WatchTheOpening` uses `CamCut`, `FX_BombExplodes`, and `PlaySFXPosid`.
- `SlaverStoneMcap` has `Capture`. `Throb` has `PlayLoopSFXArea`. `ThrobEffect` has `FX_HexStone`. Many dialogue and miner `PickAxe`/`Dig` VIGs use `PlaySFXPerson`.

`stemptop`:

- `SETUP` has `DestroyHexCompass`, `SequenceLoops`, and `SequenceRandomlySelects`. `TempSetup` has `AddBigFire`, `DisableTeleport`, `FX_Torch`, `PlayMusic`, and `SetWeather`.
- `TrapTests` (`TENTHSEC`) uses `FX_BurnPerson`, `FX_PuzzleBurn`, `FX_PuzzleFreeze`, `FX_PuzzleManifest`, and `FX_YellowFire`. `TeleportGlows` uses `FX_BlueFireGlow` and `FX_WhiteFireGlow`. `EnableMortanTeleport` uses `CamCut`, `EnableTeleport`, and glow effects.

`barrowin`:

- `SETUP` has `SequenceLoops` and `SequenceRandomlySelects`. `TempSetup` has `DisableTeleport`, `SetLiquid`, `SetWaterAnimSpeed`, and `SetWeather`.
- The `eiv`/puzzle and cutscene VIGs use `FX_*`, `Capture`, `Filter`, `CamCut`/`CamPan`, `PhotoOn`/`PhotoOff`, and `UUCameraComplete`.

`newhex` and `wsoul`:

- `newhex` uses `Epilogue`-adjacent `RememberEP`, `EPCHANGED`, `Epi*`-none, `ShowTeleportNames`, `SwapObj`, `DisableTeleport`, `FX_Torch`, `SetWeather`, `PlayLoopedMusic`, and `ShopPanel`/`SpellPanel`. `wsoul` uses the epilogue and credit command family, `SpellPanel`, `Epi*`, `SglCredit*`, `Credits*`, `GameOver`, `HideMouse`/`ShowMouse`, and `FX_*`.

Optional and special notes:

- `demo.s` is a debug/demo script. `PalFade`, `MoveCart`, and light-radius command uses in `demo.s` are outside normal play except where the same commands appear in normal maps.
- `StartRecord`/`StopRecord` are absent from the executable dispatch map. They occur in normal main-map VIGs, including `stemple` `BishopMortanAttacks`, and need a verified no-op or reject path.
- `SwapModel` uses in `common.s` `CheckChars` (363 of 374) sit in a `FALSE` debug VIG. The 11 other uses are normal model swaps in `faith`, `gthor`, `guild`, `msewer`, and `wsoul` `TempSetup` or story VIGs.
- `PlaceDove`/`MoveDove`/`CircleDove`/`RemoveDove` and `FLYING-` serve the optional dove puzzle in `emoors` and `obelisk`. `GOTORE-100` is one mine check. `Epi*`, credits, and `GameOver` are epilogue or ending commands. These are candidates for P2 after P0 and P1.

## 5. Priority and Closure Order

### P0: `eriv` new game, intro, dialogue, basic map travel, and save

| Item | Commands / predicates | Target part and owner | Test idea |
|---|---|---|---|
| P0-1 VIG, timer, and `Wait` semantics | `Wait`, timer atoms, VIG poll order, pause/abort, message dispatch | P6.2 session/VM. P6.8 scenario harness | Replay `eriv` 20 s after load. Assert exact timer atom ticks, `Wait 500`/`Wait 1500` deadlines from decoded clock, VIG order, and one-tick global atoms. |
| P0-2 Map hooks | Auto-run `EnteringMap` then `TempSetup` after level `SETUP`. verify load/save call path | P6.2 session. P6.1 transition | Load `eriv` and assert `EnteringMap` removes music flags and `TempSetup` runs once. Repeat on map load and save load per decoded call path. |
| P0-3 `eriv` intro and dialogue sequence | `Fade`, `UUFade`, `CamCut`, `CamPan`, `CamCentre`, `SetCamMoveConstant`, `SetCamMoveNormal`, `CueSnow`, `CueRain`/`CueHail`/`CueMist`/`CueSand`/`CueWind`, `UpdateWeather`, `Capture`, `MoveC_1tel`, `UndrawSwordRemember`, `UUDoorStill` | P6.2 host. P6.1 UI. P6.3 camera/renderer. P6.4 animation/dialogue | Scenario VIG test: `ErivFerryVig` completes without script error. Check flags, gold, inventory, quest log, positions, and `Widescreen` state. Run `TalkToAllis` and assert no abort. |
| P0-4 `eriv` `TempSetup` world state | `AddBigFire`, `SetLiquid`, `SetWaterType`, weather cues, `UpdateWeather` | P6.2 state. P6.3 renderer | Load `eriv` and tick. Assert `TempSetup` completes, presentation state is deterministic, and no `ScriptErrorRecord` exists. |
| P0-5 `eriv` SETUP control hooks | `WaitUntilDamaged`, `AddFilter CompletesOnSightOfPlayer`, `AddControl Filter Timeout 3 SetScriptFlagControl gg_BrigSeesPlayer`, `SetPCModel` | P6.2 host. P6.4 AI. P6.3 model | Decode `WaitUntilDamaged` and filter handlers. Simulate sight trigger. Assert `gg_BrigSeesPlayer` sets and `ErivBrigand2Attack` runs once. |
| P0-6 Quest log and save section | `QLAdd`, `QLRemove`, `QLDelete`, `QUESTLOG` typed section | P6.2 state. P6.6 save | New game intro adds `ql001` and `ql002`. `TalkToAllis` removes `ql001`. Save and load preserve entries and unknown fields byte-identically when untouched. |
| P0-7 Script load and script table | `LoadScript`, `RunS`, `TryToRunS`, script file list in `s_script.sav` | P6.2 VM/host. P6.6 save | Load `eriv`, run `InitialSetup` chain, assert loaded file table and duplicate VIG winner. Reload and compare. |
| P0-8 Audio route for intro | `PlayMusic` and audio command queue (route all audio commands in same seam) | P6.2 host. P6.5 audio | Script `PlayMusic Rpg11.wav`. Assert audio event queue receives start request and no script error. Assert `SamplesOff` does not block music. |
| P0-9 Basic map travel and predicates | `DisableTeleport`/`EnableTeleport` state on arrival maps, `LASTTELE`, `EnteringMap`/`TempSetup` on transition | P6.2 session. P6.1 transition. P6.6 save | New game in `eriv`, travel to one adjacent map, save, load. Assert level setup, hooks, teleport state, and `LASTTELE` match original observations. |
| P0-10 All-scripts audit gate | Real `GameSession` load and one VIG poll pass for all 69 scripts | P6.2 session. P6.8 harness | Record first unsupported or failing command per script and map. Assert zero `UnsupportedCommand` and zero unknown commands. Seed bug log with results. |

### P1: core gameplay across maps

| Item | Commands / predicates | Target part and owner | Test idea |
|---|---|---|---|
| P1-1 Camera and cutscene waits | `FreeCam`, `NormalCam`, `CamNLock`, `UUCameraComplete`, `PhotoOn`/`PhotoOff`, `ShowTeleportNames`/`HideTeleportNames` | P6.2 host. P6.3 camera. P6.1 UI | Synthetic camera preset and pan test. Assert `UUCameraComplete` yields and resumes when interpolation finishes. |
| P1-2 Capture and sequence layer | `Capture`, `TDCapture`, `SequenceLoops`, `SequenceRandomlySelects`, `DrawSword`, `UndrawSword`, `DrawSwordRemember`, `DoAction`, `PlayChopCapture` | P6.4 animation/dialogue. P6.2 host | Capture notify test: assert VIG callback fires at requested offsets and block resumes. Test loop/random sequence selection determinism. |
| P1-3 Audio completion | All remaining audio commands and `ISPLAYING-` | P6.2/P6.5 audio | Trigger each corpus audio command from a test script. Assert event log entries and no unsupported errors. Test attach removal on `StopSFX`. |
| P1-4 UI panels and message pump | `ShopPanel`, `SpellPanel`, `MessagePumpLongGreen`, `Message`, `MessageId`, `MessagesOff`/`MessagesOn` | P6.1 UI. P6.2 host | Open `HAMM_SHOP` in `BUYSELL` mode from `eriv`. Assert panel request fields and message gate behavior. |
| P1-5 Controller stack, filters, and sight | `AddControl` fallback subcommands, `DelayControl`, `PushControl`, `PopControl`, `Filter`, all `AddFilter` kinds, `SwitchOnSightOfPlayer`, `GiveSightOfPlayerTo`, `SwitchOnScriptFlag`, `SynchronizeWith`, `RunAwayFrom`, `SpiderAttack`, `AggressiveSpider`, `SetScriptFlagControl` | P6.4 AI. P6.2 host | Controller stack unit tests for push/pop/delay/filter timeout. Sight trigger test runs scheduled control and sets script flag. Decode `WaitUntilDamaged` before test. |
| P1-6 Quest rewards and faction state | `AwardEP`, `ChangeXP`, `RememberEP`, `ResetStats`, `EPCHANGED`, `SetGoodBad`, `SetMCap` | P6.2 state. P6.4 combat/entities | Award EP, change XP, remember EP, and assert character fields and save state. Set good/bad and assert combat relation checks use it. |
| P1-7 Macro, hex stone, charset, and hex compass | `AddMacroEntry`, `AddMacroEntryLoop`, `AddHexStone`, `DoHexStone`, `ActivateHexStone`, `HexCompass`, `DestroyHexCompass`, `GainMP`, `SetCharSet`, `HSACTIVE-` | P6.2 state. P6.6 save. P6.4 animation | Run `SetupCombatMacros`, `InitHexStones`, `InitHexCompass`. Assert typed entries match save sections. Test `Reached*Hex` flow and `HSACTIVE-`. |
| P1-8 World presentation and effects | Weather (`SetWeather`, cues, `UpdateWeather`), water (`SetLiquid`, `SetWaterType`, `SetWaterAnimSpeed`), `AddBigFire`, all `FX_*`, `Place*`/`MoveDove`/`CircleDove`/`RemoveDove`, light radius, `SwapModel`, `SwapObj` | P6.2 state. P6.3 renderer | For each `TempSetup` in maps with `SetWeather`, run load and assert no error. Snapshot presentation state for fire, torch, puzzle, and weather tests. |
| P1-9 World travel state and predicates | `EnableTeleport`, `DisableTeleport`, `EnableMover`, `MoveCart`, `SetLevelSet`, `CARTINAREA-`, `CC-`, `FLYING-` | P6.2 session. P6.4 AI/navigation | Test teleport enable/disable blocks or allows transition. Test `diamond` cart movement gates. Decode `CC-` and test `eriv` `RemoveSpider`. |
| P1-10 `StartRecord`/`StopRecord` | Debug recorder commands | P6.2 VM. P6.4 script event | Decode `ProcessCmd` unrecognized path. Assert `stemple` `BishopMortanAttacks` continues to following statements. Record explicit no-op or reject rationale. |
| P1-11 Script timing and loading fidelity | `LoadScript`, `UnloadScript`, `RunS`, `TryToRunS`, `RunSetup`, `Pause`, `UnPause`, `Abort`, `CancelAbort`, `StepMode`, `SWBP`, `LogOn`, `LogOff` | P6.2 VM/host | Compare duplicate VIG resolution, missing target behavior, pause during cursor wait, and abort scope against `ghidra/notes/vm-runtime.md`. |

### P2: optional, special, and ending content

| Item | Commands / predicates | Target part and owner | Test idea |
|---|---|---|---|
| P2-1 Epilogue and credits | `Epi*`, `UUEpi`, `SglCredit`, `SglCreditClear`, `CreditsReset`, `CreditsUnpause`, `GameOver`, `CREDITSPAUSED`, `CREDITSSKIP`, `RememberEP`, `EPCHANGED`, `HideMouse`, `ShowMouse` | P6.1 UI. P6.2 host. P6.5 cutscene | Replay `wsoul` credit VIG loop with synthetic input. Assert pause, skip, and exit states. |
| P2-2 Optional puzzle and special commands | `PlaceDove`/`MoveDove`/`CircleDove`/`RemoveDove`, `FLYING-`, `GOTORE-`, `PalFade`, `StealAllPlayersEquipmentAndPlaceAt`, `PlayChopCapture`, `DoAction` if not on main path | P6.2 host. P6.4 gameplay. P6.3 renderer | Synthetic VIG tests for dove state and mine `GOTORE-`. Verify special script load in `lilith` and `demo`. |
| P2-3 Zero-use registered predicates | `ISPLAYING-`, `ISINVISIBLE-`, `CARTXPASTPOSID-`, `CARTYPASTPOSID-`, `HASCRUCIBUSREPAIREDSOMETHING` | P6.2 host. corresponding modules | Unit test each atom for typed result or documented explicit reject. Confirm zero corpus callsites each audit run. |
| P2-4 Engine-only action commands | 78 non-corpus `ACTION_COMMANDS` in section 4.5 | P6.2 VM. module owners | Assert no shipped script reaches these names. Keep typed errors or route existing module handlers. |
| P2-5 Explicit reject register | Any command or predicate that remains rejected | P6.2. P6.8 | Every rejected entry states evidence, reachability proof, typed error, and scenario check. |

## 6. VIG, Timer, Wait, Message, and Map-Hook Semantics

### 6.1 Current behavior and original evidence

- Timers: `TimerAtoms::for_tick` uses a fixed 100 ms tick. `TENTHSEC`, `HALFSEC`, `ONESEC`, `FIVESEC`, `TENSEC`, and `ONEMIN` are true only on tick boundaries that satisfy `millis >= threshold` and `millis % threshold == 0`. The original `FUN_0058ac70` adds real elapsed `timeGetTime()` deltas to six independent counters. It sets each global flag when a counter is `> threshold` and resets that counter. It clears all six flags after `FUN_005edbd4`. All VIGs polled in one pass see the same flags (`ghidra/notes/vm-runtime.md` section 9).
- Discrepancy: the original compares with `>` and resets each counter independently. With fixed 100 ms ticks, `TENTHSEC` with threshold `>100` would fire at the second tick unless the tick model maps differently. Confirm the original frame-rate to fixed-tick mapping and pick the boundary rule from evidence. Do not mix exact-multiple phase with threshold reset semantics.
- VIG polling order: the session iterates a `BTreeMap` by lowercase VIG name. The original walks the script block list in load order. `FUN_00604fd0` replaces an existing block with the same type and case-insensitive name, so the last loaded definition wins. Replacing sorted-name order with original block order needs one decision and test.
- VIG conditions: `FALSE` routines never poll true. No active `TRUE` VIG exists. `RunS` runs a VIG body without evaluating its condition. `TryToRunS` evaluates the condition first and runs only on true. Current VM matches this. Missing target behavior needs verification.
- Polling and yields: the original runs each matching VIG body inline to completion. Blocking commands pump `0x5edbd4` inside the handler. The session yields a cursor when a blocking command returns `Wait`, then suspends further VIG polling until the wait resolves. Preserve this behavior for parity. Verify whether a blocking command can observe later timer atom transitions that the original never polls during an inline VIG body.
- `Wait`: the handler checks token count 2, parses `n`, and uses `deadline = _DAT_00709bf0 + n * 0.0015`. It loops while `now < deadline`, `DAT_0355910c == 0`, and `FUN_00689ba0() == 0`. Each loop sets `DAT_03575f44 = 1`, calls `FUN_005edbd4`, and clears the flag. The clock unit and `FUN_00689ba0` need RE. The current tick-count mapping is wrong in scale and must be replaced with the decoded time rule.
- Message queue: `PostMsg` appends one topic to a 16-slot queue. `MSG-` compares queued entries with the predicate argument and with the argument after skipping one character, case-insensitively (`ghidra/notes/dialogue.md` section 2.2). `FUN_005468d0` consumes messages with prefixes `t_`, `m_`, `i_`, `p_`, `u_`, `o_`, `f_`, `r_`, `x_`, and `b_`. `t_` and `m_` entries remain. The session currently keeps only messages with `t_` or `m_` prefixes and drops the rest after tick. Confirm that the session matches the original dispatch side effects for `i_`, `p_`, `u_`, `o_`, `f_`, `r_`, `x_`, and `b_` messages before treating this as closed.
- Script-level messages: `Message` and `MessageId` are separate from the `PostMsg` queue. They need the HUD message path.
- Map hooks: original `FUN_005f46e0` checks `DAT_034fa720 & 0x20` and returns when set. Otherwise it finds the first type-2 SETUP block and runs it, then finds VIG `EnteringMap` and runs it, then finds VIG `TempSetup` and runs it. Each body runs directly with `FUN_00618fe0`, so the VIG header condition is not evaluated. A missing name logs a diagnostic. Callers include `0x596d04` (level load hook) and `0x4c8ab0` (load/save logic). `FUN_00598190` has the same `EnteringMap` then `TempSetup` sequence inline. Which call path executes for map load versus load-game remains open (`ghidra/notes/vm-runtime.md` section 11 item 12).

### 6.2 Required session behavior

1. After a successful map load, run the level script `SETUP` block once, then run `EnteringMap` (found in loaded scripts, normally `common.s`), then run `TempSetup` (normally the level script). Run both VIG bodies directly without condition evaluation.
2. On load-game, verify the `0x4c8ab0` versus `0x598190` path before adding hook calls. Preserve the same script block list and timer state rules from the original load order.
3. Advance timer counters from ticks with the verified time base. Store global one-tick atoms for one poll pass and clear them after the game update step.
4. Keep `Wait` as a resumable session wait, but compute its duration from the decoded clock and `0.0015` multiplier. Resolve the skip and abort predicates from evidence.
5. Preserve one global timer value across all VIGs in a poll pass. Do not add per-VIG timers.
6. Keep the message queue visible to `MSG-` for the poll that triggers dialogue VIGs. Match the original prefix dispatch and removal rules.
7. Verify map-hook order against runtime observations or focused disassembly. Record the result in `ghidra/notes/vm-runtime.md` before implementation.

## 7. Test and Evidence Plan

- Unit tests: routing table for every corpus command and predicate. Assert no error status for corpus entries after closure. Assert typed error records for every entry in the explicit reject register.
- Real-host all-scripts audit: load all 69 scripts with `SOULBRINGER_GAME_DIR`, run SETUP and one VIG poll pass, and collect first error per script. Add this as an ignored integration test and a headless command.
- Per-map audit: load each of the 58 `maps.dat` maps with original data, run startup hooks, and record the first unsupported or failing command. Assert zero blocking errors for the gate.
- Scenario checkpoints: `eriv` new game intro, `TalkToAllis`, `TalkToHammer` trade panel, `eriv` save and load, `tpalace` `IncubahDead`, `stemple` `BishopMortanAttacks`, `tortoise` `TalkToQueen`, `diamond` cart gate, `stemptop` `TrapTests`, `newhex` `RememberEP`, `wsoul` credits loop, hex stone reached flow, macro setup, and message queue dispatch.
- Compare each scenario against original observations. Record flags, quest entries, inventory, gold, positions, dialogue state, controller state, and save bytes. Put blocking mismatches in `docs/BUGS.md`.
- Run `cargo test --test session --test session_integration --test session_ai_combat` and the ignored real-data suites before and after each closure slice.
- Keep `ghidra/scripts/script_audit_corpus.py` as the reproducible counts tool. Do not leave temporary JSON in the repository.

## 8. P6.2 P0 Implementation Status (2026-12-17)

Status: P0 script-closure wave implemented in `src/session/**`; details, command table, semantics, and test results are in `docs/notes/script-closure-implementation.md`. No original game launch; `src/session/persistence.rs` was not edited by this wave.

Closed P0 command/state paths:

- Presentation/cutscene: `Fade`, `UUFade`, `CamCut`, `CamPan`, `CamCentre`, `SetCamMoveConstant`, `SetCamMoveNormal`, `Capture`, `TDCapture`, `MoveC_1tel`, `UUDoorStill`, `UnDrawSwordRemember`/draw variants, typed state in `GameSnapshot.presentation`.
- World presentation: `CueHail`/`CueMist`/`CueRain`/`CueSand`/`CueSnow`/`CueWind`, `SetWeather`, `UpdateWeather`, `SetLiquid`, `SetWaterType`, `SetWaterAnimSpeed`, `AddBigFire`, generic `FX_*` records.
- Control/quest: `WaitUntilDamaged`, `AddFilter`, `AddControl FILTER ... SetScriptFlagControl`, `SetScriptFlagControl`, typed `QuestLog` (`QLAdd`, `QLAddScroll`, `QLRemove`, `QLDelete`) exposed in `GameSession::quest_log()` and `GameSnapshot.quest_log`.
- Runtime: clock-based `Wait` (`ceil(n * 1.5)` ms on 100 ms ticks), map-hook auto-run order `SETUP -> EnteringMap -> TempSetup`, map-scoped loaded script/VIG table with last-definition replacement, `LoadScript`/`UnloadScript` VM index rebuild preserving flags, source-order VIG polling, `ISPLAYING-` predicate, deterministic `SequenceRandomlySelects`/`SequenceLoops`.
- Audio: session-owned `AudioEngine<NullSoundBackend>` with `flags.dat`/`wavs.dat`/`wsfx.dat` loading (or empty tables), all non-voice script audio commands routed, tick advancement, `GameSnapshot.audio` and `GameSnapshot.audio_events`.

Verified with `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:

- `tests/session_closure.rs`: 6 passed.
- `tests/session_closure_real_data.rs` (ignored): 6 passed, covering fresh `eriv` SETUP/EnteringMap/TempSetup, `ErivFerryVig`, `TalkToAllis` gift and choice flows, `tpalace`/`diamond` sequence SETUP/TempSetup, `stemple`/`stemptop` PlayMusic/unsupported closure, `save-1` round-trip, and loaded-save tick.
- Existing `tests/session_real_data.rs` (2 ignored) and `tests/session_ai_combat.rs` (2 ignored) passed, including byte-identical `save-1` resave.
- Existing synthetic `session`, `session_integration`, `session_ai_combat`, and `session_hardening` tests passed.

Remaining blockers are listed in `docs/notes/script-closure-implementation.md` section 7 (P1/P2 AI controller stack, save/QUESTLOG wiring, renderer/UI consumers, exact capture/fade/camera curves, deferred predicates, save-load hook path, and full all-map audit).
## 9. P6.2 P1 Script Closure Status (2026-12-17)

Status: P1 wave implemented on local branch `main` without a commit. Details, command semantics, before/after histograms, and test results are in `docs/notes/script-closure-p1.md`. No original game launch occurred.

- All 114 P1 corpus commands and all 28 P2 corpus commands now route to typed state, recorded intents, or existing module handlers. All 267 corpus action commands are routed.
- All-map SETUP/EnteringMap/TempSetup audit over 58 maps changed from 9 distinct failing commands and 19 error records across 13 maps to 0 errors. Remaining unsupported commands are 12 zero-use engine-only action commands listed in `docs/notes/script-closure-p1.md` section 1.2.
- Typed save/load wiring covers `QUESTLOG`, `CHAR_MACRO_MAN`, `HEX_STONE`, `HEXCOMPLIST`, and `CHARSET`. Untouched `save-1` resave remains byte-identical.
- G1 quest/reward/profile/message state, G2 macros/hex stones/hex compass/charset/mcap/GainMP, G6 panels/message pump/epilogue/credits/game over, G7 props/doves/lights/effects/theft records, G8 filters/controller wrappers/sight/alignment, and G9 cart positions/predicates/`CC-`/`HSACTIVE-`/`FLYING-`/`GOTORE-` are closed at session state level.
- Deferred to later work: UI and renderer consumers for recorded state, full P6.4 AI execution for wrapper controls, save-load `EnteringMap`/`TempSetup` call-path decision, and typed persistence for profile flags and mcap overrides.
- Tests: synthetic `tests/session_closure_p1.rs` (5 passed), ignored `tests/session_closure_p1_real_data.rs` (4 passed), existing closure/real-data ignored suites (14 total ignored passed), full `cargo test --lib --tests --no-fail-fast` (507 passed, 0 failed, 42 ignored), and `cargo fmt -- --check` clean.
