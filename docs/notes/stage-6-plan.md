# Phase 6 Plan — Completion, Fidelity, and Parity (Stage 6)

Status: planning note, 2026-12-17. No code was changed, no commit was made, and the original game was not launched.
Scope: design of Phase 6 for `drLemis/OpenSoulbringer`. Phase 0 to 4 are complete. Phase 5 (`#33`, parts `#34` to `#37`) is in progress and supplies the playable prototype, parity seams, audio module, launcher settings, and text/UI layer.

Inputs: `START_HERE.md`, `docs/ARCHITECTURE.md`, issues `#33` to `#37`, implementation and research notes under `docs/notes/` and `ghidra/notes/`, `docs/notes/qol-research.md`, `docs/notes/launcher-design.md`, `tools/frame_diff.py`, and the current repository layout.

## 1. Phase 6 goal and definition of done

Goal: turn the Phase 5.1 playable prototype into a complete, parity-verified, robust reimplementation of Soulbringer. Phase 6 is dedicated time for parity, completeness, compatibility, and polish. It follows the OpenMW rule of "parity first, QoL later". Default settings match the original game. Every QoL feature is optional and off by default.

### Exit criteria

| Area | Exit criterion | Evidence |
|---|---|---|
| Playable loop | From the launcher, a player validates the data root, launches the engine, reaches the main menu, starts or loads a game, plays with HUD, dialogue, inventory/equipment, journal, combat, and map transitions, saves, and exits. Save on exit works. | Headless replay test from the `opensoulbringer` binary, manual windowed run notes, and a full main-path playthrough with no crashes. |
| Script closure | Zero unsupported or unknown script commands and predicates in normal play, in an all-69-script audit, and in a per-map script audit. Every corpus command and predicate is implemented or explicitly rejected with a documented rationale in the closure matrix. | `docs/notes/script-closure.md`, real-host all-scripts tests, per-map audit output, and scenario checkpoints from original scripts. |
| Frame parity | At least 10 defined checkpoints across menus, HUD, dialogue, world areas, combat, quests, inventory, journal, and cutscenes show fewer than 2% differing pixels against original 640x480 captures with `frame_diff.py --threshold 2 --tolerance 2`. | Committed checkpoint manifest and capture recipes, local captures under `captures/parity/`, parity report with per-checkpoint diff percentages, and green gate run. |
| State parity | NPC positions, controller state, inventory, equipment, flags, quest log, dialogue state, and save data match original observations at the state checkpoints within documented tolerances. | State snapshots, replay logs, save comparisons, and bug-log entries closed as verified. |
| Save compatibility | Every original save slot in the local oracle install loads. Untouched original saves round-trip byte-identically. Mutated live saves round-trip to an equivalent reloaded state, including `s_ai.sav` regeneration. Writes are atomic, validated, and backed up. | Ignored original-data test suite, mutated-save round-trip tests, corrupt-save validation fixtures, and atomic-write tests. |
| Audio and cutscenes | A real sound backend plays music, voice, and SFX at original trigger ticks. Ambient scheduling is wired. Bink cutscenes decode through FFmpeg, present in the window with synchronized audio, skip and finish as the original does, and return to play. | Replay event-log tests for trigger ticks, headless engine tests, and recorded manual checks for audible playback, sync, and skip. |
| QoL batch | The first QoL batch is implemented. Defaults match original behavior. `--parity` fails when a parity-affecting option is active. Disabled QoL features do not change parity frames, simulation snapshots, or save bytes. | Config and parity-guard tests, per-option tests, launcher headless tests, and a parity run with default config. |
| Release readiness | Full regression suite is green, including existing tests and ignored original-data suites with `SOULBRINGER_GAME_DIR`. Documentation is current. The bug log has zero open blocking bugs. The release checklist is complete. | Test logs, `README.md`, `docs/ARCHITECTURE.md`, parity report, bug log, and completed release checklist. |

## 2. Guiding principles

1. **Evidence first.** Every behavior or pixel fix cites original executable code, `D3d7Lib.dll`, original data files, Ghidra notes, or a recorded original observation. Record new findings in `ghidra/notes/` or `docs/notes/` in the same change. Do not guess formulas, timings, or layouts.
2. **No hard-coded content.** Do not hard-code map names, scripts, item stats, prices, dialogue, quest text, coordinates, or checkpoint-specific frames. Read original data through `src/data` and existing modules. A checkpoint-specific workaround is a bug.
3. **Deterministic ticks, RNG, and snapshots.** Simulation runs on fixed ticks with seeded RNG. Replays supply the same inputs and seed. Captures happen at exact ticks or frames. Normal play pacing converts real time into ticks and never changes simulation order.
4. **Parity-first defaults.** Default settings reproduce the original game. All QoL options live in `[qol]` and default to original behavior. `--parity` blocks parity-affecting options. QoL overlays never enter parity frames. Present-pass options never touch `Renderer::end_frame` output. Default mode does not write original game files.
5. **Bug log with reproduction steps.** Record every mismatch in `docs/BUGS.md` with a stable ID, scenario, expected and actual values, frame diff percentage, cause, fix commit, and status. Fix blocking mismatches before moving to later checkpoints. Do not silently skip or hide a mismatch.
6. **Regression gates on every change.** Run the full test suite before and after each change. Run the ignored original-data suites when `SOULBRINGER_GAME_DIR` is set. Run the relevant checkpoint and the full checkpoint set before closing a part. Do not regress existing tests. Fix or record baseline failures before Phase 6 edits land.
7. **Read-only original install.** Keep original data, saves, captures, and asset-bearing streams outside tracked files. The launcher, engine, and tests never modify the original install by default.

## 3. Baseline after Phase 5

| Area | Current state | Remaining gap | Part |
|---|---|---|---|
| World rendering | `wgpu` headless and windowed renderer, `D3d7Lib`-compatible adapter in `src/d3d7/`, text/UI module in `src/text/`. The world preview is an orthographic top-down terrain view with a 97% frame diff against the original `eriv` frame. | Oblique camera from `cam.dat` and defaults, tile geometry/UVs/`.spt`/slope, level texture pages, lighting/shading, object models and sprites (`.ob`/`.ty7`), animation frames, depth/order/blend parity, and adapter gaps that the game path reaches. | P6.3 |
| Text and UI | `.fnt` parser, glyph pages, layout, localization, main menu model, and HUD/dialogue mocks. Exact rectangles, colors, and leading are partly open. | Load, save, options, inventory, equipment, containers, journal, credits, and error screens. Exact text placement and pixel parity. Input, focus, and rebinding flow. | P6.1 |
| Scripts | All 69 scripts parse. Core commands are routed. `GameSession` runs SETUP and VIG blocks with resumable waits. | Special, presentation, quest, macro, hexstone, camera, and UI commands and predicates still return recorded unsupported errors or placeholder hooks. VIG polling, `Wait`, timer atoms, `EnteringMap`/`TempSetup`, and quest state are incomplete. | P6.2 |
| AI | Engine, controller stack, navigation, pathfind header readers, and script handlers exist and are being wired into `GameSession`. | Exact controller bodies, `context+0x24` substep rule, update order, sight/faction/busy rules, filter/sequence commands, `pathfind.tyy` middle and `pathfind.tyz` body, surface categories, and animation frame tables. | P6.4 |
| Combat | Armored damage formula, elemental resistance, attack state, cooldowns, and script handlers exist and are being wired into `GameSession`. | Hit geometry, attack animation/timing from action data, relations table, death/respawn tails, aggro and FX side effects, EP/XP field offsets, and observable precision details. | P6.4 |
| Inventory and dialogue | Item database, containers, equipment, shops, dialogue state machine, choices, and voice parts exist. | Consumable item effects, shop pricing formula, container weight rules, dialogue timing and interrupt quirks, and stat/flag semantics. | P6.4 |
| Audio and cutscenes | `flags.dat`, `wavs.dat`, `wsfx.dat`, WAV reader, playback state with `NullSoundBackend`, script sound commands, and cutscene player with FFmpeg adapters exist. | Real sound backend, music/voice/SFX playback, ambient `wsfx.dat` scheduling, windowed cutscene presentation with sync and skip, volume buses, and manual audio checks. | P6.5 |
| Save and load | Parsers and writers preserve untouched original saves byte-identically. New saves preserve baseline blocks. | Live-state mapping for fields in `s_ai.sav`, typed opaque sections, fresh `s_ai.sav` generation, mutated-save round-trip, all original slots load, atomic writes and backups, corrupt-save validation, and empty-slot guard. | P6.6 |
| Launcher, settings, QoL | P5.4 config, launcher core, and launcher UI behind the `launcher` feature are in progress. QoL policy and first batch are designed. | Engine flags, `--parity` guard, display/present wiring, input rebinding, audio sliders, save QoL, dialogue log, inventory view sorting, and launcher validation and launch flow. | P6.7 |
| Parity harness | P5.1/P5.2 prototypes, `tools/frame_diff.py` with unit tests, and a synthetic gate exist. No original captures in the repo. No `docs/BUGS.md`, checkpoint manifest, parity runner, or CI workflow yet. | Checkpoint matrix and recipes, local capture storage, bug-log workflow, automated headless replay and diff runner, gate enforcement, triage, manual playthrough checks, and final report. | P6.8 |

## 4. Part breakdown

Effort scale: S is under 1 engineer-week, M is 1 to 3 weeks, L is 3 to 6 weeks for one active worker. Parallel agents shorten calendar time. Parity risk describes the chance that the part changes captured pixels, simulation state, or save bytes and breaks the 2% gate or state checkpoints.

### P6.1 Playable loop, UI, input, and presentation completion

**Problem.** The Phase 5.1 prototype reaches a map and renders HUD, dialogue, and menu mocks. A player cannot yet complete the original loop with real menu screens, controls, map transitions, and windowed polish. Load/save, options, inventory, journal, and several dialogue/HUD states are missing or approximate.

**Deliverables.**

- Working menu flow: main menu, new game, load game, save game (five slots plus original auto and temp slot rules), options, inventory, equipment, containers, journal/quest log, credits, error dialogs, and quit confirmation.
- Action-based input layer with original default bindings, mouse and keyboard handling, camera controls, pointer capture and release, replay injection, and options-screen rebinding stored in user config.
- Map transitions through the original path, including level load, `LASTTELE`, setup hooks, and transition presentation.
- Dialogue and HUD integration with portraits, speech progress, choices, message queue, compass, bars, and original-screen feedback.
- Save on exit, fixed-tick pacing in normal play, and windowed robustness: focus loss, resize, alt-tab, device-loss recovery, and opt-in fullscreen/borderless handling.

**Tasks.**

1. Finish the menu state models and screens over the `src/text` layout and `.uni` text. Drive every label from localization data.
2. Build load/save slot lists from `save.dat` through the save module. Show empty slots as disabled and delegate corrupt-save errors to the P6.6 validator.
3. Add inventory, equipment, container, journal, options, credits, and error screens. Use snapshot views. Do not mutate authoritative slots in the view.
4. Add the `input` module for action mapping, default bindings, mouse deltas, rebinding, conflict checks, and reset-to-default. Keep physical-device input out of replay paths.
5. Connect dialogue input: row selection, declared choice, cancel, skip speech, skip dialogue, portrait cache, and `PostMsg` presentation.
6. Implement map transitions and level setup through `GameSession`, including `LASTTELE` and level script hooks. Coordinate the VIG hooks with P6.2.
7. Implement save-on-exit and normal-play tick pacing. Convert elapsed real time to fixed ticks without drift that changes tick order.
8. Harden the windowed path: focus loss, cursor grab/release, resize, device loss, surface recreate, texture re-upload, and clean shutdown. Keep exclusive fullscreen opt-in.
9. Add menu, transition, input, and save-on-exit integration tests through the binary seam.

**Tests and gate.** Binary replay tests navigate every menu, start and load a game, change a setting, use inventory and journal, save, and exit. Input tests assert default bindings and rebinding behavior without changing replay inputs. A headless test proves empty-slot selection does not exit the process. Ignored original-data tests load all screens with retail fonts and text. Manual windowed check records focus, resize, and save-on-exit results. Gate: the full scripted loop from launcher validation to save and exit passes headlessly, and menu/HUD checkpoints reach frame parity in P6.8.

**Dependencies.** P5.1 loop, P5.4 config and input hooks, P6.2 presentation commands, P6.6 slot validation, P6.8 harness.

**Effort.** L. **Parity risk.** Medium to high. Screen layout, text placement, input timing, and tick pacing change captured frames and state. Simulation order and save bytes must not drift.

### P6.2 Script command closure and quest completeness

**Problem.** The VM parses all 69 scripts and routes core commands, but many corpus commands and predicates still return recorded unsupported errors or placeholder hook counters. `Wait`, VIG polling, timers, `EnteringMap`/`TempSetup`, quest log, macro, and hexstone state do not fully match original behavior. Unsupported commands abort blocks during play.

**Deliverables.**

- Command and predicate closure matrix covering all 267 corpus action commands, 14 builtins, 9 control keywords, and every predicate used by the corpus, with evidence, implementation location, status, and rationale for any explicit rejection.
- Real implementations for quest log, macro, hexstone, presentation, camera, UI, and script-hook commands. No hook counters where the original has observable behavior.
- Exact VIG polling, timer atom semantics, `Wait`, pause/unpause, `EnteringMap`/`TempSetup`, `LoadScript`/`UnloadScript`, `RunS`/`TryToRunS`/`RunSetup`, and `RemoveMany` behavior from evidence.
- Typed quest state from the opaque `QUESTLOG` section and typed access to related opaque sections needed by commands and saves. Coordinate the save layout with P6.6.
- All-scripts and per-map script audits plus original-script scenario checkpoints.

**Tasks.**

1. Generate the closure matrix from `src/script/commands.rs`, `ghidra/notes/dispatch-map.tsv`, corpus usage, and `GameSession` dispatch. Mark every entry as implemented, explicit-reject with rationale, or open. The stage cannot exit with open entries.
2. Run the 69 scripts through the real `GameSession` host with original data and record the first unsupported or failing command per script and map. Seed the bug log with the result.
3. Decode and implement remaining presentation and quest commands using Ghidra evidence and original `.uni` data. Route them to P6.1 UI and P6.3 camera/presentation seams.
4. Finish timer and VIG semantics: tick base, atom boundaries, reset rules, polling order, pause rules, and blocking-resume behavior.
5. Auto-run `EnteringMap` and `TempSetup` at the original points. Verify `LoadScript`/`UnloadScript` table behavior against the executable.
6. Decode the `QUESTLOG` opaque section and any macro/hexstone section fields needed at runtime. Preserve unknown bytes on write.
7. For every corpus command that stays rejected, document why (for example debug-only or unreachable path) and return a typed error. Verify that the corpus never reaches it in normal play.
8. Build scenario checkpoints from original scripts: VIG firing, timer atoms, quest update, dialogue choice, hexstone flow, macro update, and presentation call. Use synthetic fixtures where original assets are not needed.

**Tests and gate.** Real-host all-scripts audit reports zero unsupported commands, zero unknown commands, and zero parse errors across 69 scripts. Per-map audit loads each map in `maps.dat` and reports zero blocking script errors. Unit and integration tests cover each timer, VIG, quest, and special command. Scenario checkpoints match original behavior. Gate: the closure matrix has no open items, and no placeholder hook remains for a behavior the original implements.

**Dependencies.** P6.1 UI and transition hooks, P6.4 gameplay handler semantics, P6.6 typed save sections, P6.8 harness.

**Effort.** L. **Parity risk.** High. Script timing, flags, and quest state drive AI, dialogue, saves, and every checkpoint.

### P6.3 World, terrain, and entity rendering parity

**Problem.** The game renders an orthographic top-down terrain preview. It lacks the original oblique camera, terrain slope and texture-page behavior, lighting, object models and sprites, animation frames, and original draw ordering. The `D3d7` adapter has documented approximations. The `eriv` frame diff is 97%.

**Deliverables.**

- Original camera and projection from `cam.dat` and engine defaults, including rotation, distance, pitch, and original auto-overhead behavior where present.
- Terrain tiles with original geometry, UVs, `.spt` handling, slope, level texture pages, and shading/lighting byte behavior.
- Object models and sprites (`.ob`, `.ty7`), palettes, transforms, animation frame selection, alpha test, blending, depth, buckets, and order-table sorting through `src/d3d7/`.
- Adapter fixes for every approximation the game path actually reaches, or a documented proof that a path is unreachable.
- HUD, text, menu, portrait, and cursor pixel parity over the 640x480 canvas.
- A checkpoint frame-diff campaign that tracks each visual increment against original captures.

**Tasks.**

1. Decode camera state from `cam.dat`, `CAM` save records, and the world draw path. Replace the orthographic preview with the original CPU-side projection. Record the evidence in `ghidra/notes/` and a renderer note.
2. Build terrain geometry from world cells: heights, slopes, `.spt` semantics, UVs, texture page selection, and level page loading. Verify one tile and one room visually before whole maps.
3. Implement original lighting/shading for tiles and sprites. Verify diffuse, specular, and fog usage against the DLL and EXE paths.
4. Load `.ob` and `.ty7` models and sprite frames with original palettes and animation timing. Connect frame choice to AI/combat animation state from P6.4.
5. Audit `src/d3d7/` against `docs/notes/d3d7-adapter.md`. Implement reached behaviors: blend factors, alpha test, texture formats and byte order, filtering and addressing, line/dot rasterization, transforms, order-table modes, `ViewTexture`, and fog if used. Keep unreached approximations documented.
6. Fix UI and text parity: exact rectangles, glyph UV bias, leading, colors, portraits, HUD state, and menu selection art. Coordinate screen state with P6.1.
7. Add a region diff helper that splits world, HUD, text, and overlay percentages so triage finds the owning system quickly.
8. Add checkpoint capture tests and update the parity report after each major visual fix.

**Tests and gate.** Adapter unit and integration tests cover every new state behavior. Headless 640x480 frames at all visual checkpoints pass `frame_diff.py --threshold 2 --tolerance 2` with fewer than 2% differing pixels. Repeated runs produce byte-identical frames. Negative controls still fail. Gate: all defined static, menu, world, and pinned-frame animated checkpoints pass the 2% gate with zero open blocking rendering bugs.

**Dependencies.** P6.8 manifest and capture harness, P6.1 UI screens, P6.4 entity positions and animation state.

**Effort.** L, the largest part. **Parity risk.** High. Rendering is the main stage risk and the longest pole. Start the camera and terrain spike first.

### P6.4 Gameplay fidelity fixes

**Problem.** AI, combat, inventory, and dialogue modules exist but contain documented approximations. Controller internals, pathfinding bodies, hit geometry, attack timing, item effects, shop pricing, container weight, dialogue timing, and entity update order can differ from the original in ways that change positions, inventory, flags, and frame checkpoints.

**Deliverables.**

- Original pathfinding from decoded `pathfind.tyy` middle and `pathfind.tyz` body, surface categories, collision rules, and special-cell semantics.
- Controller internals that match the original: engage, wander, follow, attack, move, look-at, sight, provocation, busy guard, filters, sequences, and update order.
- Combat fidelity: hit geometry, range and arc rules, attack animation and timing from action data, relations, death and respawn tails, aggro and feedback side effects, EP/XP field mapping, and RNG consumption order.
- Inventory and shop fidelity: consumable effects, verified shop pricing formula, container weight rules, equipment/stat semantics, charges, durability, and stack behavior.
- Dialogue fidelity: speech timing, skip and interrupt quirks, menu transitions, `UnimportantSay` and `UUSay` waits, portrait caching, and control actions.
- Exact entity update order, timer interaction, flag semantics, and predicate behavior shared with P6.2.

**Tasks.**

1. Decode and implement the `pathfind.tyy` middle and `pathfind.tyz` body. Replace fallback A* on paths that use the original graph. Keep surface category rules in navigation.
2. Reverse remaining controller virtual bodies and the actor update list order. Verify the `context+0x24` outer-substep rule with evidence. Remove approximations or document their exact bounds.
3. Implement sight, faction, provocation, busy guard, and filter/sequence control wrappers. Route command handlers from the P6.2 matrix.
4. Decode attack action timing and animation frames. Implement hit geometry, range, arc, and target rules with the verified damage path. Keep RNG calls in original order.
5. Verify the shop pricing formula and container weight math against the executable before the UI exposes prices or totals. Implement consumable item effects and remaining item stats.
6. Fix dialogue timing and interrupt behavior, including skip, choice, `Say` waits, and portrait cache rules. Verify against original observations and script checkpoints.
7. Verify the full tick order across scripts, dialogue, AI, combat, entities, and timers. Document any change in the session note.
8. Add deterministic replay scenarios for each fixed behavior and compare snapshots and original observations.

**Tests and gate.** Unit tests cover each decoded formula and rule. Replay scenario tests assert positions, controller stacks, attack states, HP, RNG state, flags, inventory, and dialogue state at fixed ticks. Original-observation checkpoints in the bug log close as verified. Gate: all gameplay state checkpoints pass, no high-severity gameplay bug remains open, and visual checkpoints do not regress.

**Dependencies.** P6.1 loop and input, P6.2 command and predicate closure, P6.8 scenario harness, P6.6 consumer of state fields.

**Effort.** L. **Parity risk.** High. Gameplay fixes change state and usually change frames, so each fix must rerun affected checkpoints.

### P6.5 Audio and cutscene completion

**Problem.** Audio tables, playback state, script sound commands, and the cutscene player are implemented over `NullSoundBackend`. No real sound backend plays audio. FFmpeg Bink decode and windowed cutscene presentation are not exercised. Ambient `wsfx.dat` scheduling is not wired. Volume buses and focus-loss behavior are not connected to the engine.

**Deliverables.**

- Real `SoundBackend` implementation for music, voice, and SFX through a selected Rust audio crate, with clear device error handling.
- Playback wiring for 64 SFX slots, loops, stops, fades, music transitions, voice waits, area and attached SFX, and volume buses from P6.7 settings.
- Ambient and random SFX scheduling from `wsfx.dat` modes at original trigger points.
- Windowed Bink cutscene presentation using decoded frames and synchronized audio, with skip, finish, error, intro gate, and return to play.
- Replay-log events and tests that assert sound and cutscene triggers at exact ticks.

**Tasks.**

1. Select an audio backend crate and record the choice and tradeoffs in `docs/notes/audio-implementation.md`. Implement the `SoundBackend` trait with a headless-safe test double and a real device backend.
2. Stream WAV PCM16 mono/stereo data into voices. Map the 64-slot model, loop, fade, music transition, and voice semantics to mixed output with deterministic event state.
3. Connect `GameSession` script and engine events to `AudioEngine` in the main loop. Log trigger tick, source, asset, target, and result in replay logs.
4. Wire `wsfx.dat` emitter, random, and ambient scheduling to original area, level, cell, and trigger rules. Verify against `ghidra/notes/audio-bink.md`.
5. Present cutscene frames in the windowed renderer. Pace video and audio from the cutscene timeline. Handle any-input skip exactly as the original does. Return to play or the next state on finish and error.
6. Exercise FFmpeg video and audio adapters with the real intro. Handle missing FFmpeg and missing assets with clear logs and no crash.
7. Connect volume buses and mute-on-focus-loss. Keep defaults equal to the original mix. Treat audio as absent in parity captures when it has no frame effect.
8. Record manual checks: audible SFX, music, and voice at representative checkpoints, cutscene audio-video sync, skip and finish behavior, and focus-loss behavior.

**Tests and gate.** Existing headless audio tests stay green. Replay tests assert SFX, music, voice, and cutscene triggers at expected ticks and assert clean cutscene end and skip. Ignored real-data tests open the intro and verify metadata and event timing. Manual audio checks are recorded in the parity report. Gate: all replay trigger checks pass, manual checks pass, and no audio or cutscene path crashes or blocks play.

**Dependencies.** P5.3 audio module, P6.1 loop and input, P6.7 volume settings.

**Effort.** M. **Parity risk.** Low to medium. Audio does not affect default frames. Cutscene checkpoint frames must match the original presentation when captured.

### P6.6 Save robustness and compatibility

**Problem.** Untouched original saves round-trip byte-identically, but live-state saving loses fields stored in the opaque `s_ai.sav` body and in opaque `s_script.sav` sections. Fresh saves write a minimal `s_ai.sav`. Mutated saves are not proven reload-equivalent. Writes lack atomic replacement, backups, validation, and an empty-slot guard.

**Deliverables.**

- Complete live-state mapping from `GameSession` to `s_main.sav`, `s_script.sav`, and `s_ai.sav`, including character position, facing, model/profile, AI state, controllers, and actor grid data stored in `s_ai.sav`.
- Typed reading and writing of opaque sections needed for quest, macro, hexstone, and character state. Preserve unknown bytes. Coordinate `QUESTLOG` typing with P6.2.
- Fresh `s_ai.sav` generation from live state, validated against the format layout.
- Every original slot in the local oracle install loads with expected state. Untouched round-trip stays byte-identical. Mutated saves round-trip to an equivalent reloaded state.
- Atomic writes with temp files and rename, rolling `.bak` copies, validate-before-load, validate-before-overwrite, clear corrupt-save errors, empty-slot guard, explicit slot directory creation, and save-on-exit error handling.
- Quicksave storage support on a separate slot for P6.7, without touching original auto or temp slots.

**Tasks.**

1. Decode the `s_ai.sav` body mapping from `ghidra/notes/save-serialization.md` and related notes. Build typed readers and writers for header, grid, and actor/controller records. Preserve unknown tails where the format allows.
2. Extend the session save adapter: map actor position, facing, AI controllers, state tags, and save passthrough into and out of `s_ai.sav`. Map remaining `P` and actor tail fields.
3. Add typed access for `QUESTLOG` and other opaque sections required by live commands. Keep untouched payloads byte-identical.
4. Make fresh saves write a valid generated `s_ai.sav` and minimal valid `s_script.sav`. Keep unknown or unmodeled blocks explicit rather than silently synthesizing false data.
5. Implement atomic bundle writes, backups, and validation helpers in `src/save`. Update `save_slot`, `save_slot_with_metadata`, and `load_slot`.
6. Add clear typed errors for corrupt, truncated, unsupported, and empty slots. Wire them to P6.1 menu and P6.7 settings. Do not exit the process from the save layer.
7. Enumerate original slots in the local install and add ignored real-data tests that load each slot and verify state coherence. Keep untouched byte-identical checks.
8. Add mutated-save round-trip tests: load, change position, controller, inventory, flag, and quest state, save, reload, and compare persistent snapshots. Also verify two identical replays produce identical save bytes.

**Tests and gate.** Original-data tests cover all available slots, untouched byte-identical round-trip, and generated fresh-save validation. Synthetic tests cover corrupt and truncated inputs, validation before overwrite, interrupted writes, backups, empty-slot guard, and quicksave slot isolation. Gate: all original slots load, mutated saves reload-equivalent, untouched bytes unchanged, and zero data-loss or panic cases remain.

**Dependencies.** P6.1 slot UI hooks, P6.2 typed sections, P6.4 state semantics, P6.7 setting and quicksave wiring.

**Effort.** M. **Parity risk.** Medium. Untouched round-trip and menu frames must not change. Fresh-save format parity and original-game readability need explicit verification.

### P6.7 Launcher settings wiring and first QoL batch

**Problem.** P5.4 defines the shared config schema, launcher core, and settings design. The engine does not yet consume every setting, the parity guard is not wired into capture runs, and the first QoL batch from `docs/notes/qol-research.md` is not implemented. QoL must ship optional, off by default, and unable to alter parity frames or simulation.

**Deliverables.**

- Engine flags `--config`, `--data-root`, `--profile`, `--portable`, and `--set` with the documented precedence. Config drives renderer, window, display, audio, save directory, language, and `[qol]`. Invalid config gives a clear nonzero error.
- `--parity` guard that rejects any non-default parity-affecting option by key name. Capture metadata includes the full settings snapshot and parity list.
- Launcher pages and headless modes that validate roots, edit profiles and settings, show parity badges, build the engine command, and launch or report child status.
- First QoL batch: integer scaling, aspect-preserve present, sharp-bilinear filter, resolution and window mode options, vsync and uncapped present, window persistence, input rebinding and mouse options, pointer capture, audio sliders and focus-loss mute, user save directory, quicksave/quickload, dialogue log, numbered choices, subtitle contrast, inventory view-only sorting/filtering, and verified-field item tooltips.
- Core save hardening from P6.6 exposed through settings where it is optional, with quicksave and quickload bindings using a separate slot.

**Tasks.**

1. Finish wiring resolved settings into `SessionConfig`, `RenderConfig`, `WindowedOptions`, audio config, save location, and localization. Remove any path that reads CLI or environment directly outside the resolver.
2. Implement and test the `--parity` guard and capture metadata snapshot. Fail before data load or GPU init when a parity-affecting option is active.
3. Implement display present options in the windowed presenter only: scale mode, aspect, filter, resolution list, window mode, vsync, uncapped present, and persistence. Keep headless `Renderer::end_frame` untouched.
4. Implement the input layer options: rebinding UI, conflict detection, reset, sensitivity, invert Y, raw input, and pointer capture. Default bindings match original. Replays ignore user rebinding.
5. Add audio buses and sliders from config, and focus-loss mute as an opt-in. Keep original three-slider behavior as default.
6. Add save QoL: `--save-dir` layout, quicksave/quickload on a dedicated QoL slot using native bundle files, and optional user directory. Do not overwrite original auto or temp slots or rewrite original `save.dat` rows for the QoL slot.
7. Add dialogue log ring buffer in the dialogue view layer, numbered choices, and contrast options. Keep all reads snapshot-only.
8. Add inventory view sorting, filtering, and verified-field comparison tooltips. Never reorder authoritative slots.
9. Add launcher pages for Play, Data Files, Graphics, Audio, QoL, Advanced, and About. Cover first-run validation, profiles, save-on-change, and launch watch loop. Keep the UI behind the `launcher` feature.
10. Update docs for config keys, flags, launcher behavior, and each QoL option's default and parity impact.

**Tests and gate.** Config tests cover schema, migration, precedence, unknown keys, and data-root validation. Parity-guard tests toggle every parity-affecting key and confirm failure with key names. Headless capture with present options stays byte-identical to default. Simulation snapshot and save-byte tests confirm each disabled QoL option changes nothing. Input replay tests confirm rebinding does not alter replay. Launcher headless tests cover `--print-command` and `--validate-root`. Manual UI smoke test uses a copy of the install and confirms original file hashes are unchanged. Gate: default config passes parity with an empty parity list, and every QoL feature can be disabled without changing frames, state, or save bytes.

**Dependencies.** P5.4 config and launcher, P6.1 menus, input, dialogue, and inventory hooks, P6.5 audio buses, P6.6 save helpers, P6.8 gate.

**Effort.** M. **Parity risk.** Low to medium. Present-pass and UI options can alter frames if defaults or guards fail. Strict default tests and the parity guard keep the risk bounded.

### P6.8 Parity campaign, bug triage, and release readiness

**Problem.** No checkpoint matrix, capture recipes, or automated parity gate proves the reimplementation matches the original across the game. There is no bug log workflow, no evidence of a complete playthrough, and no release checklist. Visual and state mismatches must be tracked, assigned, fixed, and verified systematically.

**Deliverables.**

- Committed checkpoint manifest of at least 10 checkpoints, covering new areas, boss fights, quest completions, menus, dialogue, inventory, shops, combat, cutscenes, and save/reload. Each entry states setup, capture tick or frame, input script, seed, state comparator, and expected local capture paths.
- Capture recipes for the original game and the reimplementation. Original captures, saves, and streams stay under the local parity directory outside the repo.
- Automated parity runner that executes headless replays, verifies metadata, compares states, runs `frame_diff.py --threshold 2 --tolerance 2 --json`, and fails on any missing or failing checkpoint.
- `docs/BUGS.md` bug log with triage states, severity, reproduction steps, frame diff numbers, cause, fix commit, and verification.
- Bug triage cadence and fix verification. Blocking mismatches stop progress until fixed and reverified.
- Manual playthrough checks of the launcher flow, full main path, audio, cutscenes, and save/exit behavior.
- Updated `README.md`, `docs/ARCHITECTURE.md`, notes, and a final parity report with measured results and release checklist.

**Tasks.**

1. Create the checkpoint manifest schema, input script directory, and `docs/BUGS.md` template in Wave 0. Seed the bug log with the known 97% `eriv` diff and any baseline gaps found in Phase 5.
2. Implement the parity runner and state comparator. Verify the synthetic pass case, a known failing frame, missing capture, active QoL option, wrong dimensions, and nondeterministic rerun each produce a clear failure.
3. Add checkpoint definitions as P6.1, P6.2, P6.3, and P6.5 screens and states become reachable. Keep each checkpoint small and tied to one scenario.
4. Capture original reference frames with the windowed/soundless recipe, or a documented 1:1 native 640x480 method. Record method, dimensions, install flavor, settings, and save used. Verify determinism where possible.
5. Run the full checkpoint suite at each part boundary and before stage exit. Record diff percentages and state results in the parity report and bug log.
6. Triage bugs weekly or at each gate: assign severity and owner, link evidence, fix in the owning part, and reverify.
7. Run manual checks: launcher to window and main menu, new game and load game, every menu, combat, map transition, dialogue, audio, cutscene, save, exit, and reload. Record route, build, save points, and issues.
8. Update docs and write the final parity report. Complete the release checklist: tests, ignored original-data suites, gate run, QoL-off check, docs review, bug-log status, and known limitations.

**Tests and gate.** The parity runner exits 0 only when all checkpoints pass, all frames are under 2% with tolerance 2, all states match, and metadata shows no active parity-affecting option. Default `cargo test` and the synthetic gate stay fast and CI-safe. The original-capture suite runs where captures exist and is recorded in the release evidence. Gate: zero open blocking bugs, full suite green, all exit criteria in section 1 met, and release checklist complete.

**Dependencies.** All parts. Harness scaffolding starts in Wave 0. Campaign runs in Wave 3 with continuous checkpoint additions from Wave 1 onward.

**Effort.** M, continuous. **Parity risk.** Medium. Process risk is real if checkpoints are too narrow, captures are not deterministic, or fixes skip reverification.

## 5. Parity and bug-log workflow

### 5.1 Checkpoints and capture storage

Committed files hold recipes and contracts only:

- `parity/checkpoints.toml` defines each checkpoint: ID, title, part, category, setup, input script path, seed, capture tick or cutscene frame, state comparator, expected capture filenames, and notes.
- `parity/inputs/*.txt` holds replay input scripts.
- `docs/BUGS.md` holds the bug log.
- `docs/notes/script-closure.md` holds the command and predicate closure matrix.
- `docs/notes/parity-report.md` holds measured results, capture recipe summaries, and release evidence.

Original captures, original saves, reimplementation frames, diff images, and asset-bearing streams stay outside tracked files. Use `captures/parity/` (already gitignored) or `OPENSOULBRINGER_PARITY_DIR` when set. Layout:

```text
<parity-dir>/<checkpoint-id>/
  original/frame_<tick>.png
  original/state.json           # when an original state record exists
  original/notes.md             # manual observations when no machine record exists
  reimpl/frame_<tick>.png
  reimpl/state.json
  diff/frame_<tick>.png
  meta.json                     # settings snapshot, seed, tick, dimensions, commands
  bug-ids.txt                   # bug IDs opened against this capture
```

Capture rules:

- Parity captures are 640x480 RGBA PNG files. `frame_diff.py` requires equal dimensions. Record the original capture method (windowed 640x480 client area or documented 1:1 crop) in the manifest and meta file. Do not scale, filter, or crop frames for comparison.
- The reimplementation runs in headless capture mode with `--parity`, a fixed seed, fixed tick, explicit capture tick, and the replay input script. Run it twice and require byte-identical frames and snapshots before comparing to the original.
- Capture at a pinned tick or cutscene frame. Pause or freeze the simulation before capture. Do not average frames.
- For state checks, compare discrete values exactly: inventory slots, item counts, equipment, flags, quest log entries, current dialogue line, menu state, and save fields. Compare positions to the precision of the original record and note the precision in the checkpoint. Exact float equality applies only when both sides come from deterministic binary snapshots.

### 5.2 Bug log (`docs/BUGS.md`)

Every mismatch is recorded on discovery. A blocking mismatch stops progress on later checkpoints until it is fixed and verified.

Required fields for each bug entry or table row:

| Field | Content |
|---|---|
| ID | `P6-BUG-<nnn>`, sequential, never reused |
| Title | Short description of the mismatch |
| Part and area | Owning part (`P6.1` to `P6.8`) and system (renderer, scripts, AI, combat, audio, save, UI, config) |
| Checkpoint and scenario | Checkpoint ID, tick or frame, input script, seed, and save or setup used |
| Severity | `blocker` (crash, data loss, gate failure, spec break), `major` (state mismatch or visible parity above gate), `minor` (cosmetic below gate), or `quirk` (documented original behavior to match or record as a parity exception) |
| Expected vs actual | Original value or observation against reimplementation value. For frames, include diff percentage and region breakdown (world, HUD, text, overlay). |
| Frame diff | Percentage at tolerance 2, threshold 2%, frame dimensions, and local diff image path when relevant |
| Reproduction | Exact commands or steps from a clean state |
| Evidence and cause | Root cause with code address, Ghidra note, data file, or note path |
| Fix | Commit hash, changed files, and short change summary |
| Status | `open`, `triaged`, `fixing`, `fixed`, `verified`, `duplicate`, or `wontfix-original-behavior` |
| Owner and dates | Current owner, opened date, last update date |

Rules:

- A bug moves to `verified` only after the owning checkpoint and every checkpoint in its blast radius are rerun. Record the rerun command and result.
- `wontfix-original-behavior` is valid only when the original behavior is confirmed and the mismatch is not a parity defect, or when a documented, approved parity exception exists. It is never used for an unfixed implementation gap.
- Crashes and data loss in OpenSoulbringer are blockers even when the original game has the same crash (for example, clicking an empty save row). The safe divergence is recorded as a parity exception and tested.
- Duplicate bugs link to the canonical ID and keep the affected checkpoint list.
- Every parity report line has either zero open bugs or a bug ID with a status and reason.

### 5.3 The 2% gate, tolerances, and CI enforcement

Gate definition: `python tools/frame_diff.py <original.png> <reimpl.png> --threshold 2 --tolerance 2 --json`. A pixel differs when any channel differs by more than tolerance 2. A frame fails when differing pixels are at least 2% of the 640x480 frame (6,144 pixels) or when dimensions differ. Exit code 1 fails the gate. Exit code 2 is an error and also fails the gate.

Tolerances:

- Static menu, UI, journal, dialogue, inventory, and world frames: threshold 2%, tolerance 2. No region masks by default.
- Animated content (combat, spells, doors, NPC idle, cutscenes): pin the exact tick or frame in the manifest, freeze simulation, and apply the same threshold 2% and tolerance 2 to that captured frame. Capture additional specified frames (for example, start, middle, end) with the same rule when a checkpoint includes a sequence.
- Do not loosen tolerance or exclude regions to make animated content pass. If the pinned frame is not deterministic, that is a bug. Fix determinism or the underlying state.
- Any future region mask or tolerance exception requires an explicit decision record, a bug-log `quirk` entry, and approval noted in the parity report. It is not a default path.

Gate runner (`tools/parity_run.py`):

1. Load `parity/checkpoints.toml` and selected checkpoint IDs.
2. Require local original and reimplementation captures, meta files, and required state files.
3. Reject a checkpoint when `meta.json` lists any `parity_affecting` option, when dimensions are not 640x480, or when the config profile is not the default parity profile.
4. Run or verify the reimplementation replay in headless `--parity` capture mode. Require byte-identical repeated output for the checkpoint.
5. Run `frame_diff.py` with `--threshold 2 --tolerance 2 --json` and fail on a non-pass exit code.
6. Run state comparators for state checkpoints and fail on any mismatch.
7. Write a JSON and text summary listing each checkpoint, diff percentage, state result, and bug IDs. Return nonzero if any checkpoint fails or is missing.

CI and local enforcement:

- The repository has no CI workflow yet. Default `cargo test` stays CI-safe: it runs renderer tests, `tools/test_frame_diff.py`, the synthetic CPU-vs-GPU gate, and negative controls. A regression in the diff tool or synthetic gate fails normal tests.
- Original captures cannot enter the repository, so the full original-capture gate runs in the local oracle environment or on a self-hosted runner that mounts the parity directory. The release checklist records the exact gate command, run date, and summary output.
- The parity suite is an ignored test or script gated by `OPENSOULBRINGER_PARITY_DIR`. When the variable is unset, it skips with a clear message. When set and a capture is missing, it fails instead of passing silently.
- Every bug fix touching rendering, scripts, AI, combat, save, or UI reruns the affected checkpoint and then the full checkpoint set before the stage gate.

### 5.4 No QoL in parity frames

- Parity captures run with the default parity profile, all `[qol]` keys at their original defaults, and the `--parity` flag. The runner fails when `parity_affecting` is non-empty.
- QoL overlays (dialogue log, tooltips, sorting views, numbered choices, subtitles, message logs, scaling, filters, gamma, widescreen) never draw into `Renderer::end_frame` parity output. Headless capture ignores present-pass options by construction. The runner still rejects active present options so the guard stays stricter than the headless path.
- QoL features read snapshots and never change simulation ticks, RNG, script flags, authoritative inventory slot order, or save bytes. Quicksave uses a separate slot and does not alter original slots or `save.dat` rows.
- Tests confirm each QoL toggle is off by default and that enabling it cannot pass a parity capture. Tests also confirm that default-config frames and save bytes are identical with QoL code compiled in.

## 6. Execution plan and waves

### Dependencies

| Part | Depends on | Main outputs consumed by others |
|---|---|---|
| P6.1 | P5.1, P5.4, P6.2 presentation hooks, P6.6 validation, P6.8 manifest | Screens, input layer, transitions, loop, save-on-exit |
| P6.2 | P6.1, P6.4, P6.6, P6.8 | Command closure, timers/VIGs, quest state, audit fixtures |
| P6.3 | P6.8 harness, P6.1 screens, P6.4 entity state | World, camera, sprites, adapter parity, UI pixel parity |
| P6.4 | P6.1, P6.2, P6.8 | AI, combat, item, shop, dialogue, update-order fidelity |
| P6.5 | P5.3, P6.1, P6.7 audio settings | Audio playback, ambient scheduling, cutscene presentation |
| P6.6 | P6.1, P6.2, P6.4 | Live saves, `s_ai.sav`, hardening, slot validation |
| P6.7 | P5.4, P6.1, P6.5, P6.6 | Settings wiring, parity guard, first QoL batch, launcher |
| P6.8 | None for Wave 0 harness, all parts for campaign | Manifest, bug log, parity runner, report, release gate |

P6.2 and P6.4 share command handlers. P6.2 owns the closure matrix, dispatch, and timers. P6.4 owns the gameplay semantics behind AI, combat, inventory, and dialogue commands. Resolve overlaps in the matrix with one owner per command.

### Waves

| Wave | Timing | Work | Exit check |
|---|---|---|---|
| 0: Harness and baseline | First 2 to 4 days, can start before Phase 5 wrap-up | P6.8 harness scaffolding: checkpoint manifest schema, capture recipe, `docs/BUGS.md`, `tools/parity_run.py`, metadata guard test, runner negative controls. Record baseline test results and freeze parity defaults. | Runner passes synthetic gate and fails negative controls. First checkpoint `eriv` is defined and seeded with a bug entry for the 97% diff. Baseline test status is recorded. |
| 1: Critical path start | Weeks 1 to 3 | Parallel P6.1 (loop, menus, input, slots, save-on-exit), P6.2 (closure matrix and all-scripts audit, then timer/VIG fixes), P6.3 (camera and terrain spike first, then world rendering). Also start P6.6a save hardening helpers and P6.7a config and parity-guard wiring once P5.4 lands. | Scripted loop from launcher to save and exit works headlessly. Per-map script audit is recorded. First oblique-camera world frame is captured with measured diff. Parity guard rejects active QoL options. |
| 2: Fidelity and finish | Weeks 3 to 7 | P6.4 gameplay fidelity fixes, P6.5 audio backend and cutscene presentation, P6.6b live-state saves and `s_ai.sav`, P6.7b first QoL batch, continued P6.2 and P6.3 closure. Continuous checkpoint additions and weekly bug triage. | Zero unsupported corpus commands. Real audio and cutscene presentation work in the window. Live mutated saves reload cleanly. QoL batch works with all options off by default. Visual and state checkpoints trend toward the gate. |
| 3: Parity campaign and release | Weeks 7 to 10 or later | P6.8 full checkpoint campaign, triage and fix sprints, manual playthrough checks, QoL-off parity verification, docs updates, final parity report, release checklist. | All exit criteria in section 1 pass. Full bug log has zero open blocking bugs. Release checklist is complete. |

### Recommended first wave

Start Wave 0 immediately, then Wave 1 with three parallel tracks:

1. **P6.8 harness first.** Without the manifest, bug log, and runner, every later fix is unmeasured.
2. **P6.3 camera and terrain spike.** The 97% frame diff is the largest unknown and the longest pole. Assign dedicated time from day one.
3. **P6.2 closure audit.** Run all 69 scripts and every map through the real host, build the matrix, and turn the gap list into tracked bugs before implementing fixes.
4. **P6.1 loop completion in parallel.** Menus, slot flow, input layer, transitions, and save-on-exit unblock manual checks and the parity campaign.

Single-worker order: Wave 0, P6.1, P6.3 camera/terrain spike, P6.2 audit, P6.3 full rendering, P6.4, P6.6, P6.5, P6.7, P6.8 campaign. P6.7 never blocks the parity gate and can move later if time is tight.

### Suggested time budget for dedicated fixing time

| Part | Effort | Share of Phase 6 time | Notes |
|---|---|---|---|
| P6.1 | L | 12% | Loop, menus, input, transitions |
| P6.2 | L | 16% | Command closure, timers/VIGs, quest state |
| P6.3 | L | 28% | Largest share because rendering parity is the main gap and longest pole |
| P6.4 | L | 15% | AI, combat, items, shops, dialogue, update order |
| P6.5 | M | 9% | Real audio backend, scheduling, cutscene presentation |
| P6.6 | M | 6% | Live saves, `s_ai.sav`, hardening |
| P6.7 | M | 5% | Settings wiring and first QoL batch |
| P6.8 | M | 9% | Harness, campaign, triage buffer, release evidence |
| Total | | 100% | |

For two to four parallel agents, plan 8 to 12 calendar weeks, about 30 to 45 agent-weeks total. A single agent should expect 12 to 18 weeks. Hold a small contingency inside P6.8 for parity bug fixes found late. If the schedule slips, reduce P6.7 scope and later QoL items. Do not reduce the parity gate or checkpoint set.

## 7. Issue drafts

These drafts are self-contained for `gh issue create`. Create the parent first, then create each child issue and link it as a sub-issue of the parent. Apply the `ready-for-agent` label where the project uses it.

### Parent: `[P6] Phase 6: Completion, fidelity, and parity`

````markdown
## Problem Statement

Phase 5 turns the individual systems into a playable prototype, but the prototype is not a complete game. The world renderer still draws an orthographic top-down terrain view with a 97% frame diff against the original `eriv` frame. Many script commands and predicates return recorded unsupported errors or placeholder hooks. AI controllers, pathfinding bodies, combat timing, item effects, and shop pricing are approximate. Audio has no real sound backend, and cutscene frames are not presented in the window. Live saves lose state held in `s_ai.sav`. The launcher settings and first QoL batch are in progress. No checkpoint campaign or bug log proves parity across the game.

## Solution

Run a dedicated Phase 6 stage with eight parts: P6.1 playable loop and UI completion, P6.2 script closure and quest completeness, P6.3 world and entity rendering parity, P6.4 gameplay fidelity fixes, P6.5 audio and cutscene completion, P6.6 save robustness and compatibility, P6.7 launcher settings wiring and the first QoL batch, and P6.8 the parity campaign, bug triage, and release readiness.

The deliverable is a game that runs the original loop from launcher to save and exit, passes the parity and compatibility gates, plays audio and cutscenes, keeps saves safe and compatible, and ships all QoL changes optional and off by default. The stage plan lives in `docs/notes/stage-6-plan.md`.

## User Stories

1. As a player, I want to launch from the launcher, use every menu, play the game, save, and exit, so that the full original loop works.
2. As a player, I want the world, menus, HUD, dialogue, and sprites to look like the original, so that the reimplementation is recognizable as Soulbringer.
3. As a player, I want original script behavior, quests, timers, AI, combat, items, and shops to match the original, so that gameplay is faithful.
4. As a player, I want music, voice, sound effects, ambient sound, and cutscenes at the original moments, so that the full presentation works.
5. As a player, I want original saves to load and my live progress to survive save and reload with atomic writes and backups, so that I do not lose progress.
6. As a player, I want optional QoL features that are off by default, so that I can choose convenience without changing the original experience.
7. As a tester, I want a defined checkpoint matrix, automated frame and state comparison, and a bug log, so that parity results are objective and repeatable.
8. As a developer, I want evidence-based fixes from the original executable, DLL, and data, so that no behavior is guessed or hard-coded.
9. As a maintainer, I want regression gates that protect default parity, save bytes, and existing tests, so that fixes do not introduce drift.
10. As a maintainer, I want current docs, a parity report, and a release checklist, so that completion is auditable.

## Implementation Decisions

- Phase 6 has eight parts: P6.1 loop and UI, P6.2 script closure, P6.3 rendering parity, P6.4 gameplay fidelity, P6.5 audio and cutscenes, P6.6 save robustness and compatibility, P6.7 settings and QoL, and P6.8 campaign and release.
- Default settings match the original game. All QoL options live in `[qol]`, default to original behavior, and are blocked in parity runs by `--parity`.
- Parity checkpoints use committed recipes and manifests. Original captures, saves, and asset-bearing streams stay in the local parity directory outside tracked files.
- The frame gate is `tools/frame_diff.py --threshold 2 --tolerance 2` at 640x480. A checkpoint passes below 2% differing pixels. Animated checkpoints pin a tick or cutscene frame and use the same tolerances.
- Every mismatch goes into `docs/BUGS.md` with ID, scenario, expected and actual values, frame diff percentage, cause, fix commit, and status. Blocking bugs stop progress until verified.
- Simulation stays deterministic on fixed ticks with seeded RNG and snapshots. Captures run headless with `--parity` and no active QoL option.
- Default `cargo test` remains CI-safe. The full original-capture gate runs locally or on a self-hosted runner with `OPENSOULBRINGER_PARITY_DIR`.
- No hard-coded content. Every behavior and pixel fix cites original executable or DLL evidence, original data, Ghidra notes, or a recorded original observation.

## Testing Decisions

- A good test drives the `opensoulbringer` binary, its replay and capture modes, the launcher headless modes, or the public library seams. It asserts snapshots, frames, save bytes, event logs, exit codes, and configuration results.
- Headless replay tests cover the loop from menu and map load through save and exit. Input scripts, seeds, and tick limits make runs repeatable.
- Parity tests compare reimplementation frames and states against original captures using the checkpoint runner and `frame_diff.py`. Negative controls prove the gate still fails on known mismatches.
- Save tests cover untouched byte-identical round-trip, all original slots, mutated round-trip equivalence, corrupt inputs, atomic writes, and backups.
- Audio and cutscene tests assert trigger ticks and end or skip events in replay logs. Manual checks confirm audible playback and sync.
- QoL tests confirm default-off behavior, the parity guard, no frame or state change when disabled, and no original file writes by the launcher.
- Ignored original-data suites run with `SOULBRINGER_GAME_DIR` set and are part of release evidence.

## Out of Scope

- New gameplay, maps, quests, items, balance changes, or dialogue.
- A visual or audio remaster, high-resolution assets, or new cutscenes.
- Online services, multiplayer, mod tools, or a level editor.
- Installers, store packaging, or auto-updaters.
- Later or stretch QoL items not listed in P6.7.
- Fixing original game bugs or exploits unless they cause crashes or data loss in OpenSoulbringer. Safe divergences are documented and tested.

## Further Notes

- Phase 6 follows Phase 5 (#33) and depends on Phases 0 through 5.
- Sub-issues: P6.1 playable loop and UI, P6.2 script closure, P6.3 rendering parity, P6.4 gameplay fidelity, P6.5 audio and cutscenes, P6.6 save robustness, P6.7 settings and QoL, P6.8 parity campaign and release.
- Full plan and exit criteria: `docs/notes/stage-6-plan.md`.
- References: `START_HERE.md`, `docs/ARCHITECTURE.md`, `docs/notes/qol-research.md`, `docs/notes/launcher-design.md`, `docs/notes/renderer-validation.md`, and `docs/setup/windowed-soundless.md`.
````

### Sub-issue: `[P6.1] Complete the playable loop, UI, input, and presentation`

````markdown
## Problem Statement

The Phase 5.1 loop reaches a map and shows HUD, dialogue, and main-menu mocks. It does not yet provide the full player loop. Load, save, options, inventory, equipment, container, journal, credits, and error screens are missing or incomplete. Input uses no shared action layer with default bindings and rebinding. Map transitions, dialogue input, save-on-exit, and windowed focus and device handling are incomplete.

## Solution

Complete the playable loop and player-facing screens. Build the menu screens over the `src/text` layout and localized `.uni` text. Add an action-based input layer with original default bindings and config-backed rebinding. Connect map transitions, dialogue and HUD integration, save-on-exit, fixed-tick pacing in normal play, and windowed robustness. Keep simulation rules in `GameSession` and keep views snapshot-only.

The deliverable is a scripted and manual loop from the main menu through new or loaded play to save and exit, with all menus reachable and usable.

## User Stories

1. As a player, I want working load, save, options, inventory, equipment, container, journal, credits, and error screens, so that I can play and manage the game through the original UI.
2. As a player, I want load and save slots to show original metadata and disable empty rows with a clear message, so that I do not crash or lose data.
3. As a player, I want original default controls and a rebinding options screen, so that I can play with the original bindings or change them.
4. As a player, I want map transitions and level loads to follow the original flow, so that travel between areas works.
5. As a player, I want dialogue choices, portraits, speech progress, and HUD updates integrated with the live session, so that conversation and play match the original.
6. As a player, I want the game to save on exit and pace fixed ticks in real time, so that progress is kept and speed stays correct.
7. As a player, I want focus loss, resize, alt-tab, and device loss to recover cleanly, so that the window is reliable.
8. As a tester, I want scripted replay tests through every menu and transition, so that loop regressions fail automatically.
9. As a developer, I want one input layer and snapshot-driven views, so that controls and UI do not own game state.
10. As a maintainer, I want default bindings and parity layout preserved, so that QoL and rebinding changes stay opt-in.

## Implementation Decisions

- Menu screens use `src/text` fonts, glyph pages, layout, and `Localizer`. Labels and text come from original `.uni` data. Do not hard-code screen text.
- Load and save screens read `save.dat` through `src/save`. Empty slots are disabled. Corrupt-save errors come from the save validator and show a message instead of exiting.
- Views receive read-only snapshots from `GameSession`, `Inventory`, `Dialogue`, and save metadata. They do not mutate authoritative slots or consume RNG.
- The input layer maps physical keys, mouse buttons, and wheel to actions. Default bindings match the original game. Rebinding is stored in user config. Replay input bypasses physical devices and feeds actions directly.
- Map transitions run through `GameSession`, including `LASTTELE` and level hooks. VIG hooks such as `EnteringMap` and `TempSetup` are coordinated with P6.2.
- Normal play converts elapsed real time into fixed simulation ticks. Replay mode uses fixed ticks directly.
- Save-on-exit writes through the session save adapter. Write failures return a clear error and nonzero status.
- The windowed path handles focus loss, cursor release, resize, device loss, surface recreation, texture re-upload, and clean shutdown. Exclusive fullscreen stays opt-in.
- Game rules stay in `GameSession`, scripts, and save modules. The application loop and UI do not duplicate them.

## Testing Decisions

- A good test drives the `opensoulbringer` binary with replay inputs, or tests public UI and input models. It does not assert private layout helpers.
- Binary replay tests navigate every menu, start a new game, load a save, change an option, use inventory and journal, save, and exit with code 0.
- Input tests assert default bindings, rebinding storage, conflict handling, reset-to-default, and unchanged replay behavior after rebinding.
- Headless tests prove empty-slot selection and corrupt-save selection do not exit the process.
- Ignored original-data tests load all screens with retail fonts and localization. Manual windowed checks record focus, resize, and save-on-exit results.
- Prior art: `tests/session_integration.rs`, `tests/session_real_data.rs`, `tests/text.rs`, and the Phase 5 replay loop tests.

## Out of Scope

- Gameplay rules, combat balance, AI, or script semantics. Those belong to P6.2 and P6.4.
- The full first QoL batch. P6.7 adds its screens and toggles.
- New UI art, redrawn fonts, HD assets, or layout redesign.
- Launcher pages. P6.7 owns the launcher.
- Installers or packaging.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on P5.1 loop and P5.4 config and input schema. Coordinates with P6.2 for presentation commands, P6.6 for slot validation, and P6.8 for menu and HUD checkpoints.
- Exact screen geometry, text placement, and original layout details come from `ghidra/notes/text-ui.md` and `docs/notes/text-implementation.md`. Record any new evidence in notes.
````

### Sub-issue: `[P6.2] Close script commands and complete quest and timer behavior`

````markdown
## Problem Statement

All 69 scripts parse and the core commands route through `GameSession`, but the corpus is not closed. Many special, presentation, quest, macro, hexstone, camera, and UI commands and predicates return recorded unsupported errors or increment placeholder hook counters. `Wait` uses a simplified tick count, VIG polling and timer atoms are incomplete, `EnteringMap` and `TempSetup` are not auto-run, and quest state in the opaque `QUESTLOG` save section is not typed.

## Solution

Close script behavior against the original executable. Build a command and predicate closure matrix from the VM registry, Ghidra dispatch map, and corpus usage. Implement every corpus command and predicate with evidence, or document an explicit rejection rationale. Finish timers, VIG polling, waits, script loading, and setup hooks. Decode and expose quest state and related opaque sections needed at runtime. Add all-scripts and per-map audits and original-script scenario checkpoints.

The deliverable is zero unsupported or unknown script commands and predicates in normal play, with a matrix and audits that stay green.

## User Stories

1. As a player, I want all scripts in the original game to run without unsupported-command errors, so that quests and events behave correctly.
2. As a player, I want timers and VIG polling to fire at original moments, so that scripted events and conversations happen on schedule.
3. As a player, I want quest log, macro, hexstone, and presentation commands to work, so that quests and special interfaces update properly.
4. As a player, I want waits, pausing, and resumed scripts to behave as the original does, so that dialogue and cutscenes do not skip or stall.
5. As a player, I want map entry and temporary setup hooks to run at the original points, so that each area initializes correctly.
6. As a tester, I want an audit that runs every script and map through the real session host, so that gaps are visible immediately.
7. As a developer, I want one closure matrix with evidence and owner per command, so that dispatch and gameplay fixes do not overlap.
8. As a developer, I want original-script scenario checkpoints, so that timing and state changes are verified.
9. As a maintainer, I want typed opaque save sections that preserve unknown bytes, so that quest state runs and byte-identical round-trip both hold.
10. As an agent, I want explicit typed errors for any documented rejection, so that unsupported paths are never silent no-ops.

## Implementation Decisions

- The closure matrix lives in `docs/notes/script-closure.md`. It covers all 267 corpus action commands, 14 builtins, 9 control keywords, and every predicate in the corpus. Non-corpus registry commands stay listed separately with explicit errors.
- Each matrix row records name, corpus and script occurrences, evidence link, implementation location, status, test, and rationale when rejected.
- Commands that need UI or camera hooks call the P6.1 and P6.3 seams. AI, combat, inventory, and dialogue semantics belong to P6.4 and are linked by command name.
- VIG polling, timer atoms, wait behavior, pause and unpause, `LoadScript`/`UnloadScript`, `RunS`/`TryToRunS`/`RunSetup`, and `RemoveMany` follow evidence in `ghidra/notes/vm-runtime.md` and the executable. Do not keep simplified behavior without a documented reason.
- `EnteringMap` and `TempSetup` run at the original points during map load and transition.
- `QUESTLOG` and other opaque sections needed at runtime get typed codecs in the save layer. Unknown bytes are preserved. Coordinate the write layout with P6.6.
- The corpus audit runs under the real `GameSession` host with original data. Recorded hook counters are acceptable only for behaviors that genuinely have no observable effect, with a note in the matrix.

## Testing Decisions

- A good test runs the closure matrix, the real-host all-scripts audit, a per-map audit, or a script scenario through public VM and session seams. It does not call private command helpers.
- The all-scripts integration test executes all 69 scripts and fails on any unsupported, unknown, or parse error. The per-map audit loads each map in `maps.dat` and fails on blocking script errors.
- Unit tests cover each timer atom boundary, polling-order rule, wait case, and special command. Tests cover typed quest and opaque section read and write with unknown-byte preservation.
- Scenario checkpoints from original scripts assert flags, quest entries, messages, choices, and state at fixed ticks.
- Negative tests assert that a documented rejection returns a typed error and never runs as a silent no-op.
- Ignored original-data tests run with `SOULBRINGER_GAME_DIR`. Prior art: `tests/script_commands.rs`, `tests/script_validation.rs`, and `tests/session_real_data.rs`.

## Out of Scope

- Gameplay formula and controller internals beyond command and predicate dispatch. P6.4 owns them.
- New scripts, quests, or content.
- UI screen layout. P6.1 owns screen rendering.
- Launcher or QoL features.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on P6.1 for UI and transition hooks, P6.4 for gameplay handler semantics, P6.6 for typed save sections, and P6.8 for the harness. Coordinate command handler ownership with P6.4 through the closure matrix.
- Evidence sources: `docs/notes/vm-implementation.md`, `docs/notes/session-implementation.md`, `ghidra/notes/vm-dispatch.md`, `ghidra/notes/vm-runtime.md`, `ghidra/notes/save-serialization.md`, and `src/script/commands.rs`.
````

### Sub-issue: `[P6.3] Reach world, entity, and UI rendering parity`

````markdown
## Problem Statement

The renderer has a `wgpu` backend, a `D3d7Lib`-compatible adapter, and a text/UI layer. The world preview is still an orthographic top-down terrain view with a 97% frame diff against the original `eriv` frame. It lacks the original oblique camera, terrain geometry and texture pages, lighting, object models and sprites, animation frames, and original draw ordering. The adapter also has documented approximations.

## Solution

Replace the preview with the original world draw path. Decode the camera and projection from `cam.dat`, engine defaults, and the EXE draw path. Build terrain geometry with original UVs, `.spt` and slope behavior, level texture pages, and shading. Load `.ob` and `.ty7` models and sprite frames with palettes and animation timing. Complete the adapter behaviors the game path reaches. Fix text, HUD, menu, portrait, and cursor pixel parity. Measure every step against original captures with the frame-diff gate.

The deliverable is checkpoint frames under 2% differing pixels with tolerance 2 at 640x480, with byte-identical repeated captures.

## User Stories

1. As a player, I want the world to use the original oblique camera and projection, so that maps look and navigate like the original.
2. As a player, I want terrain heights, slopes, texture pages, and lighting to match, so that areas are recognizable.
3. As a player, I want objects, characters, sprites, and animation frames to render with correct palettes, alpha, depth, and ordering, so that scenes look right.
4. As a player, I want HUD, text, menus, portraits, and the cursor to match pixel placement, so that the interface looks like the original.
5. As a player, I want renderer state behavior from D3d7Lib to match on reached paths, so that blending, alpha, sorting, and textures agree.
6. As a tester, I want headless 640x480 captures that pass the 2% frame gate at every visual checkpoint, so that parity is objective.
7. As a tester, I want region diff breakdowns, so that world, HUD, text, and overlay mismatches are easy to assign.
8. As a developer, I want camera, model, and tile behavior documented from evidence, so that no visual details are guessed.
9. As a maintainer, I want repeated captures to be byte-identical, so that the gate does not flake.
10. As an agent, I want each fixture and state approximation either fixed or proven unreachable, so that no hidden path breaks later.

## Implementation Decisions

- Camera and projection math follows evidence in `ghidra/notes/world-load.md`, `ghidra/notes/text-ui.md`, `cam.dat`, and the EXE draw path. Start with a camera and single-tile spike before whole maps.
- Terrain geometry, `.spt` handling, texture page selection, UVs, and the shading/lighting byte come from the world loader and draw path notes. Do not hard-code map-specific values.
- `.ob` and `.ty7` model and sprite loaders use original data and palettes. Animation frame choice comes from entity and AI/combat animation state owned by P6.4.
- Draw state, blending, alpha test, depth, buckets, and order-table sorting go through `src/d3d7/`. Update the adapter's approximation table in `docs/notes/d3d7-adapter.md` when a behavior becomes exact or is proven unreachable.
- UI parity uses `src/text` and the P6.1 layout models. Fix exact rectangles, glyph UV bias, leading, colors, portraits, and selection art against evidence.
- Captures are 640x480 headless frames from `Renderer::end_frame`. Present-pass and QoL options never touch them.
- A small region diff helper splits world, HUD, text, and overlay percentages for triage. It does not relax the 2% gate.

## Testing Decisions

- A good test renders public scenes through the renderer or adapter and compares 640x480 frames, or drives the binary in headless capture mode. It does not assert private draw-list internals.
- D3d7 adapter tests cover every newly implemented state behavior and keep all existing tests green. Negative controls prove the diff tool still fails on known mismatches.
- Visual checkpoints compare reimplementation frames against original captures with `tools/frame_diff.py --threshold 2 --tolerance 2`. Each frame must be under 2% differing pixels. Animated checkpoints pin the tick or cutscene frame.
- Determinism tests run the same checkpoint twice and require byte-identical PNG pixels.
- Ignored original-data tests cover retail fonts, textures, maps, and models. Prior art: `tests/d3d7.rs`, `tests/renderer.rs`, `tests/renderer_extensions.rs`, `tests/text_real_data.rs`, and `tests/world_render.rs`.

## Out of Scope

- Gameplay rules and AI/combat logic. P6.4 owns them.
- QoL display filters, widescreen projection changes, HD textures, or redrawn fonts.
- New visual effects not in the original game.
- Audio decoding and cutscene presentation. P6.5 owns them.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on the P6.8 checkpoint manifest and harness, P6.1 screens, and P6.4 entity and animation state. This is the largest and highest-risk part. Start the camera and terrain spike first.
- Evidence sources: `docs/notes/d3d7-adapter.md`, `ghidra/notes/renderer-dll.md`, `ghidra/notes/world-load.md`, `ghidra/notes/text-ui.md`, `docs/notes/world-implementation.md`, and `docs/notes/renderer-implementation.md`.
````

### Sub-issue: `[P6.4] Fix gameplay fidelity in AI, combat, items, dialogue, and update order`

````markdown
## Problem Statement

AI, combat, inventory, and dialogue modules exist but contain documented approximations. Controller internals, `context+0x24` substeps, actor update order, sight and busy rules, `pathfind.tyy` middle and `pathfind.tyz` body data, hit geometry, attack timing and animations, item effects, shop pricing, container weight, dialogue timing, and update order can differ from the original. These differences change positions, inventory, flags, and frames.

## Solution

Replace approximations with evidence-backed behavior. Decode pathfinding bodies, controller virtual methods, attack timing and hit geometry, item effects, shop pricing, container weight, and dialogue timing from the executable and data. Verify the complete tick order across scripts, dialogue, AI, combat, entities, and timers. Build deterministic replay scenarios and close parity state bugs with fixed-tick comparisons.

The deliverable is gameplay behavior that matches original observations at state checkpoints, with no high-severity fidelity bugs open.

## User Stories

1. As a player, I want NPC pathfinding over original path data and collision rules, so that characters move along the same routes.
2. As a player, I want engage, wander, follow, attack, move, look-at, filters, and sequences to match, so that enemy and NPC behavior feels original.
3. As a player, I want hits, ranges, arcs, attack timings, animations, and damage RNG order to match, so that combat outcomes are faithful.
4. As a player, I want consumable item effects, shop prices, container weight, equipment stats, charges, and durability to match, so that items work as expected.
5. As a player, I want dialogue speech timing, skipping, choices, waits, and portraits to match, so that conversations behave correctly.
6. As a player, I want entity update order, timers, and flag and predicate semantics to match, so that scripted and timed events are consistent.
7. As a tester, I want deterministic replay scenarios and fixed-tick snapshots, so that each fidelity fix has a repeatable check.
8. As a developer, I want each approximation either fixed or bounded with evidence, so that hidden differences do not linger.
9. As a maintainer, I want gameplay fixes to rerun affected visual checkpoints, so that fidelity work does not break the 2% gate.
10. As an agent, I want new findings recorded in Ghidra and module notes, so that later work can audit them.

## Implementation Decisions

- Pathfinding uses decoded `pathfind.tyy` middle and `pathfind.tyz` body data and original surface category and collision rules. Fallback search stays only for cases proven to use it.
- Controller and AI rules follow `ghidra/notes/ai-combat.md` and `ghidra/notes/world-load.md`. Record decoded virtual method behavior and thresholds in notes. Replace approximations one at a time with scenario tests.
- Combat hit geometry, arc, range, timing, animation frames, relations, death and respawn tails, feedback, aggro, and EP/XP field mapping come from executable and action data evidence. Keep RNG consumption in original order.
- Shop pricing and container weight formulas are verified against the executable before any UI shows derived prices or totals. Consumable item effects use the original item database fields and handlers.
- Dialogue timing and interrupt rules follow the dialogue notes and original observations. Skip and choice behavior are tested at exact ticks.
- Update order, timer interaction, flag width and comparison rules, and predicate semantics are checked together with P6.2. Any change to the documented main loop order requires evidence and updates the session note.
- Each fix adds evidence to `ghidra/notes/` or `docs/notes/` in the same change. Do not hard-code scenario values.

## Testing Decisions

- A good test calls the public AI, combat, inventory, dialogue, or session seams with deterministic fixtures, or drives a binary replay. It does not assert private memory layout.
- Replay scenario tests assert positions, controller stacks, paths, attack states, HP, RNG state, flags, inventory, shop totals, and dialogue state at fixed ticks.
- Unit tests cover each decoded formula, rule, and timing boundary. Golden cases come from original notes or recorded observations.
- Original-observation checkpoints compare reimplementation state near the matching tick. Any timing tolerance is documented per checkpoint and is not used to hide rule differences.
- Visual checkpoints are rerun after gameplay fixes that affect entity placement, animation, or UI state. Prior art: `tests/ai_engine.rs`, `tests/ai_nav.rs`, `tests/ai_script.rs`, `tests/combat.rs`, `tests/inventory*.rs`, `tests/dialogue*.rs`, and `tests/session_real_data.rs`.

## Out of Scope

- New gameplay, balance changes, or fixes to original quirks that do not block parity.
- Rewriting script dispatch and the closure matrix. P6.2 owns them.
- Rendering pipeline work beyond feeding correct entity and animation state.
- QoL gameplay options or combat feedback overlays.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on P6.1 for the loop, P6.2 for command and predicate routing, and P6.8 for the replay harness. P6.6 consumes actor, controller, and inventory state for saves.
- Evidence sources: `docs/notes/ai-implementation.md`, `docs/notes/combat-implementation.md`, `docs/notes/inventory-implementation.md`, `docs/notes/dialogue-implementation.md`, `docs/notes/session-implementation.md`, `ghidra/notes/ai-combat.md`, and `ghidra/notes/map-format.md`.
````

### Sub-issue: `[P6.5] Finish audio playback and cutscene presentation`

````markdown
## Problem Statement

The audio module parses tables, tracks playback state, and handles script sound commands over `NullSoundBackend`. It exposes a cutscene player with FFmpeg adapters. No real audio device backend plays sounds. Ambient `wsfx.dat` scheduling is not wired into the game. FFmpeg Bink decode and windowed cutscene presentation with synchronized audio and skip are not exercised.

## Solution

Add a real `SoundBackend` implementation and connect the playback state to the game loop. Wire music, voice, SFX, loops, fades, attached and area sounds, and `wsfx.dat` ambient scheduling at original trigger points. Present decoded Bink frames in the window with synchronized audio, skip, finish, and return to play. Log triggers for replay tests and record manual audio checks. Keep defaults at the original mix.

The deliverable is audible music, voice, and SFX at original moments and working windowed cutscenes with synchronized audio and skip.

## User Stories

1. As a player, I want sound effects, music, and voice to play at the correct moments, so that the game atmosphere and dialogue match the original.
2. As a player, I want loops, fades, music transitions, attached sounds, and area sounds to follow playback rules, so that sound behaves consistently.
3. As a player, I want ambient and random area sound from `wsfx.dat` to play on original rules, so that environments feel alive.
4. As a player, I want cutscenes to show decoded Bink frames with synchronized audio, so that story scenes are present and correct.
5. As a player, I want cutscene skip, finish, error, and intro gating to match the original, so that play continues cleanly.
6. As a player, I want clear behavior when an audio device, FFmpeg, or an asset is missing, so that play is not blocked by a crash.
7. As a tester, I want replay logs of sound and cutscene triggers at exact ticks, so that timing regressions fail automatically.
8. As a developer, I want a backend trait with a headless double, so that tests never open an audio device.
9. As a maintainer, I want volume buses and focus-loss mute wired to config, so that QoL audio controls affect the real backend.
10. As an agent, I want trigger findings recorded in notes, so that later fixes can trace timing.

## Implementation Decisions

- Select a Rust audio crate and implement the existing `SoundBackend` trait. Record the choice and tradeoffs in `docs/notes/audio-implementation.md`. Keep `NullSoundBackend` and the headless path for tests.
- Stream PCM16 mono and stereo WAV data from the existing reader. Map the 64-slot model, loops, stops, fades, music transitions, voice waits, and volume formula to mixed output.
- Connect session script events and engine events to `AudioEngine` in the main loop. Replay logs record trigger tick, source, asset, target, and result.
- `wsfx.dat` emitter, random, and ambient modes use original area, level, cell, and trigger rules from the audio notes. Use a deterministic seeded RNG where the original uses randomness.
- Cutscene frames present through the windowed output path from `CutscenePlayer` current frames. Video and audio pace from the cutscene timeline. Input during a cutscene follows the original skip rules. Finish and error return to the correct next state.
- FFmpeg adapters compile and run as optional external tools. Missing FFmpeg or missing asset logs a clear error and does not crash. The intro gate follows `flags.dat` and the original played or skipped flag.
- Volume buses come from resolved config. Defaults match the original mix. Focus-loss mute is opt-in.
- Audio never alters simulation timing or parity frames. Audio assets stay in the original install.

## Testing Decisions

- A good test drives the audio engine, session integration, or binary replay and asserts events, ticks, and exit status. It does not open a real audio device in automated tests.
- Headless tests keep the existing audio and cutscene suites green. New replay tests assert SFX, music, voice, and cutscene triggers at expected ticks, cutscene end, skip, and missing-asset errors.
- Ignored real-data tests gated on `SOULBRINGER_GAME_DIR` open the real intro, verify metadata, and exercise FFmpeg adapters when available.
- Manual checks confirm audible SFX, music, and voice at representative checkpoints, cutscene audio-video sync, skip and finish behavior, and focus-loss mute behavior. Record results in the parity report.
- Prior art: `tests/audio.rs`, `tests/audio_cutscene.rs`, `tests/audio_real_data.rs`, `docs/notes/bink.md`, and `docs/notes/audio-implementation.md`.

## Out of Scope

- Reimplementing the Bink codec or bundling FFmpeg into the installer.
- Remastered audio, new sounds, or changes to original mix timing.
- Exact DirectSound 3D attenuation, pan, or EAX reverb beyond documented original behavior.
- Non-dialogue sound captions and other later QoL audio items.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on the P5.3 audio module, P6.1 loop and input, and P6.7 volume settings.
- Evidence sources: `ghidra/notes/audio-bink.md`, `docs/notes/audio-implementation.md`, `docs/notes/bink.md`, `docs/setup/windowed-soundless.md`, and `flags.dat` or `wsfx.dat` notes in the audio research.
````

### Sub-issue: `[P6.6] Make saves robust and fully compatible`

````markdown
## Problem Statement

Untouched original saves round-trip byte-identically, but live-state saving drops state stored in the opaque `s_ai.sav` body and in opaque `s_script.sav` sections. Fresh saves write a minimal `s_ai.sav`. Mutated saves are not proven reload-equivalent. Writes lack atomic replacement, backups, validation, and an empty-slot guard, and not all original slots are covered by tests.

## Solution

Complete the live-state save mapping, including `s_ai.sav` generation and typed opaque sections. Preserve unknown bytes and untouched round-trip identity. Add atomic writes, rolling backups, validation before load and overwrite, clear corrupt-save errors, empty-slot protection, and a separate quicksave slot foundation. Test all original slots, untouched round-trip, and mutated round-trip equivalence.

The deliverable is safe saving and loading for original and live saves, with byte-identical untouched round-trip and reload-equivalent mutated saves.

## User Stories

1. As a player, I want my live position, facing, AI state, inventory, flags, quests, and world state to survive save and reload, so that I do not lose progress.
2. As a player, I want every original save slot to load with the expected state, so that existing saves work.
3. As a player, I want an untouched original save to rewrite byte-identically, so that compatibility stays exact.
4. As a player, I want fresh saves to contain a valid generated `s_ai.sav` instead of a minimal placeholder, so that saved games are complete.
5. As a player, I want atomic writes, backups, and validation before overwrite, so that a crash or bad file cannot destroy good saves.
6. As a player, I want corrupt or empty slots to show a clear error and not exit the game, so that the menu is safe.
7. As a tester, I want mutated-save round-trip tests and corrupt-input fixtures, so that save regressions fail automatically.
8. As a developer, I want typed codecs for opaque sections that preserve unknown bytes, so that quest and character data both work and round-trip.
9. As a maintainer, I want a dedicated quicksave slot that never overwrites original auto or temp slots, so that QoL saving is safe.
10. As an agent, I want the save format mapping documented and updated, so that future changes stay evidence-based.

## Implementation Decisions

- Decode and implement the `s_ai.sav` body from `ghidra/notes/save-serialization.md` and related Ghidra notes: header, grid, and actor or controller records. Preserve unknown tails where the format allows.
- Map live `GameSession` state into `s_main.sav`, `s_script.sav`, and `s_ai.sav`: character position, facing, model or profile, AI controllers and state, actor grid, inventory, doors, shops, and flags. Coordinate typed `QUESTLOG` and related section codecs with P6.2.
- Untouched original saves keep baseline raw records, stale bytes, opaque payloads, and order so resave is byte-identical. Existing raw-byte preservation rules stay in force.
- Fresh saves write a valid generated `s_ai.sav` and minimal valid script save. Do not silently synthesize false data for unmodeled blocks. Return a clear error or preserve a baseline block when required.
- Save helpers write temp files inside the slot directory, validate all parts, and rename atomically. Keep a rolling `.bak` of the previous bundle and `save.dat`. Validate before replacing existing files.
- Clear errors for missing, truncated, corrupt, unsupported, and empty slots. Do not call process exit from the save layer.
- Quicksave storage uses a separate QoL slot with the native bundle format. It does not overwrite original auto slot `-1`, temp slot `-2`, or `save.dat` rows intended for original slots.
- Slot directories are created explicitly before writes. Timestamps remain caller-supplied.

## Testing Decisions

- A good test drives public save, session, or binary seams with fixture or original files and asserts bytes, errors, snapshots, and exit codes.
- Ignored original-data tests with `SOULBRINGER_GAME_DIR` load every available original slot, check state coherence, and prove untouched round-trip is byte-identical.
- Mutated round-trip tests load, change position, controllers, inventory, flags, and quest state, save, reload, and compare persistent snapshots. Two identical replays must produce identical save bytes.
- Synthetic tests cover corrupt and truncated files for each save file, validation-before-overwrite, interrupted write leaving the old bundle intact, `.bak` creation, empty-slot guard, slot directory creation, and quicksave slot isolation.
- Prior art: `tests/save_module.rs`, `tests/save_original_data.rs`, `tests/entity_save.rs`, and `tests/session_integration.rs`.

## Out of Scope

- Changing original save formats or adding fields to native bundle files.
- Automatic migration or copying of saves without explicit user action.
- Cloud sync, extended save browser, or screenshot metadata. Those are later QoL items.
- Menu rendering and quicksave key bindings. P6.1 and P6.7 own them.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on P6.1 slot UI hooks, P6.2 typed sections, and P6.4 state semantics. P6.7 consumes the save helpers and quicksave slot.
- Evidence sources: `docs/notes/save-implementation.md`, `ghidra/notes/save-serialization.md`, `docs/notes/session-implementation.md`, and `src/save/`.
````

### Sub-issue: `[P6.7] Wire launcher settings and ship the first opt-in QoL batch`

````markdown
## Problem Statement

P5.4 defines the shared config schema, launcher core, and launcher UI behind a feature. The engine does not yet consume every setting, the parity guard is not wired into capture runs, and the first QoL batch from `docs/notes/qol-research.md` is not implemented. Users still need a complete, parity-safe way to configure and launch the engine, and every QoL change must stay off by default.

## Solution

Wire the engine and launcher to one resolved settings schema. Add `--config`, `--data-root`, `--profile`, `--portable`, `--set`, and `--parity`. Make the launcher validate roots, edit profiles, show parity badges, build the engine command, and launch or report child status. Implement the first QoL batch as opt-in, default-off views and present-pass options. Prove that defaults and disabled QoL do not change parity frames, simulation state, or save bytes.

The deliverable is a working launcher and settings flow plus the first QoL batch, with the parity guard enforced.

## User Stories

1. As a player, I want to choose and validate my original game folder in the launcher and launch the engine, so that I do not need environment variables or manual flags.
2. As a player, I want clear errors for invalid config, missing data, or unsupported schema versions, so that setup problems are easy to fix.
3. As a player, I want display options such as integer scaling, aspect preserve, sharp bilinear present, window mode, resolution, vsync, uncapped present, and window persistence, so that the game fits my display.
4. As a player, I want to rebind keys and mouse buttons, adjust mouse sensitivity, and control pointer capture, so that controls fit my setup.
5. As a player, I want master, music, SFX, and voice sliders and optional focus-loss mute, so that audio levels are easy to manage.
6. As a player, I want a user save directory, quicksave and quickload, a dialogue log, numbered choices, clearer subtitles, view-only inventory sorting and filtering, and verified item comparison tooltips, so that common friction is reduced.
7. As a parity tester, I want `--parity` to reject active parity-affecting options and record the settings snapshot, so that captures cannot silently drift.
8. As a developer, I want one config schema and resolver shared by launcher and engine, so that settings never diverge.
9. As a maintainer, I want QoL views to read snapshots only, so that they never reorder authoritative slots or change simulation.
10. As a player, I want the launcher and engine to leave original game files untouched by default, so that my install stays safe.

## Implementation Decisions

- The resolver follows `docs/notes/launcher-design.md`: defaults, base config, active profile, environment, and CLI, with clear errors naming the source and key. Invalid values fail before launch.
- The engine reads the config once at startup and adapts it to session, renderer, window, audio, save location, and localization types. Do not pass one flag per setting from the launcher.
- `--parity` fails before data load or GPU init when any parity-affecting option differs from its default. Capture metadata includes the resolved snapshot and parity list.
- Present options live only in the windowed present pass: integer scale, aspect preserve, sharp-bilinear filter, resolution list, window mode, vsync, uncapped present, and persistence. Headless `Renderer::end_frame` stays unchanged.
- The input layer maps actions to keys and mouse buttons with original defaults. Rebinding, conflict checks, reset, sensitivity, invert Y, raw input, and pointer capture are config-backed. Replays bypass physical input.
- Audio buses use config sliders. Defaults match the original mix. Focus-loss mute is opt-in.
- Save QoL uses P6.6 helpers: user save directory and a dedicated quicksave slot on native bundles. Do not overwrite original auto or temp slots or rewrite original `save.dat` rows for the QoL slot. Core hardening from P6.6 is exposed where optional.
- Dialogue log is an in-memory ring buffer in the dialogue view. Numbered choices and subtitle contrast are view options. Inventory sorting and filtering and verified-field tooltips use snapshots and never reorder authoritative slots.
- Launcher pages cover Play, Data Files, Graphics, Audio, QoL, Advanced, and About, with first-run validation, profiles, save-on-change, and launch watch behavior. The UI stays behind the `launcher` feature. Headless modes always build.
- Only first-batch options enter the registry. Do not expose a key before its hook exists.

## Testing Decisions

- A good test drives public config, launcher, session, renderer, or binary seams with temp directories and synthetic fixtures. It never writes under real `%APPDATA%` or the original install.
- Config tests cover defaults, TOML round-trip, validation, migration, precedence, unknown keys, data-root validation, profiles, and recents. Launcher headless tests cover `--print-command` and `--validate-root` output and exit codes.
- Parity-guard tests toggle each parity-affecting key and assert `--parity` fails with the key name. Headless capture with present options must remain byte-identical to default.
- Per-option tests assert disabled QoL options do not change simulation snapshots, frames, or save bytes. Input replay tests assert rebinding does not alter replay.
- Manual UI smoke test with a copy of the install confirms wizard flow, page edits, launch, windowed 640x480 play, and unchanged original file hashes. Prior art: `tests/config.rs`, `tests/config_root.rs`, `tests/launcher.rs`, `tests/launcher_cli.rs`, `tests/session.rs`, and `tests/renderer_extensions.rs`.

## Out of Scope

- Later and stretch QoL items from `docs/notes/qol-research.md`: widescreen FOV, UI or font scaling, HD assets, gamma or colorblind filters, FSR or NIS, camera changes, map or minimap overlay, quest markers, damage numbers, gamepad, mod override folders. The debug console (#129) is implemented separately as an always-compiled, in-game windowed developer tool with no config key or `--parity` gate and no replay events. Keep it closed and do not run its commands in parity captures (`docs/notes/debug-console.md`).
- Installers, packaging, auto-updaters, or game data downloads.
- Writing settings into original game files by default or overwriting `soul.opt`, `flags.dat`, `lang.dat`, or `save.dat` beyond normal slot saves.
- Default-on gameplay, timing, or balance changes.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- Depends on P5.4 config and launcher, P6.1 menu, input, dialogue, and inventory hooks, P6.5 audio buses, P6.6 save helpers, and the P6.8 gate.
- Reference documents: `docs/notes/launcher-design.md`, `docs/notes/qol-research.md`, and `docs/notes/stage-6-plan.md` sections 2, 5, and 6.
````

### Sub-issue: `[P6.8] Run the parity campaign, triage bugs, and prepare release evidence`

````markdown
## Problem Statement

The project has no checkpoint matrix, capture recipes, automated parity runner, or bug log proving that the reimplementation matches the original game across the main path. The `eriv` world preview differs by 97%. There is no evidence of a complete playthrough, and no release checklist or final parity report. Mismatches need a single tracked workflow so fixes are verified and do not regress.

## Solution

Create the parity harness first: a committed checkpoint manifest of at least 10 checkpoints, capture recipes, local capture layout, `docs/BUGS.md`, and a runner that enforces metadata rules and the 2% frame gate. Add checkpoints as parts land. Run the full campaign, triage bugs by severity, reverify fixes, complete manual playthrough checks, update docs, and finish with a parity report and release checklist.

The deliverable is a repeatable parity suite, a clean blocking bug log, a documented playthrough result, and release evidence that meets all Phase 6 exit criteria.

## User Stories

1. As a tester, I want a defined checkpoint matrix with setup, tick, input, and capture method, so that parity runs repeat the same situations.
2. As a tester, I want an automated runner that replays checkpoints, checks metadata, compares states, and runs the frame diff gate, so that failures are objective and fast to find.
3. As a tester, I want original captures and saves stored outside the repository, so that copyrighted assets stay local while recipes stay shareable.
4. As a developer, I want every mismatch in `docs/BUGS.md` with ID, scenario, expected and actual values, frame diff, cause, fix commit, and status, so that fixes are tracked and verified.
5. As a developer, I want blocking mismatches to stop progress until fixed and reverified, so that errors do not stack.
6. As a player, I want a recorded manual playthrough from launcher to save and exit with no crashes, so that the game is reliable.
7. As a player, I want audio, cutscene, menu, combat, quest, and save checks confirmed, so that the complete experience works.
8. As a maintainer, I want the 2% gate enforced by scripts and CI-safe tests, so that the gate cannot silently pass.
9. As a maintainer, I want QoL options rejected in parity captures, so that opt-in features cannot contaminate frame evidence.
10. As a maintainer, I want updated docs, a parity report, and a release checklist, so that completion is auditable.

## Implementation Decisions

- Checkpoints live in `parity/checkpoints.toml` with input scripts in `parity/inputs/`. Entries record ID, title, category, setup, seed, tick or cutscene frame, state comparator, expected capture names, and notes. Include new areas, boss fights, quest completions, menus, dialogue, inventory, shops, combat, cutscenes, and save or reload.
- Original captures, saves, frames, and diff images live in `captures/parity/` or `OPENSOULBRINGER_PARITY_DIR`. Tracked files never contain original screenshots, saves, or asset-bearing streams.
- Parity frames are 640x480 captures. Static frames use `tools/frame_diff.py --threshold 2 --tolerance 2`. A frame fails at 2% or more differing pixels (6,144 pixels). Animated checkpoints pin the exact tick or cutscene frame, freeze simulation, and use the same tolerances. Do not relax tolerance for animated content.
- `tools/parity_run.py` loads the manifest, requires captures and meta files, rejects any active `parity_affecting` option, checks dimensions and the default parity profile, verifies repeated replay output is byte-identical, runs the frame diff tool, runs state comparators, and exits nonzero on any missing or failing checkpoint.
- State comparisons use exact matching for discrete values such as inventory, equipment, flags, quest entries, dialogue line, menu state, and save fields. Positions use the precision of the original record, stated per checkpoint.
- Default `cargo test` stays CI-safe with renderer tests, `tools/test_frame_diff.py`, the synthetic CPU reference gate, and negative controls. The repository has no CI workflow yet. The full original-capture gate runs locally or on a self-hosted runner with `OPENSOULBRINGER_PARITY_DIR`, and the release checklist records the command and summary.
- `docs/BUGS.md` has fields for ID, title, part and area, checkpoint and scenario, severity (`blocker`, `major`, `minor`, `quirk`), expected vs actual, frame diff percentage and region breakdown, reproduction, cause and evidence, fix commit, status (`open`, `triaged`, `fixing`, `fixed`, `verified`, `duplicate`, `wontfix-original-behavior`), and owner and dates. Bugs move to `verified` only after affected and blast-radius checkpoints rerun.
- Crashes and data loss in OpenSoulbringer are blockers even when the original game has the same crash, such as clicking an empty save row. Record the safe divergence as a documented parity exception with a test.
- Manual checks cover the launcher flow, windowed main menu, new and load game, every menu, combat, dialogue, map transition, audio, cutscene, save, exit, and reload. Record route, build, save points, and observations.

## Testing Decisions

- A good test runs the parity runner, the binary in replay and capture mode, `tools/frame_diff.py`, or state comparators against local parity data. It asserts exit codes, summary output, and failure reasons, not internal helpers.
- Runner tests cover a passing synthetic checkpoint, a known failing frame, missing capture, wrong dimensions, active QoL option, non-default parity profile, non-deterministic rerun, and state mismatch. Each must produce a clear, nonzero result where expected.
- Default test runs prove the synthetic gate passes, the shifted negative control fails, and `tools/test_frame_diff.py` stays green.
- The full checkpoint suite reruns after every bug fix that touches rendering, scripts, AI, combat, save, or UI, and before the stage exit gate.
- A recorded manual playthrough of the main path completes with no crashes. Prior art: `tools/frame_diff.py`, `tools/test_frame_diff.py`, `tools/render_reference.py`, `tests/renderer.rs`, and the Phase 5 replay and checkpoint tests.

## Out of Scope

- New gameplay, maps, content, or balance changes.
- Public distribution of original screenshots, saves, or game assets.
- Installing or configuring CI runners or paid infrastructure.
- Redesigning the parity threshold or relaxing tolerances.
- Release packaging or store distribution.

## Further Notes

- Part of the [P6] Phase 6 parent issue. Full plan: `docs/notes/stage-6-plan.md`.
- The harness scaffolding starts in Wave 0 before other parts. The full campaign runs in Wave 3 and depends on all other parts.
- Gate definition: below 2% differing pixels at tolerance 2 on 640x480 frames. See `docs/notes/renderer-validation.md` and `docs/notes/qol-research.md` for the original validation context and parity policy.
````

## 8. Risks and open questions

### Risks

| Risk | Impact | Mitigation | Part |
|---|---|---|---|
| The 97% world frame diff reflects unknown camera, lighting, and ordering behavior. | Gate cannot pass in schedule. | Start the camera and terrain spike first. Decompose diffs by region. Cite EXE, DLL, and `cam.dat` evidence. Budget 28% of the phase for rendering parity and verify one tile, one room, then whole maps. | P6.3 |
| Script semantics, VIG polling, and timers cause cascading state drift. | Many checkpoints fail with unclear cause. | Keep the closure matrix and per-map audit green from early on. Add original-script scenario checkpoints. Fix blocking script mismatches before later checkpoints. | P6.2 |
| `s_ai.sav` body and opaque quest sections are not fully decoded. | Live saves lose state or fresh saves are invalid. | Decode with Ghidra before exposing fresh-save claims. Keep baseline byte preservation until typed mapping is proven. Require mutated round-trip tests and coordinate quest codecs with P6.2. | P6.6 |
| AI, combat, and pathfinding timing rules are subtle and interact. | Small rule errors change positions and frames. | Pin ticks in replays. Fix one rule at a time with golden cases. Record evidence in notes. Rerun affected checkpoints after each fix. | P6.4 |
| Original capture method is not deterministic or not 640x480. | Frame gate evidence is weak or unrepeatable. | Verify the capture recipe in Wave 0. Record dimensions, method, settings, and save per checkpoint. Reject scaled or mixed-dimension comparisons. | P6.8 |
| Audio device, FFmpeg, or sync issues block play on some machines. | Crash, stall, or silent cutscenes. | Keep the headless backend for tests. Return clear errors for missing device or FFmpeg. Test trigger ticks in logs and record manual sync checks. | P6.5 |
| A QoL option leaks into parity frames or defaults. | Gate passes for the wrong build or results drift. | Derive the parity flag from one option registry. Enforce `--parity` in the runner. Test each key. Keep QoL views out of `Renderer::end_frame` captures. | P6.7, P6.8 |
| Long-pole parts slip while later parts wait. | Release date slips. | Run P6.1, P6.2, and P6.3 in parallel in Wave 1. Keep P6.7 optional scope small. Cut later QoL items before cutting gate or checkpoint coverage. | All |
| Shared-tree churn from parallel agents breaks tests. | False regressions and wasted triage. | Give each agent clear file ownership. Run the full test suite and checkpoints before integration. Keep changes small and commit per fix. | All |
| No CI workflow enforces the original-capture gate. | Release evidence depends on manual discipline. | Keep default tests CI-safe. Provide a deterministic runner script. Record gate command and summary in the release checklist. Consider a self-hosted runner later. | P6.8 |
| Original crashes or data loss exist on some paths, such as empty-slot clicks. | Strict parity would reproduce bad behavior. | Treat OpenSoulbringer crashes and data loss as blockers. Use safe divergence as a documented, tested parity exception that does not affect normal frames or saves. | P6.1, P6.6, P6.8 |

### Open questions

1. **Original 640x480 capture method.** Is a true 640x480 client window under the GOG `patch.dll` recipe reliable, or should captures come from a documented 1:1 crop of the borderless frame? Resolve in Wave 0 and record the method in the manifest.
2. **Fresh-save readability by the original game.** Must an OpenSoulbringer-generated save load in the original EXE, or is "original save compatibility" read-only plus format-valid output? Proposal: required is original-to-OpenSoulbringer loading and byte-identical untouched round-trip. Add original-EXE load of generated saves as a verification target once `s_ai.sav` writing is proven.
3. **Checkpoint count and mix.** Is the minimum 10 checkpoints total, or 10 static plus additional animated checkpoints? Proposal: at least 12 entries in the matrix, including menus, world, UI, combat, quest, cutscene, and save or reload, and report each frame and state result separately.
4. **Parity exceptions for crashes and undefined behavior.** Confirm the policy that safe divergence is allowed for crashes and data loss only, never for normal behavior, and that each exception gets a bug-log entry and a test.
5. **Audio backend and FFmpeg distribution.** Which audio crate fits the build-speed and dependency rules? Should FFmpeg remain an optional system tool with a clear error, or be located through a configurable path for release checks?
6. **QoL present options and the guard.** The launcher design blocks parity captures for active present-pass options even though headless frames bypass the present pass. Confirm that stricter guard for Phase 6.
7. **CI scope.** Should this stage add a workflow for the CI-safe synthetic gate, or keep gate execution as scripts plus release evidence? At minimum, the parity runner and default tests must be runnable without original captures in the repo.
8. **Original state records.** For manual checkpoints, original captures provide frames but not machine-readable NPC or inventory state. Decide which checkpoints use deterministic original-side records (save comparison, replay-like observations) and which use documented manual observation sheets.
9. **`s_ai.sav` scope for fresh saves.** Determine the minimum typed actor and controller fields needed for a fresh valid save that reloads in OpenSoulbringer without a baseline. Mark unmodeled blocks explicitly and test them.
10. **Scope cut order under schedule pressure.** Proposal: defer later and stretch QoL items first, then polish items, then reduce checkpoint count no lower than 10. Never relax the 2% threshold, tolerance 2, or the bug-log verification rule.
