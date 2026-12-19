# P6.2 P0 Script Closure Implementation

Status: implemented in `src/session/**`, `src/script/**` (no changes needed),
`tests/session_closure.rs`, `tests/session_closure_real_data.rs`, and small
expectation updates in `tests/session_integration.rs` and
`tests/session_ai_combat.rs`. `src/session/persistence.rs` was not edited by
this task. The original game was not launched.

References: `docs/notes/script-closure.md`, `ghidra/notes/vm-runtime.md`,
`ghidra/notes/audio-bink.md`, `ghidra/notes/entities.md`,
`ghidra/notes/ai-combat.md`, `docs/notes/audio-implementation.md`, and the
shipped `eriv.s`, `common.s`, `setup.s`, `tpalace.s`, `diamond.s`, `stemple.s`,
and `stemptop.s`.

## 1. Files and ownership

| File | Change |
|---|---|
| `src/session/presentation.rs` | New typed presentation, world-presentation, control/filter/sequence, and quest-log state; snapshot-safe `Clone`/`PartialEq`. |
| `src/session/audio_state.rs` | New session-owned `AudioEngine<NullSoundBackend>` wrapper, `flags.dat`/`wavs.dat`/`wsfx.dat` loading, bounded audio event log, snapshot accessors. |
| `src/session/state.rs` | `PendingWait` clock, fade, camera, and door-wait variants. |
| `src/session/host.rs` | Audio command routing, P0 command handlers, filter/control recording, capture notifications, sequence selection, quest-log edits, `ISPLAYING-` predicate, `EPCHANGED` comparison. |
| `src/session/mod.rs` | New session fields/accessors, map entry hooks, clock-based `Wait`, map-scoped script index/VIG order, audio tick, presentation/control tick, save-index resync, public `notify_sight_of_player`. |
| `src/session/ai_combat.rs` | Session-owned capture/sequence/teleport commands are no longer routed to the AI rejection path. |
| `src/session/snapshot.rs` | Added `presentation`, `quest_log`, `audio`, `audio_events` to `GameSnapshot`; new wait variants; persistent normalization for transient presentation/audio state. |
| `tests/session_closure.rs` | 6 synthetic closure tests. |
| `tests/session_closure_real_data.rs` | 6 ignored original-data tests gated on `SOULBRINGER_GAME_DIR`. |
| `tests/session_integration.rs`, `tests/session_ai_combat.rs` | Updated old tests that expected `PlayMusic` or `Capture` to be unsupported; they now use `GameOver` for the explicit reject path. |

`GameSession` owns one `SessionAudio`:

```text
SessionAudio {
    engine: AudioEngine<NullSoundBackend>,
    event_log: Vec<AudioEvent>,   // bounded 512
    wavs: WavTable,               // empty when data/wavs.dat is absent
    wsfx: WsfxTable,              // empty when data/wsfx.dat is absent
}
```

`AudioAssets` is attached only when `data/wavs` exists. This keeps synthetic
fixtures able to exercise command routing without WAV files, while original
data uses the same resolver as the audio module. Volumes use
`AudioVolumes::default()` (all `1.0`). `AudioEngineConfig::from_flags` applies
`SFX`/`MUSIC` gates when `flags.dat` is present.

## 2. P0 command semantics

All handlers below return `Ok` with a typed state change. Wrong argument counts
and non-numeric numeric arguments return `SessionError::InvalidState`.

| Command(s) | Implemented state / rule |
|---|---|
| `Fade`, `PalFade` | `FadeState { from, level, target, duration_ticks, elapsed_ticks, active, fade_count }`. Argument 2 is modeled as a duration in session ticks. Duration `0` completes immediately; otherwise linear integer interpolation per tick. `PalFade` with no args is a recorded no-op. |
| `UUFade` | Yields `PendingWait::Fade` while `fade.active`; completes immediately when inactive. |
| `CamCut` | Records preset/name plus raw args, clears active pan, increments `cut_count`; numeric second arg is stored as lock angle. |
| `CamPan` | Sets pan target and a move lasting `SetCamMoveConstant` ticks (default 1, clamped 1..60); ticks copy the target to `current_preset` on completion. `UUCameraComplete` waits on `moving`. |
| `CamCentre` | Records target and increments `centre_count`; app arbiter recenters the camera. |
| `SetCamMoveConstant` | Stores optional integer move constant; used as pan tick duration. |
| `SetCamMoveNormal` | Sets mode `Normal`, stores optional integer value, cancels moving state. |
| `FreeCam`, `NormalCam`, `CamNLock` | Set `CameraMode::Free`, `Normal`, or `Locked`; lock angle is stored when numeric. `NormalCam` clears presets, centre, lock, and pan state. |
| `UUCameraComplete` | Yields `PendingWait::Camera` while a camera move is active, then resumes; increments `camera_complete_count`. See `docs/notes/camera-arbiter.md` for app-side resolution. |
| `PhotoOn`/`PhotoOff`, `Show/HideTeleportNames`, `Hide/ShowMouse` | Toggle typed `UiToggles` fields. |
| `PleaseSteveDontMessWithTheLightingAfterThisVignette` | Deterministic no-op presentation hook. |
| `CueHail`, `CueMist`, `CueRain`, `CueSand`, `CueSnow` | Store two integer cue values per weather type. |
| `CueWind` | Stores three integer wind values. |
| `SetWeather` | Requires 8 integers; stores them in `WeatherState::set_weather`. |
| `UpdateWeather` | Increments `update_count` and rebuilds `active_cues` from `SetWeather` plus non-`None` cue fields. |
| `SetLiquid` | Stores `LiquidState { surface, level, depth, anim }` keyed case-insensitively; uses 4 args. |
| `SetWaterType`, `SetWaterAnimSpeed` | Store typed integer water state. |
| `AddBigFire` | Appends `FireRecord { x, y }`. |
| `MoveCart` | Stores per-id cart direction and incrementing move count (`n`/`s`/`e`/`w`). |
| `DisableTeleport`, `EnableTeleport`, `EnableMover` | Store per-name enabled flags in typed teleport/mover tables. |
| `MoveC_1tel` | Parses `<char> <teleport> <posid> [mode]`, resolves `posid` through `spos.dat`/`tele.dat`, moves the entity when present, syncs AI, and records a `TeleportMoveRecord { character, teleport, posid, mode, applied }`. Missing positions are recorded with `applied = false` instead of aborting. |
| `Capture` | Parses 2-arg, `notify <ms> <vig>`, and `Notifies <n> <ms> <vig>...` forms. Records `CaptureRecord`, latest animation per character, entity `ai.animation`, and schedules VIG callbacks at `clock_ms + delay_ms`. |
| `TDCapture`, `TCapture` | Records animation, optional position id, and `notify`/`Notifies` callbacks with the same scheduler. |
| `SequenceRandomlySelects` | Takes the pending `AddControl` entries for the character and selects `session_rng % entries.len()` using the deterministic session RNG; stores `SequenceState { mode: Random, entries, selected, activation_count }`. |
| `SequenceLoops` | Stores `mode: Loop`, `selected = Some(0)` for the first entry when non-empty. |
| `UnDrawSwordRemember`, `DrawSwordRemember` | Store current `drawn` in `remembered`, then set the requested state. |
| `UnDrawSword`, `DrawSword` | Set `SwordState::drawn`. |
| `UUDoorStill` | Yields `PendingWait::DoorStill { door }` while the current-map door is `Closing`, `Opening`, or `Locking` (raw states `4`, `8`, `16`); completes immediately otherwise or when the door stops transitioning. |
| `WaitUntilDamaged` | Arms a character in `PresentationState::wait_until_damaged`; no blocking yield. A tick clears the armed entry once `unknown_a8 & 1` is set or `hp < max_hp`. |
| `AddFilter` | Records typed `FilterRecord { character, kind, args, active, completed, remaining_ticks }`. `Timeout <n>` uses `n * 10` ticks (seconds at 100 ms/tick). `CompletesOnSightOfPlayer` completes on sight; `CompletesOnDamaged` completes on the damaged tick. |
| `AddControl <char> FILTER ...` | Parses nested `timeout <n>` and `SetScriptFlagControl <flag>`; records `FilterControlRecord`, completes on sight or timeout, and sets the flag to `0` (presence semantics). When an active `AddFilter <char> CompletesOnSightOfPlayer` exists for the same character, the control is sight-gated: its timeout does not run until that character sees the player. |
| `AddControl <char> SetScriptFlagControl <flag>` | Sets a flag to `0` through the deferred flag queue (applied after the VM cursor returns or immediately for direct actions). |
| `AddControl` other subcommands | Recorded as `ControlSpec` in the per-character sequence buffer and counted in `script_hooks.controls`; AI-supported subcommands still run through `AiEngine`. |
| `SetScriptFlagControl` | Direct form sets `<flag>` to `0` through the deferred flag queue. |
| `QLAdd`, `QLAddScroll` | Adds an active typed `QuestEntry { id, title, body, field_a: QUEST_ACTIVE = 1, field_b }`; `field_b` is `0` for `QLAdd` and `1` for `QLAddScroll`. Duplicate ids update title/body/state fields in place at the same list position and reactivate the entry. |
| `QLRemove`, `QLDelete` | `QLRemove` marks the matching id completed in place (`field_a: QUEST_COMPLETED = 0`) and preserves order, title, body, and `field_b`. `QLDelete` unlinks and removes the matching id case-insensitively. Missing ids are no-ops. |
| `SetPCModel` | Requires one arg; stores it in `script_state.player_model` and `presentation.player_model`. |
| `ShopPanel`, `SpellPanel` | Records typed `ShopPanelState`/`SpellPanelState` and legacy `UiPanelState { kind, fields }`. Later UI work consumes them as one-shot requests (#77 shop screen, #76 spell screen). |
| `DestroyHexCompass` | Stores the last destroyed target in `presentation.destroyed_hex_compass`. |
| `SwapObj`, `SwapModel` | Records `SwapRecord { command, from, to }` (bounded 512). |
| `StartRecord`, `StopRecord` | Typed `presentation.recording` debug flag; accepted as deterministic no-ops instead of errors. |
| `DoAction`, `PlayChopCapture` | Recorded as effect records (bounded 512). |
| `FX_*`, `SlaverStoneEffect`, `MineEffect`, `FreeMinerEffect`, `DocartEffects` | Recorded as `EffectRecord { name, args }` (bounded 512). |
| `AddBigFire` and `SetWeather` etc. | See above; all state appears in `GameSnapshot::presentation`. |

### Predicates

| Predicate | Implemented route |
|---|---|
| `ONESEC`, `HALFSEC`, `TENTHSEC`, `TENSEC`, `FIVESEC`, `ONEMIN` | Existing `TimerAtoms`; see timing rule below. |
| `ISPLAYING-<wav>` | Routed to `AudioEngine::handle_predicate`; true while an active SFX slot matches the name case-insensitively. |
| `SPEAKING`, `MENUEXIT`, `MSG-`, `LANG-` | Existing dialogue routes. |
| `DAMAGED-`, `ISDEAD-`, `INCOMBAT-`, `LOCKED-`, `CANBEHIT-`, `ISFROZEN-` | Existing combat/AI routes. |
| `POS-`, `INAREA-`, `DOORSTILL-`, `DISTFROM-`, etc. | Existing entity/inventory routes. |
| `EPCHANGED` | Compares `remembered_ep` (set by `RememberEP`, now defaulting to `P` when called with zero args) with the current `P` character EP. |
| `CC-`, `HSACTIVE-`, `CARTINAREA-`, `FLYING-`, `GOTORE-`, `CREDITS*` | Remain explicit deferred predicates returning `false`; they do not error. |

## 3. Wait, timer, VIG, message, and map-hook behavior

### Wait

`ghidra/notes/vm-runtime.md` gives `deadline = _DAT_00709bf0 + n * 0.0015` as
a double clock; the clock unit is open in the notes. The session models the
clock in milliseconds as `tick * 100` (100 ms per simulation tick) and treats
the `0.0015` multiplier as seconds per Wait unit:

```text
duration_ms = ceil(n * 0.0015 * 1000) = ceil(n * 1.5)
deadline_ms = clock_ms + duration_ms
```

`Wait` yields `PendingWait::Clock { deadline_ms }` and resumes on the first
tick with `clock_ms >= deadline_ms` or when `script_abort` is set. Examples:
`Wait 500` -> 750 ms -> 8 ticks; `Wait 1500` -> 2250 ms -> 23 ticks. The
original blocking busy-wait pumping `0x5edbd4` is represented by the resumable
session cursor, so VIG polling pauses while a Wait is pending.

### Timers

Timers remain global one-tick atoms computed from the 100 ms tick clock:
`TENTHSEC` at every 100 ms boundary, `HALFSEC` at 500 ms, `ONESEC` at 1000 ms,
`FIVESEC` at 5000 ms, `TENSEC` at 10000 ms, and `ONEMIN` at 60000 ms. This is
the discrete-tick equivalent of the original independent elapsed-millisecond
counters reset at their thresholds (`> threshold` in continuous time maps to
`>= threshold` at exact 100 ms ticks). All VIGs polled in one tick see the same
atoms; atoms clear on the following tick.

### VIG order and script table

The VM block table and VIG poll list are rebuilt from loaded scripts in source
order, with the active level script ordered last so its definitions override
helper scripts. Duplicate VIG names replace the existing entry and keep its
original position (last loaded definition wins). Global helper scripts load at
session creation. A level script is added when its map loads, and other level
scripts are removed from the loaded table so map VIGs do not run on unrelated
maps. `LoadScript`/`UnloadScript` update the loaded file set and mark the VM
index dirty; the index is rebuilt without losing VM variables. `RunS` runs a
VIG body without evaluating its condition; `TryToRunS` evaluates it first.
Missing targets still return an explicit script error (used by no shipped
script; `DR_GENERIC_FAIL` is a real VIG in `common.s`).

### Map hooks

`GameSession::load_map` runs the active level script `SETUP` block, then the
`EnteringMap` VIG body, then the `TempSetup` VIG body. Both bodies run directly
without evaluating their header condition, matching `FUN_005f46e0`
(`ghidra/notes/vm-runtime.md` section 8.5). Executed hook names are recorded in
`snapshot.presentation.map_hook_runs` and `hook_history`. For example, `eriv`
records `["EnteringMap", "TempSetup"]` and `EnteringMap` removes the level
music flags before `TempSetup` adds the fire, liquid, water type, and weather
state. The save-load call path (`0x4c8ab0` versus `0x598190`) remains an open
RE question; `load_from_path` is owned by the save task and does not invoke
these hooks. The script index is resynchronized on the first tick after load so
loaded-save VIGs still poll correctly.

### Messages

`PostMsg`/`MSG-` behavior remains the existing dialogue queue. On each tick,
queued `t_` and `m_` messages remain visible; other recognized interaction
prefixes (`i_`, `p_`, etc.) are dropped after the poll pass, matching the
session's original prefix dispatch contract.

## 4. Capture notifications, controls, and sight

`Capture`/`TDCapture` schedule named VIG callbacks into
`PresentationState::scheduled_notifications`. During each tick the
`tick_presentation_controls` phase fires due callbacks in `(due_ms, insertion)`
order by running the VIG body directly; fired names are kept in
`fired_notifications` (bounded 256). Invalid notification syntax is an explicit
`InvalidState` error.

`AddFilter` and `AddControl FILTER` state is ticked after `EntityStore::tick`
and before VIG polling, so completion flags are visible to VIG conditions in
the same tick. Sight is completed explicitly by
`GameSession::notify_sight_of_player(character)` or approximately when a living
character is within `AiConfig::sight_range` of the living player. This is a
deterministic session approximation because the exact original sight cone and
filter/control handlers remain open; `CC-`, `HSACTIVE-`, and full controller
stack behavior remain P1/P4 work.

Issue #123 (`eriv` intro brigand line): the shipped `eriv.s` SETUP installs
`AddFilter ER_BRIG_2 CompletesOnSightOfPlayer`, then
`AddControl ER_BRIG_2 FILTER timeout 3 setscriptflagcontrol gg_BrigSeesPlayer`.
`FilterControlRecord::requires_sight_of_player` marks that queued control when
an active sight filter exists for the same character. A sight-gated filter
control keeps its full timeout budget and does not complete from wall-clock
ticks alone; it completes and sets `gg_BrigSeesPlayer` only when sight of the
player is reported or detected. `ErivBrigand2Attack` therefore still waits for
the road encounter next to `ER_BRIG_2` and does not play `br011b` (speaker
`Brigand1`) during or immediately after `ErivFerryVig`. Generic
`AddControl FILTER timeout ... SetScriptFlagControl` controls without an active
sight filter keep their original timeout behavior.

## 5. Snapshots and persistence-facing state

`GameSnapshot` adds:

- `presentation: PresentationState` — fade, camera, UI toggles, sword, player
  model, captures, notifications, weather, liquids, water type/animation,
  fires, carts, effects, teleport/mover tables and move log, filters, filter
  controls, wait-until-damaged set, sight set, pending/selected control
  sequences, UI panel, hex compass destruction, swaps, recording flag, map-hook
  order.
- `quest_log: QuestLog` — ordered typed entries with `id`, `title`, `body`,
  `field_a: u32` (quest state `1` active or `0` completed), and
  `field_b: u32` (origin `0` for `QLAdd`, `1` for `QLAddScroll`), matching the
  `QUESTLOG` save section shape. Save/load maps the payload through
  `quest_log()` and writes canonical bytes when state differs from baseline.
  Legacy pre-#81 saves that stored `field_a = 0` for active entries load as
  completed and have no safe automatic migration.
- `audio: AudioSnapshot` — full engine snapshot with `event_count` reflecting
  the session audio event log length.
- `audio_events: Vec<AudioEvent>` — recent engine events.

`GameSnapshot::persistent_snapshot()` normalizes transient presentation and
audio state (and clears the audio event log) because the original save format
does not store this runtime state. The quest log is retained in the persistent
snapshot for future save wiring.

## 6. Tests and results

Synthetic (`tests/session_closure.rs`, 6 passed):

- `wait_uses_clock_rule_and_timers_and_vig_poll_order_are_deterministic` —
  Wait 500/1500 deadlines, invalid Wait errors, timer atoms, source-order VIG
  polling, message-queue `MSG-` dispatch and consumption.
- `audio_commands_route_to_session_engine_and_isplaying_predicate` — PlaySFX,
  PlaySFXPerson, PlayLoopSFXPosid, AttachLoopSFXArea, StopSFX, FadeSFX,
  NextAreaSFXRandom, SamplesOff/On, PlayMusic, PlayLoopedMusic, STOP!, audio
  events, `ISPLAYING-`, and invalid-audio-argument errors.
- `presentation_commands_update_typed_state_and_blocking_waits` — fade/UUFade,
  camera cut/pan/complete/centre/modes, UI toggles, weather cues/SetWeather/
  UpdateWeather, liquid/water/fire/FX state, teleport tables, MoveC_1tel, cart,
  ShopPanel, swaps, hex compass, recording, DoAction, UUDoorStill blocking and
  immediate paths.
- `capture_notifications_sword_quest_controls_and_sequences` — Capture notify
  and Notifies callbacks, TDCapture, invalid capture errors, sword
  remember/draw states, quest add/update/remove/delete, WaitUntilDamaged,
  AddFilter sight/timeout, AddControl filter timeout/flag, sight callbacks
  running once, and deterministic sequence random/loop states.
- `map_hooks_auto_run_in_order_and_load_unload_modify_script_table` — SETUP ->
  EnteringMap -> TempSetup order, conditionless hook bodies, LoadScript/
  UnloadScript duplicate VIG replacement, missing-script errors, VM variables
  preserved across index rebuild.
- `invalid_presentation_arguments_remain_explicit_errors` — explicit errors
  for malformed Fade/UUFade/cues/SetWeather/SetLiquid/AddBigFire/Capture/
  TDCapture/AddControl/AddFilter/quest/ShopPanel/SetPCModel/MoveC_1tel/
  sequence commands.

Ignored original-data (`SOULBRINGER_GAME_DIR` set):

- `tests/session_closure_real_data.rs` - **7 passed**:
  - `original_eriv_load_runs_setup_enteringmap_and_tempsetup_in_order` -
    zero errors, hook order, music-flag removal, fire/liquid/water/weather/
    model/filter/control state.
  - `original_eriv_ferry_vig_completes_with_presentation_audio_and_quest_state`
    - complete intro through dialogue skips/waits, no errors, fade/camera/
    capture/teleport state, `ql001`/`ql002`, music event `Rpg11.wav`; the
    sight flag stays unset while the player remains away from the brigand.
  - `original_eriv_intro_excludes_brigand_line_until_road_encounter` - drives
    the real `ErivFerryVig` cutscene tick by tick, asserts only the intended
    ferryman/Allis/player lines play, `br011b` and `gg_BrigSeesPlayer` stay
    absent through the intro and later idle ticks, then moves `P` next to
    `ER_BRIG_2` and asserts the sight flag sets once and `ErivBrigand2Attack`
    plays `br011b` (`Brigand1`) exactly once.
  - `original_eriv_talk_to_allis_gift_flow_and_choice_loop` — gift flow
    removes `ql001`, sets sword memory/capture, and the greeting choice loop
    opens and exits through declared choice 0 with zero errors.
  - `original_select_and_temple_maps_load_without_errors` — `tpalace` and
    `diamond` SETUP/TempSetup sequences (`Random`/`Loop` states), `stemple`
    `PlayMusic` and `DisableTeleport`, `stemptop` five fires, FX_Torch,
    teleport disables, and sequence states; zero `PlayMusic`/unsupported errors.
  - `original_eriv_save_roundtrip_still_works_with_closure_changes` — load
    `save-1`, resave, reload, persistent snapshots equal.
  - `original_save_load_rebuilds_script_index_and_ticks_without_script_errors`
    — loaded save ticks without script errors.
- Existing `tests/session_real_data.rs` (2 ignored) passed, including
  byte-identical `save-1` resave. Existing `tests/session_ai_combat.rs`
  (2 ignored) passed.

Commands and results:

- `cargo test --test session --test session_integration --test session_ai_combat --test session_closure`
  -> **25 passed, 0 failed, 2 ignored** (4 + 7 + 8 + 6; 2 ignored in
  `session_ai_combat`).
- `cargo test session` -> passed across matched binaries (session,
  session_ai_combat, session_closure, session_hardening, session_integration,
  session_real_data, world_render example).
- `SOULBRINGER_GAME_DIR=... cargo test --test session_closure_real_data --test session_real_data --test session_ai_combat -- --ignored`
  -> **10 passed, 0 failed** (6 + 2 + 2).
- `rustfmt --edition 2024` applied to the touched session and session test
  files.
- Full default `cargo test --no-fail-fast` was blocked in the shared tree by
  `target/debug/examples/gpu_probe.exe` being locked/denied while another
  concurrent task was editing/building the `gpu_probe` example; that file is
  outside this task's scope and was not modified.

## 7. Remaining P1/P2 blockers

- G1: `AwardEP`/`ChangeXP`/`ResetStats` field mutation, profile registry
  updates for `ChangeProfile*`, and full HUD message duration consumer remain
  open. `QUESTLOG` save-section read/write wiring is now implemented in the
  session persistence layer. `EPCHANGED` is based on `RememberEP`/current `P`
  EP.
- G2: typed macro entries (`CHAR_MACRO_MAN`), hex stones/hex compass
  (`HEX_STONE`/`HEXCOMPLIST`), `HSACTIVE-`, `GainMP`, `SetCharSet` consumer,
  `SetMCap` animation mapping.
- G3: `Capture`/`TDCapture` remain non-blocking state messages instead of
  blocking animation playback with exact durations; `DoAction`,
  `PlayChopCapture`, and full animation/layer behavior remain approximate.
  `Sequence*` selection is deterministic session state; AI/capture playback
  execution of the selected sequence is deferred to P6.4.
- G4: `Fade` curves/units, exact camera easing curves, and lighting restore
  remain approximated. `UUCameraComplete` timing and app camera preset/pan
  resolution are wired in P8.2.1 (`docs/notes/camera-arbiter.md`).
- G5: audio uses the headless `NullSoundBackend`; no real DirectSound backend
  or ambient/emitter scheduling. Script command routing and event/snapshot
  state are closed.
- G6: `ShopPanel` and `SpellPanel` typed state is consumed by the one-shot
  shop (#77) and spell (#76) screens. `MessagePump*`, epilogue/credits,
  `GameOver` and `Epi*` remain P2 errors in this phase note.
- G7: weather/water/fire/FX state now drives the renderer in
  `src/app/presentation.rs` (P8.1.3, `docs/notes/world-presentation.md`).
  `SetWeather` field meanings and real weather curves need further RE, and
  liquid surfaces and generic FX use basic deterministic approximations.
- G8: full controller stack push/pop/delay/filter/sight AI behavior,
  `Filter` inline wrappers, `SwitchOnSightOfPlayer` execution, `SetGoodBad`
  faction state, and `WaitUntilDamaged` original exact semantics remain P1/P4;
  P0 control/filter bookkeeping and sight completion are implemented in the
  session.
- G9: `CARTINAREA-` predicates still return false because cart position state
  is not modeled beyond `MoveCart` records; `CC-`, `FLYING-`, `GOTORE-`,
  `CREDITSPAUSED`/`CREDITSSKIP`, and zero-use registered predicates remain
  deferred.
- G10: exact `LoadScript` replacement rules for the save `script_files` list
  and duplicate blocks on all loader paths, `StartRecord`/`StopRecord` audit
  fan-out, and the save-load `EnteringMap`/`TempSetup` call path
  (`0x4c8ab0`/`0x598190`) remain open. `LoadScript`/`UnloadScript` now rebuild
  the loaded script/VIG table and preserve VM variables.
