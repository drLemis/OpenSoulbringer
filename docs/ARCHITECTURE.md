# OpenSoulbringer Architecture

Status: Phases 0 through 3 are complete. Later phases update this document as decisions become concrete.

## Purpose

OpenSoulbringer is a clean-room Rust reimplementation of the Soulbringer engine. It loads the original `data/` folder unmodified and reproduces the original game's behavior and visual output on modern Windows.

## Module map

| Module | Responsibility | Owning stage |
|---|---|---|
| `data` | Parsers and summary readers for `.s`, `.b16`, `NWOBJ.DAT`, `s_main.sav`, `lang.dat`, and `.bk` metadata | Phase 1 |
| `script` | Tokenizer, parser, syntax tree, `ScriptVM`, command handlers, VM host contract, validation | Phase 2 |
| `renderer` | `Renderer` contract, `wgpu` backend, texture upload, virtual UI canvas, headless frame capture | Phase 3 |
| `world` | Map model from `NWOBJ.DAT`: rooms, tiles, heights, placed objects, world queries | Phase 4.1 |
| `entity` | Entity state, spawn, update, despawn, stable identity, snapshots | Phase 4.2 |
| `ai` | Original AI state machine and script-driven goals and permissions | Phase 4.3 |
| `combat` | Original timing, attack resolution, damage, cooldowns, death, rewards | Phase 4.4 |
| `inventory` | Items, containers, equipment, drops, script item operations | Phase 4.5 |
| `dialogue` | Dialogue data, conversation trees, conditions, effects, view state | Phase 4.6 |
| `save` | `s_main.sav` serialization and game-state loading | Phase 4.7 |

The package has a library target that exposes these modules and a binary target named `opensoulbringer`. The binary owns argument handling, startup, the main loop, and process exit. Integration tests use the binary seam and the library seams.

## Dependency direction

- Game systems use contracts instead of renderer internals.
- The renderer draws world and UI state and contains no game rules.
- Data parsers do not depend on gameplay modules.
- The script VM calls game-facing operations through a host contract. A recording mock host serves Phase 2 tests. `GameSession` implements the real host in Phase 4.
- `GameSession` owns the world, entity store, VM, tick counter, and random number generator. The renderer consumes snapshots and does not own simulation state.
- The simulation advances in deterministic ticks. Inputs and random seeds replay the same run.

## Test seams

| Seam | Stage | What it proves |
|---|---|---|
| `opensoulbringer` binary with replay and checkpoints | Meta, Phase 5 | The assembled game works end to end |
| `opensoulbringer inspect` | Phase 1 | Parsers read original formats and report stable summaries |
| `ScriptVM` public API with recording host | Phase 2 | Scripts parse and execute with original command semantics |
| `Renderer` contract with headless frame target | Phase 3 | Draw streams reproduce original frames within the pixel threshold |
| `GameSession` headless API | Phase 4 | Gameplay systems behave correctly through deterministic ticks and snapshots |

Tests assert observable behavior through these seams. They do not call private helpers or assert internal memory layout.

## Current state

Phase 0 provides the compiling package, domain module placeholders, documentation, reference summaries, original-game launch notes, and command-line smoke tests.

Phase 1 provides the validated `data` readers for `.s` scripts, `.b16` textures, `NWOBJ.DAT`, `s_main.sav`, localization data, and Bink metadata. The `opensoulbringer inspect` command checks all 767 supported files in the retail game root with 0 failures. The format reference is `docs/FORMATS.md`, and the script language reference is `docs/SCRIPT_LANG.md`.

Phase 2 provides the `.s` parser and AST, the script VM with a host contract and recording mock host, VM-owned state flags, control-flow execution, `RunS`/`TryToRunS`/`RunSetup` handling, and the command registry from the Ghidra dispatch map. All 267 corpus action commands have direct handler tests, and the ignored all-scripts validation executes 1,093 blocks with 0 unknown commands. See `docs/notes/vm-implementation.md`, `ghidra/notes/vm-dispatch.md`, and `ghidra/notes/vm-runtime.md`.

Phase 3 provides the `D3d7Lib.dll` export analysis (all 76 cdecl exports mapped to verified D3D7 behavior and engine operations), the `wgpu` renderer with D3D12 default and Vulkan selectable, a headless RGBA frame target with PNG capture, `.b16` texture upload through `data::b16`, the 640x480 virtual UI canvas, clipping, straight-alpha blending, depth-tested world draws, a windowed winit output path, and a Python frame-diff tool. The synthetic 640x480 scene matches an independent CPU reference with 0 differing pixels at tolerance 2 and passes the 2% parity gate. The gameplay modules are still placeholders. See `docs/RENDERER_API.md`, `docs/notes/renderer-implementation.md`, `docs/notes/renderer-validation.md`, and `ghidra/notes/renderer-dll.md`.
