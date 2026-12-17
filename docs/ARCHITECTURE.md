# OpenSoulbringer Architecture

Status: Phases 0 through 4 are complete. Phase 5 is mostly complete (playable loop, replay, launcher, audio/cutscene backend, text/UI). Phase 6 is in progress (script closure, save hardening, QoL batch, UI screens, render3d parity work, parity harness). The 2% frame-parity gate is not yet met; see `docs/STATUS.md` for current measurements and gaps.

## Purpose

OpenSoulbringer is a clean-room Rust reimplementation of the Soulbringer engine. It loads the original `data/` folder unmodified and reproduces the original game's behavior and visual output on modern Windows.

## Module map

| Module | Responsibility | Owning stage |
|---|---|---|
| `data` | Parsers and summary readers for `.s`, `.b16`, `NWOBJ.DAT`, `s_main.sav`, `lang.dat`, `.bk` metadata, and related containers | Phase 1 |
| `script` | Tokenizer, parser, syntax tree, `ScriptVM`, command handlers, VM host contract, validation | Phase 2 |
| `renderer` | `Renderer` contract, `wgpu` backend, texture upload, virtual UI canvas, present pass, headless frame capture | Phase 3 |
| `world` | Map model from `NWOBJ.DAT`/`.hed`/`.map`: rooms, tiles, heights, placed objects, world queries, terrain/surface data | Phase 4.1 |
| `entity` | Entity state, spawn, update, despawn, stable identity, snapshots, save records | Phase 4.2 |
| `ai` | Original AI state machine, controller stack, navigation, pathfind readers, script-driven goals and permissions | Phase 4.3 |
| `combat` | Original timing, attack resolution, damage, cooldowns, death, rewards, combat script handlers | Phase 4.4 |
| `inventory` | Items, containers, equipment, shops, drops, item effects, `actions.dat`, script item operations | Phase 4.5 |
| `dialogue` | Dialogue data, conversation trees, conditions, effects, voice parts, profiles, view state | Phase 4.6 |
| `save` | `s_main.sav`/`s_script.sav`/`s_ai.sav`/`save.dat` serialization, validation, atomic writes, backups, quicksave | Phase 4.7 |
| `session` | `GameSession`: binds world, entities, AI, combat, inventory, dialogue, scripts, and saves into one deterministic simulation | Phase 4.8 |
| `text` | `.fnt` parsing, glyph pages, localization, text layout, main menu/HUD/dialogue views, 640x480 UI screen draw helpers | Phase 5.1 / 6.1 |
| `audio` | `flags.dat`/`wavs.dat`/`wsfx.dat` tables, WAV parsing, playback engine, mixer/winmm backend, script sound commands, cutscene player and FFmpeg decode | Phase 5.3 / 6.5 |
| `d3d7` | `D3d7Renderer`: engine-level adapter mirroring the `D3d7Lib.dll` export contract (buckets, order table, state, texture slots) over `Renderer`; no C ABI | Phase 5 |
| `config` | Shared TOML settings schema, defaults, profiles, precedence, validation, root checks, option registry, effective snapshot, `--set`, parity-affecting detection | Phase 5.4 |
| `launcher` | Launcher core, recent roots/profiles, engine command builder, launch metadata, shared CLI, optional `eframe`/`egui` GUI behind the `launcher` feature | Phase 5.4 / 6.7 |
| `app` | Engine CLI (`play`/`replay`), startup, fixed-tick windowed loop, headless play/replay, input mapping, screen stack, terrain view, intro/cutscene presentation, audio runtime | Phase 5.1 / 6 |
| `render3d` | Oblique camera/projection, level page containers, terrain mesh/shading, `.ob` objects, `.ty7` sprites, snow, HUD/cursor composition, RGB565 output | Phase 6 (P6.3) |

The package has a library target that exposes these modules plus two binary targets: `opensoulbringer` (engine CLI, `inspect`, `play`, `replay`) and `opensoulbringer-launcher` (headless by default, GUI with `--features launcher`). `app` owns process startup and exit; `GameSession` owns simulation state. Integration tests use the binary seams and the public library seams.

## Phase ownership

| Phase | Modules | Status |
|---|---|---|
| Phase 0 | Scaffold, docs, reference summaries, launch notes | Complete |
| Phase 1 | `data`, `inspect` | Complete |
| Phase 2 | `script` | Complete |
| Phase 3 | `renderer` | Complete |
| Phase 4 | `world`, `entity`, `ai`, `combat`, `inventory`, `dialogue`, `save`, `session` | Complete |
| Phase 5 | `app`, `text`, `d3d7`, `audio`, `config`, `launcher` | Mostly complete |
| Phase 6 | `render3d`; extensions to `app`, `text`, `audio`, `save`, `config`, `launcher`, `session`, parity tools | In progress |

## Dependency direction

- `app` owns the loop: startup, config resolution, fixed-tick advancing, windowed and headless output, replay orchestration, input, screens, and process exit. It calls `GameSession` for simulation and consumes draw snapshots; it does not own game rules.
- `GameSession` owns the simulation: world, entity store, AI, combat, inventory, dialogue, VM/host, tick counter, deterministic RNG, audio events, quest/meta state, and save conversion. Game systems use contracts and read-only snapshots instead of renderer internals.
- `renderer` draws primitives, textures, and frames and contains no game rules. `render3d` builds the world scene (camera, terrain, objects, sprites, snow, HUD/cursor) from read-only session/world snapshots and draws through `renderer`; `text` lays out fonts, localized text, menus, HUD/dialogue, and UI screens and draws through `renderer`. Neither mutates simulation state.
- `d3d7` maps the original `D3d7Lib.dll` contract onto `renderer` (state IDs, buckets, order table, texture slots, frame lifecycle). It has no simulation state or game rules.
- `config` is shared by the launcher and the engine. The launcher edits/validates config and builds the engine command; the engine resolves config precedence and applies `render`, `display`, `audio`, `save`, `language`, and `[qol]` settings. `--parity` rejects active parity-affecting options before data load or GPU init.
- `audio` owns tables, playback state, mixer/backend, cutscene decode, and script sound handlers. The windowed app owns the real `AudioRuntime` and forwards session audio events; headless play, replay, and default tests use `NullSoundBackend` and open no device. Intro cutscene presentation is app-owned and uses the audio module's cutscene player.
- Data parsers do not depend on gameplay modules.
- The script VM calls game-facing operations through a host contract. A recording mock host serves Phase 2 tests; `SessionScriptHost` implements the real host in `GameSession`.
- The simulation advances in deterministic ticks. Inputs and random seeds replay the same run.

## Test seams

| Seam | Stage | What it proves |
|---|---|---|
| `opensoulbringer` CLI: `play --headless`, `replay`, checkpoint JSON, frames, `meta.json` | Phase 5.1 / 6 | The assembled game loop works end to end, is deterministic, and writes saves and capture artifacts |
| `opensoulbringer inspect` | Phase 1 | Parsers read original formats and report stable summaries |
| `ScriptVM` public API with recording host | Phase 2 | Scripts parse and execute with original command semantics |
| `Renderer` contract with headless frame target | Phase 3 | Draw streams reproduce reference frames within the pixel threshold |
| `GameSession` headless API | Phase 4 | Gameplay systems behave correctly through deterministic ticks and snapshots |
| `config` API and `opensoulbringer-launcher` headless binary (`--print-command`, `--validate-root`, `--screenshot-exit`) | Phase 5.4 / 6.7 | Config precedence/schema/parity guard, root validation, engine command generation, launcher CLI contract, and optional GUI screenshots |
| `render3d`, `text`, and UI screen headless APIs; `text_demo`, `ui_screens_demo`, `render3d_scene`, `render3d_terrain` examples | Phase 5 / 6 | Deterministic 640x480 menu/screen/HUD/world frames and full-scene composition without a window |
| `d3d7::D3d7Renderer` public API | Phase 5 | Original DLL export contract state, bucket, order-table, and texture behavior over `Renderer` |
| `audio` mixer/backend/cutscene public API | Phase 5.3 / 6.5 | Headless playback state, mixer math, script sound events, cutscene decode and skip behavior |
| `tools/parity_run.py` with `parity/checkpoints.toml` and `tools/frame_diff.py` | Phase 6 (P6.8) | Checkpoint manifest, metadata/dimension/profile guards, gate evaluation, replay staging, and determinism checks |

Tests assert observable behavior through these seams. They do not call private helpers or assert internal memory layout.

## Current state

Phase 0 provides the compiling package, documentation, reference summaries, original-game launch notes, and command-line smoke tests.

Phase 1 provides the validated `data` readers for `.s` scripts, `.b16` textures, `NWOBJ.DAT`, `s_main.sav`, localization data, and Bink metadata. The `opensoulbringer inspect` command checks all 767 supported files in the retail game root with 0 failures. The format reference is `docs/FORMATS.md`, and the script language reference is `docs/SCRIPT_LANG.md`.

Phase 2 provides the `.s` parser and AST, the script VM with a host contract and recording mock host, VM-owned state flags, control-flow execution, `RunS`/`TryToRunS`/`RunSetup` handling, and the command registry from the Ghidra dispatch map. All 267 corpus action commands have direct handler tests, and the ignored all-scripts validation executes 1,093 blocks with 0 unknown commands. See `docs/notes/vm-implementation.md`, `ghidra/notes/vm-dispatch.md`, and `ghidra/notes/vm-runtime.md`.

Phase 3 provides the `D3d7Lib.dll` export analysis (all 76 cdecl exports mapped to verified D3D7 behavior and engine operations), the `wgpu` renderer with D3D12 default and Vulkan selectable, a headless RGBA frame target with PNG capture, `.b16` texture upload through `data::b16`, the 640x480 virtual UI canvas, clipping, straight-alpha blending, depth-tested world draws, a windowed winit output path, and a Python frame-diff tool. The synthetic 640x480 scene matches an independent CPU reference with 0 differing pixels at tolerance 2 and passes the 2% parity gate. See `docs/RENDERER_API.md`, `docs/notes/renderer-implementation.md`, `docs/notes/renderer-validation.md`, and `ghidra/notes/renderer-dll.md`.

Phase 4 provides the world/map loader, entity store, AI engine with controllers/navigation/pathfind readers, combat damage/attack state, inventory/equipment/shops, dialogue state machine and profiles, save parsing/writing, and the `GameSession` integration that binds them with the script VM on deterministic ticks. Untouched original saves round-trip byte-identically (`save-1`). See `docs/notes/world-implementation.md`, `docs/notes/entity-implementation.md`, `docs/notes/ai-implementation.md`, `docs/notes/combat-implementation.md`, `docs/notes/inventory-implementation.md`, `docs/notes/dialogue-implementation.md`, `docs/notes/save-implementation.md`, and `docs/notes/session-implementation.md`.

Phase 5 provides the engine CLI and playable loop (`play`, `replay`, `inspect`), deterministic headless replay with checkpoints/frames/meta, the windowed `winit`/`wgpu` loop with main menu/HUD/dialogue, the `.fnt`/localization text layer, the `D3d7Renderer` adapter, the audio tables/WAV/cutscene module, and the shared config plus headless and feature-gated GUI launcher. See `docs/notes/game-loop-implementation.md`, `docs/notes/text-implementation.md`, `docs/notes/d3d7-adapter.md`, `docs/notes/audio-implementation.md`, and `docs/notes/launcher-implementation.md`.

Phase 6 is in progress. Implemented so far: script command/predicate closure with zero unsupported normal-play commands (12 zero-use engine-only names still return explicit errors) and zero all-map setup errors; hardened saves with atomic writes, rolling backups, validation, empty-slot guards, and quicksave; the first opt-in QoL batch (all options off by default); windowed load/save/options/inventory/journal/pause/credits/message screens; render3d waves 1-3 (oblique camera/projection, level page containers, terrain, `.ob` objects, `.ty7` sprite path, snow, HUD/cursor, RGB565 output) wired into windowed play and replay; real winmm mixer backend and intro cutscene video presentation; gameplay fidelity waves 0-1 (update order, combat relation/damage, EP/XP, shop pricing, `actions.dat`, timed item effects, attack timing, AI collision); and the parity harness (`tools/parity_run.py`, `parity/checkpoints.toml`, `docs/BUGS.md`, `docs/notes/parity-report.md`). The parity campaign is not passing; known gaps and metrics are in `docs/STATUS.md`.
