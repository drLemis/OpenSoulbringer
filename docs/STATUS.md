# Status

Last updated: 2026-12-17. This is the dashboard for a returning reader. Detailed evidence lives in the linked notes; the owning notes are authoritative when numbers evolve.

## Summary

OpenSoulbringer is a clean-room Rust reimplementation of Soulbringer. Phases 0-4 are complete. Phase 5 is mostly complete and Phase 6 is in progress. Today you can validate a data root with the headless launcher, open the optional launcher GUI, inspect the original data files, run windowed or headless play with load/save, menus, inventory/journal/pause screens, text/UI and audio/cutscene output, run deterministic headless replay with checkpoints and frames, and evaluate the parity runner. The engine renders the oblique `eriv` scene (terrain, objects, sprites, snow, HUD) through `render3d`, but the full 2% frame-parity gate is not met yet.

## Feature matrix

Status values: **implemented** means the area works and has passing default-test coverage; **partial** means core behavior works but documented fidelity or parity gaps remain.

| Area | Status | Evidence |
|---|---|---|
| Data formats (`.s`, `.b16`, `NWOBJ.DAT`, saves, `lang.dat`, `.bk`, maps, `actions.dat`) | Implemented | `docs/FORMATS.md`, `docs/notes/world-implementation.md`, `docs/notes/inventory-implementation.md`, `docs/notes/gameplay-fidelity-wave1.md` |
| Scripts / VM | Implemented (closure) | `docs/notes/script-closure.md`, `docs/notes/script-closure-implementation.md`, `docs/notes/script-closure-p1.md`, `docs/notes/vm-implementation.md`; 267/267 corpus action commands routed, zero all-map setup errors, 12 zero-use engine-only commands still explicit rejects |
| World / maps | Implemented | `docs/notes/world-implementation.md`, `docs/notes/map-format.md`, `ghidra/notes/world-load.md` |
| Entities | Implemented | `docs/notes/entity-implementation.md`, `docs/notes/gameplay-fidelity.md` |
| AI | Partial | `docs/notes/ai-implementation.md`, `docs/notes/gameplay-fidelity.md`, `docs/notes/gameplay-fidelity-wave1.md`; original grid search, exact controller branches, surface rules, and pathfinding body remain open |
| Combat | Partial | `docs/notes/combat-implementation.md`, `docs/notes/gameplay-fidelity.md`, `docs/notes/gameplay-fidelity-wave1.md`; action timing column mapping, narrow-phase collision, death animation tail remain open |
| Inventory / equipment | Partial | `docs/notes/inventory-implementation.md`, `docs/notes/gameplay-fidelity.md`, `docs/notes/gameplay-fidelity-wave1.md`; exact timed-formula math, bomb/spell world callbacks, and loot/shop edges remain open |
| Dialogue | Implemented with fidelity gaps | `docs/notes/dialogue-implementation.md`, `docs/notes/gameplay-fidelity.md` |
| Saves and hardening | Partial | `docs/notes/save-implementation.md`, `docs/notes/save.md`, `docs/notes/session-implementation.md`, `docs/notes/save-live-state.md`; untouched saves byte-identical, atomic writes/backups/validation/quicksave exist; `s_ai.sav` is an opaque wrapper or minimal image, and generated save live AI/controller/combat/presentation state persists in `s_live.json` schema 2 |
| Renderer (`wgpu`, windowed/headless, present pass) | Implemented | `docs/RENDERER_API.md`, `docs/notes/renderer-implementation.md`, `docs/notes/renderer-validation.md`, `docs/notes/d3d7-adapter.md` |
| Text / UI and screens | Partial | `docs/notes/text-implementation.md`, `docs/notes/ui-screens.md`, `docs/notes/qol-batch.md`; screens are functional, exact panel art/text pixel parity is open |
| `render3d` world/scene parity | Partial | `docs/notes/render3d-implementation.md`, `docs/notes/render3d-wave2.md`, `docs/notes/render3d-wave3.md`, `docs/notes/render-parity.md`; ~67.8% full-frame diff at the capture camera |
| Audio / cutscenes | Partial | `docs/notes/audio-implementation.md`, `docs/notes/audio-backend.md`, `docs/notes/game-loop-implementation.md`; winmm backend, mixer, script forwarding, and intro video presentation work; cutscene audio/video sync, ambient/attached SFX scheduling, 3D pan remain open |
| Launcher / config | Implemented | `docs/notes/launcher-implementation.md`, `docs/notes/launcher-design.md`, `docs/notes/qol-implementation.md` |
| QoL (first batch) | Implemented (off by default) | `docs/notes/qol-research.md`, `docs/notes/qol-implementation.md`, `docs/notes/qol-batch.md`; present-pass, pacing, audio wiring, language, input, dialogue log, numbered choices, subtitle contrast, inventory view, quicksave |
| Parity harness / campaign | Harness implemented; campaign partial/failing | `docs/notes/parity-harness.md`, `docs/notes/parity-report.md`, `docs/BUGS.md` |

## Parity metrics

All frame diffs use 640x480 captures and `tools/frame_diff.py` with tolerance 2 at channel level. The gate requires strictly fewer than 2% differing pixels. These are baseline measurements; check `docs/BUGS.md` and `docs/notes/parity-report.md` for updates.

| Checkpoint / sample | Frame diff | Gate | Evidence |
|---|---:|---|---|
| `main-menu` (interim `text_demo` frame) | ~35.0% (35.0312%, 107,616 / 307,200) | Fail | `docs/notes/parity-report.md` |
| `eriv-arrival` full scene, `--camera capture` | ~67.8% (67.77% in wave 3) | Fail | `docs/notes/render3d-wave3.md` |
| `eriv` save-1 full frame, save camera | ~71.8% (71.84% in wave 3) | Fail | `docs/notes/render3d-wave3.md` |
| Earlier staged `eriv-arrival` replay baseline (pre-render3d app integration) | ~88.9% (88.8678%, 273,002 / 307,200); restaged tree in report 81.01% | Fail | `docs/notes/parity-report.md`, `docs/BUGS.md` |
| Phase 3 synthetic renderer CPU vs GPU reference | 0.0% | Pass | `docs/notes/renderer-validation.md` |

The parity report's staged replay capture has not been refreshed with the latest wave-3 capture camera; the owning render3d note carries the current ~67.8% / ~71.8% numbers. No gameplay or menu checkpoint passes the 2% gate yet.

## Verification commands and test totals

```powershell
$env:SOULBRINGER_GAME_DIR = 'C:\path\to\Soulbringer'

# Default suite: last recorded run 796 passed, 0 failed, 11 ignored.
cargo test --lib --tests
cargo test --lib --tests -- --test-threads=1

# Original-data tests compile only with the real-data feature and stay ignored.
# real_data has 78 tests. research_audit has 4 slow all-map/audit diagnostics.
cargo test --features real-data --test real_data -- --ignored --nocapture
cargo test --features real-data --test research_audit -- --ignored --nocapture

# Manual window and real-device smoke tests stay in one ignored target.
cargo test --test manual -- --ignored --nocapture

# Parity tool tests.
python tools/test_frame_diff.py     # 20 tests
python tools/test_parity_run.py     # 28 tests

# Parity manifest and capture readiness.
python tools/parity_run.py --list

# Deterministic replay smoke.
cargo run -- replay --data-root $env:SOULBRINGER_GAME_DIR --map eriv --seed 0 --ticks 60 --checkpoint-ticks 1,30,60 --frames-dir captures\game_loop\check --parity
```

Test counts drift as tests are added; the 796 passed and 11 ignored counts are from the cleanup run recorded in `docs/notes/test-cleanup-audit.md`. The default build has seven test executables: the library unit tests plus six grouped suite targets (`core_data`, `core_session`, `render_gpu`, `ui_text_cli`, `media_runtime`, `manual`). The default suite opens no window, no audio device, and needs no original data. The 11 ignored default tests are ten manual window/device smokes plus one library GPU smoke. The `real_data` and `research_audit` targets require `--features real-data`; they contain the ignored original-data tests and manual audits.

## Known limitations and next steps

- **Render parity residuals:** HUD colour/filter path for gold borders and fills; player `.ty7` part-stack placeholder (no verified profile/pose); `.spt` types `1..8` fall back to normal quads; script/camera commands and player-follow are not wired (`--camera` selects fixed save/default/capture poses); deterministic snow does not match original `CueSnow` RNG. See `docs/notes/render3d-wave3.md` and `docs/notes/render-parity.md`.
- **Save compatibility:** `s_ai.sav` stays opaque for original saves and minimal for generated saves. Live AI actors, controllers, combat slots, pending script waits, and presentation state restore from the `s_live.json` schema 2 sidecar. Mutated-save round trips and the local original-slot matrix pass; full original-slot coverage depends on available local slots. See `docs/notes/save-live-state.md`.
- **Gameplay fidelity (P6.4):** remaining AI controller/pathfinding/attack timing mapping gaps, collision narrow phase, timed-effect exact formulas, bomb/spell world callbacks, and loot/shop edges. See `docs/notes/gameplay-fidelity-wave1.md` and `docs/notes/gameplay-fidelity.md`.
- **Parity campaign (P6.8):** only a subset of checkpoints has staged captures; the gate does not pass. Missing captures fail. See `docs/BUGS.md` and `docs/notes/parity-report.md`.
- **Launcher GUI:** requires `--features launcher`; default builds are headless only. GUI launch-to-window path is not fully exercised in automated tests.
- **Audio/cutscenes:** intro video presents and skips, but the cutscene audio track is not mixed or synced; ambient/random/emitter `wsfx.dat` scheduling, attached SFX forwarding, and 3D pan/reverb remain open.
- **UI screens:** functional but approximate panel art, layout, localization, inventory actions/icons, journal scrolling, and editable options/rebinding UI are incomplete.
- **No CI workflow:** tests and parity checks run locally. Default `cargo test` is the CI-safe target; the original-capture gate needs local captures or `OPENSOULBRINGER_PARITY_DIR`.

## Issue tracking

- #33 - Phase 5 (playable loop, replay, launcher, audio, text/UI).
- #38 - Phase 6 (completion, fidelity, and parity), with P6.1-P6.8 sub-issues and the plan in `docs/notes/stage-6-plan.md`.
