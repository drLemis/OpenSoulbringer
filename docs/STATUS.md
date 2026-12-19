# Status

Last updated: 2026-12-19. This dashboard summarizes the 0.2.0 playable preview
release. The authoritative feature and parity details live in
`docs/FEATURE_MATRIX.md` and `docs/PARITY_MATRIX.md`. Owning notes remain the
source of truth when measurements change.

## Summary

OpenSoulbringer 0.2.0 is a playable preview of the clean-room Rust
reimplementation of Soulbringer. You can validate a data root with the
headless launcher, open the optional launcher GUI, inspect original data files,
run windowed or headless play with load/save, menus, inventory, character,
journal, combo, shop, spell, save/load, options, credits, pause, and game-over
screens, and play the opening `eriv` slice with scripted cutscenes, dialogue,
combat, combos, magic, and world interaction. The 0.2.0 release adds fast-forward
cutscene skip, the paused developer debug console, smooth windowed presentation
interpolation, and opt-in UI text scale and contrast controls. The renderer
draws the oblique `eriv` scene through `render3d`. Headless replay, checkpoints,
frames, and the parity runner work.

The release is not parity-complete. The 2% frame-parity gate fails. Epilogue
and credits, exact magic/trade/journal fidelity polish, and final acceptance
work remain open.

## Feature status summary

The full feature matrix is in `docs/FEATURE_MATRIX.md`.

| Area | Status | Key evidence or gap |
|---|---|---|
| Data formats and scripts | Implemented | `docs/FORMATS.md`, `docs/notes/script-closure.md`, `docs/notes/script-closure-implementation.md`; 267/267 corpus action commands routed, zero all-map setup errors, 12 zero-use engine-only commands are explicit rejects |
| World, maps, entities | Implemented | `docs/notes/world-implementation.md`, `docs/notes/map-format.md`, `docs/notes/entity-implementation.md` |
| Launcher, config, and QoL | Implemented | Headless launcher flags, setup wizard GUI, schema 1 TOML profiles, atomic config saves, diagnostics, display and present options, input rebinding, dialogue log, inventory sort and filter, tooltips, quicksave, opt-in UI text scale and contrast with launcher controls |
| Deterministic replay and parity tools | Implemented | `docs/notes/replay-events.md`, `docs/notes/parity-harness.md`, `tools/README.md` |
| Movement and camera | Implemented | Click-to-move, run, collision, follow and script cameras, RMB orbit, Numpad controls, cursor stability, movement-click sparkle, `docs/PLAY_GUIDE.md` |
| World interaction and inventory | Partial | Pickup, drop, examine, containers, doors, keys, carts, equip, unequip, filters, click actions, and shop/trade screens. Item icons, drag and drop, bags, container browsing, and exact screen art remain open. |
| Dialogue and cutscenes | Partial | Voiced dialogue with part timing, choices, logs, stale-row cleanup, scripted cutscenes, camera cuts and pans, fades, fast-forward skip, intro video, and smooth windowed presentation interpolation. Some art, animation, and timing details remain approximate. |
| Combat and combos | Partial | Targeting, action profiles, attack phases, enemy aggro and retaliation, action sidebar, 15-action combos, death and game-over flow. Exact timing, collision shapes, and status fidelity remain open. |
| AI | Partial | `docs/notes/ai-implementation.md`, `docs/notes/ai-fidelity-wave2.md`; original grid search, exact controller branches, surface rules, and pathfinding body remain open |
| Saves and hardening | Partial | Untouched original saves stay byte-identical, atomic writes, backups, validation, quicksave. `s_ai.sav` stays opaque or minimal, and generated live state uses `s_live.json` schema 2. |
| `render3d` world and scene parity | Partial | `docs/notes/render3d-wave3.md`, `docs/notes/render-parity.md`; about 67.8% full-frame diff at the capture camera |
| Audio | Partial | Windows `winmm` mixer, voice parts, script SFX and music, ambient and emitter `wsfx`, attached SFX, cutscene audio sync, focus mute. Linux and macOS use silent Null fallback in 0.2.0. 3D pan and reverb remain open. |
| Text, UI, and screens | Partial | `docs/notes/ui-screens.md`, `docs/notes/journal-ui.md`, `docs/notes/shop-ui.md`, `docs/notes/text-readability.md`; screens are functional, with opt-in text scale/contrast, while exact panel art and text pixel parity are open |
| Debug console | Implemented | `docs/notes/debug-console.md`; paused in-game developer console with script, VIG, quest, navigation, and cutscene-skip commands | Developer surface; not part of normal parity |
| Platform builds | Implemented for three desktop targets | Windows x64 static CRT ZIP, Linux x64 glibc 2.31+ tar.gz, macOS universal tar.gz workflow. See `docs/FEATURE_MATRIX.md` section 1. |
| Magic, trade, journal/VIG | Implemented with gaps | `docs/notes/magic-implementation.md`, `docs/notes/shop-ui.md`, `docs/notes/journal-ui.md`; exact coefficients, teacher flow, trade dialogs, and journal capture/search polish remain open |
| Epilogue, credits, and acceptance | Open | Tracked in Phase 8 issues #82 and #87 |
| Parity campaign | Harness implemented; gate failing | `docs/PARITY_MATRIX.md`, `docs/BUGS.md`, `docs/notes/parity-report.md` |
| Mod support and texture upscaling | Not implemented | Deferred Phase 9 work |

## Parity metrics

All frame diffs use 640x480 captures and `tools/frame_diff.py` with tolerance 2
at channel level. The gate requires strictly fewer than 2% differing pixels.
See `docs/PARITY_MATRIX.md` for the full matrix.

| Checkpoint or sample | Frame diff | Gate | Evidence |
|---|---:|---|---|
| `main-menu` (interim `text_demo` frame) | 33.9951% (104,433 / 307,200) | Fail | `docs/notes/parity-report.md` |
| `eriv-arrival` full scene, `--camera capture` | 67.7702% (208,190 / 307,200) | Fail | `docs/notes/parity-report.md`, `docs/BUGS.md` P6-BUG-001 |
| `eriv` save-1 full frame, save camera | 71.84% | Fail | `docs/notes/render3d-wave3.md` |
| Remaining 8 manifest checkpoints | Pending or missing capture | Fail | `parity/checkpoints.toml` |
| Phase 3 synthetic renderer CPU vs GPU reference | 0.0% | Pass | `docs/notes/renderer-validation.md` |

No gameplay or menu checkpoint passes the 2% gate yet.

## Verification commands and test totals

```powershell
$env:SOULBRINGER_GAME_DIR = 'C:\path\to\Soulbringer'

# Default suite: 979 passed, 0 failed, 11 ignored (2026-12-19).
cargo test --lib --tests -- --test-threads=1

# Original-data tests compile only with the real-data feature and stay ignored.
cargo test --features real-data --test real_data -- --ignored --nocapture
cargo test --features real-data --test research_audit -- --ignored --nocapture

# Manual window and real-device smoke tests stay in one ignored target.
cargo test --test manual -- --ignored --nocapture

# Parity tool tests.
python tools/test_frame_diff.py
python tools/test_parity_run.py

# Parity manifest and capture readiness.
python tools/parity_run.py --list

# Deterministic replay smoke.
cargo run -- replay --data-root $env:SOULBRINGER_GAME_DIR --map eriv --seed 0 --ticks 60 --checkpoint-ticks 1,30,60 --frames-dir captures\game_loop\check --parity
```

The default build has seven test executables: the library unit tests plus six
grouped suite targets (`core_data`, `core_session`, `render_gpu`, `ui_text_cli`,
`media_runtime`, `manual`). The default suite opens no window, no audio device,
and needs no original data. The 11 ignored default tests are ten manual
window/device smokes plus one library GPU smoke. The `real_data` and
`research_audit` targets require `--features real-data` and contain the ignored
original-data tests and manual audits.

Latest default suite result on 2026-12-19: 979 passed, 11 ignored, 0 failed.
Counts by target: library 233 passed and 1 ignored, `core_data` 248,
`core_session` 145, `media_runtime` 74, `render_gpu` 138, `ui_text_cli` 141,
and `manual` 10 ignored.

Some local ignored real-data checks can fail against a modified local
`save-1` or a pre-existing object-triangle assertion. Use a clean save layout
for release checks.

## CI and release workflow

- `.github/workflows/ci.yml` builds and tests Windows, Linux, and macOS and
  runs Clippy and format checks on Ubuntu.
- `.github/workflows/release.yml` builds Windows x64, Linux x64, and macOS
  universal archives on `v*` tags and publishes them with combined checksums.
- `scripts/build_dist.ps1` builds the Windows static CRT ZIP.
- `scripts/build_dist.sh` stages Linux glibc 2.31+ and macOS archives. The
  Linux release uses Zig through `cargo-zigbuild`.

## Known limitations and next steps

- **Render parity residuals:** HUD gold border and fill path, player `.ty7`
  part-stack pose, `.spt` types 1 through 8 fallback, `.ob` shading and order
  ties, and deterministic snow RNG. See `docs/notes/render3d-wave3.md` and
  `docs/notes/render-parity.md`.
- **Open systems:** Epilogue and credits (#82) and final acceptance (#87).
  Exact magic/trade fidelity and journal capture/search polish remain open.
- **Save compatibility:** `s_ai.sav` stays opaque for original saves and
  minimal for generated saves. Live state restores from `s_live.json` schema 2.
  Full original-slot coverage depends on available local slots.
- **Audio/cutscenes:** Real output works on Windows only in 0.2.0. Linux and
  macOS use the silent Null fallback. 3D pan and reverb remain open. Bink
  cutscenes need an external FFmpeg executable.
- **UI screens:** Functional but approximate panel art, layout, localization,
  item icons, drag and drop, bags, containers, and trade dialogs remain
  incomplete.
- **Launcher GUI:** Built with `--features launcher`. Automated tests cover
  the headless modes, while the GUI launch-to-window path needs desktop
  verification.
- **Next steps:** Finish the remaining Phase 8 acceptance work, close the parity
  campaign, add real audio for Linux and macOS, and then close the deferred
  mod and texture upscaling work.

## Issue tracking

- #1 - Project meta issue.
- #57 - Phase 8 playable game completion (close-enough frontier).
- #82, #87 - Remaining Phase 8 systems and acceptance.
- #47 - Phase 7 parity closure, release, and polish (deferred).
- #96-#103 - Deferred mod support and layered resource overrides.
