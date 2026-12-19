# Phase 7 Plan — Parity Closure, Release, and Polish (Stage 7)

Status: planning note, 2026-12-17. No code was changed, no commit was made, and the original game was not launched.

Scope: design of Phase 7 for `drLemis/OpenSoulbringer`. Phases 0 to 4 are complete. Phase 6 (`#38`, parts P6.1 to P6.8) produced a playable prototype, the parity harness, the first opt-in QoL batch, hardened saves, and the `render3d` world scene. Phase 6 remains open on the frame-parity gate and on documented fidelity, capture, and release gaps. Release distribution work (`scripts/build_dist.ps1`, `dist/`) is in progress.

Inputs: `START_HERE.md`, `docs/STATUS.md`, `docs/BUGS.md`, `docs/notes/stage-6-plan.md`, `docs/notes/parity-report.md`, `docs/notes/render-parity.md`, `docs/notes/main-menu-parity.md`, `docs/notes/render3d-wave3.md`, `docs/notes/gameplay-fidelity-wave1.md`, `docs/notes/save-implementation.md`, `docs/notes/qol-research.md`, `docs/notes/qol-batch.md`, `docs/notes/ui-screens.md`, `docs/notes/parity-harness.md`, `docs/setup/windowed-soundless.md`, `parity/checkpoints.toml`, and GitHub issues `#38` and `#46`.

## 1. Phase 7 goal and definition of done

**Goal.** Turn the Phase 6 playable prototype into the first distributable OpenSoulbringer release. Every defined checkpoint must pass the 2% frame gate and its gameplay state must match the original checkpoints. Remaining fidelity gaps must close with evidence. Optional advanced features ship off by default behind `[qol]` and fail the `--parity` guard when active.

**Theme.** Parity Closure, Release, and Polish.

### Exit criteria

| Area | Exit criterion | Evidence |
|---|---|---|
| Frame parity gate | Every defined checkpoint passes `tools/frame_diff.py --threshold 2 --tolerance 2` at 640x480 with strictly fewer than 2% differing pixels (below 6,144 of 307,200 pixels). A repeated reimplementation capture is byte-identical. | Green `tools/parity_run.py` run over the full manifest, per-checkpoint diff percentages in `docs/notes/parity-report.md`, and no missing captures. |
| Capture coverage | Every manifest checkpoint has a local original capture, `meta.json`, required `state.json`, and a replay capture where applicable. The manifest defines at least 16 checkpoints across menus, HUD, dialogue, world, inventory, journal, combat, shop, quest, save/reload, and cutscene. | `python tools/parity_run.py --list` shows zero missing original frames or state files. Capture recipes and install hashes are recorded. |
| Gameplay state parity | State checkpoints match discrete game state exactly (inventory slots, counts, equipment, flags, quest log, dialogue and menu state, save fields). Positions match to the precision recorded per checkpoint. | State comparator results in the runner report, replay logs, and snapshots. |
| Full-game content | All 50 NWOBJ maps and 69 scripts load and run through the real `GameSession` host with zero setup errors, zero unsupported commands, and zero panics. Map transitions, doors, carts, quests/quest log, shops, and save/load at checkpoints match original observations. | All-map audit output, playthrough segment replays, and state checkpoints. |
| Gameplay, save, and audio fidelity | Remaining P6.4 and P6.5 fidelity gaps close: AI controllers, pathfinding search, attack timing columns, collision narrow-phase and callback selection, bomb and spell callbacks, loot/`WillBuy`/shops, timed effect math, cross-system tick order, typed `s_ai.sav` generation and restore, camera commands and player-follow, and audio/cutscene trigger fidelity. | Unit tests, deterministic replay scenarios, typed `s_ai.sav` round-trip tests, and closed bugs in `docs/BUGS.md`. |
| Save compatibility | Every available original save slot loads. Untouched original saves rewrite byte-identically. Mutated live saves save, reload, and compare equivalent, including a generated `s_ai.sav`. Writes stay atomic, validated, and backed up. | Ignored original-data tests, mutated round-trip tests, corrupt-input fixtures, and save bundle hashes. |
| Performance and stability | Release-build profiles exist for CPU and GPU hot paths. Startup, map load, simulation tick, present, and memory budgets are recorded and met or have a documented exception. Long-run replay and windowed soak runs pass with no crash, data loss, or leak. | Profile logs, soak results, repeated deterministic replays, and windowed smoke records for focus loss, resize, alt-tab, device loss, and multi-monitor. |
| Release distribution | `scripts/build_dist.ps1` produces a reproducible `dist/` folder and zip with the engine, launcher, version metadata, quickstart, readme, license, third-party notices, and default config. A clean-profile smoke test passes from the extracted zip. | Build script log, dist manifest and checksums, clean-profile smoke record, and an unchanged hash set for the original install. |
| Release gate | Full default suite, ignored original-data suites, tool tests, all audits, and the full parity gate are green on the release candidate. `docs/BUGS.md` has zero open blockers. Docs, parity report, release notes, and tag checklist are complete. | Final gate command and output, completed release checklist, and tags. |
| Advanced QoL (optional) | Any Phase 7.7 feature that ships is listed in the config registry, defaults to original behavior, is rejected by `--parity` when parity-affecting, and cannot change default frames, state, or save bytes. Unfinished features stay out of the release and remain in the backlog. | Per-feature default-off tests, `tests/qol_parity.rs`, and updated QoL docs. The core release gate does not depend on Phase 7.7. |

## 2. Guiding principles

1. **Parity first.** Close the defined frame and state gates before new features. Every pixel, formula, state, or trigger fix cites original EXE/DLL code, original data, Ghidra notes, or a recorded original observation in the same change. No guessed constants and no checkpoint-specific branches.
2. **QoL optional and off by default.** All QoL keys live in `[qol]` and default to original behavior. `--parity` rejects any active parity-affecting option by key name before data load or GPU init. QoL overlays and present-pass options never enter `Renderer::end_frame` output, parity frames, simulation ticks, RNG, or save bytes. Views read snapshots only.
3. **Evidence-based reverse engineering.** Decode remaining functions in Ghidra and record findings in `ghidra/notes/` or `docs/notes/`. Calibrate visual rules against original captures with measured region breakdowns. Replace a fallback only with evidence and a scenario test.
4. **Deterministic replay.** Simulation uses fixed ticks, seeded RNG, and replay input scripts. Captures pin a tick or cutscene frame and freeze simulation. Two runs must write byte-identical frames, checkpoint JSON, and normalized `meta.json`. Nondeterminism is a bug.
5. **Original files read-only.** Never modify the original install by default. Original captures, saves, streams, and game assets stay outside tracked files under `captures/` or `$OPENSOULBRINGER_PARITY_DIR`. `SOULBRINGER_GAME_DIR` gates ignored tests. No original game data goes into the release zip.
6. **No hard-coded content.** Read maps, scripts, items, prices, dialogue, quest text, coordinates, and frames through `src/data`, `src/world`, and the existing modules. A map-specific rendering branch or a hard-coded checkpoint frame is a bug.
7. **Bug log with verification.** Record every mismatch in `docs/BUGS.md` on discovery. A bug moves to `verified` only after its owning checkpoint and blast-radius checkpoints rerun. Blocking bugs stop progress. `wontfix-original-behavior` requires confirmed evidence or an approved parity exception.
8. **Reproducible distribution.** The release build must run from an extracted zip on a clean Windows profile without a Rust toolchain, environment variables, or developer paths. The build script records versions, checksums, and runtime decisions such as static CRT use. Crash and error reporting is local and opt-in for diagnostics.
9. **Performance budgets.** Profile release builds before optimizing. Set budgets for startup to menu, map load, simulation tick cost, present frame time, and memory. Reject any optimization that changes checkpoint frames, state, RNG order, or save bytes.
10. **Safe divergence from original crashes.** Crashes and data loss in OpenSoulbringer are blockers even when the original game has the same defect, for example empty-slot selection. Fix the safe path, document the divergence as a parity exception, and test it.

## 3. Baseline after Phase 6 in-progress work

Measured on the current tree at or near commit `ec727fb` plus the in-progress distribution work. Detailed evidence lives in the linked notes. Update numbers in `docs/STATUS.md` and `docs/notes/parity-report.md` as work lands.

| Area | Current state | Remaining gap | Part |
|---|---|---|---|
| Frame parity (`main-menu`) | **33.9951%** diff (104,433 / 307,200 at tolerance 2, threshold 2%, 640x480). Progression: 41.7256% to 35.0312% to 33.9951%. | Remaining text colour variance across glyph pixels (`P6-BUG-004`) and background/button/medallion texel-selection or D3D7 resampling/filter phase (`P6-BUG-005`). The reimplementation frame is still an interim `text_demo` example, not a menu replay capture. | P7.1, P7.2 |
| Frame parity (`eriv-arrival`) | **67.7702%** diff (208,190 / 307,200). World viewport `(0,0)-(536,420)` 70.9648%. HUD right panel 51.6071%. Bottom bar 67.4271%. World center 85.3747%. | Camera sub-pixel/texel flips, `.ob` object shade/order/UV (`P6-BUG-011`), `Brigand1` player placeholder (`P6-BUG-008`), `.spt` types 1..8 fallback (`P6-BUG-009`), snow RNG/alpha (`P6-BUG-012`), HUD RGB565 filter/modulation and missing dynamic details (`P6-BUG-006`, `P6-BUG-010`), and overall world/camera residual (`P6-BUG-001`). | P7.1 |
| Other camera baselines | Earlier wave-2/3 measurements: save-1 `CAM` view 71.84%, default new-level camera 79.47%. | The calibrated `--camera capture` pose (`render3d::capture_camera()`) is used for `eriv-arrival`. Save and script camera commands and player-follow remain unwired. | P7.1, P7.4 |
| Synthetic renderer gate | CPU reference vs GPU scene 0.0% (pass). Negative control 2.9167% fails as required. | No known regression. | P7.5, P7.8 |
| Parity harness | `tools/parity_run.py` enforces metadata, default profile, empty `parity_affecting`, 640x480 dimensions, deterministic replay, state equality, and the 2% gate. `tools/test_frame_diff.py`: 20 tests. `tools/test_parity_run.py`: 28 tests. | Manifest has 10 checkpoints. 2 have local original and reimplementation frames staged and both fail the frame gate. 8 lack original captures: `tpalace-preview` has reimplementation output only, and `hud-static`, `dialogue-ferryman`, `inventory-open`, `combat-basic`, `save-roundtrip`, `options-menu`, and `journal-open` are fully pending. Replay input supports only `choose`, `choose_declared`, `post_message`, `move`, `move_fixed`, `skip_speech`, `skip_dialogue`, `cancel_choice`, and `quit`. Menu, inventory, journal, shop, and attack events are missing. There is no menu-mode replay capture. | P7.2 |
| Scripts and content | 69 scripts parse. 267/267 corpus action commands route. 14 builtins and 9 control keywords are handled. Zero all-map setup errors and zero unsupported commands in the all-scripts audit. 12 zero-use engine-only commands return explicit rejects. 58 shipped map `.tyy`/`.tyz` files parse. | Full 50 NWOBJ map and 69 script real-data audits are not yet reported as one gate. Map transitions, doors, carts, quests across maps, shops, and original save-slot compatibility lack end-to-end checkpoint coverage. | P7.3 |
| Gameplay fidelity (P6.4 residual) | Update order, damage relation, `SetGoodBad`, EP/XP, shop pricing, container weight, `actions.dat` parse, item-use effects, attack wrapper constants, death-flag path, AI collision masks, and wave-1 controller fields landed. | Exact timed-handler math and terrain-plane side effect, bomb/spell world callbacks and radii/fuse, per-action attack timing column mapping, collision narrow-phase and callback selection, death animation constants, exact AI controller branches, original pathfinding search, `WillBuy`/loot/chance, cross-system tick order, camera commands and player-follow. See `docs/notes/gameplay-fidelity-wave1.md` section 6 and `docs/notes/gameplay-fidelity.md` section 10. | P7.4 |
| Saves | Untouched original save round-trips byte-identically (`s_main.sav` 249,467 bytes, `s_script.sav` 112,050 bytes, `s_ai.sav` 256,318 bytes, `save.dat` 680 bytes). Atomic writes, rolling backups, validation, empty-slot guards, and dedicated quicksave slot exist. | `s_ai.sav` remains an opaque wrapper. No generated live AI body and no typed restore of actor/controller records. Mutated saves are not proven reload-equivalent across all original slots. | P7.3, P7.4 |
| Audio and cutscenes | winmm backend, mixer, WAV playback, script sound forwarding, intro video presentation, and skip exist. | Cutscene audio is not mixed or synchronized. `wsfx.dat` ambient/random/emitter scheduling, attached SFX forwarding, and verified trigger ticks remain open. | P7.4 |
| UI screens | Load/save, options, inventory, journal, pause, credits, message popups, and view-only QoL overlays work. QoL options default off. | Screen art is styled approximation, not original panel art. Options is read-only. Inventory lacks icons, drag/drop, use/equip/drop, containers, and shop actions. Journal lacks scrolling and search. Screen chrome localization is incomplete. | P7.1, P7.3, P7.6 |
| Tests | Last recorded full default run: 605 passed, 0 failed, 56 ignored. Original-data suites pass with `SOULBRINGER_GAME_DIR`. Counts drift as tests land. | No repeated-run flake audit or long soak. Default suite is CI-safe but no CI workflow exists. Parity gate runs locally with captures. | P7.5, P7.8 |
| Launcher and release | Shared config schema, headless launcher, feature-gated GUI, `--validate-root`, `--print-command`, first-run validation, display/present options, and window persistence exist. `scripts/build_dist.ps1` and `dist/` are in progress. | Static CRT/runtime decision, release version metadata, first-run config/data-root wizard, dist path resolution, crash reporting, license/quickstart/third-party notices, clean-profile smoke, and release checklist are open. | P7.6 |
| Open bugs in `docs/BUGS.md` | `P6-BUG-002` fixed (still needs `dialogue-ferryman` and real menu replay capture for verification). `P6-BUG-003` verified. `P6-BUG-007` fixed (needs rerun of remaining replay checkpoints). | Open blockers: `P6-BUG-001` (world/camera residual), `P6-BUG-004` (main-menu text), `P6-BUG-005` (main-menu background art), `P6-BUG-006` (eriv HUD), `P6-BUG-010` (HUD RGB565/filter path). Open major: `P6-BUG-008` (player placeholder), `P6-BUG-011` (`.ob` shading/order/UV). Open minor: `P6-BUG-009` (`.spt` fallback), `P6-BUG-012` (snow RNG/alpha). | P7.1, P7.2 |

## 4. Part breakdown

Effort scale: S is under 1 engineer-week, M is 1 to 3 weeks, L is 3 to 6 weeks for one active worker. Parallel agents shorten calendar time. Parity risk is the chance that the part changes captured pixels, simulation state, or save bytes and breaks the 2% gate or state checkpoints. Release risk is the chance that the part delays or invalidates a distributable candidate.

### P7.1 Render parity closure to below 2% on defined checkpoints

**Problem.** The world and UI renderer matches the scene structure, but both staged checkpoints fail the gate by a wide margin. `main-menu` is 33.9951% and `eriv-arrival` is 67.7702% at tolerance 2. Residuals come from unresolved D3D7 sampling, modulation, and RGB565 output paths, sub-pixel camera/texel flips, placeholder character art, incomplete `.spt` shapes, `.ob` shading/order/UV differences, snow RNG/alpha, and approximate HUD dynamic art. The interim `main-menu` frame is not a real replay capture.

**Deliverables.**

- `main-menu` frame below 2%: exact glyph colour path, background/button/medallion sampling, and a real menu capture from P7.2.
- `eriv-arrival` frame below 2%: world (camera, terrain sampling/shading, `.spt` types 1..8, `.ob` shading and order-table ties, `.ty7` character assembly/palette/pose, snow RNG/alpha) and HUD (RGB565 colour/filter/modulation path for gold borders and fills, 6-row `CUT` glyph, compass, weapon sword, orbs, enemy bar, cursor).
- D3D7 adapter behavior verified for every reached path: bucket filtering, modulation/vertex colour scaling, A1R5G5B5/RGB565 quantization, alpha test/blend, depth and order-table ties, texture expansion, and sampling phase.
- Repeatable frame-diff iteration workflow: region breakdowns, delta histograms, source-texel classification, and hypothesis tests per subsystem. Region masks appear only as explicit, approved exceptions.
- Closed P6 render bugs (`P6-BUG-001`, `004`, `005`, `006`, `008` to `012`) and any new `P7-BUG` render entries.

**Tasks.**

1. Build a calibration workspace for the two staged checkpoints. Report per-region diff, per-channel delta distribution, exact/near/exceeding pixel classes, and candidate source-texel matches. Keep the tooling deterministic and free of committed original pixels.
2. Decode the remaining draw paths in Ghidra and record notes. Cover `.ob` shade `0x0041e028`, order-table tie rules, bucket-2 filter state, `.ty7` part assembly near `0x004f98xx` and `0x00552c50`, the snow/`CueSnow` producer, and HUD bucket-2/bucket-4 draws (`0x004a912c`, weapon-box sword, orb interiors, compass state, cursor slot `0x52`).
3. Resolve the D3D7/RGB565 path that produces the per-pixel ±1-step colour variants in the main menu, HUD gold borders, and fills. Test candidate filter/modulation/dither or conversion models against original crops before changing renderer code.
4. Fix main-menu text colour and geometry first, then background/button art. Rerun `main-menu` after each change and record the diff delta.
5. Fix `eriv-arrival` world residuals in order of area share: road/cobble and snow sampling, camera sub-pixel calibration, house/roof/wall object shading and UVs, crates and tree, player `.ty7` profile/pose/palette, and snow alpha/RNG.
6. Implement `.spt` shape types 1..8 in `src/render3d/terrain.rs` from the `0x004fb4fc` vertex and `.spg` UV evidence. Remove the `special_types_skipped` fallback for reached types and verify on the default camera.
7. Fix HUD composition: colour/filter/modulation path, `CUT` glyph height, compass, weapon sword, orbs, enemy bar selection, and cursor. Keep all art from `.b16`/data, not from captured pixels.
8. Keep the calibrated `--camera capture` pose stable for `eriv-arrival` while P7.4 wires script camera and follow commands. Verify the pose again after each fidelity change.
9. Record each finding in `docs/notes/render-parity.md`, `docs/notes/d3d7-adapter.md`, or a new wave-4 note. Close a bug only after its checkpoint and blast-radius checkpoints rerun.

**Tests and gate.** `python tools/parity_run.py --parity-dir captures/parity --only main-menu,eriv-arrival --run-replay --verify-determinism --write-diff --json` exits 0. Both frames are below 2% at tolerance 2 and repeated runs are byte-identical. Existing `render3d`, `d3d7`, `renderer`, and `text` tests stay green. Negative controls still fail. Every new world/HUD checkpoint added by P7.2 also passes once its owning render fixes land. Gate: zero open render-parity blockers in `docs/BUGS.md`.

**Dependencies.** P7.2 for real menu replay capture and additional checkpoint originals. P6.1 text/UI and P6.3 `render3d` code. P7.4 for exact animation frame and camera state input. P7.5 runs after render code settles.

**Effort.** L, the largest part. **Parity risk.** High. **Release risk.** High, because this gate blocks release.

### P7.2 Original capture campaign and parity suite completion

**Problem.** Only 2 of 10 manifest checkpoints have staged local original frames, and both fail. Eight checkpoints lack original captures. The replay input parser has no menu, inventory, journal, shop, or attack events, and menu-mode replay capture does not exist, so `main-menu` uses an interim example image. State snapshots for exact checkpoints are not yet produced or compared in practice. The local oracle workflow is manual and lacks automation for repeated capture campaigns.

**Deliverables.**

- Original 640x480 captures for every manifest checkpoint, taken with the verified windowed/soundless recipe or a documented 1:1 native method.
- Replay and capture support for the remaining screens and actions: menu navigation/activate/back, load/save slot flow, options open, inventory open/close, journal open/close, shop open/buy/sell, attack/use/equip actions, and cutscene frame capture. Events are deterministic replay inputs and bypass physical devices.
- Menu-mode headless capture so `main-menu`, `options-menu`, and related menu checkpoints replay through the binary instead of an example.
- `original/state.json` and `reimpl/state.json` for every exact checkpoint, with a documented schema for inventory slots/counts, equipment, flags, quest log, dialogue and menu state, character position/HP/gold, and save bundle hashes.
- Manifest growth to at least 16 checkpoints covering menus, HUD, dialogue, world areas, inventory, journal, combat, shop, quest, save/reload, and cutscene. Existing IDs stay stable.
- Automated local oracle staging: commands/scripts to validate originals, check hashes, stage `meta.json`, run deterministic replay twice, and write the parity report.
- Closed `P6-BUG-002` (real replay captures for `eriv-arrival` and `dialogue-ferryman` plus real menu capture) and full verification of `P6-BUG-007` across all replay checkpoints.

**Tasks.**

1. Run a baseline inventory of `parity/checkpoints.toml` and `parity/inputs/`. Record which checkpoints are ready, missing original only, or fully pending, with `python tools/parity_run.py --list`.
2. Extend `src/app/replay_input.rs` and replay mode with action events for menu stack, slot load/save, options, inventory, journal, shop, and combat attacks. Add unit tests for parsing and rejected invalid events.
3. Add menu-mode capture or a menu entry route in replay so the binary draws the main menu and screens through the normal path with default profile and `--parity`.
4. Capture the pending original frames with the verified windowed/soundless recipe: `dialogue-ferryman`, `hud-static`, `inventory-open`, `options-menu`, `journal-open`, `combat-basic`, `save-roundtrip`, and `tpalace-preview`. Record crop rectangle, install flavor, save slot, route, and settings in `meta.json`.
5. Add new checkpoints: shop open, map transition/travel, quest update, cutscene frame, and a second world area or save/reload state. Define setup, seed, pinned tick or frame, input script, comparator, and expected frame names.
6. Define and populate `state.json` files for exact checkpoints. Compare discrete values exactly. Record position precision per checkpoint.
7. Harden original capture checks: hash the original install before and after capture, hash each original frame, reject non-640x480 frames, and verify the crop origin. Never stage original captures into tracked files.
8. Exercise the full harness with `--run-replay --verify-determinism` for every replay checkpoint. Record results in `docs/notes/parity-report.md` and link bugs in `bug-ids.txt`.
9. Update `tools/test_parity_run.py` and `tools/frame_diff.py` tests for new comparator, event, and metadata cases.

**Tests and gate.** `--list` shows every checkpoint ready with staged local originals, metadata, and required state files. Every replay-enabled checkpoint reports `replay.runs = 2` and `replay.deterministic = true`. Exact state checkpoints compare equal on the release tree. The runner still rejects missing captures, wrong dimensions, active QoL options, non-default profiles, and nondeterministic replay. Gate: zero missing capture or state artifacts across the full manifest of at least 16 checkpoints. Frame failures remain assigned to P7.1/P7.4.

**Dependencies.** P7.1 consumes the captures. P7.3 supplies routes for travel, shop, and quest checkpoints. P7.4 supplies combat and save state semantics. P7.6 uses the release build for final capture verification. Capture staging can run in parallel with P7.1, P7.4, and P7.6.

**Effort.** M, continuous. **Parity risk.** Low. **Release risk.** Medium, because missing capture evidence blocks the release gate.

### P7.3 Full-game content and playthrough parity

**Problem.** Current validation centers on `eriv`, `tpalace`, script parsing, and selected save tests. It does not prove that all 50 NWOBJ maps and 69 scripts run cleanly, that transitions, doors, carts, quests, shops, and saves work across maps, or that original save slots load and round-trip in the real flow. There are no scripted end-to-end playthrough segments compared against original state.

**Deliverables.**

- Single all-map and all-script real-data audit: load every NWOBJ map and every script through the real `GameSession` host, run setup and one VIG poll, load entities/objects, and snapshot the map. Report zero setup errors, zero unsupported commands, and zero panics.
- Map transition coverage: teleporters, `LASTTELE`, level load, `EnteringMap` and `TempSetup`, doors and door interpolation, carts/movement transitions, and area change state.
- Quest and journal coverage across maps: typed `QUESTLOG` entries, quest updates from scripts, journal screen state, and flag updates.
- Save/load coverage at multiple checkpoints and maps: original save slot compatibility, untouched byte-identical round-trip, fresh engine save validation, mutated-save reload equivalence, auto slot `-1`, temp slot `-2`, menu slots `0..4`, and quicksave `-3` isolation.
- Scripted end-to-end playthrough segments with original-vs-reimplementation state comparison. At minimum: `eriv` arrival to dialogue to travel to combat to shop to save and reload, a `tpalace` segment, and one door/cart/quest segment.
- Content audit note with map count, script count, missing or unresolved asset references, and typed error behavior for missing assets.

**Tasks.**

1. Add a headless audit command or ignored test that loads all maps from `data/maps.dat` and `NWOBJ.DAT` through `GameSession`. Record per-map setup results, script counts, entity counts, and first failure.
2. Run the 69 scripts through the real host with the full map set. Triage any open-world setup error into `docs/BUGS.md` and fix in the owning module.
3. Exercise transitions, doors, and carts through replay scripts. Compare door state, position, map ID, setup flags, and entity sets against original observations.
4. Add quest update and journal checkpoints using real scripts. Verify typed `QUESTLOG` state survives save and reload.
5. Build a save compatibility matrix over local original slots and generated saves. Run it on a temporary copy of the save root and assert the original install hash set is unchanged.
6. Write the playthrough segment scripts and state comparators. Run each segment twice and require deterministic state and frames.
7. Audit asset references for all maps: terrain pages, level containers, object models, `.ty7` profiles, fonts, portraits, audio tables, and cutscenes. Record missing or optional assets with the expected error path.
8. Update `docs/notes/save-implementation.md`, `docs/notes/world-implementation.md`, and a content audit note with measured counts and open issues.

**Tests and gate.** All-map/all-script audit passes with zero errors. Playthrough segments pass state comparisons exactly for discrete fields and within documented precision for positions. Original slots load, untouched round-trip is byte-identical, and mutated saves reload equivalent with a typed `s_ai.sav`. Zero open content, transition, quest, or save blockers. Gate: content coverage matrix complete and green.

**Dependencies.** P7.2 replay events and checkpoints. P7.4 for typed `s_ai.sav`, camera/follow, and gameplay rules. P6.2 script closure and P6.6 save hardening. Audit scaffolding can start early.

**Effort.** L. **Parity risk.** High. **Release risk.** High.

### P7.4 Remaining gameplay, save, and audio fidelity closure

**Problem.** Phase 6 documented approximations remain in AI, pathfinding, combat timing, collision, item effects, bombs/spells, shops, timed ticks, save body typing, camera control, and audio/cutscene triggers. These differences can change positions, combat outcomes, inventory, flags, quest state, and frames.

**Deliverables.**

- AI controllers: exact Engage, Wander, Follow, Attack, Move, LookAt, sight/LOS, provocation, busy guard, filter/sequence/rectangle wrappers, actor update order, and cross-system tick order.
- Original pathfinding: decode `0x10062030` and `0x10060980` grid/waypoint search and direct-segment query `0x1001b1b0`, `.tyy`/`.tyz` record semantics, and surface categories 0..9. Replace fallback A* on paths the original graph uses. Keep fallback only where proven.
- Attack timing columns: map `actions.dat` tokens 5 and 15..20 plus cinfo ability floats to windup, active, recovery, cooldowns, capture frames, and animation selection. Remove invented timing constants.
- Collision geometry and callback selection: per-class `+0x50` narrow-phase shape math, primary/secondary selection (`+0x198` versus `+0x150`/`+0x19c`/`+0x1a0`), masks and group rules.
- Timed effects: exact per-tick heal, mana, poison, shield, and status math, duration and strength rules, terrain-plane side effect `0x4585a8`, and poison/sickness runtime semantics `0x41ac00`.
- Bomb and spell world callbacks: fuse, radius, damage, projectiles, area targeting, scroll/wand behavior, and visual/audio side effects.
- Loot, chance, `WillBuy`, and shops: loot generation and chance scaling, `WillBuy` rules, remaining `actions.dat` columns, and shop edge behavior.
- Typed `s_ai.sav`: parse and write header, cell grid, and actor/controller records. Generate a live body from session state and restore it with equivalent snapshots. Preserve unknown tails and keep untouched original saves byte-identical.
- Camera commands, player-follow, and view state from script and session data. Keep the `eriv-arrival` capture camera choice stable unless original evidence requires a change.
- Audio/cutscene trigger fidelity: cutscene audio mix and sync, ambient/random/emitter `wsfx.dat` scheduling, attached SFX forwarding at original trigger ticks, and clean missing-device or missing-FFmpeg behavior.

**Tasks.**

1. Rank the gap list by checkpoint blast radius. Decode one subsystem at a time in Ghidra. Add findings to `ghidra/notes/ai-combat.md`, `items.md`, `save-serialization.md`, `audio-bink.md`, or new notes.
2. Implement and test pathfinding search and surface categories first. Compare routes and positions on real maps.
3. Implement controller branches, wrappers, and actor update order. Add deterministic AI scenarios for each controller.
4. Map attack timing columns and animation selection. Update combat timing tests and replay scenarios. Verify RNG call order.
5. Complete collision narrow-phase shapes and callback selection. Add unit fixtures for each class and mask case.
6. Implement timed effect math, bombs/spells, loot/`WillBuy`, and shop edges with data-driven values from `actions.dat`, `obj.dat`, and `cyber.dat` where applicable. Remove invented constants or mark a bound with evidence.
7. Type `s_ai.sav` records. Implement generation from live state and restore into the entity/AI stores. Add untouched round-trip, fresh-save validation, and mutated round-trip tests. Coordinate with P7.3.
8. Wire script camera commands and player-follow. Add replay scenarios for camera state and player movement. Rerun render checkpoints.
9. Wire audio/cutscene event logging and scheduling. Add replay tests for trigger ticks, cutscene end/skip, and missing-asset errors. Record manual audible checks.
10. Document the tick order across scripts, dialogue, AI, combat, entities, timers, and effects in the session note.

**Tests and gate.** Unit tests cover each formula, rule, and timing boundary. Replay scenarios assert positions, controller stacks, paths, attack state, HP, RNG state, flags, inventory, shop totals, quest state, camera state, and audio/cutscene trigger ticks at fixed ticks. Typed `s_ai.sav` tests prove untouched byte identity, fresh-save validity, and mutated reload equivalence. All affected visual checkpoints rerun after each fix. Gate: zero high-severity gameplay, save, or audio fidelity bugs open, and all gameplay state checkpoints pass.

**Dependencies.** P6.2 closure, P7.2 replay scenarios and harness, P7.3 content states. P7.1 consumes animation, camera, and sprite state. P7.5 runs after functional churn settles.

**Effort.** L. **Parity risk.** High. **Release risk.** High.

### P7.5 Performance, stability, and soak

**Problem.** No release-build profile exists for CPU/GPU hot paths. Startup, map load, asset caching, and menu responsiveness are not measured. Windowed robustness covers only smoke tests. There is no long-run soak, leak check, or flake audit. The parity runner and frame diff have no runtime budget.

**Deliverables.**

- Release-build profiles for CPU and GPU hot paths with recorded baseline and after numbers.
- Startup/asset-load caching for fonts, HUD pages, menu art, portraits, icons, model pages, and map transition assets at safe points, with no simulation or frame change.
- Frame pacing and present stability checks on high-refresh displays and with windowed, borderless, and fullscreen modes. The fixed 100 ms tick remains unchanged.
- Windowed robustness matrix: focus loss, alt-tab, resize, DPI and monitor change, device loss and surface recreation, texture re-upload, multi-monitor restore validation, and clean shutdown with save-on-exit.
- Long-run deterministic replay and soak coverage: multi-thousand-tick runs across maps, repeated save/load cycles, memory and handle leak checks, GPU resource release, and audio device open/close.
- Test and harness hardening: repeated default and ignored suite runs, GPU/window test isolation, flake fixes, and measured parity runner runtime. Keep default `cargo test` safe and fast.
- Recorded performance budgets and an evidence note.

**Tasks.**

1. Set up release profiling on a reference machine. Record startup to main menu, map load, per-tick simulation, present frame time, peak memory, and parity runner duration.
2. Propose budgets from the baseline. Record them in `docs/notes/performance.md`. Treat an exception as a documented decision, not a silent miss.
3. Profile hot paths. Optimize the largest measured costs first. Rerun the full parity gate after each optimization and reject any change that alters frames, RNG order, state, or save bytes.
4. Add preload/caching at safe points such as menu entry, map load, and screen open. Do not move simulation work into a render or loading path.
5. Run the windowed robustness matrix with manual and automated checks. Fix device loss, focus, resize, and monitor-restore failures.
6. Add long-run soak replays and windowed soak runs. Track memory, handles, GPU resources, and save integrity. Add a leak check to release evidence.
7. Run the default suite and ignored original-data suites multiple times. Stabilize flaky tests and document the required test-thread settings for GPU/window tests.
8. Measure and speed up `tools/parity_run.py` and `tools/frame_diff.py` without weakening checks. Keep repeated determinism runs mandatory.

**Tests and gate.** Profiles and budget table exist. Memory stays bounded across the soak. Windowed matrix passes. Repeated replays stay byte-identical. Default and original-data suites pass across repeated runs. Gate: no crash, data loss, or leak in soak and all stability blockers closed.

**Dependencies.** Starts with a baseline profile early, then runs optimization after P7.1, P7.3, and P7.4 code stabilizes. P7.6 uses the stability results.

**Effort.** M. **Parity risk.** Medium. **Release risk.** High.

### P7.6 Release engineering and distribution

**Problem.** There is no first distributable release. `scripts/build_dist.ps1` and `dist/` are being added in the working tree. The project lacks a static CRT/runtime decision, release version metadata, a first-run config and data-root wizard, robust launcher-to-engine path resolution in a dist layout, crash and error reporting, license and quickstart docs, a clean-profile smoke test, and a release checklist.

**Deliverables.**

- Working `scripts/build_dist.ps1` release pipeline that builds release binaries, includes the optional feature-gated launcher build, stages the `dist/` layout, writes version metadata and checksums, and produces a zip.
- `dist/` layout with engine binary, launcher binary, `README.md`, `QUICKSTART.md`, `LICENSE`, third-party notices, default config/example config, and version manifest. No original game data, saves, captures, or asset-bearing files.
- Static CRT/runtime decision recorded with evidence, including wgpu backend needs, winmm audio, FFmpeg external tool expectations, and binary size or deployment tradeoffs.
- Version metadata from one source of truth: Cargo version, `--version` output, config schema version, version manifest, release notes, and tag naming.
- First-run config and data-root wizard in the launcher: validate the original game root, check required files, write config to the user config path or portable path, never write into the original install by default, and offer headless equivalents.
- Launcher-to-engine path resolution for a dist layout: engine binary beside the launcher, space-safe quoting, cwd selection, streamed status and errors, and nonzero exit reporting.
- Crash and error reporting: panic/error log file, user-visible message, cleanup that preserves saves, and opt-in diagnostic export with no original assets.
- License, data policy, readme, quickstart, known limitations, release checklist, and optional GitHub release artifacts/checksums/signing notes.
- Clean-profile smoke test from the extracted zip with no Rust toolchain, dev PATH, or environment variables.

**Tasks.**

1. Finish and review `scripts/build_dist.ps1`. Make it fail on missing files, dirty version mismatch, or test/build failure. Document inputs and outputs.
2. Decide static versus dynamic CRT and runtime dependencies. Test both if needed. Record the decision and reasons.
3. Add version metadata and `--version` checks across engine, launcher, and dist manifest. Verify they match.
4. Build the first-run wizard and data-root validation in the launcher. Test valid, missing, partial, and wrong-root cases. Confirm original install hashes are unchanged.
5. Verify launcher-engine launch from an extracted dist directory, including paths with spaces, missing engine, and engine error exit codes.
6. Add crash/error logging to a user-writable path with size limits and a clear recovery message. Never log original asset bytes.
7. Write `QUICKSTART.md`, license, data policy, third-party notices, and known limitations. State that the user supplies the original Soulbringer data folder.
8. Run a clean-profile smoke test from the zip: extract, validate the game root, launch, reach the main menu, load a save, play, save, exit, reload, and confirm no original file changes. Record commands and results.
9. Complete the release checklist and document optional GitHub release artifact, checksum, and signing steps.

**Tests and gate.** `scripts/build_dist.ps1` succeeds from a clean checkout and produces the documented dist files and checksums. `--version` matches the manifest. Launcher spawns the engine from the dist layout. Clean-profile smoke test passes every step. Original install hash set is unchanged. Gate: release candidate zip and completed checklist exist.

**Dependencies.** P7.3 and P7.4 for feature-complete builds. P7.5 for stability evidence. P7.7 scope decision before final packaging. P7.8 runs the final gate on the candidate. The build pipeline can start in parallel with P7.1 and P7.2.

**Effort.** M. **Parity risk.** Low to medium. **Release risk.** High.

### P7.7 Advanced QoL and moddability (optional/stretch, off by default)

**Problem.** The first QoL batch ships in Phase 6. The remaining advanced items from `docs/notes/qol-research.md` are not implemented: upscaling filters, HD texture and font-page hooks, camera options, widescreen/FOV, gamma/colorblind, gamepad, data override folder, hot reload, localization tooling, and TTS hooks. Each item can change visuals, input, or content and must never contaminate parity. The debug console (#129) is now implemented separately as an always-compiled windowed-only developer tool with no config key or `--parity` gate and no replay events; keep it closed and do not run its commands in parity captures (`docs/notes/debug-console.md`).

**Deliverables (each optional, off by default, with a recorded parity impact and config key).**

- Present-pass upscaling: FSR1/NIS/EASU-style shader plus the existing sharp-bilinear option. Input is the 640x480 offscreen frame. `Renderer::end_frame` output stays untouched.
- HD texture and font-page upscaling hooks: sidecar override loader or RGBA atlas per page, preserving `.fnt` metrics by default or using an explicit opt-in scale. No replacement of original pages in parity mode.
- Camera options: zoom/distance, disable auto-overhead, free rotation, and smoothing. Opt-in only. Default camera, collision, click targeting, and script camera commands stay original.
- Widescreen/FOV projection: CPU x-scale from the original formula family and `Dialogue::set_widescreen` semantics. Off by default. Hit testing and world queries follow the projected view.
- Gamma, brightness, contrast, colorblind/daltonization, and high-contrast HUD/text options in the present pass or view layer.
- UI/text scaling and optional CRT/scanline filter in the present pass.
- Gamepad support with a new input backend, virtual cursor/stick mapping, action bindings, and optional prompts. No simulation timing change.
- Data override folder with layered asset loading, logged override list, and hashed override metadata in capture runs. Off and ignored in parity captures.
- Script/asset hot reload behind a development flag.
- Debug console (#129): implemented as a windowed-only developer tool over `GameSession` commands (`docs/notes/debug-console.md`). It opens in game with Backquote, is always compiled, and has no config key or `--parity` gate. It has no replay events. Commands mutate live state and the open overlay changes windowed frames, so keep it closed and do not run commands in parity captures.
- Localization tooling: `.uni` export/import helpers, runtime language reload at the main menu, and optional dialogue TTS hooks.

**Tasks.**

1. Confirm release scope with the release owner. Prefer low-risk present-pass and input items for the first release. Keep high-risk projection and HD asset work as stretch unless evidence and tests are complete.
2. Add each config key and registry metadata with default value and `parity_affecting` flag. Document the parity impact table in `docs/notes/qol-advanced.md`.
3. Implement present-pass shaders and gamma/colorblind math behind existing `PresentOptions` and the window presenter seam. Add unit and offscreen GPU tests.
4. Implement widescreen projection only on the CPU camera path. Test projection landmarks and click mapping. Verify default projection frames stay byte-identical.
5. Implement gamepad input as an action source that bypasses replay and default keyboard bindings. Test mapping without opening a real device in automated tests.
6. Implement the override layer with a deterministic root order, logging, and capture metadata hash. Test that `--parity` rejects an active override or hot reload.
7. The debug console (#129) is implemented as a windowed-only developer tool with no config or `--parity` gate. Keep it out of replay and parity captures. Implement hot reload behind an explicit development flag and exclude it from release parity defaults.
8. Add per-feature default-off tests: default config frames, snapshots, and save bytes are identical with the code compiled in. Active parity-affecting keys fail `--parity` by key name.

**Tests and gate.** Each shipped feature has a default-off test, a `--parity` rejection test where applicable, and feature-specific tests (shader math, projection, input mapping, override logging, console backend/state/window behavior). `tests/qol_parity.rs` covers the combined toggled-on case for non-parity-affecting keys. Gate: no shipped optional feature can change default frames, state, or save bytes when off, and no optional feature is required for the core release gate. Unfinished items stay documented in the backlog and out of the zip.

**Dependencies.** P7.1 for stable projection/render output. P7.4 for script camera and session state. P6.7 config and QoL framework. P7.6 for packaging decisions. Best scheduled after the core release gate or in parallel only for isolated, low-risk items.

**Effort.** M to L combined, each item S to M. **Parity risk.** Low for present-pass and gamepad. High for widescreen, HD textures, camera changes, data override, and hot reload. **Release risk.** Medium, from scope creep and guard leaks.

### P7.8 Final parity campaign, release gate, and post-release readiness

**Problem.** The release needs one final, repeatable proof that all checkpoints pass, all state checks match, all tests and audits are green, the bug log has zero open blockers, docs are current, and a clean-machine candidate passes. Post-release triage and patch steps must be ready.

**Deliverables.**

- Full checkpoint matrix green below 2% with tolerance 2. Every state checkpoint equal. Every metadata file valid with default profile and empty `parity_affecting`.
- All default tests, ignored original-data suites, tool tests, all-map audits, playthrough segments, performance checks, and soak evidence green.
- Zero open blockers in `docs/BUGS.md`. Open minor or quirk items are documented with owner, impact, and rationale.
- Clean-machine release smoke from the zip, original install hash check, and original-slot save check.
- Current docs: `README.md`, `docs/STATUS.md`, `docs/ARCHITECTURE.md`, `docs/FORMATS.md` if changed, `docs/BUGS.md`, `docs/notes/parity-report.md`, `docs/notes/stage-7-plan.md`, release notes, quickstart, license, data policy, and known limits.
- Tag/candidate checklist, release evidence archive, and post-release runbook for capture, triage, patch, and candidate rebuild.
- Optional GitHub release with zip, checksums, release notes, and signing notes when a certificate and publishing approval exist.

**Tasks.**

1. Freeze feature work for the release candidate. Run the full parity gate, all tests, all audits, and performance/soak checks.
2. Triage every failure with a `P7-BUG` entry. Fix, rerun the owning checkpoint and blast radius, then rerun the full gate.
3. Verify the bug log has zero open blockers and that every fixed or verified bug records its rerun command and result.
4. Run the clean-profile smoke test and original-file hash check on the exact candidate zip.
5. Review docs, release notes, version metadata, checksums, and license/data policy. Remove stale screenshots, paths, and machine-specific values from tracked files.
6. Complete the tag and candidate checklist. Tag the candidate. Publish optional release artifacts when approved.
7. Write the post-release runbook: how to capture a new checkpoint, open and triage a bug, patch without breaking parity, and roll a new candidate.

**Tests and gate.** Full gate exits 0. All suites and audits pass. Clean-profile smoke passes. Release checklist is complete. Gate: all Phase 7 exit criteria in section 1 are met and the candidate is tagged.

**Dependencies.** All parts. P7.7 only if selected for release.

**Effort.** M. **Parity risk.** Medium. **Release risk.** High.

## 5. Bug-log and parity workflow carried forward

### 5.1 Bug log (`docs/BUGS.md`)

Open `P6-BUG` entries stay in the log until fixed and verified. New Phase 7 bugs use `P7-BUG-<nnn>` starting at `P7-BUG-001`. Never reuse an ID. A carried P6 bug keeps its P6 ID and adds a P7 owner link. Do not renumber or close a P6 bug without its rerun evidence.

Required fields stay the same as `docs/notes/stage-6-plan.md` section 5.2: ID, title, part and area (`P7.1` to `P7.8` and system), checkpoint and scenario, severity (`blocker`, `major`, `minor`, `quirk`), expected vs actual, frame diff with region breakdown when relevant, reproduction, evidence and cause, fix commit, status (`open`, `triaged`, `fixing`, `fixed`, `verified`, `duplicate`, `wontfix-original-behavior`), and owner and dates.

Rules:

- Record every mismatch on discovery. A blocking mismatch stops progress on later checkpoints until fixed and verified.
- Move a bug to `verified` only after the owning checkpoint and every checkpoint in its blast radius rerun. Record the rerun command and result.
- A render, script, AI, combat, save, UI, or audio fix reruns its affected checkpoints and then the full checkpoint set before a part or release gate.
- Crashes and data loss in OpenSoulbringer are blockers even when the original game has the same behavior. Fix the safe path, record a `quirk` parity exception, and test it.
- `wontfix-original-behavior` is valid only with confirmed original behavior or an approved parity exception. It never covers an unfixed implementation gap.
- Missing captures, metadata, or state files fail the gate. They never count as passes or skips.
- Every parity report line has zero open bugs or a linked bug ID with status and reason.

### 5.2 Checkpoint manifest and capture layout

Keep the schema and stable IDs in `parity/checkpoints.toml`. Add checkpoints with new IDs. Update `part` ownership and notes as Phase 7 closure parts take over existing checkpoints. Each entry keeps setup, input script, seed, capture tick or cutscene frame, expected frames, comparator, `reimpl_command`, and notes.

Local layout stays unchanged:

```text
<parity-dir>/<checkpoint-id>/
  original/frame_<tick>.png
  original/state.json          # when state_comparator = "exact"
  original/notes.md
  reimpl/frame_<tick>.png
  reimpl/state.json
  diff/frame_<tick>.png
  meta.json
  bug-ids.txt
```

Use `captures/parity/` or `$OPENSOULBRINGER_PARITY_DIR`. Tracked files hold only recipes, manifests, input scripts, tools, tests, and docs. Original captures, saves, frames, diff images, and asset-bearing streams stay local and gitignored.

State comparison rules:

- Compare discrete values exactly: inventory slot order and counts, equipment, gold, flags, quest log entries, current dialogue line and choices, menu and screen state, and save fields.
- Compare positions to the precision of the original record and state that precision in the checkpoint.
- Exact float equality applies only when both sides come from deterministic binary snapshots.
- Every exact checkpoint supplies both `original/state.json` and `reimpl/state.json`.

### 5.3 Gate rules and no QoL in parity frames

Gate definition: `python tools/frame_diff.py <original.png> <reimpl.png> --threshold 2 --tolerance 2 --json`. A pixel differs when any channel differs by more than tolerance 2. A frame fails at 2% or more differing pixels (6,144 of 307,200) or on a dimension mismatch. Frames are 640x480. Do not scale, filter, crop, or average frames for comparison.

- Static and animated checkpoints use the same threshold 2% and tolerance 2. Animated checkpoints pin the exact tick or cutscene frame and freeze simulation.
- Region masks or tolerance exceptions are not a default path. An exception requires a decision record, a `quirk` bug entry, approval noted in `docs/notes/parity-report.md`, and a test. Prefer fixing the underlying render or state rule.
- Parity runs use the default profile, all `[qol]` keys at original defaults, and `--parity`. The runner rejects non-empty `parity_affecting`, non-default profiles, and non-640x480 frames.
- QoL overlays, present-pass options, widescreen projection, HD textures, overrides, and hot reload never enter parity frames. The debug console (#129) is windowed-only and has no replay events. Keep it closed during parity captures because the overlay changes frames and its commands mutate live state. Headless capture ignores present-pass options by construction, and the guard still rejects active present options.
- Repeated replay runs must be byte-identical across frames, checkpoint JSON/state JSON, and normalized `meta.json`. Normalize staging paths in metadata as `P6-BUG-007` did.
- Original capture runs follow `docs/setup/windowed-soundless.md` section 8: windowed 640x480 client, sound disabled, skip intro, crop `(8,31)-(648,511)`, record settings, and verify original file hashes before and after.
- Automated local oracle runs stage originals, run the replay twice, verify determinism, compare states, and write the report. The full gate runs locally or on a self-hosted runner with `OPENSOULBRINGER_PARITY_DIR`. Default `cargo test` stays CI-safe with synthetic gates and negative controls.

## 6. Execution plan and waves

### 6.1 Dependencies

| Part | Depends on | Main outputs consumed by others |
|---|---|---|
| P7.1 | P7.2 captures, P6.1 text/UI, P6.3 `render3d`, P7.4 animation/camera state | Frames below 2% on defined checkpoints, verified D3D7 rules, closed render bugs |
| P7.2 | P7.3 routes, P7.4 combat/save state, in-progress capture work | Staged originals, replay events, state comparators, 16+ checkpoints, green harness |
| P7.3 | P6.2 closure, P6.6 saves, P7.2 events, P7.4 typed `s_ai.sav` and rules | Full map/script audit, transitions, quests, playthrough segments, save matrix |
| P7.4 | P6.2, P7.2 harness, P7.3 content states | Fidelity fixes, typed `s_ai.sav`, camera/follow, audio/cutscene triggers, state checkpoints |
| P7.5 | P7.1, P7.3, P7.4 code stability, early baseline profile | Budgets, caching, windowed robustness, soak, flake-free suites |
| P7.6 | P7.3, P7.4 feature complete, P7.5 stability, P7.7 scope | Dist folder and zip, wizard, version, crash reporting, clean-profile smoke |
| P7.7 | P7.1 render, P7.4 camera/state, P6.7 QoL framework, P7.6 packaging | Optional off-by-default features with parity guards and tests |
| P7.8 | All parts | Final gate, bug-log signoff, docs, candidate tag, release evidence |

Shared-file coordination: P7.1 owns `src/render3d/**` and renderer sampling changes. P7.4 owns `src/session/**`, `src/ai/**`, `src/combat/**`, `src/inventory/**`, and save body typing. P7.2 owns `parity/**` and `src/app/replay_input.rs` event parsing. P7.6 owns `scripts/**`, `dist/**`, and packaging files. Keep edits to shared files in one track at a time or split by file ownership.

### 6.2 Waves

| Wave | Timing | Work | Exit check |
|---|---|---|---|
| 0: Baseline and harness | First 2 to 4 days | Record Stage 7 baseline metrics, test counts, and bug triage. Start P7.2 capture inventory, replay event work, and state schema. Start P7.1 calibration workspace on `main-menu` and `eriv-arrival`. Review in-progress `scripts/build_dist.ps1` and `dist/` with P7.6. Rank P7.4 decode gaps by checkpoint blast radius. | Baseline report is committed. Harness lists all 10 checkpoints and missing items. Calibration workspace reproduces 33.9951% and 67.7702%. Dist build gaps have a checklist. |
| 1: Render closure, captures, fidelity start, dist spike | Weeks 1 to 4 | Parallel tracks: P7.1 fixes main-menu text/background and starts HUD/`eriv` world fixes. P7.2 captures pending originals and adds menu/inventory/journal/combat replay events. P7.4 decodes pathfinding body, attack timing columns, collision narrow-phase, and typed `s_ai.sav`. P7.3 runs the all-map/all-script audit. P7.6 builds the dist layout, static CRT decision, version metadata, and first-run wizard. | `main-menu` reaches below 2% with a real replay capture. At least 12 checkpoints have staged originals. All-map audit is recorded. First dist folder builds from script. |
| 2: Integration and gate trend | Weeks 4 to 8 | P7.1 closes `eriv-arrival` world/HUD and `.spt`/`.ty7`/`.ob`/snow gaps. P7.2 completes 16+ checkpoints and exact state JSON. P7.3 runs playthrough segments, transitions, carts, doors, quests, and save matrix. P7.4 closes remaining AI, timed effects, bombs/spells, loot/shop, camera/follow, and audio/cutscene sync. P7.5 profiles baseline once churn slows. | All 16+ checkpoints staged and replay-deterministic. Both original staged checkpoints pass below 2%. Playthrough segments pass state checks. Typed `s_ai.sav` round-trip passes. |
| 3: Hardening, release candidate, optional QoL | Weeks 8 to 11 | P7.5 performance work, caching, windowed robustness, soak, and flake audit. P7.6 clean-profile smoke and release docs. P7.7 optional low-risk features only if the core gate is green and budget remains. P7.8 full parity campaign, bug-log burn-down, docs, release notes, candidate tag. | Full gate and all suites green. Zero open blockers. Clean-profile smoke passes. Candidate zip and checklist ready. Optional features default-off or deferred. |
| 4: Post-release readiness | After candidate | Publish optional GitHub release artifacts. Write the post-release runbook. Keep the capture and parity workflow ready for patch candidates. | Release evidence archived. Runbook and rollback/backup steps recorded. |

### 6.3 Recommended first wave

Start Wave 0 immediately, then run four parallel tracks in Wave 1:

1. **P7.1 render calibration first.** The 33.9951% menu and 67.7702% `eriv-arrival` failures are the main gate blockers and the longest unknown. Assign dedicated time to D3D7 sampling/modulation/RGB565 recovery and `.ty7` player assembly.
2. **P7.2 capture campaign and replay events.** Missing originals and missing menu/inventory/journal/combat events block every later state and frame checkpoint. Capture work can proceed alongside P7.1 without waiting for render fixes.
3. **P7.4 fidelity decode in parallel.** Pathfinding search, attack timing columns, collision narrow-phase, and `s_ai.sav` typing are independent research tracks. Record evidence and scenario tests before changing shared session code.
4. **P7.6 distribution spike and P7.3 audit.** The release build script and clean-profile path can progress early. The all-map/all-script audit exposes content gaps before they become release surprises.

Single-worker order: Wave 0, P7.2 capture/event groundwork, P7.1 menu then `eriv` world/HUD, P7.4 pathfinding/attack/save typing, P7.3 content and saves, P7.1 remaining checkpoints with P7.2 captures, P7.4 residual audio/camera/shop, P7.5 hardening, P7.6 dist, P7.8 release gate. P7.7 moves last or stays in the backlog if time is tight.

### 6.4 Milestones

- M0: Stage 7 baseline recorded and harness inventory complete.
- M1: `main-menu` and `eriv-arrival` pass below 2% with byte-identical repeated captures.
- M2: At least 16 checkpoints have staged originals, metadata, state files where exact, and deterministic replay.
- M3: All 50 NWOBJ maps and 69 scripts audit green. Playthrough segments and save matrix green.
- M4: Gameplay state checkpoints pass. Typed `s_ai.sav` generates and restores. Zero high-severity fidelity bugs.
- M5: Performance budgets, windowed robustness, soak, and flake audit green.
- M6: Release candidate zip passes clean-profile smoke and full parity gate.
- M7: Candidate tagged and post-release runbook complete.

### 6.5 Suggested time budget

| Part | Effort | Share of Phase 7 time | Notes |
|---|---|---|---|
| P7.1 | L | 24% | Largest share because render parity blocks the gate |
| P7.2 | M | 12% | Capture campaign, replay events, state comparators |
| P7.3 | L | 12% | All-map/script audits, transitions, quests, saves, playthroughs |
| P7.4 | L | 18% | AI, pathfinding, combat timing, collision, items, `s_ai.sav`, camera, audio |
| P7.5 | M | 9% | Profiling, caching, windowed robustness, soak, flakes |
| P7.6 | M | 11% | Build script, dist layout, wizard, version, crash reporting, smoke |
| P7.7 | M-L | 6% | Optional and stretch, after core gate or in slack time |
| P7.8 | M | 8% | Full campaign, bug burn-down, docs, release gate |
| Total | | 100% | |

For two to four parallel agents, plan 10 to 14 calendar weeks and about 35 to 50 agent-weeks. A single agent should expect 14 to 20 weeks. Cut P7.7 first if the schedule slips. Then trim optional extra checkpoints beyond the required coverage while keeping the 2% gate, the 16-checkpoint matrix, state comparisons, and original-save compatibility. Never loosen tolerance, add masks, or skip missing captures to meet a date.

## 7. Issue drafts

These drafts are self-contained for `gh issue create`. Create the parent first, then create each child issue and link it as a sub-issue of the parent. Replace `#<future parent>` with the created parent issue number. Apply the `ready-for-agent` label where the project uses it.

### Parent: `[P7] Phase 7: Parity closure, release, and polish`

````markdown
## Problem Statement

Phase 6 built a playable prototype, the parity harness, the first QoL batch, and the `render3d` scene, but the game is not distributable yet. Both staged checkpoints fail the 2% frame gate: `main-menu` is 33.9951% and `eriv-arrival` is 67.7702%. Eight manifest checkpoints lack original captures, and the replay parser cannot drive menus, inventory, journal, shop, or combat captures. Some gameplay fidelity gaps remain in AI, pathfinding, attack timing, collision, item effects, bombs/spells, loot, shops, timed ticks, typed `s_ai.sav`, camera follow, and audio/cutscene sync. There is no release pipeline evidence, clean-profile smoke test, performance budget, or soak run. Optional advanced QoL features are not implemented.

## Solution

Run a dedicated Phase 7 stage with eight parts: P7.1 render parity closure, P7.2 original capture campaign and parity suite completion, P7.3 full-game content and playthrough parity, P7.4 remaining gameplay/save/audio fidelity closure, P7.5 performance/stability/soak, P7.6 release engineering and distribution, P7.7 optional advanced QoL and modding hooks, and P7.8 the final parity campaign and release gate.

The deliverable is the first distributable OpenSoulbringer release. At least 16 defined checkpoints pass the 2% frame gate with tolerance 2 and exact gameplay state checks. All 50 NWOBJ maps and 69 scripts audit clean. Original saves stay compatible. The release zip passes a clean-profile smoke test. Optional features ship off by default or stay in the backlog. The plan lives in `docs/notes/stage-7-plan.md`.

## User Stories

1. As a player, I want the first release to run the original game loop from a clean install, so that I can play without a dev environment.
2. As a player, I want menus, HUD, world, dialogue, combat, inventory, journal, shops, and cutscenes to match the original within the 2% frame gate, so that the game looks and feels faithful.
3. As a player, I want AI, pathfinding, combat, items, shops, quests, and timers to match original behavior, so that gameplay is reliable.
4. As a player, I want original saves to load and my progress to survive save and reload safely, so that I do not lose state.
5. As a player, I want a first-run wizard, clear errors, and crash recovery, so that setup and failures are understandable.
6. As a player, I want optional advanced features off by default, so that the default experience stays original.
7. As a tester, I want a complete checkpoint matrix with original captures, state checks, deterministic replay, and a bug log, so that parity is measurable.
8. As a developer, I want evidence-based fixes and clear ownership, so that changes do not stack hidden drift.
9. As a maintainer, I want performance budgets, soak runs, reproducible dist builds, and a release checklist, so that a candidate is auditable.
10. As a maintainer, I want no hard-coded content, no original files modified, and no game data in the release zip, so that the project stays clean and lawful.

## Implementation Decisions

- Phase 7 has eight parts: P7.1 render closure, P7.2 capture campaign and harness, P7.3 full-game content and playthrough parity, P7.4 fidelity closure, P7.5 performance and stability, P7.6 release engineering, P7.7 optional advanced QoL, and P7.8 final gate.
- The frame gate stays `tools/frame_diff.py --threshold 2 --tolerance 2` at 640x480. A checkpoint passes below 2% differing pixels (fewer than 6,144 of 307,200). Region masks require a decision record, a `quirk` bug, and approval.
- Default settings match the original game. All QoL keys live in `[qol]`, default off, and active parity-affecting keys fail `--parity` by name. QoL never enters parity frames, simulation, or save bytes.
- State comparisons use exact equality for discrete values (inventory, equipment, flags, quest log, dialogue/menu state, save fields) and documented precision for positions.
- Every mismatch is recorded in `docs/BUGS.md`. New Phase 7 bugs use `P7-BUG-nnn`. A bug is verified only after its checkpoint and blast-radius checkpoints rerun.
- Original captures, saves, and assets stay local under `captures/` or `OPENSOULBRINGER_PARITY_DIR`. The release zip ships no game data. Original install files stay read-only.
- Simulation stays deterministic on fixed ticks with seeded RNG. Replay captures are byte-identical across repeated runs. Present-pass and optional features cannot change `Renderer::end_frame` output.
- Release builds come from `scripts/build_dist.ps1` into `dist/` and a zip with version metadata, checksums, docs, license, third-party notices, and default config. A clean-profile smoke test gates the candidate.

## Testing Decisions

- A good test drives the `opensoulbringer` binary, replay and capture modes, launcher headless or GUI flows, or public library seams. It asserts frames, state JSON, save bytes, exit codes, event logs, and config results.
- The full parity gate runs over the manifest with local originals and fails on any missing, nondeterministic, dimension-wrong, metadata-invalid, state-mismatched, or over-2% checkpoint.
- The all-map and all-script audit runs through the real `GameSession` host with `SOULBRINGER_GAME_DIR` set. Playthrough segment replays compare state against original observations.
- Save tests cover all local original slots, byte-identical untouched round-trip, mutated reload equivalence with typed `s_ai.sav`, corrupt inputs, atomic writes, and backups.
- Performance and soak tests record budgets and check memory, handles, determinism, and repeated replay stability. Windowed smoke checks cover focus loss, alt-tab, resize, device loss, and multi-monitor.
- Build and release tests run `scripts/build_dist.ps1` and the clean-profile smoke from the extracted zip, then confirm original install hashes are unchanged.
- Ignored original-data suites run with `SOULBRINGER_GAME_DIR` and form part of release evidence.

## Out of Scope

- New gameplay, maps, quests, items, balance changes, or dialogue.
- A visual or audio remaster, new cutscenes, or bundled game data.
- Online services, multiplayer, or a storefront or installer suite.
- Changing the 2% gate, relaxing tolerance, or hiding mismatches behind masks.
- Publishing original captures, saves, or assets.
- Making optional QoL features part of the default experience.

## Further Notes

- Phase 7 follows Phase 6 (#38) and depends on Phases 0 through 6. Child issues: P7.1 to P7.8.
- Full plan, exit criteria, baseline, and waves: `docs/notes/stage-7-plan.md`.
- References: `docs/STATUS.md`, `docs/BUGS.md`, `docs/notes/parity-report.md`, `docs/notes/parity-harness.md`, `docs/notes/qol-research.md`, `docs/setup/windowed-soundless.md`, and `parity/checkpoints.toml`.
````

### Sub-issue: `[P7.1] Reach render parity below 2% on defined checkpoints`

````markdown
## Problem Statement

The `render3d` pipeline draws terrain, objects, sprites, snow, and HUD, but both staged checkpoints fail the 2% frame gate. `main-menu` is 33.9951% and `eriv-arrival` is 67.7702% (world 70.96%, HUD right 51.61%, bottom bar 67.43%). Residuals remain in D3D7 sampling, modulation, and RGB565 output, camera sub-pixel texel flips, `.ob` shading/order/UV, the `Brigand1` player placeholder, `.spt` types 1..8 fallback, snow RNG/alpha, HUD gold-border/fill colour variants, glyph height, compass, weapon sword, orbs, enemy bar, and cursor. The main-menu capture is still an interim example.

## Solution

Decode the remaining D3D7 and draw-path behavior with Ghidra and calibrated frame diffs, then fix the renderer until every defined checkpoint is below 2% at tolerance 2. Use region breakdowns and hypothesis tests, not checkpoint-specific branches or pixel masks. Verify each reached adapter behavior against the original evidence. Close the open render bugs in `docs/BUGS.md`.

The deliverable is green frame parity on `main-menu`, `eriv-arrival`, and every new render checkpoint, with byte-identical repeated captures and zero open render blockers.

## User Stories

1. As a player, I want the main menu to match the original text, background, borders, and buttons, so that the first screen looks right.
2. As a player, I want terrain, road, snow, house, trees, crates, and characters to match the original, so that the world is faithful.
3. As a player, I want the HUD panels, fills, labels, compass, weapon box, orbs, and cursor to match, so that the interface is correct.
4. As a player, I want character sprites to use the original `.ty7` profiles and poses, so that the player and NPCs look right.
5. As a player, I want special terrain shapes and objects to render from original data, so that other maps and camera angles work.
6. As a player, I want snow and lighting to match the original, so that weather and shading stay faithful.
7. As a tester, I want each checkpoint measured by the 2% gate with region breakdowns, so that progress is objective.
8. As a developer, I want D3D7 sampling, modulation, quantization, and ordering rules from evidence, so that fixes generalize across maps.
9. As a maintainer, I want no hard-coded pixels or map-specific branches, so that the renderer stays a clean reimplementation.
10. As a maintainer, I want repeated captures to be byte-identical, so that the gate does not flake.

## Implementation Decisions

- The frame gate stays `tools/frame_diff.py --threshold 2 --tolerance 2` at 640x480. A frame passes only below 2% differing pixels (fewer than 6,144 of 307,200).
- Region masks and tolerance exceptions are not a default path. An exception needs a decision record, a `quirk` bug entry, and approval in the parity report.
- Decode remaining code and record findings in `docs/notes/render-parity.md`, `docs/notes/d3d7-adapter.md`, or a wave-4 note before changing renderer code. Cover object shade `0x0041e028`, order-table ties, `.ty7` part assembly, `.spt` types 1..8 from `0x004fb4fc`, `CueSnow`, HUD bucket-2/bucket-4 draws, and D3D7 filter/modulation/RGB565 state.
- Fix `main-menu` text colour and geometry, then background/button art. Fix `eriv-arrival` world and HUD in area-share order.
- Keep the calibrated `--camera capture` pose stable for `eriv-arrival` while P7.4 adds camera commands. Verify it after fidelity changes.
- All art and data come from original files through existing loaders. Do not store captured pixels, per-checkpoint overrides, or reference images in tracked files.
- Close `P6-BUG-001`, `004`, `005`, `006`, `008`, `009`, `010`, `011`, and `012` only after their checkpoint and blast-radius reruns pass.

## Testing Decisions

- A good test renders public checkpoints through the headless renderer or binary replay and compares 640x480 frames with `frame_diff.py`. It does not assert private draw-list internals.
- Each fix reruns the owning checkpoint and records the before/after diff percentage and region breakdown.
- `python tools/parity_run.py --parity-dir captures/parity --only main-menu,eriv-arrival --run-replay --verify-determinism --write-diff --json` must exit 0.
- Existing `render3d`, `d3d7`, `renderer`, and `text` suites stay green. Negative controls still fail.
- `.spt` types 1..8 tests check projected geometry and heights on the default camera. `.ty7` tests check profile assembly, palette, and pose. Snow tests check the decoded RNG/state. D3D7 tests check reached sampling, modulation, and RGB565 rules.
- Ignored original-data tests run with `SOULBRINGER_GAME_DIR`. Prior art: `tests/render3d.rs`, `tests/render3d_real_data.rs`, `tests/text_real_data.rs`, and `tests/d3d7.rs`.

## Out of Scope

- Gameplay rules, AI, combat, and camera command semantics. P7.4 owns them.
- Present-pass upscaling, widescreen/FOV, HD textures, or QoL visual filters. P7.7 owns them.
- New visual effects or art not in the original game.
- Relaxing the gate or masking regions to pass.
- Rebuilding capture infrastructure beyond what the render diagnostics need. P7.2 owns captures.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`. P7.1 is the largest gate part and starts first.
- Depends on P7.2 for a real menu replay capture and new checkpoint originals, and on P7.4 for exact animation and camera state input.
- Evidence sources: `docs/notes/render-parity.md`, `docs/notes/render3d-wave3.md`, `docs/notes/main-menu-parity.md`, `docs/notes/d3d7-adapter.md`, `docs/BUGS.md`, and `ghidra/notes/renderer-dll.md`, `text-ui.md`, and `world-load.md`.
````

### Sub-issue: `[P7.2] Complete the original capture campaign and parity suite`

````markdown
## Problem Statement

Only 2 of 10 manifest checkpoints have staged local original frames, and both fail the frame gate. Eight checkpoints lack original captures: `dialogue-ferryman`, `hud-static`, `inventory-open`, `options-menu`, `journal-open`, `combat-basic`, `save-roundtrip`, and `tpalace-preview`. The replay parser supports only a small set of events and cannot drive menu, inventory, journal, shop, or combat captures. Menu checkpoints still use an interim example frame. Exact state JSON files are not staged for exact checkpoints.

## Solution

Run a capture campaign with the verified windowed/soundless recipe and stage original frames locally with metadata and state files. Extend replay input and menu-mode capture so every checkpoint runs through the binary deterministically. Add menu, inventory, journal, shop, combat, save, quest, transition, and cutscene checkpoints until the manifest has at least 16 checkpoints with no missing originals or state files. Automate the local oracle run: validate captures and hashes, run replay twice, verify determinism, compare state, and write the parity report.

The deliverable is a complete, locally staged checkpoint matrix with zero missing artifacts and deterministic replay for every checkpoint.

## User Stories

1. As a tester, I want an original 640x480 capture for every defined checkpoint, so that the frame gate can evaluate every scenario.
2. As a tester, I want deterministic replay input for menus, inventory, journal, shop, combat, and save screens, so that captures do not need manual input.
3. As a tester, I want menu-mode capture, so that the main menu and options frames come from the real binary.
4. As a tester, I want exact state JSON for state checkpoints, so that discrete game state is compared objectively.
5. As a tester, I want original and reimplementation frames stored outside tracked files, so that copyright and assets stay safe.
6. As a developer, I want a single command to stage and verify the local oracle, so that reruns are fast and repeatable.
7. As a developer, I want capture metadata to record recipe, crop, install flavor, save, tick, and settings, so that captures are reproducible.
8. As a developer, I want repeated replay runs to be byte-identical across frames, state, and metadata, so that the gate is stable.
9. As a maintainer, I want at least 16 checkpoints across all major categories, so that coverage is credible.
10. As a maintainer, I want `P6-BUG-002` and `P6-BUG-007` fully verified, so that old harness gaps close with evidence.

## Implementation Decisions

- Original captures follow `docs/setup/windowed-soundless.md` section 8: windowed 640x480 client, sound disabled, skip intro, 640x480 client crop `(8,31)-(648,511)`, no scaling, filtering, or averaging.
- Record install hashes before and after capture. Reject wrong dimensions. Keep captures under `captures/parity/` or `$OPENSOULBRINGER_PARITY_DIR`. Never commit original captures, saves, or diff images.
- Existing checkpoint IDs stay stable. Add new checkpoint IDs for shop, transition, quest, cutscene, another world area, and save/reload variants.
- Extend `src/app/replay_input.rs` and `src/app/replay.rs` with deterministic action events for menu and screen navigation, slot load/save, options, inventory, journal, shop, and combat attacks. Invalid events fail clearly.
- Add menu-mode capture through the replay/binary path so menu and options checkpoints use the real draw path with default profile and `--parity`.
- Exact checkpoints require `original/state.json` and `reimpl/state.json`. Discrete values compare exactly. Position precision is recorded per checkpoint.
- Replay metadata normalizes staging paths so repeated runs are byte-identical, following `P6-BUG-007`.
- The runner fails on any missing capture, metadata, input script, or state file. There is no skip or allow-missing flag for the gate.

## Testing Decisions

- A good test runs `tools/parity_run.py`, the binary replay/capture path, or parser tests for replay input. It asserts staged artifacts, exit codes, determinism, and state equality.
- `python tools/parity_run.py --list` must show zero missing originals, metadata, or state files for the full manifest.
- `--run-replay --verify-determinism` must pass for every replay-enabled checkpoint.
- Negative tests still fail on missing captures, wrong dimensions, active QoL options, non-default profiles, state mismatch, and nondeterministic output.
- `tools/test_parity_run.py` and `tools/test_frame_diff.py` cover new events, comparator cases, and metadata rules.
- The local oracle run is tested on a temporary parity directory and leaves the original install unchanged. Prior art: `docs/notes/parity-harness.md`, `tools/parity_run.py`, and `tests/replay_cli.rs`.

## Out of Scope

- Fixing frame or state mismatches. P7.1 and P7.4 own the fixes.
- Publishing original captures, saves, or game art.
- CI infrastructure that stores original assets.
- Relaxing gate thresholds or tolerances.
- Changing the core checkpoint schema beyond additive fields and comparators.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on P7.3 for travel, shop, and quest routes and on P7.4 for combat and save state semantics. Capture staging can run in parallel with P7.1 and P7.6.
- References: `docs/notes/parity-harness.md`, `docs/notes/parity-report.md`, `docs/setup/windowed-soundless.md`, `parity/checkpoints.toml`, and `parity/inputs/`.
````

### Sub-issue: `[P7.3] Verify full-game content and playthrough parity`

````markdown
## Problem Statement

Current validation focuses on `eriv`, `tpalace`, script closure, and selected save files. It does not prove that all 50 NWOBJ maps and 69 scripts run cleanly through the real host, that map transitions, doors, carts, quests, shops, and saves work across maps, or that original save slots load in the real flow. There are no scripted end-to-end playthrough segments with original-vs-reimplementation state comparison.

## Solution

Build an all-map and all-script audit through the real `GameSession` host. Add transition, door, cart, quest, journal, and shop coverage. Verify save compatibility across all local original slots and generated saves. Run scripted playthrough segments from `eriv` arrival to dialogue, travel, combat, shop, save, and reload, plus `tpalace` and door/cart/quest segments. Compare state to original observations and log every mismatch in `docs/BUGS.md`.

The deliverable is a full content coverage matrix with zero setup errors, zero unsupported commands, working transitions and quests, and compatible saves across original and generated data.

## User Stories

1. As a player, I want every original map to load and play, so that I can visit the whole game.
2. As a player, I want map transitions, teleporters, doors, and carts to work, so that travel behaves like the original.
3. As a player, I want quests, the quest log, and journal updates to work across maps, so that progression is tracked.
4. As a player, I want shops, items, and gold to work in real play, so that trading and inventory stay consistent.
5. As a player, I want original save slots to load and my saves to reload cleanly at any checkpoint, so that progress is safe.
6. As a tester, I want an all-map and all-script audit, so that content gaps appear before release.
7. As a tester, I want scripted playthrough segments with state comparisons, so that multi-system behavior is verified.
8. As a developer, I want missing assets reported with typed errors, so that optional and required files are distinguished.
9. As a maintainer, I want zero open content, transition, quest, or save blockers, so that release coverage is defensible.
10. As a maintainer, I want original files untouched by save tests, so that the local oracle install stays intact.

## Implementation Decisions

- The audit loads every map through `GameSession` with `SOULBRINGER_GAME_DIR`, runs setup and VIG polling, loads entities and objects, and snapshots the result. It reports zero setup errors, zero unsupported commands, and zero panics.
- Map transitions use the original path: teleporters, `LASTTELE`, level load, `EnteringMap`, and `TempSetup`. Door state and interpolation follow `src/save` and world data.
- Quest state comes from typed `QUESTLOG` entries. Journal views stay snapshot-only.
- Save tests use temporary copies of the save root. Untouched original saves must rewrite byte-identically. Fresh engine saves must validate and reload. Mutated saves must reload equivalent, including a generated `s_ai.sav` from P7.4.
- Playthrough segments are replay-driven and deterministic. Discrete state compares exactly. Positions use documented precision per checkpoint.
- Save compatibility covers original menu slots `0..4`, auto slot `-1`, temp slot `-2`, and quicksave slot `-3`. Quicksave never overwrites original slots or `save.dat` rows.
- No hard-coded map names, quest text, prices, or coordinates in tests. Use original data through existing modules.

## Testing Decisions

- A good test runs `GameSession` public APIs, an audit CLI or ignored test, the replay binary, or save helpers with temp copies. It does not assert private struct fields.
- All-map/all-script audit passes with zero errors and zero unsupported commands.
- Playthrough segments run twice and produce byte-identical state and frames. State comparisons pass at start, transition, combat, shop, save, and reload points.
- Save matrix tests cover corrupt, truncated, missing, empty, and valid slots, atomic writes, backups, and quicksave isolation.
- Asset audit tests report every missing or optional asset with a typed error and no panic.
- Ignored original-data tests run with `SOULBRINGER_GAME_DIR`. Prior art: `tests/session_real_data.rs`, `tests/session_closure_real_data.rs`, `tests/save_original_data.rs`, `tests/save_hardening_original_data.rs`, `tests/world_real_data.rs`, and `tests/inventory_real_data.rs`.

## Out of Scope

- Implementing new AI, combat, or item formulas. P7.4 owns them.
- New content, quests, maps, or balance changes.
- Publishing original saves or data.
- Building the release zip. P7.6 owns it.
- Redesigning menu art or screen layouts. P7.1 and P7.6 own visual issues.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on P7.2 replay events and checkpoints and on P7.4 typed `s_ai.sav`, camera/follow, and gameplay rules.
- References: `docs/notes/world-implementation.md`, `docs/notes/save-implementation.md`, `docs/notes/script-closure.md`, `docs/FORMATS.md`, and `docs/BUGS.md`.
````

### Sub-issue: `[P7.4] Close remaining gameplay, save, and audio fidelity`

````markdown
## Problem Statement

Documented approximations remain in AI, pathfinding, combat timing, collision, item effects, bombs/spells, shops, timed effects, save body typing, camera control, and audio/cutscene triggers. Exact AI controller branches and the original grid search are not complete, the fallback A* remains in use, attack timing columns are not mapped, collision narrow-phase callback selection is open, timed handler math and bomb/spell callbacks are approximate, loot/`WillBuy` edges remain open, `s_ai.sav` is still an opaque wrapper with no typed body or live generation, camera commands and player-follow are not wired, and cutscene audio mixing/sync and `wsfx.dat` scheduling are open.

## Solution

Decode and implement the remaining behaviors with Ghidra and original data evidence. Rank gaps by checkpoint blast radius. Start with pathfinding search, attack timing columns, collision narrow-phase, and `s_ai.sav` typing. Then close controller branches, timed math, bombs/spells, loot/`WillBuy`/shops, camera/follow, and audio/cutscene trigger fidelity. Add deterministic scenario tests and rerun affected visual and state checkpoints after each fix.

The deliverable is gameplay, save, and audio behavior that matches original checkpoints with zero high-severity fidelity bugs open.

## User Stories

1. As a player, I want enemies and NPCs to follow original controller decisions and routes, so that movement and behavior feel right.
2. As a player, I want attack windup, active, recovery, cooldowns, and animations to match action data, so that combat timing is faithful.
3. As a player, I want hits, collisions, and callback selection to match, so that melee and spells resolve correctly.
4. As a player, I want potions, timed effects, poisons, bombs, scrolls, wands, and statuses to match original math, so that items work correctly.
5. As a player, I want loot, chance, shop prices, and `WillBuy` behavior to match, so that economy and drops are faithful.
6. As a player, I want my AI and controller state saved and restored through typed `s_ai.sav` data, so that reloads behave like the original.
7. As a player, I want script camera commands and player-follow to work, so that viewpoints change on schedule.
8. As a player, I want cutscene audio and ambient/attached sound effects at original trigger points, so that presentation is complete.
9. As a tester, I want deterministic scenario replays and fixed-tick state snapshots, so that each fix stays verified.
10. As a maintainer, I want every formula and rule recorded with evidence, so that no guessed constant remains.

## Implementation Decisions

- Every decoded rule cites original EXE/DLL addresses, data, or notes in `ghidra/notes/` and `docs/notes/`. Remove invented constants or bound them with evidence.
- Pathfinding uses decoded `0x10062030`/`0x10060980` search and `0x1001b1b0` queries with `.tyy`/`.tyz` semantics and surface categories 0..9. Keep fallback A* only where proven.
- Attack timing maps `actions.dat` tokens 5 and 15..20 and cinfo floats to windup, active, recovery, cooldown, capture frames, and animation selection. RNG call order stays original.
- Collision implements per-class `+0x50` narrow-phase shapes and primary/secondary callback selection. Masks and group rules stay as verified.
- Timed effects, bombs, spells, loot, `WillBuy`, and shops read original data fields. No hard-coded item IDs or scenario values.
- `s_ai.sav` typing parses and writes header, grid, and actor/controller records. Unknown tails are preserved. Untouched saves stay byte-identical. Fresh saves generate a valid body and reload equivalent. Coordinate with P7.3.
- Camera commands and player-follow read script and session state. Keep the `eriv-arrival` capture camera stable unless original evidence requires a change. Rerun render checkpoints after each change.
- Audio and cutscene triggers are logged with tick, source, asset, and result. Cutscene audio sync and skip behavior follow original rules. Missing devices or FFmpeg return clear errors and do not crash.
- Tick order across scripts, dialogue, AI, combat, entities, timers, and effects is documented in the session note.

## Testing Decisions

- A good test calls public AI, combat, inventory, dialogue, save, session, or audio seams with deterministic fixtures, or runs a replay scenario. It does not assert private memory layouts.
- Unit tests cover each decoded formula, controller branch, path rule, timing column, collision shape, timed tick, shop edge, and save record.
- Replay tests assert positions, controller stacks, paths, attack state, HP, RNG state, flags, inventory, shop totals, quest state, camera state, audio/cutscene trigger ticks, and save bytes at fixed ticks.
- `s_ai.sav` tests cover untouched byte-identical round-trip, fresh generation and validation, mutated reload equivalence, and unknown-tail preservation.
- Affected visual checkpoints rerun after fixes that change entity placement, animation, camera, or HUD state.
- Ignored original-data tests run with `SOULBRINGER_GAME_DIR`. Prior art: `tests/ai_engine.rs`, `tests/ai_nav.rs`, `tests/ai_collision.rs`, `tests/combat_attack_timing.rs`, `tests/session_item_effects.rs`, `tests/session_fidelity.rs`, `tests/save_hardening_original_data.rs`, and `tests/audio_real_data.rs`.

## Out of Scope

- New gameplay, items, quests, balance changes, or content.
- Script command dispatch closure. P6.2 owns the matrix.
- Rendering pipeline parity fixes. P7.1 owns them.
- Performance optimization that changes simulation order. P7.5 owns performance.
- Optional QoL gameplay options or combat overlays.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on P6.2 closure, P7.2 replay scenarios, and P7.3 content states. P7.1 consumes animation, camera, and sprite state.
- Evidence sources: `docs/notes/gameplay-fidelity.md`, `docs/notes/gameplay-fidelity-wave1.md`, `docs/notes/save-implementation.md`, `docs/notes/audio-implementation.md`, `ghidra/notes/ai-combat.md`, `items.md`, `save-serialization.md`, and `audio-bink.md`.
````

### Sub-issue: `[P7.5] Profile, harden stability, and run soak tests`

````markdown
## Problem Statement

No release-build profile exists for CPU or GPU hot paths. Startup, map load, menu responsiveness, and asset caching are not measured. Windowed robustness has only smoke coverage for focus, resize, alt-tab, device loss, and multi-monitor. Long-run replay and windowed soak runs, leak checks, and repeated-run flake audits are missing. The parity tools have no runtime budget.

## Solution

Record release-build profiles and budgets first. Optimize measured hot paths and add safe startup/asset caching without changing simulation or frames. Verify frame pacing on high-refresh displays. Run windowed robustness checks and long deterministic replays and soak runs while tracking memory, handles, GPU resources, and save integrity. Stabilize tests and speed up the parity harness without weakening checks.

The deliverable is measured performance within recorded budgets, a stable windowed and headless path, zero leaks or data loss in soak, and flake-free repeated suites.

## User Stories

1. As a player, I want the game to start quickly and open menus and maps without long pauses, so that play feels responsive.
2. As a player, I want smooth frame pacing at the fixed simulation tick, so that play speed matches the original.
3. As a player, I want alt-tab, focus loss, resize, monitor changes, and device loss to recover cleanly, so that I do not crash or lose input.
4. As a player, I want long sessions to stay stable without leaks or slowdowns, so that I can play for hours.
5. As a player, I want saves to stay intact if a crash or focus change occurs, so that progress is safe.
6. As a tester, I want performance budgets and profile evidence, so that regressions are visible.
7. As a tester, I want repeated deterministic replays and soak runs, so that flakiness and leaks fail the gate.
8. As a tester, I want a faster parity runner, so that full campaigns finish in reasonable time.
9. As a developer, I want optimizations rejected when they change frames, state, RNG, or saves, so that speed never costs parity.
10. As a maintainer, I want stable suites and documented test settings, so that local runs are trustworthy.

## Implementation Decisions

- Profile release builds on a reference machine before optimizing. Record startup to menu, map load, simulation tick, present frame time, peak memory, and parity runner time.
- Propose budgets from the baseline and record them in `docs/notes/performance.md`. Document any exception with reason.
- Add startup and asset caching at safe points only. Do not move simulation work into loading or render paths. Do not change tick order or RNG.
- Keep the fixed 100 ms tick and present modes. Verify high-refresh and windowed, borderless, and fullscreen behavior.
- Windowed robustness covers focus loss, alt-tab, resize, DPI/monitor change, device loss, surface recreation, texture re-upload, multi-monitor window restore, and clean shutdown with save-on-exit.
- Soak tests cover multi-thousand-tick replays across maps, repeated save/load cycles, memory and handle growth, GPU resource release, and audio device open/close.
- Repeated default and ignored suites run with documented thread settings for GPU and window tests. Fix flakes rather than skipping the test.
- Optimize parity tools only without weakening validation, determinism checks, or error handling.

## Testing Decisions

- A good test measures the binary, renderer, session, or tools through public or binary seams. Performance tests compare before and after numbers on the same machine.
- Profile and budget results are recorded in docs with commands and hardware notes.
- Soak tests assert bounded memory and handles, stable frames or state at pinned ticks, and byte-identical repeated replay output.
- Windowed smoke records cover focus, resize, alt-tab, device loss, multi-monitor, and save-on-exit.
- The full parity gate reruns after every optimization and must stay green. Default and ignored suites pass repeated runs.
- Prior art: `tests/app_window.rs`, `tests/renderer_extensions.rs`, `tests/replay_cli.rs`, and `docs/notes/build-speed.md`.

## Out of Scope

- New features, gameplay changes, or visual changes.
- Optimizing before measuring.
- Removing determinism, parity, or windowed smoke coverage to make tests faster.
- CI infrastructure or paid services.
- Rewriting the renderer or simulation architecture.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Starts with a baseline profile early, then optimizes after P7.1, P7.3, and P7.4 code settles.
- Depends on P7.1, P7.3, and P7.4. P7.6 uses the stability evidence. P7.8 reruns soak and benchmarks on the candidate.
- References: `docs/notes/build-speed.md`, `docs/notes/qol-research.md`, `docs/notes/ui-screens.md`, and `docs/notes/parity-harness.md`.
````

### Sub-issue: `[P7.6] Build release engineering and distribution`

````markdown
## Problem Statement

The project has no distributable release. `scripts/build_dist.ps1` and `dist/` are being added in the working tree, but the static CRT/runtime decision, version metadata, first-run config and data-root wizard, dist path resolution, crash and error reporting, license and quickstart docs, release checklist, and clean-profile smoke test are not complete. A user on a clean profile cannot yet install or run a packaged build with confidence.

## Solution

Finish the release pipeline and distribution layout. Build a reproducible `dist/` folder and zip with the engine, launcher, version metadata, checksums, readme, quickstart, license, third-party notices, and default config. Record the static CRT and runtime decision. Add first-run config/data-root setup, dist-safe launcher-to-engine path resolution, and local crash/error reporting. Write the release checklist and run a clean-profile smoke test from the zip without a Rust toolchain or environment variables.

The deliverable is a reproducible release candidate zip that runs from a clean Windows profile, preserves original files, and passes smoke checks.

## User Stories

1. As a player, I want to download and extract a zip, point the launcher at my original Soulbringer folder, and play, so that setup is simple.
2. As a player, I want the launcher and engine to resolve paths correctly in a dist folder, so that spaces and missing files give clear errors.
3. As a player, I want a first-run wizard and readable docs, so that I know what data the game needs.
4. As a player, I want crashes and errors logged with a clear message, so that I can recover and report issues.
5. As a player, I want my original game files left untouched, so that the install stays safe.
6. As a tester, I want reproducible dist builds with checksums, so that the candidate can be verified.
7. As a tester, I want a clean-profile smoke test from the zip, so that release assumptions are proven.
8. As a developer, I want a recorded static CRT/runtime decision, so that dependencies are understood.
9. As a maintainer, I want version metadata from one source and release notes, so that releases are traceable.
10. As a maintainer, I want no original game data in the zip, so that the distribution respects data policy.

## Implementation Decisions

- `scripts/build_dist.ps1` builds release binaries, stages `dist/`, writes version metadata and checksums, and creates the zip. It fails on missing files, version mismatch, or failed build/test.
- The dist layout includes the engine, optional feature-gated launcher, `README.md`, `QUICKSTART.md`, `LICENSE`, third-party notices, default or example config, and version manifest. No game data, saves, captures, or asset streams.
- Decide static versus dynamic CRT and runtime dependencies with evidence. Record the choice and tradeoffs, including wgpu, winmm, and FFmpeg external tool handling.
- One version source feeds Cargo version, `--version`, config schema version, manifest, release notes, and tag naming.
- The first-run wizard validates the game root, checks required files, writes config to the user or portable path, and never writes into the original install by default.
- The launcher resolves the engine binary beside itself in a dist layout, handles spaces and quoting, sets cwd, and streams status and nonzero exits.
- Crash/error reporting writes a size-limited local log, shows a clear message, preserves saves, and exports diagnostics only on request with no original assets.
- Save writes stay atomic and backed up. Original install hash checks run during smoke tests.
- Release docs state that the user supplies the original Soulbringer data folder.

## Testing Decisions

- A good test runs `scripts/build_dist.ps1`, the extracted launcher and engine on a clean profile or temp `APPDATA`, and checks files, versions, checksums, exit codes, and file hashes.
- Build tests verify required dist files, checksum correctness, version agreement, and absence of game data or stray machine paths.
- Wizard tests cover valid, missing, partial, and wrong roots and different config locations without touching the original install.
- Smoke tests run from the extracted zip: validate root, launch, reach main menu, load a save, play, save, exit, reload, and confirm original install hashes are unchanged.
- Crash reporting tests verify log creation, size limits, safe cleanup, and no asset bytes in logs.
- Prior art: `tests/launcher_cli.rs`, `tests/config_root.rs`, and `tools/README.md`.

## Out of Scope

- Store packaging, auto-updaters, or code-signing certificate purchase.
- Bundling original game data or FFmpeg binaries unless a later license and size decision approves it.
- New engine features or gameplay changes.
- Advanced QoL features. P7.7 owns them.
- Changing default config or parity behavior.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on P7.3 and P7.4 for feature-complete builds and on P7.5 for stability evidence. P7.7 scope is decided before final packaging. P7.8 runs the final gate on the candidate.
- References: `README.md`, `docs/STATUS.md`, `docs/setup/windowed-soundless.md`, `docs/notes/launcher-implementation.md`, and `docs/notes/qol-implementation.md`.
````

### Sub-issue: `[P7.7] Add optional advanced QoL and modding hooks (off by default)`

````markdown
## Problem Statement

Phase 6 shipped the first opt-in QoL batch. The remaining advanced items from `docs/notes/qol-research.md` are not implemented: present-pass upscaling (FSR1/NIS), HD texture and font-page upscaling hooks, camera options, widescreen/FOV projection, gamma and colorblind filters, gamepad support, data override folders, script and asset hot reload, localization tooling, and TTS hooks. Each item can change visuals, input, or content, so it must stay optional and default-off to protect the 2% gate. The debug console (#129) is implemented separately as an always-compiled windowed-only developer tool with no config key or `--parity` gate and no replay events. Keep it closed and do not run its commands in parity captures.

## Solution

Implement selected advanced items behind config keys that default to original behavior. Keep visual filters in the present pass and keep `Renderer::end_frame` unchanged. Keep camera, widescreen, override, and hot reload behavior opt-in and rejected by `--parity` when active. The already implemented debug console has no config key or `--parity` gate, so keep it closed and do not run its commands in parity captures. Add per-feature default-off tests and document the parity impact. Ship only complete, tested items and leave the rest in the backlog.

The deliverable is a documented set of optional advanced features with parity guards, zero default-behavior change, and no release dependency on optional scope.

## User Stories

1. As a player, I want optional high-quality upscaling on modern displays, so that the 640x480 canvas looks better in a window.
2. As a player, I want optional gamma, colorblind, and contrast settings, so that I can see the game comfortably.
3. As a player, I want a gamepad option, so that I can play from a couch or handheld.
4. As a player, I want optional camera and widescreen choices, so that I can adjust the view without changing original defaults.
5. As a player, I want optional HD texture and font-page hooks, so that I can use custom art packs.
6. As a player, I want runtime language selection and localization tools, so that text and voice are easier to use.
7. As a modder, I want a data override folder with clear override logging, so that I can test changes safely.
8. As a developer, I want a windowed debug console and opt-in hot reload, so that testing is faster.
9. As a tester, I want every optional feature off by default and rejected by `--parity` when parity-affecting, so that parity captures stay clean.
10. As a maintainer, I want unfinished optional work left out of the release, so that core quality stays the priority.

## Implementation Decisions

- All advanced keys live in config with a default value, `parity_affecting` flag, and documented parity impact in `docs/notes/qol-advanced.md`.
- Present-pass filters (upscaling, sharpening, gamma, colorblind, CRT) run only in `WindowPresenter`. `Renderer::end_frame`, replay frames, and checkpoints never read them.
- FSR1/NIS or EASU-style upscaling takes the 640x480 offscreen texture as input. It does not change the render target size or UI canvas.
- HD texture and font-page hooks load sidecar overrides and preserve `.fnt` metrics by default. An explicit opt-in scale is separate. Original pages stay untouched in parity mode.
- Camera options and widescreen/FOV change the CPU projection or camera state only when enabled. Hit testing and world queries follow the projected view. Default camera and script commands stay original.
- Gamepad support uses a separate input backend that maps to actions and never changes simulation timing. Replay bypasses physical devices.
- Data override folders use a deterministic root order, log every override, and hash override state into capture metadata. The override layer is off in parity captures and `--parity` rejects it when active.
- The debug console (#129) is windowed-only and never part of replay or parity flows. Keep it closed and do not run its commands during parity captures. Hot reload remains development-gated, absent or disabled in release parity runs, and never enabled by default.
- Unfinished items stay out of the release zip and are listed in the backlog.

## Testing Decisions

- A good test uses config, launcher, renderer, input, or binary seams with synthetic fixtures. It never requires original assets or a real gamepad in default tests.
- Each shipped feature has a default-off test that proves frames, snapshots, and save bytes are identical with the code compiled in.
- Each parity-affecting key has a `--parity` rejection test naming the key. Non-parity-affecting keys pass the guard and still cannot change default frames.
- Present-pass tests cover shader math and offscreen GPU blits. Widescreen tests cover projection landmarks and click mapping. Input tests cover gamepad action mapping without a device.
- Override tests cover root order, logging, metadata hashing, and guard rejection. Console tests cover backend commands, console input/state, overlay rendering, and window routing. Hot reload tests cover release gating.
- Prior art: `tests/qol.rs`, `tests/qol_parity.rs`, `tests/renderer_extensions.rs`, and `tests/app_settings.rs`.

## Out of Scope

- Making any optional feature the default.
- Changing balance, simulation rules, quest text, or original assets.
- Physical container auto-sort, new HUD layout, or hold-to-move input.
- Shipping unfinished optional features or adding release blockers from this part.
- Bundling third-party art or fonts that are not already licensed.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on P7.1 for stable render output, P7.4 for camera and session state, P6.7 QoL framework, and P7.6 packaging. Schedule after the core release gate unless an item is low risk and has full tests.
- References: `docs/notes/qol-research.md`, `docs/notes/qol-batch.md`, `docs/notes/qol-implementation.md`, and `docs/notes/stage-7-plan.md`.
````

### Sub-issue: `[P7.8] Run the final parity campaign, release gate, and post-release readiness`

````markdown
## Problem Statement

The release needs one final repeatable proof that all checkpoints pass, all state checks match, all tests and audits are green, the bug log has zero open blockers, docs are current, and a clean-machine candidate passes. There is no frozen candidate, final parity report, tag checklist, or post-release triage runbook yet.

## Solution

Freeze the release candidate. Run the full parity gate, all default and ignored original-data suites, all-map and playthrough audits, performance and soak checks, and the clean-profile release smoke from the exact zip. Triage failures with `P7-BUG` entries, fix and rerun the blast radius, and confirm zero open blockers. Finish docs, release notes, checksum checks, tag and candidate checklist, optional GitHub release artifacts, and the post-release runbook.

The deliverable is a tagged release candidate with complete evidence and all Phase 7 exit criteria met.

## User Stories

1. As a player, I want a tagged, verified release that passes all parity and smoke checks, so that I can trust the download.
2. As a maintainer, I want zero open blockers and a complete parity report, so that release readiness is auditable.
3. As a maintainer, I want all tests, audits, soak runs, and clean-profile smoke recorded for the exact candidate zip, so that evidence matches the artifact.
4. As a tester, I want one command and one report for the full checkpoint matrix, so that regressions are easy to spot.
5. As a developer, I want every fix linked to rerun evidence, so that the bug log stays trustworthy.
6. As a developer, I want a post-release runbook for capture, triage, patch, and candidate rebuild, so that future fixes stay controlled.
7. As a reviewer, I want updated README, status, architecture, parity report, release notes, quickstart, and known limits, so that docs match the release.
8. As a maintainer, I want optional GitHub release artifacts and signing notes when approved, so that publishing is repeatable.
9. As a player, I want known limits and data policy stated clearly, so that I know what the release needs and does not include.
10. As a maintainer, I want original install hashes unchanged and no game data in the zip, so that release evidence stays clean.

## Implementation Decisions

- The final gate is `python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json`. It must exit 0 across every checkpoint.
- All state comparators pass. Metadata shows default profile and empty `parity_affecting`. Every replay checkpoint reports deterministic repeated runs.
- Full default tests, ignored original-data suites with `SOULBRINGER_GAME_DIR`, tool tests, all-map audits, playthrough segments, benchmarks, and soak checks pass on the candidate tree.
- `docs/BUGS.md` has zero open blockers. Fixed and verified bugs record rerun commands and results. Minor and quirk items list owner, impact, and rationale.
- The clean-profile smoke runs on the exact candidate zip and checks original install hashes afterward.
- Version metadata, checksums, release notes, tag name, and dist manifest agree.
- Docs are updated before tagging: `README.md`, `docs/STATUS.md`, `docs/ARCHITECTURE.md`, `docs/BUGS.md`, `docs/notes/parity-report.md`, release notes, quickstart, license, data policy, and known limits.
- Optional P7.7 scope is frozen before the candidate. Deferred items stay out of the zip and in the backlog.
- The post-release runbook covers capture, bug triage, patch verification, and candidate rebuild without weakening the gate.

## Testing Decisions

- A good test runs the final gate command, all suites, audits, and clean-profile smoke on the candidate artifact. It asserts exit codes, report contents, checksums, and unchanged original hashes.
- The full checkpoint matrix passes below 2% at tolerance 2 with deterministic replay. Negative controls still fail.
- Every exact state checkpoint passes. Save compatibility tests pass for original slots and generated saves.
- The clean-profile smoke passes from the extracted zip: validate root, launch, main menu, load, play, save, exit, reload, original files unchanged.
- Release checklist and evidence archive are complete and reviewed. Prior art: `docs/notes/parity-report.md`, `docs/notes/parity-harness.md`, and `tools/parity_run.py`.

## Out of Scope

- New features, content, balance changes, or optional work after freeze.
- Relaxing the 2% gate, masking regions, or skipping missing captures.
- Publishing original captures, saves, or assets.
- Paid signing certificates or storefront setup.
- Rewriting the release engineering pipeline during the final gate.

## Further Notes

Part of #<future parent>.

- Full plan: `docs/notes/stage-7-plan.md`.
- Depends on all parts: P7.1 render closure, P7.2 capture suite, P7.3 content and playthrough parity, P7.4 fidelity closure, P7.5 performance and stability, P7.6 release engineering, and P7.7 optional scope decision.
- References: `docs/BUGS.md`, `docs/notes/parity-report.md`, `docs/STATUS.md`, `README.md`, and `docs/notes/stage-7-plan.md`.
````

## 8. Risks and open questions

### 8.1 Risks

| Risk | Impact | Likelihood | Mitigation |
|---|---|---:|---|
| Render residuals are tied to the original D3D7 rasterizer/filter phase and RGB565 surface path and resist simple fixes. | Release gate slips. | High | Decode D3D7 state and conversion rules in Ghidra. Calibrate against original crops with hypothesis tests. Isolate main-menu and HUD colour paths. Keep region masks only as an approved exception. Do not hard-code pixels. |
| Original capture campaign depends on manual windowed/soundless runs and can vary by machine or settings. | Captures are unrepeatable or originals are modified. | Medium | Follow `docs/setup/windowed-soundless.md` section 8. Hash the install before and after. Record crop, settings, save, and route in `meta.json`. Spot-check repeated captures. Keep originals local and gitignored. |
| Original captures are static screen grabs without a simulation tick clock. | Tick alignment is approximate and state may drift. | Medium | Pin capture by observable state and input script. Document tick approximation in the manifest and parity report. Compare state at matching snapshots. Do not mask mismatches. |
| Full fidelity decode (AI, pathfinding, collision, timing, `s_ai.sav`) is larger than the estimate. | Schedule slip and incomplete state parity. | Medium to high | Rank by checkpoint blast radius. Parallelize independent research tracks with subagents. Fix the highest-impact gaps first. Keep fallback behavior only with documented proof. |
| Typed `s_ai.sav` generation or restore breaks original save compatibility. | Data loss or byte mismatch on original saves. | Medium | Keep untouched byte-identical round-trip as a hard gate. Preserve unknown tails. Add fresh-save validation and mutated round-trip tests. Test every local original slot on a temporary copy. |
| Camera commands, player-follow, or gameplay fixes change entity placement and regress render checkpoints. | 2% frame gate regresses. | Medium to high | Keep the calibrated capture pose stable for `eriv-arrival`. Rerun affected visual checkpoints after each fidelity change. Record blast radius for each bug. |
| Performance work changes simulation order, RNG, or render output. | Parity gate or save bytes drift. | Medium | Profile first. Keep optimizations local to caching, allocation, or batching. Reject any change that alters frames, RNG state, checkpoints, or save bytes. Rerun the full gate. |
| Release build behaves differently from dev build due to CRT, runtime, paths, or FFmpeg absence. | Clean-machine smoke fails or a shipped binary differs from tested code. | Medium | Run parity, click-through, and soak checks on the release binary. Record the CRT/runtime decision. Test from the extracted zip on a clean profile. |
| Phase 7.7 optional scope leaks into defaults or consumes gate time. | Parity contamination or release delay. | Medium | Keep every option off by default. Add registry parity flags and `--parity` rejection tests. Schedule optional work after the core gate. Cut P7.7 first when time is tight. |
| Test or harness flakiness hides real failures or slows campaigns. | False green or false red results. | Medium | Repeat runs. Isolate GPU and window tests with documented thread settings. Keep determinism checks mandatory. Add time budgets without weakening checks. |
| Local-only CI and machine-specific paths reduce portability. | Broken builds or gate runs on another machine. | Low to medium | Keep default tests CI-safe. Use `SOULBRINGER_GAME_DIR` and temp directories. Normalize paths in metadata. Document local oracle steps. Optionally add a self-hosted CI job for default tests and synthetic gate. |
| Copyright or data-policy mistake in the release zip. | Legal issue or takedown. | Low | Ship no game data, captures, saves, or FFmpeg unless approved. Include license, third-party notices, and data policy. Check the zip manifest in the build test. |

### 8.2 Open questions

1. **What exact D3D7/RGB565 path produces the main-menu and HUD ±1-step colour variants?** The answer decides whether P7.1 needs a small renderer state change or a broader conversion model. Resolve by decoding the DLL/EXE state and testing candidate models against original crops.
2. **Is the `eriv-arrival` capture camera reproducible from original save and script camera state at the dialogue exit?** Until evidence shows it, keep `--camera capture` for that checkpoint and keep camera commands in P7.4 separate from the calibrated pose.
3. **How many checkpoints must the final release matrix contain?** The plan sets a minimum of 16 across all major categories. Approve any lower count explicitly or keep the requirement.
4. **Which distribution channel and signing options apply?** Define whether the first release is a local or GitHub zip, whether code signing exists, and whether FFmpeg is an external prerequisite. Do not bundle tools or assets without a license decision.
5. **What are the concrete performance budgets?** Set numbers on the reference machine during the P7.5 baseline. Record hardware, build profile, and measurement method.
6. **Which P7.7 features are in the first release?** Prefer low-risk present-pass and input items after the core gate. Keep widescreen, HD textures, camera changes, hot reload, and data override as stretch unless fully tested and approved.
7. **How is audio/cutscene sync accepted?** Use replay trigger ticks plus manual audible checks. The original device mixing path may not be fully observable on modern hardware, so record the evidence limits.
8. **Will any parity exception use a region mask?** The default answer is no. Any exception needs a written decision, a `quirk` bug entry, and approval in `docs/notes/parity-report.md`.
9. **Should a self-hosted CI job run the default suite and synthetic gate?** It is optional for release, but it reduces local-only risk. The original-capture gate stays local or self-hosted because captures cannot be committed.
10. **What is the post-release support window for new captures or patches?** Define it in the runbook so future fixes use the same manifest, bug log, and rerun rules.
