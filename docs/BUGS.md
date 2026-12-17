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
| P6-BUG-007 | Replay `meta.json` echoes per-run staging paths so `--run-replay --verify-determinism` rejects a deterministic replay | P6.8 / parity harness (with P5.1) | blocker (spec break) | open | P6.8, P5.1 |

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
| Frame diff | `n/a` for the launch path check. The staged `main-menu` frame is compared separately in `P6-BUG-004` and `P6-BUG-005` (41.7256%, 128,181 / 307,200, FAIL). |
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
| Severity | `blocker` (gate failure cluster; contributes to the 41.7256% main-menu frame failure) |
| Expected vs actual | Expected: the five menu labels and the copyright line match the original glyph shapes, slant, tint, and placement, and the combined frame is below the 2% gate. Actual: the reimplementation draws the localized labels at matching text extents (±1 px) but with different glyph rendering. The original labels show slanted gold glyphs with denser strokes. The reimplementation labels are upright and thinner. Measured in the `New Game` label crop `(252,80)-(388,118)`: original yellow-mask pixels = 265, mean RGB `[191.3, 177.4, 34.2]`; reimplementation yellow-mask pixels = 192, mean RGB `[190.9, 182.6, 40.0]`. The copyright line differs more: original text bounding box `(274,463)-(599,477)` with 1,182 yellow-mask pixels in band `(240,455)-(600,480)`; reimplementation box `(258,465)-(599,478)` with 827 pixels. The reimplementation copyright starts 16 px too far left and is taller. Region breakdown: button labels band `(255,65)-(405,425)` = 18,779 / 54,000 = 34.7759% of the region (6.1130% of the frame). Copyright band `(0,450)-(640,480)` = 9,193 / 19,200 = 47.8802% of the region (2.9925% of the frame). Copyright band `(240,455)-(620,480)` = 5,762 / 9,500 = 60.65% of the region. The five label row crops differ by 2.90% to 6.06% of each crop. Background and button art differences are tracked separately in `P6-BUG-005`. |
| Frame diff | Full `main-menu` frame: **41.7256%** (128,181 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480. Text cluster regions listed above. Diff image: `captures/parity/main-menu/diff/frame_0.png`. |
| Reproduction | 1. Crop `captures/original/main-menu-windowed.png` at `(8,31,648,511)` to `captures/parity/main-menu/original/frame_0.png`.<br>2. `cargo run --example text_demo -- --data 'E:\SteamLibrary\steamapps\common\Soulbringer\data' --out captures/text`<br>3. Copy `captures/text/main_menu.png` to `captures/parity/main-menu/reimpl/frame_0.png`.<br>4. `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`<br>5. Inspect label and copyright crops: `python tools/frame_diff.py captures/parity/main-menu/original/frame_0.png captures/parity/main-menu/reimpl/frame_0.png --threshold 2 --tolerance 2 --json`. |
| Evidence and cause | `src/text/render.rs::draw_main_menu_screen` draws labels with `draw_centered_role_text` and `FontRole::MainMenu` (`magc.fnt`), using `UI_TEXT_NORMAL` (white) and `UI_TEXT_SELECTED` (`rgb(255,238,176)`), and draws the copyright with `TextStyle::right()` in the approximate `layout.copyright` rect `(220,461,410,19)`. `src/text/ui.rs::MainMenuLayout::standard` marks the copyright rect and exact placement as approximate. `docs/notes/text-implementation.md` "UI layout constants / Main menu" lists the approximate rects and open rounding. The measured differences indicate missing original italic/slant glyph rendering, text palette/color differences, and an approximate copyright rectangle. |
| Fix | none; open. Planned in P6.1/P6.3 text parity work (font style/italic rendering, exact palette/color handling, measured copyright placement). |
| Status | `open` |
| Owner and dates | Owner P6.1. Opened 2026-12-17. Last update 2026-12-17. |

## P6-BUG-005 — Main-menu background, border, and button art differs across background regions

| Field | Content |
|---|---|
| ID | `P6-BUG-005` |
| Title | Main-menu background, border, and button art differs across background regions |
| Part and area | `P6.3` — renderer (UI texture sampling/UV) (with `P6.1` UI art layout) |
| Checkpoint and scenario | `main-menu`, tick 0 (`frame_0.png`), `parity/inputs/main-menu.txt` (no events), seed 0, default profile, `parity_affecting = []`. Pair: `captures/parity/main-menu/original/frame_0.png` (client crop of `captures/original/main-menu-windowed.png`) against `captures/parity/main-menu/reimpl/frame_0.png` (interim `examples/text_demo.rs` `main_menu.png`). |
| Severity | `blocker` (gate failure cluster; largest area contributor to the 41.7256% main-menu frame failure) |
| Expected vs actual | Expected: menu background tiles, gold borders, medallions, and button frame art match the original pixels within tolerance 2. Actual: 128,181 / 307,200 pixels (41.7256%) differ at tolerance 2. Exact-equal pixels are 49.8470% of the frame. Pixels with channel delta <= 2 are 58.2744% of the frame. Delta distribution: delta 3-16 = 18.3268% (56,300 px), delta 17-64 = 9.1465% (28,098 px), delta > 64 = 12.4544% (38,260 px). Region breakdown: buttons column `(160,55)-(500,430)` = 60,702 / 127,500 = 47.6094% of the region (19.7598% of the frame). Left background `(0,0)-(160,480)` = 29,402 / 76,800 = 38.2839% (9.5710% of the frame). Right background `(500,0)-(640,480)` = 27,722 / 67,200 = 41.2530% (9.0241% of the frame). Top band `(0,0)-(640,55)` = 34.4915%. Bottom band `(0,430)-(640,480)` = 41.1219%. Left medallion `(0,180)-(160,300)` = 52.1927%. Right medallion `(480,180)-(640,300)` = 51.4635%. The diff image shows red along arc edges, gold border edges, medallion details, and button frame edges. An integer shift search over `dx,dy` in `-6..6` reduces the frame diff only to 37.2578% at `(1,1)`, so the mismatch is not one global pixel shift. Text cluster differences are tracked separately in `P6-BUG-004`. |
| Frame diff | **41.7256%** (128,181 / 307,200) at tolerance 2, threshold 2% — FAIL, 640x480. Diff image: `captures/parity/main-menu/diff/frame_0.png`. |
| Reproduction | 1. Stage `captures/parity/main-menu/original/frame_0.png` and `captures/parity/main-menu/reimpl/frame_0.png` as in `P6-BUG-004`.<br>2. `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`<br>3. View `captures/parity/main-menu/diff/frame_0.png` and compare background/button regions with `python tools/frame_diff.py`. |
| Evidence and cause | `src/text/render.rs::draw_main_menu_tiles` draws the six `.b16` background pages (`fetlu.b16`, `fetmu.b16`, `fetru.b16`, `feblu.b16`, `febmu.b16`, `febru.b16`) into fractional cells `213.33 x 240` and `213.34 x 240` with `UvRect::FULL`. The labels and button tiles are the same source art, yet edges and gradients differ across the whole background. This is consistent with a texture sampling, UV bias/rounding, or palette/color pipeline difference. The exact root cause is not confirmed yet. `docs/notes/text-implementation.md` "UI layout constants" records the cell geometry. |
| Fix | none; open. Planned in P6.3 renderer/UI texture sampling parity work (UV bias, cell rounding/filtering, palette/color format) with P6.1 layout checks. |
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
| Expected vs actual | Expected: the harness runs the replay twice in separate staging directories. It requires byte-identical frames, state JSON, and metadata, then stages the outputs and evaluates the checkpoint. Actual: two independent replay runs into `eriv_run1` and `eriv_run2` wrote byte-identical `frame_100.png` (SHA-256 `442a49531da51bffa282aab3752ac4bfec966529d137bea1cfb7fd40bd035de0`) and `checkpoint_100.json` (SHA-256 `7791de4e6ca5d07b35147ae5c5d54ba89880af79cc370071b35a1642e1297114`). `meta.json` SHA-256 values were `d3435ec54a13c558b3b21176504e61462d534f502e128feb4e533081979ec42f` and `05871cc89b15b787f53bd938891267fbcad954bd90aa966e46531dec5d84aba3`. The harness reported exit code 1 with error `nondeterministic replay output for 'eriv-arrival': differing files between repeated runs: meta.json`, `replay.deterministic = false`, `replay.runs = 2`, and it promoted no files (`reimpl/frame_100.png` and `meta.json` missing in the temp parity dir). Manual staging then confirmed the frames and checkpoint JSON are deterministic. |
| Frame diff | `n/a` for this harness determinism bug; the harness produced no frame diff because it rejected the run before staging. The staged frame result is 88.8678% (`P6-BUG-001`, `P6-BUG-006`). |
| Reproduction | 1. Create a temp parity dir with `<temp>\eriv-arrival\original\frame_100.png` copied from `captures/parity/eriv-arrival/original/frame_100.png`.<br>2. Set `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`.<br>3. Run the harness command above.<br>4. Exit code is 1 and stderr/report lists only `meta.json` as a differing file between runs.<br>5. Run `target\debug\opensoulbringer.exe replay ...` twice into two temp dirs and compare SHA-256 of `frame_100.png`, `checkpoint_100.json`, and `meta.json`. |
| Evidence and cause | `src/app/replay.rs::write_replay_meta` writes `commands: std::env::args().collect()` and `replay.frames_dir: args.frames_dir.display().to_string()`. Both include the per-run staging directory passed through `{out_dir}`. `tools/parity_run.py::_run_replay` creates separate temp run directories (`run1`, `run2`) and hashes staging `meta.json` byte-for-byte together with frames and state. `docs/notes/game-loop-implementation.md` "Windowed limitations and known gaps" states that repeated replay runs into different directories differ in the `commands` meta field while checkpoint JSON and PNG bytes stay deterministic. |
| Fix | none; open. Planned fix options: exclude or normalize path-echo fields (`commands`, `replay.frames_dir`, `replay.inputs`) from the determinism comparison, or stop writing per-run staging paths into replay `meta.json`. No Rust or harness edits were made in this pass. |
| Status | `open` |
| Owner and dates | Owners P6.8 and P5.1. Opened 2026-12-17. Last update 2026-12-17. |

## Adding a bug

1. Allocate the next unused `P6-BUG-<nnn>`.
2. Copy the 12-row field table and fill every row. Link the checkpoint ID and `bug-ids.txt` entry.
3. Add an index row at the top.
4. Record the measured frame diff or state comparison in the parity report.
5. Update the status only with evidence; include the rerun command and result when moving to `verified`.
