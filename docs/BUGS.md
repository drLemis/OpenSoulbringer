# OpenSoulbringer Bug Log

Status: Wave 0 seeded on 2026-12-17. Measured parity checkpoint passes and the wave-3 full-scene `eriv` restage updated on 2026-12-17 (Phase 5.2 / P6.8).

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
| P6-BUG-001 | `eriv` arrival frame differs 67.7702% from original (world/camera residual) | P6.3 / renderer (world) | blocker (gate failure) | open | P6.3 |
| P6-BUG-002 | No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture | P6.8 / harness (with P6.1) | blocker | fixed | P6.8, P6.1 |
| P6-BUG-003 | Launcher GUI launch reaches engine argument rejection until engine CLI is wired | P6.7 / config and launcher CLI (with P5.1) | blocker | verified | P5.1, P6.7 |
| P6-BUG-004 | Main-menu label and copyright text differs in glyph shape, slant, color, and placement | P6.1 / UI text (with P6.3) | blocker (gate failure) | open | P6.1 |
| P6-BUG-005 | Main-menu background, border, and button art differs across background regions | P6.3 / renderer (UI texture sampling, with P6.1) | blocker (gate failure) | open | P6.3, P6.1 |
| P6-BUG-006 | `eriv` gameplay HUD overlay differs in right action panel and bottom bar | P6.1 / UI HUD (with P6.3) | blocker (gate failure) | open | P6.1 |
| P6-BUG-007 | Replay `meta.json` echoes per-run staging paths so `--run-replay --verify-determinism` rejects a deterministic replay | P6.8 / parity harness (with P5.1) | blocker (spec break) | fixed | P6.8, P5.1 |
| P6-BUG-008 | `eriv` player/character sprite uses a `Brigand1` part-stack placeholder | P6.3 / renderer (sprites) | major (visible parity above gate; contributes to `P6-BUG-001`) | open | P6.3 |
| P6-BUG-009 | `.spt` shape types 1..8 fall back to the normal quad | P6.3 / renderer (terrain) | minor (not visible in capture view; fidelity gap for other views) | open | P6.3 |
| P6-BUG-010 | `eriv` HUD gold borders and fills still differ due to unresolved RGB565/filter path | P6.1 / UI HUD (with P6.3 renderer) | blocker (gate failure) | open | P6.1, P6.3 |
| P6-BUG-011 | `eriv` `.ob` object pass residual shading, order-table ties, and wall UV/brightness | P6.3 / renderer (objects) | major (visible parity above gate) | open | P6.3 |
| P6-BUG-012 | `eriv` snow overlay RNG and app alpha differ from reference/wave-3 composition | P6.3 / renderer (effects/app integration) | minor (142 snow pixels vs wave-3 sample; part of gate residual) | open | P6.3 |
| P7-BUG-001 | Generated-save reload loses live NPC positions, player facing, and character profiles | P7.4 / gameplay and save (with P7.3) | blocker (save data loss) | fixed | P7.4, P7.3 |
| P7-BUG-002 | Door key lists are lost across generated-save reload | P7.3 / gameplay and save | major (state mismatch, save data loss) | fixed | P7.3, P7.4 |
| P7-BUG-003 | AI actor/controller state, `next_actor_id`, and character numeric IDs reset on generated-save reload | P7.4 / AI and save | major (state mismatch) | fixed | P7.4 |
| P7-BUG-004 | `current_script` and `player_model` presentation state reset on generated-save reload | P7.4 / script and presentation save | major (state mismatch) | fixed | P7.4 |
| P7-BUG-005 | Original install has documented missing optional assets (wavs, music, portraits, unused model) | P7.3 / content audit | quirk (original data gaps; loaders tolerate) | open | P7.3 |

## P6-BUG-001 — `eriv` arrival frame differs 67.7702% from original (world/camera residual)

| Field | Content |
|---|---|
| ID | `P6-BUG-001` |
| Title | `eriv` arrival frame differs 67.7702% from original (world/camera residual) |
| Part and area | `P6.3` — renderer (world) |
| Checkpoint and scenario | `eriv-arrival`, tick 100, `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/eriv-arrival/original/frame_100.png` (640x480 client crop of `captures/original/map-eriv.png` after the `ER_JETTY` ferryman arrival dialogue in `eriv`) against `captures/parity/eriv-arrival/reimpl/frame_100.png` (headless `opensoulbringer replay --inputs parity/inputs/eriv-arrival.txt --load save-1 --camera capture --checkpoint-ticks 100 --ticks 100 --parity --seed 0`). The input script sends `skip_speech` at ticks 1-20 and `skip_dialogue` at ticks 21-100; `checkpoint_100.json` reports `dialogue.speaking = false`, `menu_active = false`, `current_line_id = null`, `choices = []`, and `menu_exit = true`. Tick 100 is the aligned checkpoint approximation because the original capture is a static post-dialogue screen capture with no simulation tick clock. |
| Severity | `blocker` (fails the 2% frame-parity gate; also a major visible world-rendering gap) |
| Expected vs actual | Expected: fewer than 2% differing pixels (strictly below 6,144 of 307,200) at threshold 2%, tolerance 2. Actual on the current tree (wave-3 full scene, capture camera, post-dialogue input): 208,190 / 307,200 differing pixels = **67.7702%**. World viewport `(0,0)-(536,420)`: 159,756 / 225,120 = 70.9648% of the region (52.0039% of the frame). World center `(150,100)-(450,350)`: 64,031 / 75,000 = 85.3747% of the region (20.8434% of the frame). Full-frame regions: HUD right panel `(536,0)-(640,420)` 22,542 / 43,680 = 51.6071% (7.3379% of the frame); HUD bottom bar `(0,420)-(640,480)` 25,892 / 38,400 = 67.4271% (8.4284% of the frame). The original frame shows the oblique 3D gameplay view with snowy village terrain, house, tree, crates, path, player, NPC, sky, lighting, snow, and HUD. The reimplementation now draws the wave-2/3 render3d full scene (level-page terrain, `.ob` objects, character sprites, deterministic snow, render3d HUD/cursor) using the calibrated `render3d::capture_camera()` pose (`--camera capture`), plus the text dialogue overlay when active. Residual world mismatch is dominated by camera sub-pixel/texel flips, the `Brigand1` player placeholder (`P6-BUG-008`), `.spt` type fallback (`P6-BUG-009`), object shading/order/UV gaps (`P6-BUG-011`), and snow mismatch (`P6-BUG-012`). HUD residuals are tracked in `P6-BUG-006` and `P6-BUG-010`. Wave-3 note subregion measurements on the same capture-camera frame: road 94.03%, snow 82.36%, house 67.90%, right_mid 40.28%, right_low 45.10%, bottom_m 65.33%. |
| Frame diff | **67.7702%** at tolerance 2, threshold 2% — FAIL, 640x480, 307,200 total pixels, 208,190 differing pixels. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. Earlier baselines: 88.8678% (273,002 / 307,200, orthographic preview), 81.0137% (248,874 / 307,200, pre-render3d restaged tree), and 76.3089% (234,421 / 307,200, capture camera with the old input that left line `Hx0001` active at tick 100). |
| Reproduction | 1. `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`<br>2. `target\debug\opensoulbringer.exe replay --inputs parity/inputs/eriv-arrival.txt --load save-1 --camera capture --checkpoint-dir <dir> --frames-dir <dir> --checkpoint-ticks 100 --parity --seed 0 --ticks 100`<br>3. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`<br>4. Exit code is 1, `passed` is false, percentage is 67.7702% (208,190 / 307,200). Harness determinism reproduction: prepend `target\debug` to `PATH`, then `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json` gives `replay.runs = 2`, `replay.deterministic = true`. |
| Evidence and cause | `docs/notes/render3d-wave3.md` records the wave-3 full capture frame at 67.77% (world 70.96%, right column 51.61%, bottom bar 67.43%) with camera eye `(12103.55, 4544.64, 1483.12)`, target `(14877.73, 4526.06, 132.41)`, and the remaining root causes listed in `P6-BUG-006` and `P6-BUG-008` through `P6-BUG-012`. `src/app/terrain.rs::TerrainView` renders the render3d scene; `src/render3d/camera.rs::capture_camera` provides the calibrated pose; `src/app/replay.rs` selects `CameraPreference::Capture` with `--camera capture`; `src/app/terrain.rs::hud_state_from_session` binds player health/mana into `HudState`. The measured replay frame matches the wave-3 capture-camera composition (`captures/parity_render3d/eriv_full_capture_camera.png`) except for 142 snow pixels caused by the app snow alpha 210 vs the render3d composer alpha 225 (`P6-BUG-012`). |
| Fix | Partial fixes landed: `fddcbe0` (oblique terrain integration), `66c7c05` (level-page terrain/objects/sprites/HUD), `021e5fd` (wave-2 full scene in app/replay and `--camera capture`), `9a86353` (camera refinement, nearest object sampling, HUD fills/labels, snow). Gate remains failed; residual causes split into `P6-BUG-006`, `P6-BUG-008`..`P6-BUG-012`. |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-002 — No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture

| Field | Content |
|---|---|
| ID | `P6-BUG-002` |
| Title | No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture |
| Part and area | `P6.8` — parity harness (with `P6.1` playable loop/replay capture) |
| Checkpoint and scenario | `eriv-arrival` (tick 100, `parity/inputs/eriv-arrival.txt`, seed 0) and `dialogue-ferryman` (tick 2, `parity/inputs/dialogue-ferryman.txt`, seed 0). Original scenario: load `data/save/save-1` at `ER_JETTY` in `eriv`. The ferryman arrival dialogue starts with portrait and letterbox. Advance the dialogue to normal gameplay. The reference capture `captures/original/map-eriv.png` includes the post-dialogue gameplay HUD. |
| Severity | `blocker` (no reproducible reimplementation capture existed, so the parity gate could not evaluate these checkpoints and missing captures fail the gate) |
| Expected vs actual | Expected: headless `opensoulbringer replay` with `--parity`, seed 0, explicit tick, and the replay input script reproduces the original save load, post-dialogue gameplay/HUD state, and 640x480 frame deterministically twice. Actual at Wave 0: no replay capture existed. Actual at 2026-12-17 wave-3 restage: `eriv-arrival` is staged under `captures/parity/eriv-arrival/`. The replay accepts `--load save-1 --camera capture --parity --seed 0 --ticks 100 --inputs parity/inputs/eriv-arrival.txt`. `checkpoint_100.json` reports `dialogue.speaking = false`, `menu_active = false`, `current_line_id = null`, `choices = []`, `menu_exit = true`, player `P` at `(20102, 4464, 240)` with `hp = 100`, and four living characters. Two independent replay runs via `python tools/parity_run.py --only eriv-arrival --run-replay --verify-determinism` wrote byte-identical `frame_100.png` (SHA-256 `cc56cb2920f7a1240e40163d4edb54433c40fbf33816a28ad0349be0e0198258`), `checkpoint_100.json` (SHA-256 `529485ecb1534f55b4dd8fe35ca7f9958e13823713df6eb8a365a291b81b2f3c`), and normalized `meta.json` (`replay.runs = 2`, `replay.deterministic = true`, `P6-BUG-007` fixed). The `eriv-arrival` gate now fails on the frame mismatch (`P6-BUG-001`, `P6-BUG-006`, `P6-BUG-008`..`P6-BUG-012`), not on missing captures. `dialogue-ferryman` original capture and replay capture remain pending, and `main-menu` still uses the `text_demo` example because menu-mode replay capture is pending. |
| Frame diff | `n/a` for capture existence. The staged `eriv-arrival` frame comparison is **67.7702%** (208,190 / 307,200), tracked by `P6-BUG-001`, `P6-BUG-006`, and `P6-BUG-008`..`P6-BUG-012`. |
| Reproduction | 1. `python tools/parity_run.py --parity-dir captures/parity --list`<br>2. `main-menu` and `eriv-arrival` report `ready`; `tpalace-preview` reports `missing original/frame_0.png`.<br>3. Prepend `target\debug` to `PATH`, set `SOULBRINGER_GAME_DIR`, and run `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --json`; compare the two staging hashes and `replay.deterministic = true`.<br>4. See `docs/setup/windowed-soundless.md` sections 8.4-8.5 for the original capture route. |
| Evidence and cause | `src/app/replay.rs` writes `checkpoint_<tick>.json`, `frame_<tick>.png`, and `meta.json`, and normalizes path echoes in metadata (`e999334`). `docs/notes/game-loop-implementation.md` documents the replay CLI and determinism contract. Local staged files: `captures/parity/eriv-arrival/reimpl/frame_100.png`, `captures/parity/eriv-arrival/reimpl/checkpoint_100.json`, `captures/parity/eriv-arrival/meta.json`, and `captures/parity/eriv-arrival/original/frame_100.png`. |
| Fix | Local staging completed on 2026-12-17 with the working-tree binary built at `ffee122` (`target\debug\opensoulbringer.exe`). No commit. `dialogue-ferryman` and menu-mode replay capture remain pending, so this bug is not yet `verified`. |
| Status | `fixed` |
| Owner and dates | Owners P6.8 and P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-003 — Launcher GUI launch reaches engine argument rejection until engine CLI is wired

| Field | Content |
|---|---|
| ID | `P6-BUG-003` |
| Title | Launcher GUI launch reaches engine argument rejection until engine CLI `--config/--data-root/--profile` is wired |
| Part and area | `P6.7` — config and launcher CLI (with `P5.1` engine game loop) |
| Checkpoint and scenario | `main-menu` launch path: launcher Play/launch flow with the default profile and engine command `opensoulbringer --config <abs config> --data-root <normalized game root> --profile default`. Input script `parity/inputs/main-menu.txt`, seed 0, tick 0. |
| Severity | `blocker` (spec break: the launcher flow cannot start the engine, so the main-menu capture cannot be reached through the documented launch path) |
| Expected vs actual | Expected: the launcher writes launch metadata and spawns the engine. The engine parses `--config`, `--data-root`, and `--profile`, resolves settings, and starts play. Actual at Wave 0: `src/lib.rs::run` accepted only `--help`, `--version`, and `inspect`, so launch commands failed with `error: too many arguments` and exit code 2. At 2026-12-17 verification: `target\debug\opensoulbringer-launcher.exe --print-command --config <temp config.toml> --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer'` printed an engine command JSON with `program` = `E:\Code\OpenSoulbringer\target\debug\opensoulbringer.exe`, `args` = `["--config", "...", "--data-root", "E:\\SteamLibrary\\steamapps\\common\\Soulbringer", "--profile", "default"]`, and `cwd` = the game root (exit 0). The engine accepted the same flags with added headless smoke flags and printed `play(headless): map=eriv ticks=1 slot=-1 saved=<temp>\save\save-1` with exit code 0. The windowed GUI Play-to-main-menu path was not exercised in this pass. |
| Frame diff | `n/a` for the launch path check. The staged `main-menu` frame is compared separately in `P6-BUG-004` and `P6-BUG-005` (baseline 41.7256%; current 33.9951%, 104,433 / 307,200, FAIL). |
| Reproduction | 1. Create an empty temp config TOML.<br>2. `target\debug\opensoulbringer-launcher.exe --print-command --config <temp config.toml> --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer'`<br>3. `target\debug\opensoulbringer.exe --config <temp config.toml> --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer' --profile default --headless --map eriv --seed 0 --auto-quit-after-ticks 1 --save-dir <temp save dir> --parity`<br>4. Exit code is 0 and the engine prints the headless play line. |
| Evidence and cause | `src/app/cli.rs` parses `play`, `replay`, and `inspect` with shared launch/config flags. `src/lib.rs` dispatches to `app::run`. Commit `f239e21` contains the Phase 5 CLI wiring. `docs/notes/launcher-implementation.md` documents `build_engine_command` and the argument array. |
| Fix | `f239e21` (Phase 5: play/replay CLI, deterministic checkpoints, windowed loop). Verification on 2026-12-17 confirms the engine accepts the launcher command flags. |
| Status | `verified` |
| Owner and dates | Owners P5.1 and P6.7. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-004 — Main-menu label and copyright text differs in glyph shape, slant, color, and placement

| Field | Content |
|---|---|
| ID | `P6-BUG-004` |
| Title | Main-menu label and copyright text differs in glyph shape, slant, color, and placement |
| Part and area | `P6.1` — UI text (with `P6.3` renderer text) |
| Checkpoint and scenario | `main-menu`, tick 0 (`frame_0.png`), `parity/inputs/main-menu.txt` (no events), seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/main-menu/original/frame_0.png` (640x480 client crop `(8,31)-(648,511)` of `captures/original/main-menu-windowed.png`) against `captures/parity/main-menu/reimpl/frame_0.png` (interim `examples/text_demo.rs` `main_menu.png`, 640x480 RGBA; not a launcher or replay capture). |
| Severity | `blocker` (gate failure cluster; contributes to the 33.9951% main-menu frame failure) |
| Expected vs actual | Expected: the five menu labels and the copyright line match the original glyph shapes, slant, tint, and placement, and the combined frame is below the 2% gate. Actual baseline: the reimplementation drew upright, thinner glyphs with a 16 px left-shifted copyright (original copyright ink `(274,463)-(639,477)`, reimpl `(258,465)-(599,478)`). Updated 2026-12-17: main-menu glyphs now use the measured D3D7 `(width+1) x (height+1)` rasterization with first/last texel-centre alignment, material-0 spaces advance without the `+1` step, palette colours pass through RGB565 rounding, and the copyright rect `(220,460,420,19)` right-aligns to x=640. Reimplementation ink boxes match the original: `New Game` `(282,92)-(356,103)` and copyright `(274,463)-(639,477)`. After the background 8-bit scaling/quantization pass, the combined `main-menu` frame is **33.9951%** (104,433 / 307,200), still FAIL. Remaining text gap: the original 16-bit capture shows per-pixel bright colour variants such as `rgb(239,235,41)` and `rgb(247,235,41)` plus anti-aliased edge colours, while the flat-colour glyph path emits one colour per palette index. Region breakdown after fix: buttons column `(160,55)-(500,430)` 52,568 / 127,500 = 41.2298%; button labels band `(255,65)-(405,425)` 14,689 / 54,000 = 27.2019%; copyright band `(0,450)-(640,480)` 6,044 / 19,200 = 31.4792%; copyright text crop `(240,455)-(620,480)` 3,461 / 9,500 = 36.4316%. Background/button art differences remain in `P6-BUG-005`. |
| Frame diff | Full `main-menu` frame: **33.9951%** (104,433 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480; baseline 41.7256% (128,181 / 307,200). Diff image: `captures/parity/main-menu/diff/frame_0.png`. |
| Reproduction | 1. Crop `captures/original/main-menu-windowed.png` at `(8,31,648,511)` to `captures/parity/main-menu/original/frame_0.png`.<br>2. `cargo run --example text_demo -- --data 'E:\SteamLibrary\steamapps\common\Soulbringer\data' --out captures/text`<br>3. Copy `captures/text/main_menu.png` to `captures/parity/main-menu/reimpl/frame_0.png`.<br>4. `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`<br>5. Inspect label and copyright crops: `python tools/frame_diff.py captures/parity/main-menu/original/frame_0.png captures/parity/main-menu/reimpl/frame_0.png --threshold 2 --tolerance 2 --json`. |
| Evidence and cause | `src/text/render.rs::draw_main_menu_screen` previously drew labels with `draw_centered_role_text` and `magc.fnt` at nominal glyph sizes, tinted white or `UI_TEXT_SELECTED`, and drew the copyright in approximate rect `(220,461,410,19)`. Baseline evidence showed the original glyph quads occupy `width+1 x height+1` pixels, material-0 spaces advance by width only (fixing "New Game" to 75 px and copyright to 366 px), and copyright is right-aligned to x=640 at y=460. Fixed in `src/text/render.rs` (`draw_menu_glyphs`, `menu_glyph_color`), `src/text/layout.rs` (space advance), and `src/text/ui.rs` (`copyright` rect). Remaining cause is unmodeled 16-bit text colour variation (dominant `rgb(239,235,41)` vs `rgb(247,235,41)` variants). |
| Fix | Partial local fix (uncommitted on 2026-12-17): `src/text/render.rs`, `src/text/layout.rs`, `src/text/ui.rs`; tests updated in `tests/text.rs` and `tests/text_real_data.rs`. Main-menu frame improved 41.7256% -> 35.0312% -> 33.9951% after the background colour path update in `P6-BUG-005`. Still open due to per-pixel text colour variance; see `docs/notes/text-implementation.md` "Phase 6 main-menu parity fixes" and `docs/notes/main-menu-parity.md`. |
| Status | `open` |
| Owner and dates | Owner P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-005 — Main-menu background, border, and button art differs across background regions

| Field | Content |
|---|---|
| ID | `P6-BUG-005` |
| Title | Main-menu background, border, and button art differs across background regions |
| Part and area | `P6.3` — renderer (UI texture sampling/UV) (with `P6.1` UI art layout) |
| Checkpoint and scenario | `main-menu`, tick 0 (`frame_0.png`), `parity/inputs/main-menu.txt` (no events), seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/main-menu/original/frame_0.png` (client crop of `captures/original/main-menu-windowed.png`) against `captures/parity/main-menu/reimpl/frame_0.png` (interim `examples/text_demo.rs` `main_menu.png`). |
| Severity | `blocker` (gate failure cluster; largest area contributor to the 33.9951% main-menu frame failure) |
| Expected vs actual | Expected: menu background tiles, gold borders, medallions, and button frame art match the original pixels within tolerance 2. Actual baseline: 128,181 / 307,200 pixels (41.7256%) differed at tolerance 2; exact-equal pixels 49.8470%. Updated 2026-12-17: the main-menu background is pre-composed on the CPU from the six `.b16` pages with the measured vertex-anchored nearest texel mapping inside fractional 213.33 x 240 cells. The colour path now expands A1R5G5B5 source texels to 8-bit (green via 5-to-6-bit replication `(g5 << 1) | (g5 >> 4)` then 6-to-8-bit replication), applies the measured 8-bit scaling stage `((v * 256 + 127) / 255).min(255)` (equivalent to a 0x80 modulate-2x path), truncates to the RGB565 output surface (`>> 3`, `>> 2`, `>> 3`), and bit-replicates back to 8-bit. The frame diff is **33.9951%** (104,433 / 307,200), a reduction of 23,748 pixels (-7.0365 points) from the 41.7256% baseline and 3,183 pixels (-1.0361 points) from the previous 35.0312% step. Updated region breakdown: buttons column `(160,55)-(500,430)` 52,568 / 127,500 = 41.2298%; left background `(0,0)-(160,480)` 23,361 / 76,800 = 30.4180%; right background `(500,0)-(640,480)` 21,589 / 67,200 = 32.1265%; top band `(0,0)-(640,55)` 9,342 / 35,200 = 26.5398%; bottom band `(0,430)-(640,480)` 8,902 / 32,000 = 27.8188%; left medallion `(0,180)-(160,300)` 8,690 / 19,200 = 45.2604%; right medallion `(480,180)-(640,300)` 8,576 / 19,200 = 44.6667%. Control checks on the original pixels: 77.6% match a source texel exactly and 97.9% are within +/-2 5-bit levels of a texel in a 5 x 5 window; comparing original against the transformed point-sampled source at the measured mapping gives ~64.5% background pixel agreement, and a point model beats bilinear (59.4%) and bicubic/Lanczos fits in optimized L1. Tolerance detail after fix: exact 66.0049%, delta 3-4 2.5641%, delta 5-8 13.0026%, delta 9-16 5.8158%, delta 17-64 10.1361%, delta >64 2.4766%. |
| Frame diff | **33.9951%** (104,433 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480; previous 35.0312% (107,616 / 307,200), baseline 41.7256% (128,181 / 307,200). Diff image: `captures/parity/main-menu/diff/frame_0.png`. |
| Reproduction | 1. Stage `captures/parity/main-menu/original/frame_0.png` and `captures/parity/main-menu/reimpl/frame_0.png` as in `P6-BUG-004`.<br>2. `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`<br>3. View `captures/parity/main-menu/diff/frame_0.png` and compare background/button regions with `python tools/frame_diff.py`. |
| Evidence and cause | Baseline `src/text/render.rs::draw_main_menu_tiles` drew the six `.b16` pages as quads with `UvRect::FULL` under the renderer's fractional-center nearest convention, and the original capture is 16-bit RGB565 output (red/blue have 32 levels, green 64 levels) with vertex-anchored tile sampling. Measured across the six cells, the original mapping matches `floor(local_x * 1.1972)` and `floor(local_y * 1.0625)` inside the fractional 213.33 x 240 cells; the colour path in `src/text/render.rs::compose_main_menu_background` now applies the 8-bit scale-and-truncate RGB565 round-trip described above, loaded as `TextUiAssets::main_menu_background` and drawn by `draw_main_menu_tiles`; synthetic fixtures without the six pages keep the placeholder path. Residual cause (`docs/notes/main-menu-parity.md`): about 34% of pixels still differ by 1-2 5-bit steps along gradients/edges, concentrated on the gold rings, medallions, and button frames. The residual is not removed by per-tile or global affine shifts, single-axis or two-axis bilinear, bicubic/Lanczos, wider box/Gaussian kernels, mip blending, or quadratic/homography warps: the original 640x480 capture appears to sample the six 256x256 pages with a slightly different per-pixel resampling/filter phase than the clean-room vertex-anchored nearest path, and no affine model reproduces it at the source resolution. |
| Fix | Partial local fix (uncommitted on 2026-12-17): `src/text/render.rs` pre-composed RGB565 background with 8-bit scale/truncate colour path; tests updated in `tests/text_real_data.rs` (17 live textures). Main-menu frame 41.7256% -> 35.0312% -> 33.9951%. Still open: residual texel-selection/filter mismatch keeps the gate failed. |
| Status | `open` |
| Owner and dates | Owners P6.3 and P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-006 — `eriv` gameplay HUD overlay differs in right action panel and bottom bar

| Field | Content |
|---|---|
| ID | `P6-BUG-006` |
| Title | `eriv` gameplay HUD overlay differs in right action panel and bottom bar |
| Part and area | `P6.1` — UI HUD (with `P6.3` renderer) |
| Checkpoint and scenario | `eriv-arrival`, tick 100 (`frame_100.png`), `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/eriv-arrival/original/frame_100.png` (post-ferryman gameplay client crop) against `captures/parity/eriv-arrival/reimpl/frame_100.png` (headless replay frame with world plus HUD overlays from `render_session_frame`). `checkpoint_100.json` reports dialogue closed, player `P` at `hp = 100`, `max_hp = 100`, `gold = 7`, and four living characters. |
| Severity | `blocker` (gate failure cluster; the HUD overlay regions alone exceed the 2% gate) |
| Expected vs actual | Expected: the right action panel and bottom HUD bar match the original 640x480 HUD tiles, fills, labels, and state within tolerance 2. Actual on the current tree: the replay draws the render3d HUD from `.b16` pages via `src/render3d/hud.rs::draw_hud` (nearest-filtered tiles, 15-row gauge fills at the measured destinations, `CUT`/`CUT LOW`/`COMBO` label baselines, slot dots, cursor, compass), not the earlier text `HudLayout` mock. Measured regions on the current 67.7702% frame: HUD right panel `(536,0)-(640,420)` = 22,542 / 43,680 = **51.6071%** of the region (7.3379% of the frame). Right upper `(536,0)-(640,240)` = 14,416 / 24,960 = 57.7564%. Right lower `(536,240)-(640,420)` = 8,126 / 18,720 = 43.4081%. HUD bottom bar `(0,420)-(640,480)` = 25,892 / 38,400 = **67.4271%** of the region (8.4284% of the frame). Bottom left `(0,420)-(320,480)` = 14,542 / 19,200 = 75.7396%. Bottom right `(320,420)-(640,480)` = 11,350 / 19,200 = 59.1146%. Wave-3 diagnostics: flat black rows match page 73 palette colours exactly, while colored/gold border rows and fills contain ±1 RGB565-step variants not produced by direct nearest or bilinear sampling (`P6-BUG-010`); `CUT` glyph height is 6 px vs the 5 px glyph path (1 px difference); compass/weapon sword remain approximate. The original frame shows the ornate right action panel and bottom bar with compass, orbs, health/mana fills, and enemy/portrait elements. |
| Frame diff | Full `eriv-arrival` frame: **67.7702%** (208,190 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480. HUD right panel 51.6071% of region, HUD bottom bar 67.4271% of region. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. World-renderer mismatch is tracked in `P6-BUG-001` and `P6-BUG-008`..`P6-BUG-012`; HUD colour/filter residual is split into `P6-BUG-010`. |
| Reproduction | 1. Run the replay command in `P6-BUG-001` reproduction steps.<br>2. Copy `frame_100.png` to `captures/parity/eriv-arrival/reimpl/frame_100.png` (or use `--run-replay --verify-determinism`).<br>3. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`<br>4. Inspect `captures/parity/eriv-arrival/diff/frame_100.png` and the HUD region crops. |
| Evidence and cause | `src/render3d/hud.rs` (`HUD_B16_PAGES`, `standard_hud_tiles`, `draw_hud`) defines the current HUD tile/fill/label path; `src/app/terrain.rs::hud_state_from_session` binds player health/mana and keeps the enemy bar suppressed (`None`) because the arrival reference has no enemy bar; `src/app/terrain.rs::draw_scene` draws the HUD after snow. `docs/notes/render3d-wave3.md` records the measured fill/label tuning, the page 73/74/75/76 diagnostics, and remaining gaps: gold-border/fill ±1 RGB565-step variants (`P6-BUG-010`), 1 px `CUT` glyph height, approximate compass/weapon sword, and unverified enemy-bar selection. The Model-0 legacy text HUD (`src/text/render.rs::draw_hud_screen`) is only a fallback when render3d HUD assets fail to load. |
| Fix | Partial fixes landed in `66c7c05` (full HUD composition from `.b16` pages) and `9a86353` (15-row gauge fills, measured destinations, label baselines, palette-preserving white tint). Still open: HUD colour/filter residual and approximate compass/weapon/label details. |
| Status | `open` |
| Owner and dates | Owner P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-007 — Replay `meta.json` echoes per-run staging paths so `--run-replay --verify-determinism` rejects a deterministic replay

| Field | Content |
|---|---|
| ID | `P6-BUG-007` |
| Title | Replay `meta.json` echoes per-run staging paths so `--run-replay --verify-determinism` rejects a deterministic replay |
| Part and area | `P6.8` — parity harness (with `P5.1` replay metadata) |
| Checkpoint and scenario | `eriv-arrival`, tick 100, `parity/inputs/eriv-arrival.txt`, seed 0, default profile. Harness run: `python tools/parity_run.py --parity-dir <temp parity dir> --only eriv-arrival --run-replay --verify-determinism --replay-cmd "target\debug\opensoulbringer.exe replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}" --json` with `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`. |
| Severity | `blocker` (spec break: the automated replay determinism gate fails for a deterministic replay, so `--run-replay --verify-determinism` cannot stage real replay outputs) |
| Expected vs actual | Expected: the harness runs the replay twice in separate staging directories and requires byte-identical frames, state JSON, and metadata, then stages the outputs and evaluates the checkpoint. Actual baseline: `meta.json` SHA-256 differed (`d3435ec5...` vs `05871cc8...`) because `commands` and `replay.frames_dir` echoed per-run staging paths; the harness exited 1 with `nondeterministic replay output for 'eriv-arrival': differing files between repeated runs: meta.json`. Fixed and committed in `e999334` (`src/app/replay.rs` metadata path normalization, `tests/replay_cli.rs` byte-identical meta assertion). Re-verified 2026-12-17 on the current tree with the updated `eriv-arrival` input and `--camera capture`: `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json` (with `target\debug` on `PATH`) ran `replay.runs = 2` with `replay.deterministic = true`, `replay.errors = []`, and staged `reimpl/frame_100.png` and normalized `meta.json`. The checkpoint still fails only on the frame diff (`67.7702%`, 208,190 / 307,200) from `P6-BUG-001`, `P6-BUG-006`, and `P6-BUG-008`..`P6-BUG-012`. |
| Frame diff | `n/a` for this harness determinism bug. The restaged `eriv-arrival` frame is compared under `P6-BUG-001`/`P6-BUG-006` (current tree 67.7702%, 208,190 / 307,200, FAIL). |
| Reproduction | 1. Set `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'` and prepend `target\debug` to `PATH` so `opensoulbringer` resolves.<br>2. Run `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json` (uses the manifest `reimpl_command` with `--camera capture`).<br>3. Report shows `replay.runs = 2`, `replay.deterministic = true`, `replay.errors = []`; no `meta.json` determinism error. The frame gate still exits 1 on the 67.7702% diff.<br>4. `cargo test --test replay_cli` asserts two runs into different staging directories write byte-identical `meta.json` with no staging paths. |
| Evidence and cause | `src/app/replay.rs::write_replay_meta` previously wrote `commands: std::env::args().collect()` and `replay.frames_dir: args.frames_dir.display()`; both included the per-run staging directory. Fix: `normalize_command_args` reduces argv[0] to its file name, replaces path-valued flags (`--config`, `--data-root`, `--save-dir`, `--checkpoint-dir`, `--frames-dir`, `--inputs`, `--save`, `--save-on-exit`) and path-looking arguments with `<path>`, keeps non-path flags/values, and `normalized_path_echo` writes `<path>` for present `replay.inputs`/`frames_dir`/`save_on_exit`/`save`. `snapshot.config_path` becomes `<config>` while `config_sha256`, `effective` settings, `seed`, `tick`, `dimensions`, `parity_affecting`, and checkpoint ticks stay intact. `tests/replay_cli.rs` now runs both replays with `--save-on-exit` and asserts `meta.json` bytes are identical and contain no staging paths. |
| Fix | Committed in `e999334` (`src/app/replay.rs`: `normalize_command_args`, `normalized_path_echo`, `<config>` snapshot path; `tests/replay_cli.rs`: byte-identical meta assertion). Determinism re-verified on `eriv-arrival` on 2026-12-17 via `python tools/parity_run.py --only eriv-arrival --run-replay --verify-determinism --write-diff --json` with the updated input and `--camera capture`: `replay.runs = 2`, `replay.deterministic = true`. Other replay checkpoints (`tpalace-preview`, pending captures) were not rerun, so status remains `fixed` rather than `verified`. |
| Status | `fixed` |
| Owner and dates | Owners P6.8 and P5.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-008 — `eriv` player/character sprite uses a `Brigand1` part-stack placeholder

| Field | Content |
|---|---|
| ID | `P6-BUG-008` |
| Title | `eriv` player/character sprite uses a `Brigand1` part-stack placeholder |
| Part and area | `P6.3` — renderer (sprites) |
| Checkpoint and scenario | `eriv-arrival`, tick 100 (`frame_100.png`), `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`, `--load save-1 --camera capture`. Pair: `captures/parity/eriv-arrival/original/frame_100.png` against `captures/parity/eriv-arrival/reimpl/frame_100.png`. |
| Severity | `major` (visible sprite mismatch above the 2% gate; contributor to `P6-BUG-001`) |
| Expected vs actual | Expected: the player and visible characters match the original `.ty7` profile/part assembly, palette, pose, and anchor in the arrival frame. Actual: the app draws one placeholder profile from the first level code directory that has `Brigand1` (`src/app/terrain.rs::default_character_setup`: `ER1`, anchor `(267, 293)`, height 64 px, rotation 0, elevation 1.9635), matching `examples/render3d_scene.rs` defaults. Wave-2 diagnostics measured the player placeholder region at 98% diff (MAE 25); reference player pixel colours are not in the shipped `ER1`/`ER2` b16 page decode under either green expansion tested. |
| Frame diff | Full `eriv-arrival` frame **67.7702%** (208,190 / 307,200), 640x480, tolerance 2, threshold 2% — FAIL. Player/character region residual is a sub-contribution recorded in `docs/notes/render3d-wave3.md` and `docs/notes/render3d-wave2.md`; local diff `captures/parity/eriv-arrival/diff/frame_100.png`. |
| Reproduction | 1. Run the replay command in `P6-BUG-001` reproduction steps with `--camera capture`.<br>2. Compare the player/character region in `captures/parity/eriv-arrival/reimpl/frame_100.png` against `captures/parity/eriv-arrival/original/frame_100.png` and the diff image.<br>3. Reference comparison sample: `captures/parity_render3d/eriv_full_capture_camera.png`. |
| Evidence and cause | `src/app/terrain.rs::default_character_setup` hardcodes the `Brigand1` profile search and placeholder pose; `src/render3d/sprites.rs` assembles parts from `.ty7` profiles/pages (`CharacterProfile`, `CharacterPages`, `compose_character_sprites`) but the exact arrival profile, part selection, palette decode, and pose are unresolved. `docs/notes/render3d-wave3.md` "Dominant remaining error clusters" and "Remaining gaps" records the placeholder and the palette finding. |
| Fix | none; open. Requires resolving the original `.ty7` profile/part assembly and arrival character pose/palette in P6.3. |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-009 — `.spt` shape types 1..8 fall back to the normal quad

| Field | Content |
|---|---|
| ID | `P6-BUG-009` |
| Title | `.spt` shape types 1..8 fall back to the normal quad |
| Part and area | `P6.3` — renderer (terrain) |
| Checkpoint and scenario | `eriv-arrival`, tick 100, `parity/inputs/eriv-arrival.txt`, seed 0, `--load save-1 --camera capture`. Also affects the default-camera and other-map terrain views. |
| Severity | `minor` (fidelity gap; none of the skipped special cells are visible in the capture view) |
| Expected vs actual | Expected: all `.spt` shape types reconstruct their original polygons/walls. Actual: `src/render3d/terrain.rs::build_terrain` reconstructs `.spt` type 0 (box top + side walls from `has_spt` bits) and type 9 (full top quad), while types 1..8 increment `special_types_skipped` and keep the normal terrain quad fallback. The wave-3 capture camera reports 11 skipped special cells on the default-camera diagnostic path; none are visible in the capture view, so this does not explain the 67.7702% capture diff but can affect other camera angles and maps. |
| Frame diff | `n/a` for the capture view (not visible in the `eriv-arrival` capture camera frame; full frame remains 67.7702%). |
| Reproduction | 1. Run `cargo test --test render3d_real_data -- --ignored --nocapture` to inspect `special_types_skipped` in the terrain stats.<br>2. Inspect `src/render3d/terrain.rs` lines around the `special_types_skipped` branch. |
| Evidence and cause | `src/render3d/terrain.rs::build_terrain` comments at the type 1..8 branch ("Polygons for types 1..8 are not reconstructed in wave 1; the normal quad above remains the documented fallback") and increments `TerrainRenderStats::special_types_skipped`. `docs/notes/render3d-wave3.md` "Remaining gaps" item 5 records that `.spt` types 1..8 still use the fallback (11 skipped on the default camera, none visible in the capture view). |
| Fix | none; open. Planned in P6.3 terrain special-shape reconstruction. |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-010 — `eriv` HUD gold borders and fills still differ due to unresolved RGB565/filter path

| Field | Content |
|---|---|
| ID | `P6-BUG-010` |
| Title | `eriv` HUD gold borders and fills still differ due to unresolved RGB565/filter path |
| Part and area | `P6.1` — UI HUD (with `P6.3` renderer) |
| Checkpoint and scenario | `eriv-arrival`, tick 100 (`frame_100.png`), `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`, `--load save-1 --camera capture`. |
| Severity | `blocker` (gate failure; dominates the HUD residual) |
| Expected vs actual | Expected: HUD tiles, gold borders, gauge fills, labels, slot dots, compass, weapon box, and cursor match the original pixels within tolerance 2. Actual on the current frame: flat black rows of the right column match `tpage73.b16` palette colours 100%, but the gold border rows contain colours that are not in the page palette and are mostly within one RGB565 quantization step. Right column `(536,0)-(640,420)` = 22,542 / 43,680 = 51.6071% (upper 57.7564%, lower 43.4081%); bottom bar `(0,420)-(640,480)` = 25,892 / 38,400 = 67.4271% (bottom-mid 65.33%). Wave-3 controls: `FilterMode::Linear` for HUD quads worsened right column 51.71% -> 57.89% and bottom 67.64% -> 69.69%; decoding b16 green as `g5 << 1` changed right 51.71% -> 51.82% and bottom 67.64% -> 67.77% (reverted); `tpage74.b16`/`tpage76.b16` do not contain the reference bottom-bar gold-border colours directly. `CUT` glyph height is 6 px vs the 5 px glyph path; compass/weapon sword remain approximate. |
| Frame diff | Full `eriv-arrival` frame **67.7702%** (208,190 / 307,200), 640x480, tolerance 2, threshold 2% — FAIL. HUD right panel 51.6071% of region, HUD bottom bar 67.4271% of region. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. |
| Reproduction | 1. Run `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`.<br>2. Inspect the right column `(536,0)-(640,420)` and bottom bar `(0,420)-(640,480)` in `captures/parity/eriv-arrival/diff/frame_100.png`.<br>3. Compare page palettes (`data/tpage73.b16`..`tpage77.b16`, `tpage89.b16`) against reference pixel colours as recorded in `docs/notes/render3d-wave3.md`. |
| Evidence and cause | `src/render3d/hud.rs` draws nearest-filtered HUD tiles (`FilterMode::Nearest`), gauge fills from `tpage77.b16`, labels via `FontSet`/`GlyphPages`, slot dots, cursor, and compass; `src/render3d/pages.rs::decode_b16_page_rgba` expands A1R5G5B5 texels; `src/render3d/compose.rs::quantize_rgb565_buffer` and `src/app/common.rs::render_session_frame` apply RGB565 output quantization. `docs/notes/render3d-wave3.md` "HUD study findings" and "Remaining gaps" item 1 record the ±1 RGB565-step variants and conclude the original path is likely a D3D7 filtering/modulation or dithering state not yet identified. |
| Fix | Partial fixes landed in `66c7c05` and `9a86353` (HUD tiles/fills/labels from `.b16` pages, nearest filtering, measured fill destinations, label baselines). Still open: exact colour modulation/filter/dither path, 1 px label glyph height, compass/weapon art. |
| Status | `open` |
| Owner and dates | Owners P6.1 and P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-011 — `eriv` `.ob` object pass residual shading, order-table ties, and wall UV/brightness

| Field | Content |
|---|---|
| ID | `P6-BUG-011` |
| Title | `eriv` `.ob` object pass residual shading, order-table ties, and wall UV/brightness |
| Part and area | `P6.3` — renderer (objects) |
| Checkpoint and scenario | `eriv-arrival`, tick 100 (`frame_100.png`), `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`, `--load save-1 --camera capture`. Affects the house, crates/barrel, and other `.ob` placements in the arrival view. |
| Severity | `major` (visible object shading/UV mismatch above the 2% gate; contributor to `P6-BUG-001`) |
| Expected vs actual | Expected: `.ob` object lighting, fade/shade, draw order, and wall panel UVs match the original. Actual: the replay draws `.ob` batches nearest-filtered (`src/render3d/objects.rs`, changed from linear in wave 3), which reduced full-frame tolerance-2 diff and sharpened wall/roof/crate texels, but the object lighting constant `0x0041e028`, order-table tie handling, and wall panel brightness/UV offsets still differ (house wall MAE 16.5 in wave 3; wave-3 subregions include house 67.90% diff; wave-2 clusters: house wall 94.4% diff MAE 17.5, crates/barrel 84-97%). |
| Frame diff | Full `eriv-arrival` frame **67.7702%** (208,190 / 307,200), 640x480, tolerance 2, threshold 2% — FAIL. World `(0,0)-(536,420)` 70.9648% of region. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. |
| Reproduction | 1. Run `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`.<br>2. Inspect house/crate/object regions in the diff image and compare with `captures/parity_render3d/eriv_full_capture_camera.png`.<br>3. Run `cargo test --test render3d_real_data -- --ignored --nocapture` for object placement/triangle stats. |
| Evidence and cause | `src/render3d/objects.rs` implements `ObModel` parsing, `build_objects`, `draw_object_mesh`, and the object render options (`ObjectRenderOptions` with retail shade and no backface cull); the nominal bucket-2 linear state is exposed for calibration at line ~587. `docs/notes/render3d-wave3.md` "Remaining gaps" item 4 and "Dominant remaining error clusters" record the object lighting constant `0x0041e028`, order-table ties, and wall panel brightness/UV offsets. |
| Fix | Partial: `9a86353` switched `.ob` batches to nearest filtering. Open: exact retail object shade/fade model, order-table tie/upper-bucket behavior, wall UV/brightness offsets. |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-012 — `eriv` snow overlay RNG and app alpha differ from reference/wave-3 composition

| Field | Content |
|---|---|
| ID | `P6-BUG-012` |
| Title | `eriv` snow overlay RNG and app alpha differ from reference/wave-3 composition |
| Part and area | `P6.3` — renderer (effects/app integration) |
| Checkpoint and scenario | `eriv-arrival`, tick 100 (`frame_100.png`), `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`, `--load save-1 --camera capture`. |
| Severity | `minor` (low-contrast snow specks; 142 pixels differ from the wave-3 composition sample and snow residual contributes to `P6-BUG-001`) |
| Expected vs actual | Expected: snow positions, timing, size, brightness, and alpha match the original `CueSnow` overlay and the render3d full-frame composer. Actual: replay uses the deterministic xorshift generator in `src/render3d/compose.rs::snow_particles` seeded with `seed 0`, `tick = session.tick_count()` (100 at capture), `count 110`, size 1/2 px, brightness 150..240; this matches the wave-3 sample positions but `src/app/terrain.rs::draw_scene` draws them with alpha `210` while `src/render3d/compose.rs::render_full_frame` uses alpha `225`. Comparing the replay frame to `captures/parity_render3d/eriv_full_capture_camera.png` shows 142 differing pixels (max channel delta 17), all on low-contrast snow specks. Both frames have the same 208,190 differing pixels vs the original (67.7702%), because the 142 snow pixels lie inside regions already differing above tolerance 2; the alpha difference changes snow shade but not the tolerance-2 count. The generator is not the original `CueSnow` RNG, so original snow positions/timing are not reproduced. |
| Frame diff | Full `eriv-arrival` frame **67.7702%** (208,190 / 307,200), 640x480, tolerance 2, threshold 2% — FAIL. 142 pixels differ between the replay frame and `captures/parity_render3d/eriv_full_capture_camera.png` at tolerance 0 (max delta 17). Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. |
| Reproduction | 1. Run the replay command in `P6-BUG-001` reproduction steps.<br>2. Compare `frame_100.png` against `captures/parity_render3d/eriv_full_capture_camera.png` with `python tools/frame_diff.py` / NumPy; the 142 differing pixels are snow specks.<br>3. Inspect `src/app/terrain.rs` snow color alpha vs `src/render3d/compose.rs` snow alpha. |
| Evidence and cause | `src/render3d/compose.rs::SnowOptions` (enabled, seed 0, tick 100, count 110), `snow_particles`, and `render_full_frame` snow pass use `Color::rgba(brightness, brightness, brightness, 225)`. `src/app/terrain.rs::TerrainView::draw_scene` builds `SnowOptions { tick: session.tick_count(), ..Default::default() }` and uses `Color::rgba(brightness, brightness, brightness, 210)`. `docs/notes/render3d-wave3.md` "Changes applied" item 5 and "Remaining gaps" item 6 record the snow tuning and that the deterministic generator does not reproduce original `CueSnow` positions/timing. |
| Fix | Partial: wave-3 snow tuning (`9a86353`) reduced sky diff 14.8% -> 13.2% with 110 particles. Open: align app/composer snow alpha (210 vs 225) and determine original `CueSnow` RNG/state. |
| Status | `open` |
| Owner and dates | Owner P6.3. Opened 2026-12-17. Last update 2026-12-17. |

## P7-BUG-001 - Generated-save reload loses live NPC positions, player facing, and character profiles

| Field | Content |
|---|---|
| ID | `P7-BUG-001` |
| Title | Generated-save reload loses live NPC positions, player facing, and character profiles |
| Part and area | `P7.4` - gameplay and save (with `P7.3` content audit) |
| Checkpoint and scenario | `original_generated_save_reload_gap_diagnostic` in `tests/content_playthrough_real_data.rs`: `eriv` arrival, gift flow, save to temp dir, reload in fresh session, seed 11 (original session) / 111 (reload). No parity checkpoint ID yet. |
| Severity | `blocker` (save data loss; non-blocking for the preview build but blocks P7.3/P7.4 save parity) |
| Expected vs actual | Expected: live character positions, facing, and profiles round-trip through a generated save. Original gap: `P` facing `-1.5887156` became `0.785315` (map start angle); `ALLIS` position `(1155, 3196, 576)` became `(20097, 4185, 240)`; `ALLIS` profile `Mcitizen_AllisHam` became `ALLIS`. Resolved 2026-12-18: `s_live.json` restores position, facing, profile, model, visibility, and `mcap`; windowed slot/directory loads no longer call the `eriv` preview start. The real-data diagnostic now reports `KNOWN GENERATED-SAVE RELOAD GAPS: []`. |
| Frame diff | `n/a` (state mismatch). |
| Reproduction | `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'; cargo test --test content_playthrough_real_data original_generated_save_reload_gap_diagnostic -- --ignored --nocapture --test-threads=1` |
| Evidence and cause | Original cause: `docs/notes/content-audit.md` section 4; `MainSave` character records lack positions/profile names and reload recomputed positions from map starts/named points; windowed `enter_game` forced `pP_TALK`. Fix: `s_live.json` schema 2 in `src/save/live_state.rs` and `src/session/persistence.rs`, plus `GameEntryOrigin` in `src/app/window.rs` so only fresh New Game uses the preview start. |
| Fix | `b802940` (`src/save/live_state.rs`, `src/session/persistence.rs`, `src/app/window.rs`, `tests/save_live_state.rs`, `tests/app_window.rs`). Tests: generated save/load round trip, real-data diagnostic, local original-slot matrix, windowed save/quit/relaunch/load. |
| Status | `fixed` |
| Owner and dates | Owner P7.4, with P7.3. Opened 2026-12-17. Last update 2026-12-18. |

## P7-BUG-002 - Door key lists are lost across generated-save reload

| Field | Content |
|---|---|
| ID | `P7-BUG-002` |
| Title | Door key lists are lost across generated-save reload |
| Part and area | `P7.3` - gameplay and save |
| Checkpoint and scenario | `original_generated_save_reload_gap_diagnostic`, `eriv` gift flow save/reload: door `dallis` keys. |
| Severity | `major` (state mismatch, save data loss) |
| Expected vs actual | Expected: `dallis` keys `["allis_key"]` after reload. Original gap: `[]` because the save adapter had no key field. Fixed: door keys use the native `DOORKEY` section in `s_script.sav`, apply on load, and round-trip on generated saves. |
| Frame diff | `n/a` (state mismatch). |
| Reproduction | Same test command as `P7-BUG-001`; also `cargo test --test save_live_state -- --ignored --test-threads=1`. |
| Evidence and cause | Original cause: `docs/notes/content-audit.md` section 4; `DoorRecord` has no key list. Fix: typed `DOORKEY` helpers in `src/save/script_save.rs` and canonical save/apply in `src/session/persistence.rs`. |
| Fix | `7003ac4` (DOORKEY persistence) and `b802940` (extended live-state round-trip tests and validation). |
| Status | `fixed` |
| Owner and dates | Owner P7.3, with P7.4. Opened 2026-12-17. Last update 2026-12-18. |

## P7-BUG-003 - AI actor/controller state, `next_actor_id`, and character numeric IDs reset on generated-save reload

| Field | Content |
|---|---|
| ID | `P7-BUG-003` |
| Title | AI actor/controller state, `next_actor_id`, and character numeric IDs reset on generated-save reload |
| Part and area | `P7.4` - AI and save |
| Checkpoint and scenario | `original_generated_save_reload_gap_diagnostic`, `eriv` gift flow save/reload. |
| Severity | `major` (state mismatch) |
| Expected vs actual | Expected: live AI targets/controllers/animation state, `next_actor_id = 5`, and `ER_SPIDER_2 = CharacterId(4)` survive reload. Original gap: actors reloaded idle, `next_actor_id = 4`, and `ER_SPIDER_2 = CharacterId(3)`. Fixed: `s_live.json` schema 2 restores character IDs, `next_character_id`, all AI actors and controller stacks with goals/paths/flags/targets, AI RNG, `next_actor_id`, and combat slots/RNG. |
| Frame diff | `n/a` (state mismatch). |
| Reproduction | Same test command as `P7-BUG-001`; also `cargo test --test save_live_state generated_save_restores_ai_combat_presentation_and_character_state`. |
| Evidence and cause | Original cause: `docs/notes/content-audit.md` section 4; opaque `s_ai.sav` and character IDs reassigned from spawn order. Fix: `LiveAiState`/`LiveController` sidecar DTOs and restore in `src/session/persistence.rs`, `EntityStore::restore_character`, and `CombatState::slot_states`/`restore_slot_states`. `s_ai.sav` stays opaque/minimal; live AI restore is sidecar-driven. |
| Fix | `b802940` (`src/save/live_state.rs`, `src/session/persistence.rs`, `src/entity/store.rs`, `src/combat/state.rs`, `src/ai/engine.rs`, tests). |
| Status | `fixed` |
| Owner and dates | Owner P7.4. Opened 2026-12-17. Last update 2026-12-18. |

## P7-BUG-004 - `current_script` and `player_model` presentation state reset on generated-save reload

| Field | Content |
|---|---|
| ID | `P7-BUG-004` |
| Title | `current_script` and `player_model` presentation state reset on generated-save reload |
| Part and area | `P7.4` - script and presentation save |
| Checkpoint and scenario | `original_generated_save_reload_gap_diagnostic`, `eriv` gift flow save/reload. |
| Severity | `major` (state mismatch) |
| Expected vs actual | Expected: `current_script = hcompass.s` and `player_model = PCstage1` after reload. Original gap: `current_script = eriv.s` and `player_model = None`. Fixed: `build_script_save` preserves the live `current_script` in the `s_script.sav` header; `s_live.json` restores `player_model` and presentation/camera state. |
| Frame diff | `n/a` (state mismatch). |
| Reproduction | Same test command as `P7-BUG-001`; also `cargo test --test save_live_state generated_save_restores_ai_combat_presentation_and_character_state`. |
| Evidence and cause | Original cause: `docs/notes/content-audit.md` section 4; `build_script_save` overwrote `current_script` with the active level script and presentation was reset on load. Fix: live `current_script` retention in `src/session/persistence.rs`, schema 2 `player_model`/`presentation` persistence and restore. |
| Fix | `b802940` (`src/session/persistence.rs`, `src/save/live_state.rs`, `src/session/presentation.rs`, tests). |
| Status | `fixed` |
| Owner and dates | Owner P7.4. Opened 2026-12-17. Last update 2026-12-18. |

## P7-BUG-005 - Original install has documented missing optional assets (wavs, music, portraits, unused model)

| Field | Content |
|---|---|
| ID | `P7-BUG-005` |
| Title | Original install has documented missing optional assets (wavs, music, portraits, unused model) |
| Part and area | `P7.3` - content audit |
| Checkpoint and scenario | `original_asset_reference_audit` / `original_missing_asset_gap_diagnostic` across all 58 maps and 69 scripts. |
| Severity | `quirk` (gaps exist in the original installation; loaders tolerate them) |
| Expected vs actual | Expected: all referenced assets resolve. Actual: `wavs.dat` rows 2/718/766 (`ig_106.wav`, `m-f-ex1.wav`, `scaree.wav`); script music `rpg13.wav`, `rpg25.wav`, `rpg29.wav`, `rpg32.wav`; cinfo portraits `dwarevl.bin`, `gargosdmn.bin`, `gargoshmn.bin`, `vampire.bin`; script `blood.s` line 103 typo `lghtstrl.bin` (install has `LGHTSTLR.bin`); unused `dhex1: Bpoly.ob`. Required loader paths (terrain pages, 65 `.b16` containers/968 pages, 1,001 `.ob` placement refs, 328 `.ty7` profiles/3,796 parts, fonts, glyph pages, 378 `wsfx.dat` records, `intro.bik`) have zero missing/errors. |
| Frame diff | `n/a` (asset audit). |
| Reproduction | `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'; cargo test --test content_playthrough_real_data original_asset_reference_audit original_missing_asset_gap_diagnostic -- --ignored --nocapture --test-threads=1` |
| Evidence and cause | `docs/notes/content-audit.md` sections 2-4. Missing files are absent from the shipped install itself; typo in `blood.s`; unused model-list entry. |
| Fix | n/a - documented original-data gaps. Keep loaders tolerant with clear warnings; no action for release gate. |
| Status | `open` (documented quirk) |
| Owner and dates | Owner P7.3. Opened 2026-12-17. Last update 2026-12-17. |

## Adding a bug

1. Allocate the next unused `P6-BUG-<nnn>`.
2. Copy the 12-row field table and fill every row. Link the checkpoint ID and `bug-ids.txt` entry.
3. Add an index row at the top.
4. Record the measured frame diff or state comparison in the parity report.
5. Update the status only with evidence; include the rerun command and result when moving to `verified`.
