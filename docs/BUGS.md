# OpenSoulbringer Bug Log

Status: seeded Wave 0 of Phase 6 (P6.8) on 2026-12-17.

This log records every parity, fidelity, save, script, audio, UI, or launcher mismatch found during Phase 6. It follows the schema and rules in `docs/notes/stage-6-plan.md` section 5.2.

## Required fields

Every bug entry uses these fields. Do not omit a field; write `n/a` or `none` when it does not apply.

| Field | Content |
|---|---|
| ID | `P6-BUG-<nnn>`, sequential, never reused. |
| Title | Short description of the mismatch. |
| Part and area | Owning part (`P6.1` to `P6.8`) and system (renderer, scripts, AI, combat, audio, save, UI, config, harness). |
| Checkpoint and scenario | Checkpoint ID, tick or frame, input script, seed, and save or setup used. |
| Severity | `blocker` (crash, data loss, gate failure, spec break), `major` (state mismatch or visible parity above gate), `minor` (cosmetic below gate), or `quirk` (documented original behavior to match or record as a parity exception). |
| Expected vs actual | Original value or observation against reimplementation value. For frames, include diff percentage and region breakdown (world, HUD, text, overlay). |
| Frame diff | Percentage at tolerance 2, threshold 2%, frame dimensions, and local diff image path when relevant. |
| Reproduction | Exact commands or steps from a clean state. |
| Evidence and cause | Root cause with code address, Ghidra note, data file, or note path. |
| Fix | Commit hash, changed files, and short change summary. |
| Status | `open`, `triaged`, `fixing`, `fixed`, `verified`, `duplicate`, or `wontfix-original-behavior`. |
| Owner and dates | Current owner, opened date, last update date. |

## Rules

- Record every mismatch on discovery. A blocking mismatch stops progress on later checkpoints until it is fixed and reverified.
- A bug moves to `verified` only after the owning checkpoint and every checkpoint in its blast radius are rerun. Record the rerun command and result.
- `wontfix-original-behavior` is valid only when the original behavior is confirmed and the mismatch is not a parity defect, or when a documented, approved parity exception exists. It is never used for an unfixed implementation gap.
- Crashes and data loss in OpenSoulbringer are blockers even when the original game has the same crash. Record the safe divergence as a parity exception and test it.
- Duplicate bugs link to the canonical ID and keep the affected checkpoint list.
- Every parity report line has either zero open bugs or a bug ID with a status and reason.
- Frame mismatches cite `python tools/frame_diff.py <original> <reimpl> --threshold 2 --tolerance 2 --json` and the 640x480 frame dimensions.
- Never hide or silently skip a mismatch. Missing captures fail the gate; they do not count as passes.

## Bug index

| ID | Title | Part / area | Severity | Status | Owner |
|---|---|---|---|---|---|
| P6-BUG-001 | `eriv` world preview differs 97.1768% from original frame | P6.3 / renderer (world) | blocker (gate failure) | open | P6.3 |
| P6-BUG-002 | No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture | P6.8 / harness (with P6.1) | blocker | open | P6.8, P6.1 |
| P6-BUG-003 | Launcher GUI launch reaches engine argument rejection until engine CLI is wired | P6.7 / config and launcher CLI (with P5.1) | blocker | open | P5.1, P6.7 |

## P6-BUG-001 — `eriv` world preview differs 97.1768% from original frame

| Field | Content |
|---|---|
| ID | `P6-BUG-001` |
| Title | `eriv` world preview differs 97.1768% from original frame |
| Part and area | `P6.3` — renderer (world) |
| Checkpoint and scenario | `eriv-arrival`, tick 100, `parity/inputs/eriv-arrival.txt`, seed 0. Diagnostic pair: `captures/original/map-eriv.png` vs `captures/world/eriv.png` (Phase 4.1 preview). The reference `captures/original/map-eriv.png` is the 640x480 client crop after the `ER_JETTY` ferryman arrival dialogue in `eriv` (oracle save slot 1). |
| Severity | `blocker` (fails the 2% frame-parity gate; also a major visible world-rendering gap) |
| Expected vs actual | Expected: fewer than 2% differing pixels (strictly below 6,144 of 307,200) at threshold 2%, tolerance 2. Actual: 97.1768% differing pixels (298,527 / 307,200). World region dominates the difference; original oblique camera, terrain geometry/UVs/lighting, object models and sprites, HUD, fonts, and overlays are absent or approximated in the preview. No region-mask or tolerance exception is requested. |
| Frame diff | 97.1768% at tolerance 2, threshold 2% — FAIL, 640x480, 307,200 total pixels, 298,527 differing pixels. No diff image committed; write locally with `--write-diff` to `captures/parity/eriv-arrival/diff/frame_100.png`. Re-running `frame_diff.py` on 2026-12-17 against the current gitignored preview reports 97.1595% (298,474 / 307,200), also a gate failure with the same cause. |
| Reproduction | 1. `cargo run --example render_world -- 'E:\SteamLibrary\steamapps\common\Soulbringer' eriv captures/world/eriv.png`<br>2. `python tools/frame_diff.py captures/original/map-eriv.png captures/world/eriv.png --threshold 2 --tolerance 2 --json`<br>3. Exit code is 1, `passed` is false, percentage is 97.1768% (298,527 / 307,200) for the Phase 4.1 baseline. |
| Evidence and cause | `docs/notes/world-implementation.md` sections "Simplifications and open areas", "Sample renders", and "Test results" record that Phase 4.1 renders an orthographic top-down cell grid with concatenated `b16s.b16` page heuristics and color-coded fallback cells. It has no original `cam.dat` oblique camera/projection, `.spg`/slope geometry, lighting/shading, `.ob`/`.ty7` models and sprites, animation frames, draw order/blend parity, HUD, fonts, or overlay rendering. The gate verification and follow-up are listed in `docs/notes/renderer-validation.md` "Limitations" and `docs/notes/stage-6-plan.md` P6.3. |
| Fix | none; open. Planned in P6.3 (camera and terrain parity, models/sprites, lighting, adapter fixes, HUD/text parity). |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-002 — No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture

| Field | Content |
|---|---|
| ID | `P6-BUG-002` |
| Title | No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture |
| Part and area | `P6.8` — parity harness (with `P6.1` playable loop/replay capture) |
| Checkpoint and scenario | `eriv-arrival` (tick 100, `parity/inputs/eriv-arrival.txt`, seed 0) and `dialogue-ferryman` (tick 2, `parity/inputs/dialogue-ferryman.txt`, seed 0). Original scenario: load `data/save/save-1` at `ER_JETTY` in `eriv`; the ferryman arrival dialogue starts with portrait and letterbox; advance the dialogue to normal gameplay; the reference capture `captures/original/map-eriv.png` includes the post-dialogue gameplay HUD (and the preceding captured state is the ferryman dialogue). |
| Severity | `blocker` (no reproducible reimplementation capture exists, so the parity gate cannot evaluate these checkpoints and missing captures fail the gate) |
| Expected vs actual | Expected: headless `opensoulbringer replay` with `--parity`, seed 0, explicit tick, and the replay input script reproduces the original save load, ferryman dialogue/HUD state, and 640x480 frame deterministically twice. Actual: at Wave 0 seed time `src/lib.rs::run` implemented only `--help`, `--version`, and `inspect`. During Wave 0 the P5.1 game-loop front end (`src/app/cli.rs`, `src/app/replay.rs`, `src/app/replay_input.rs`) landed in the working tree and `src/lib.rs` now dispatches to `app::run`, but no parity captures are staged under `captures/parity/` yet and this load/dialogue/HUD sequence has not been run or verified. `python tools/parity_run.py --only eriv-arrival` fails on missing input/capture/meta files until originals and replay outputs are staged. |
| Frame diff | `n/a` — reimplementation capture does not exist yet. The separate diagnostic preview comparison is `P6-BUG-001` (97.1768%). |
| Reproduction | 1. `python tools/parity_run.py --only eriv-arrival`<br>2. Observe exit 1 with missing input/capture/meta files (expected until captures are staged).<br>3. Compare `docs/setup/windowed-soundless.md` sections 8.4-8.5 for the original capture route (`Load Game` slot, `The Eastern River` loading screen, `ER_JETTY` ferryman dialogue, ~20 advances, `map-eriv.png`). |
| Evidence and cause | `docs/setup/windowed-soundless.md` section 8.5 documents the original menu-to-map steps and dialogue advance; section 8.4 documents the `eriv` capture. `docs/notes/text-implementation.md` "Remaining gaps for Phase 5" states `TextUiAssets` is not connected to `GameSession`, input, or the windowed loop. `docs/notes/launcher-implementation.md` "Engine CLI integration (remaining work)" lists the missing engine launch/replay path. The replay CLI (`src/app/cli.rs`, `src/app/replay.rs`, `src/app/replay_input.rs`) and `meta.json` contract are in the working tree; `parity/inputs/*.txt` now matches `src/app/replay_input.rs`, and `parity/checkpoints.toml` has matching `reimpl_command` templates. Capture staging and verification remain open. |
| Fix | none; open. Blocked on P6.1 replay/checkpoint CLI and P6.8 capture staging (`reimpl_command` template in `parity/checkpoints.toml`). |
| Status | `open` |
| Owner and dates | Owners P6.8 and P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-003 — Launcher GUI launch reaches engine argument rejection until engine CLI is wired

| Field | Content |
|---|---|
| ID | `P6-BUG-003` |
| Title | Launcher GUI launch reaches engine argument rejection until engine CLI `--config/--data-root/--profile` is wired |
| Part and area | `P6.7` — config and launcher CLI (with `P5.1` engine game loop) |
| Checkpoint and scenario | `main-menu` launch path: launcher Play/launch flow with the default profile; engine command `opensoulbringer --config <abs config> --data-root <normalized game root> --profile default`. Input script `parity/inputs/main-menu.txt`, seed 0, tick 0. |
| Severity | `blocker` (spec break: the launcher flow cannot start the engine, so the main-menu capture cannot be reached through the documented launch path) |
| Expected vs actual | Expected: the launcher writes launch metadata and spawns the engine, the engine parses `--config`, `--data-root`, and `--profile`, resolves settings with `--parity`, and opens/reaches the 640x480 main menu. Actual at Wave 0 seed time: `src/lib.rs::run` accepted only `--help`, `--version`, and `inspect`; any launch command with `--config` failed with `error: too many arguments` / unknown argument and exit code 2, so the launcher reported a failed child rather than a running game. Update: the P5.1 engine CLI (`src/app/cli.rs`) and `src/lib.rs` dispatch to `app::run` are present in the working tree, but the launcher Play-to-main-menu path has not been verified end-to-end or included in a fix commit. |
| Frame diff | `n/a` — no frame is produced through the launch path. Interim main-menu mock frames are under `captures/text/` and are not staged as parity captures yet. |
| Reproduction | 1. `cargo run --bin opensoulbringer-launcher -- --print-command --config <temp config.toml> --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer'` prints the engine command JSON.<br>2. Run the printed command (or launch Play in the GUI) against the built `opensoulbringer` binary.<br>3. Verify that the engine accepts `--config/--data-root/--profile`, passes `--parity`, and reaches the windowed 640x480 main menu; the pre-P5.1 binary exits 2 with argument rejection. |
| Evidence and cause | `docs/notes/launcher-implementation.md` "Engine CLI integration (remaining work)" items 1-4 and "Other intentional gaps" record that the engine `run()` path did not parse launch options when issue #37 closed. `docs/notes/launcher-design.md` section 6.1 defines the engine flags. The P5.1 CLI implementation in `src/app/cli.rs` now covers play/replay/inspect parsing; verification and a fix commit are still required to close this bug. |
| Fix | partial/unverified: P5.1 CLI parsing and dispatch in `src/app/` and `src/lib.rs` (working tree, no commit/reverification yet). |
| Status | `open` |
| Owner and dates | Owners P5.1 and P6.7. Opened 2026-12-17. Last update 2026-12-17. |

## Adding a bug

1. Allocate the next unused `P6-BUG-<nnn>`.
2. Copy the 12-row field table and fill every row. Link the checkpoint ID and `bug-ids.txt` entry.
3. Add an index row at the top.
4. Record the measured frame diff or state comparison in the parity report.
5. Update the status only with evidence; include the rerun command and result when moving to `verified`.
