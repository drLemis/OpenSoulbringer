# OpenSoulbringer Bug Log

Status: Wave 0 seeded on 2026-12-17. First measured parity checkpoint pass updated on 2026-12-17 (Phase 5.2 / P6.8).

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
| P6-BUG-001 | `eriv` arrival frame differs 88.8678% from original (world renderer, camera, sprites) | P6.3 / renderer (world) | blocker (gate failure) | open | P6.3 |
| P6-BUG-002 | No matching headless replay checkpoint for original `eriv` arrival/dialogue/HUD capture | P6.8 / harness (with P6.1) | blocker | fixed | P6.8, P6.1 |
| P6-BUG-003 | Launcher GUI launch reaches engine argument rejection until engine CLI is wired | P6.7 / config and launcher CLI (with P5.1) | blocker | verified | P5.1, P6.7 |
| P6-BUG-004 | Main-menu label and copyright text differs in glyph shape, slant, color, and placement | P6.1 / UI text (with P6.3) | blocker (gate failure) | open | P6.1 |
| P6-BUG-005 | Main-menu background, border, and button art differs across background regions | P6.3 / renderer (UI texture sampling, with P6.1) | blocker (gate failure) | open | P6.3, P6.1 |
| P6-BUG-006 | `eriv` gameplay HUD overlay differs in right action panel and bottom bar | P6.1 / UI HUD (with P6.3) | blocker (gate failure) | open | P6.1 |
| P6-BUG-007 | Replay `meta.json` echoes per-run staging paths so `--run-replay --verify-determinism` rejects a deterministic replay | P6.8 / parity harness (with P5.1) | blocker (spec break) | fixed | P6.8, P5.1 |

## P6-BUG-001 — `eriv` arrival frame differs 88.8678% from original (world renderer, camera, sprites)

| Field | Content |
|---|---|
| ID | `P6-BUG-001` |
| Title | `eriv` arrival frame differs 88.8678% from original (world renderer, camera, sprites) |
| Part and area | `P6.3` — renderer (world) |
| Checkpoint and scenario | `eriv-arrival`, tick 100, `parity/inputs/eriv-arrival.txt`, seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/eriv-arrival/original/frame_100.png` (640x480 client crop of `captures/original/map-eriv.png` after the `ER_JETTY` ferryman arrival dialogue in `eriv`) against `captures/parity/eriv-arrival/reimpl/frame_100.png` (headless `opensoulbringer replay --inputs parity/inputs/eriv-arrival.txt --load save-1 --checkpoint-ticks 100 --ticks 100 --parity --seed 0`). Tick 100 is the aligned checkpoint approximation because the original capture is a static post-dialogue screen capture with no simulation tick clock. |
| Severity | `blocker` (fails the 2% frame-parity gate; also a major visible world-rendering gap) |
| Expected vs actual | Expected: fewer than 2% differing pixels (strictly below 6,144 of 307,200) at threshold 2%, tolerance 2. Actual: 273,002 / 307,200 differing pixels = **88.8678%**. World viewport `(0,0)-(536,420)`: 218,256 / 225,120 = 96.9510% of the region (71.0469% of the frame). World center `(150,100)-(450,350)`: 74,097 / 75,000 = 98.7960% of the region (24.1201% of the frame). The original frame shows the oblique 3D gameplay view: snowy village terrain, house, tree, crates, path, player, NPC, sky, and lighting. The reimplementation frame shows the full-map orthographic top-down tile grid from the Phase 4/5.1 preview renderer. It has no original oblique camera, terrain geometry/slope/UV/lighting, models, sprites, sky, or draw-order/blend parity. The HUD overlay mismatch is tracked separately in `P6-BUG-006`. The Phase 4.1 preview `captures/world/eriv.png` measured 97.1595% (298,474 / 307,200) against the same original frame. The replay frame differs from that preview by 26.1169% because `render_session_frame` adds HUD overlays. |
| Frame diff | **88.8678%** at tolerance 2, threshold 2% — FAIL, 640x480, 307,200 total pixels, 273,002 differing pixels. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. Earlier preview baseline: 97.1768% (298,527 / 307,200) and 97.1595% (298,474 / 307,200). |
| Reproduction | 1. `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`<br>2. `target\debug\opensoulbringer.exe replay --inputs parity/inputs/eriv-arrival.txt --load save-1 --checkpoint-dir <dir> --frames-dir <dir> --checkpoint-ticks 100 --parity --seed 0 --ticks 100`<br>3. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`<br>4. Exit code is 1, `passed` is false, percentage is 88.8678% (273,002 / 307,200). |
| Evidence and cause | `docs/notes/world-implementation.md` sections "Simplifications and open areas", "Sample renders", and "Test results" record that `draw_world_snapshot` is an orthographic top-down projection fitted to the full map. It concatenates the level `b16s.b16` pages and uses `tpage` as a page index. It has no original `cam.dat` oblique camera/projection, `.spg`/slope geometry, lighting/shading, `.ob`/`.ty7` models and sprites, animation frames, draw order/blend parity, sky, or original HUD. `src/app/common.rs::render_session_frame` calls `draw_world_snapshot` and then `draw_session_overlays`. `docs/notes/game-loop-implementation.md` "Windowed limitations and known gaps" records the same world parity gap. |
| Fix | none; open. Planned in P6.3 (camera and projection, terrain geometry/UVs/lighting, models/sprites/animation, order-table/blend parity, adapter fixes). |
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
| Expected vs actual | Expected: headless `opensoulbringer replay` with `--parity`, seed 0, explicit tick, and the replay input script reproduces the original save load, ferryman dialogue/HUD state, and 640x480 frame deterministically twice. Actual at Wave 0: no replay capture existed. Actual at 2026-12-17 baseline pass: `eriv-arrival` is staged under `captures/parity/eriv-arrival/`. The replay accepts `--load save-1 --parity --seed 0 --ticks 100 --inputs parity/inputs/eriv-arrival.txt`. `checkpoint_100.json` reports `dialogue.speaking = false`, `menu_active = false`, `menu_exit = true`, player `P` at `(20102, 4464, 240)` with `hp = 100`. Two independent replay runs wrote byte-identical `frame_100.png` (SHA-256 `442a49531da51bffa282aab3752ac4bfec966529d137bea1cfb7fd40bd035de0`) and `checkpoint_100.json` (SHA-256 `7791de4e6ca5d07b35147ae5c5d54ba89880af79cc370071b35a1642e1297114`). `meta.json` differs across staging directories in path echoes (`P6-BUG-007`). The `eriv-arrival` gate now fails on the frame mismatch (`P6-BUG-001`, `P6-BUG-006`), not on missing captures. `dialogue-ferryman` original capture and replay capture remain pending, and `main-menu` still uses the `text_demo` example because menu-mode replay capture is pending. |
| Frame diff | `n/a` for capture existence. The staged `eriv-arrival` frame comparison is **88.8678%** (273,002 / 307,200), tracked by `P6-BUG-001` and `P6-BUG-006`. |
| Reproduction | 1. `python tools/parity_run.py --parity-dir captures/parity --list`<br>2. `main-menu` and `eriv-arrival` report `ready`; `tpalace-preview` reports `missing original/frame_0.png`.<br>3. Run `opensoulbringer replay ...` twice into separate directories and compare SHA-256 of `frame_100.png` and `checkpoint_100.json`.<br>4. See `docs/setup/windowed-soundless.md` sections 8.4-8.5 for the original capture route. |
| Evidence and cause | `src/app/replay.rs` writes `checkpoint_<tick>.json`, `frame_<tick>.png`, and `meta.json`. `docs/notes/game-loop-implementation.md` documents the replay CLI and determinism contract. Local staged files: `captures/parity/eriv-arrival/reimpl/frame_100.png`, `captures/parity/eriv-arrival/reimpl/checkpoint_100.json`, `captures/parity/eriv-arrival/meta.json`, and `captures/parity/eriv-arrival/original/frame_100.png`. |
| Fix | Local staging completed on 2026-12-17 with the working-tree binary built from `f239e21` (`target\debug\opensoulbringer.exe`). No commit. `dialogue-ferryman` and menu-mode replay capture remain pending, so this bug is not yet `verified`. |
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
| Frame diff | `n/a` for the launch path check. The staged `main-menu` frame is compared separately in `P6-BUG-004` and `P6-BUG-005` (baseline 41.7256%; current 35.0312%, 107,616 / 307,200, FAIL). |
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
| Expected vs actual | Expected: the right action panel and bottom HUD bar match the original 640x480 HUD tiles, fills, labels, and state within tolerance 2. Actual: the reimplementation draws HUD overlays through the approximate Phase 5.1 `HudLayout`: right action column, bottom bar, orbs, compass, health/mana/enemy fills, and `CUT`, `CUT LOW`, `COMBO` labels. The original frame shows the ornate right action panel and bottom bar with compass, orbs, health/mana fills, and enemy/portrait elements. Measured regions: HUD right panel `(536,0)-(640,420)` = 25,802 / 43,680 = **59.0705%** of the region (8.3991% of the frame). Right upper `(536,0)-(640,240)` = 65.4167%. Right lower `(536,240)-(640,420)` = 50.6090%. HUD bottom bar `(0,420)-(640,480)` = 28,944 / 38,400 = **75.3750%** of the region (9.4219% of the frame). Bottom left `(0,420)-(320,480)` = 80.4948%. Bottom right `(320,420)-(640,480)` = 70.2552%. The diff image shows red over most of the right panel button rows and labels, and over most of the bottom bar tiles, fills, and orbs. |
| Frame diff | Full `eriv-arrival` frame: **88.8678%** (273,002 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480. HUD right panel 59.0705% of region, HUD bottom bar 75.3750% of region. Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. World-renderer mismatch is tracked in `P6-BUG-001`. |
| Reproduction | 1. Run the replay command in `P6-BUG-001` reproduction steps.<br>2. Copy `frame_100.png` to `captures/parity/eriv-arrival/reimpl/frame_100.png`.<br>3. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --write-diff --json`<br>4. Inspect `captures/parity/eriv-arrival/diff/frame_100.png` and the HUD region crops. |
| Evidence and cause | `src/text/ui.rs::HudLayout::standard` defines the approximate 640x480 HUD tiles and fills. `docs/notes/text-implementation.md` "UI layout constants / HUD" and "Remaining gaps" record approximate rounding, colors, and incomplete HUD parity. `src/app/common.rs::hud_view_from_session` builds the HUD view from player HP/max HP, `secondary[0]/secondary[1]` mana, and the first living non-player character health, with `message = None`. `src/text/render.rs::draw_hud_screen` draws the HUD tiles, fills, and labels. Portrait/cursor/state details and exact HUD text placement remain incomplete. |
| Fix | none; open. Planned in P6.1/P6.3 HUD parity work (exact HUD tile/UV placement, fills, fonts/colors, portraits, state-driven HUD elements). |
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
| Expected vs actual | Expected: the harness runs the replay twice in separate staging directories and requires byte-identical frames, state JSON, and metadata, then stages the outputs and evaluates the checkpoint. Actual baseline: `meta.json` SHA-256 differed (`d3435ec5...` vs `05871cc8...`) because `commands` and `replay.frames_dir` echoed per-run staging paths; the harness exited 1 with `nondeterministic replay output for 'eriv-arrival': differing files between repeated runs: meta.json`. Fixed 2026-12-17: `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json --replay-cmd "target\debug\opensoulbringer.exe replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}"` ran `replay.runs = 2` with `replay.deterministic = true` and staged `reimpl/frame_100.png` and normalized `meta.json`. The checkpoint still fails only on the frame diff (`81.0137%` on the current tree, 248,874 / 307,200) from `P6-BUG-001`/`P6-BUG-006`. |
| Frame diff | `n/a` for this harness determinism bug. The restaged `eriv-arrival` frame is compared under `P6-BUG-001`/`P6-BUG-006` (current tree 81.0137%, 248,874 / 307,200, FAIL). |
| Reproduction | 1. Set `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`.<br>2. Run `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json --replay-cmd "target\debug\opensoulbringer.exe replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}"`.<br>3. Report shows `replay.runs = 2`, `replay.deterministic = true`, `replay.errors = []`; no `meta.json` determinism error. The frame gate still exits 1 on the 81.0137% diff.<br>4. `cargo test --test replay_cli` asserts two runs into different staging directories write byte-identical `meta.json` with no staging paths. |
| Evidence and cause | `src/app/replay.rs::write_replay_meta` previously wrote `commands: std::env::args().collect()` and `replay.frames_dir: args.frames_dir.display()`; both included the per-run staging directory. Fix: `normalize_command_args` reduces argv[0] to its file name, replaces path-valued flags (`--config`, `--data-root`, `--save-dir`, `--checkpoint-dir`, `--frames-dir`, `--inputs`, `--save`, `--save-on-exit`) and path-looking arguments with `<path>`, keeps non-path flags/values, and `normalized_path_echo` writes `<path>` for present `replay.inputs`/`frames_dir`/`save_on_exit`/`save`. `snapshot.config_path` becomes `<config>` while `config_sha256`, `effective` settings, `seed`, `tick`, `dimensions`, `parity_affecting`, and checkpoint ticks stay intact. `tests/replay_cli.rs` now runs both replays with `--save-on-exit` and asserts `meta.json` bytes are identical and contain no staging paths. |
| Fix | Local uncommitted fix on 2026-12-17: `src/app/replay.rs` (`normalize_command_args`, `normalized_path_echo`, `<config>` snapshot path), `tests/replay_cli.rs` (byte-identical meta assertion). Determinism verified on `eriv-arrival` via `tools/parity_run.py --run-replay --verify-determinism` (`deterministic = true`). Other replay checkpoints (`tpalace-preview`, pending captures) were not rerun, so status is `fixed` rather than `verified`. |
| Status | `fixed` |
| Owner and dates | Owners P6.8 and P5.1. Opened 2026-12-17. Last update 2026-12-17. |

## Adding a bug

1. Allocate the next unused `P6-BUG-<nnn>`.
2. Copy the 12-row field table and fill every row. Link the checkpoint ID and `bug-ids.txt` entry.
3. Add an index row at the top.
4. Record the measured frame diff or state comparison in the parity report.
5. Update the status only with evidence; include the rerun command and result when moving to `verified`.
