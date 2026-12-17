# Parity Report (Phase 6)

Report date: 2026-12-17 (Wave 0 baseline, updated after the first measured parity checkpoint pass and the wave-3 full-scene parity restage for Phase 5.2 / P6.8).

Status: the harness and manifest are in place. The local original-capture gate is not green. Two checkpoints have staged original and reimplementation frames and measured diffs. Both fail the 2% gate: `main-menu` is 33.9951% and `eriv-arrival` is 67.7702% on the current wave-3 full-scene `--camera capture` replay with the post-dialogue input. The rest of the checkpoints remain pending because original captures are missing. No original captures are committed to the repository. All local captures live under `captures/parity/` or `$OPENSOULBRINGER_PARITY_DIR` and are gitignored.

## Gate command

```powershell
python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json
```

First measured pass command (2026-12-17):

```powershell
python tools/parity_run.py --parity-dir captures/parity --only main-menu,eriv-arrival --write-diff --json --report-out captures/parity/report.json
```

Result after the wave-3 full-scene restage: exit code 1. Summary: 0 passed, 2 failed, 2 total. Threshold 2%, tolerance 2. `main-menu`: 104,433 / 307,200 = 33.9951% (FAIL, metadata ok). `eriv-arrival`: 208,190 / 307,200 = 67.7702% (FAIL, metadata ok). The JSON report is at `captures/parity/report.json`. Diff images refreshed at `captures/parity/main-menu/diff/frame_0.png` and `captures/parity/eriv-arrival/diff/frame_100.png`.

Replay determinism/staging command (2026-12-17, `eriv-arrival` only):

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
$env:PATH = (Resolve-Path target\debug).Path + ';' + $env:PATH
python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json --report-out captures/parity/eriv-replay-report.json
```

Result: exit code 1 (frame gate only). `replay.ran = true`, `replay.runs = 2`, `replay.deterministic = true`, `replay.errors = []`; the manifest `reimpl_command` expanded to `opensoulbringer replay --inputs <...>/eriv-arrival.txt --load save-1 --camera capture --checkpoint-dir <staging>/run1 --frames-dir <staging>/run1 --checkpoint-ticks 100 --parity --seed 0 --ticks 100`. Frames, `checkpoint_100.json`, and normalized `meta.json` were byte-identical across the two runs. `main-menu` has no `reimpl_command` (interim `text_demo` example), so the combined gate command is run without `--run-replay`; the per-checkpoint replay report is kept at `captures/parity/eriv-replay-report.json`.

Gate definition: `python tools/frame_diff.py <original> <reimpl> --threshold 2 --tolerance 2 --json`. A frame passes only when differing pixels are strictly below 2% (fewer than 6,144 of 307,200 pixels) at tolerance 2. Frames must be 640x480. Metadata must declare dimensions 640x480, profile `"default"`, and empty `parity_affecting`. State checkpoints (`state_comparator = "exact"`) require JSON equality between `original/state.json` and `reimpl/state.json`.

## Environment and baseline evidence

- Date: 2026-12-17.
- Platform: Windows, Python 3.11+ (`tomllib`), Pillow, numpy. Local oracle install at `E:\SteamLibrary\steamapps\common\Soulbringer` (GOG-patched build in a Steam library path).
- Original capture method: verified windowed/soundless recipe in `docs/setup/windowed-soundless.md` section 8 (`Config.ini` windowed 640x480 client, `Device=4`, `flags.dat SFX=0 MUSIC=0`, `SkipIntro=1`, 640x480 client crop at `(8,31)-(648,511)`).
- Synthetic renderer gate from `docs/notes/renderer-validation.md`: CPU reference vs GPU scene 0 differing pixels (0.0%), pass. Shifted negative control 8,960 differing pixels (2.9167%), fail.
- `python tools/test_frame_diff.py`: 20 tests passed. `python tools/test_parity_run.py`: 28 tests passed. Both suites stay green after this pass.
- `python tools/parity_run.py --parity-dir captures/parity --list`: 10 checkpoints total, 2 ready (`main-menu`, `eriv-arrival`), 8 missing (`tpalace-preview` misses only the original frame. Seven other checkpoints are pending fully).
- Replay input scripts match the format in `src/app/replay_input.rs`. The manifest replay commands match `opensoulbringer replay --inputs ... --load save-1 --camera capture --checkpoint-dir ... --frames-dir ... --checkpoint-ticks ... --parity --seed ... --ticks ...` in `src/app/cli.rs` and `src/app/replay.rs`. `meta.json` from replay (`snapshot`, top-level `parity_affecting`, `dimensions`, `seed`, `tick`, `replay`) is accepted by the metadata validator for both staged checkpoints. `meta.passed = true` for both measured checkpoints. On this host `opensoulbringer` is not on the default `PATH`; prepend `target\debug` when using the manifest `reimpl_command` with `--run-replay`, or pass `--replay-cmd "target/debug/opensoulbringer.exe replay ..."`.
- Launcher/engine CLI check: `target\debug\opensoulbringer-launcher.exe --print-command --config <temp config> --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer'` prints the engine command with `--config`, `--data-root`, and `--profile default` (exit 0). `target\debug\opensoulbringer.exe` accepts those flags with `--headless --map eriv --seed 0 --auto-quit-after-ticks 1 --save-dir <temp> --parity` and exits 0 with `play(headless): map=eriv ticks=1 slot=-1 saved=<temp>\save\save-1`. `P6-BUG-003` moved to `verified`. The windowed GUI Play path was not exercised in this pass.

## Checkpoint results

Legend: `pending` = capture not staged or replay not available. `FAIL` = measured frame diff at or above the 2% gate. `n/a` = state comparator not used by this checkpoint.

| Checkpoint | Part | Category | Original path and recipe | Reimpl command | Tick | Dimensions | Frame diff (threshold 2%, tolerance 2) | Gate result | Bug IDs / status |
|---|---|---|---|---|---|---|---|---|---|
| `main-menu` | P6.1 | menu | `captures/parity/main-menu/original/frame_0.png`: 640x480 crop `(8,31,648,511)` of `captures/original/main-menu-windowed.png` (656x519 window grab, windowed/soundless recipe) | `cargo run --example text_demo -- --data 'E:\SteamLibrary\steamapps\common\Soulbringer\data' --out captures/text`, then copy `captures/text/main_menu.png` to `captures/parity/main-menu/reimpl/frame_0.png` (interim example capture) | 0 | 640x480 RGB original, 640x480 RGBA reimpl | **33.9951%** (104,433 / 307,200) | **FAIL** (>= 2%). Diff image: `captures/parity/main-menu/diff/frame_0.png` | `P6-BUG-004` open (text, improved), `P6-BUG-005` open (background/button art, improved), `P6-BUG-003` verified (launch CLI) |
| `eriv-arrival` | P6.3 | world | `captures/parity/eriv-arrival/original/frame_100.png`: copy of `captures/original/map-eriv.png`, 640x480 client crop after the `ER_JETTY` ferryman arrival dialogue. No original tick clock exists. Tick 100 is the alignment approximation. | Manifest replay template: `opensoulbringer replay --inputs {input_script} --load save-1 --camera capture --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}`<br>Direct: `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`<br>`target\debug\opensoulbringer.exe replay --inputs parity/inputs/eriv-arrival.txt --load save-1 --camera capture --checkpoint-dir <dir> --frames-dir <dir> --checkpoint-ticks 100 --parity --seed 0 --ticks 100` | 100 (approx.) | 640x480 RGB original, 640x480 RGBA reimpl | **67.7702%** (208,190 / 307,200) | **FAIL** (>= 2%). Diff image: `captures/parity/eriv-arrival/diff/frame_100.png` | `P6-BUG-001` open (world/camera), `P6-BUG-006` open (HUD), `P6-BUG-008`..`P6-BUG-012` open (player/spt/HUD color/objects/snow), `P6-BUG-002` fixed, `P6-BUG-007` fixed in `e999334` (meta normalized; determinism true) |
| `tpalace-preview` | P6.3 | world | Pending. `captures/parity/tpalace-preview/original/frame_0.png` is intentionally missing. No original tpalace capture exists locally. | `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`<br>`target\debug\opensoulbringer.exe replay --inputs parity/inputs/tpalace-preview.txt --map tpalace --checkpoint-dir <dir> --frames-dir <dir> --checkpoint-ticks 0 --parity --seed 0 --ticks 0` (staged reimpl frame_0.png, checkpoint_0.json, meta.json) | 0 | 640x480 RGBA reimpl; original missing | Not measured; original missing | **FAIL** on missing original capture (not fabricated) | None. Full P6.3 world renderer required. Diagnostic preview `captures/world/tpalace.png` is not staged as parity. |
| `hud-static` | P6.1 | hud | Pending original 640x480 gameplay HUD crop. | Pending replay. `captures/text/hud.png` is a mock only. | 60 | 640x480 target | Not measured | Pending (missing capture fails gate) | Replay capture pending P6.1 UI/replay events. |
| `dialogue-ferryman` | P6.1 | dialogue | Pending first stable `ER_JETTY` ferryman dialogue crop. | Pending replay. `captures/text/dialogue.png` is a mock only. | 2 | 640x480 target | Not measured | Pending (missing capture fails gate) | Related `P6-BUG-002` (fixed for `eriv-arrival`, pending for this checkpoint). |
| `inventory-open` | P6.1 | inventory | Pending original capture plus discrete `state.json`. | Pending replay. | 80 | 640x480 target | Not measured | Pending (missing captures/state fail gate) | Exact state comparator pending. Inventory screen P6.1. |
| `combat-basic` | P6.4 | combat | Pending pinned attack tick original capture. | Pending replay. | 100 | 640x480 target | Not measured | Pending (missing capture fails gate) | Encounter route pending P6.4. No tolerance loosening. |
| `save-roundtrip` | P6.6 | save | Pending save/reload view capture plus discrete `state.json`. | Pending replay. | 40 | 640x480 target | Not measured | Pending (missing captures/state fail gate) | Save/reload state and byte checks P6.6. |
| `options-menu` | P6.1 | menu | Pending default Options screen original capture. | Pending replay. | 10 | 640x480 target | Not measured | Pending (missing capture fails gate) | Options screen P6.1. |
| `journal-open` | P6.1 | journal | Pending quest log/journal original capture. | Pending replay. | 80 | 640x480 target | Not measured | Pending (missing capture fails gate) | Journal screen P6.1/P6.2. |

## Measured baseline details

### `main-menu` (2026-12-17, updated after the second P6-BUG-004/005 parity iteration)

- **Pair:** `captures/parity/main-menu/original/frame_0.png` (640x480 RGB, client crop of the 656x519 window grab) against `captures/parity/main-menu/reimpl/frame_0.png` (640x480 RGBA, `examples/text_demo.rs` main-menu frame with the pre-composed RGB565 background and stretched glyph path).
- **Result:** 104,433 differing pixels of 307,200 = **33.9951%** at tolerance 2 and threshold 2%, exit 1 (**FAIL**). Previous baseline was 35.0312% (107,616 / 307,200) and 41.7256% (128,181 / 307,200), so the latest colour-path fix removed 3,183 differing pixels (-1.0361 percentage points). Diff image: `captures/parity/main-menu/diff/frame_0.png`. Metadata check passed (profile `default`, `parity_affecting []`, 640x480).
- **Region breakdown (updated):**

| Region | Rect | Differing / total | % of region | % of frame |
|---|---|---:|---:|---:|
| Full frame | `(0,0)-(640,480)` | 104,433 / 307,200 | 33.9951% | 33.9951% |
| Buttons column | `(160,55)-(500,430)` | 52,568 / 127,500 | 41.2298% | 17.1120% |
| Button labels band | `(255,65)-(405,425)` | 14,689 / 54,000 | 27.2019% | 4.7816% |
| Left background | `(0,0)-(160,480)` | 23,361 / 76,800 | 30.4180% | 7.6045% |
| Right background | `(500,0)-(640,480)` | 21,589 / 67,200 | 32.1265% | 7.0277% |
| Top band | `(0,0)-(640,55)` | 9,342 / 35,200 | 26.5398% | 3.0410% |
| Bottom band | `(0,430)-(640,480)` | 8,902 / 32,000 | 27.8188% | 2.8978% |
| Copyright band | `(0,450)-(640,480)` | 6,044 / 19,200 | 31.4792% | 1.9674% |
| Copyright text crop | `(240,455)-(620,480)` | 3,461 / 9,500 | 36.4316% | 1.1266% |
| Left medallion | `(0,180)-(160,300)` | 8,690 / 19,200 | 45.2604% | 2.8288% |
| Right medallion | `(480,180)-(640,300)` | 8,576 / 19,200 | 44.6667% | 2.7917% |

- **Tolerance detail:** 66.0049% of pixels are exact-equal, 2.5641% differ by delta 3-4, 13.0026% by delta 5-8, 5.8158% by delta 9-16, 10.1361% by delta 17-64, and 2.4766% by delta >64.
- **What changed:** The pre-composed main-menu background now expands each A1R5G5B5 source texel to 8-bit (green through 5-to-6-bit and 6-to-8-bit bit replication), applies the measured 8-bit scaling stage `((v * 256 + 127) / 255).min(255)`, truncates to the RGB565 output surface (`>> 3`, `>> 2`, `>> 3`), and bit-replicates back to 8-bit. This reproduces the bright-channel +1-step variants in the original capture and is implemented in `src/text/render.rs::compose_main_menu_background`. The earlier glyph geometry/space/copyright changes from the first pass are unchanged (`P6-BUG-004` partial).
- **Where mismatches remain:** Residual differences are dominated by per-pixel sampling/filter differences along gradients, rings, medallions, and button frames; the original is point-like rather than bilinear/bicubic and matches the transformed source at ~64.5% of background pixels under the best affine mapping. Per-tile/global affine shifts, single-axis/two-axis bilinear, bicubic/Lanczos, wider box/Gaussian kernels, mip blending, and quadratic/homography warps did not lower the residual below the point-sampled model. Text colour variance remains (`P6-BUG-004` open); see `docs/notes/main-menu-parity.md` for the full diagnostic evidence.
- **Scope note:** The reimplementation frame is still an interim `text_demo` example, not a launcher or replay capture. Menu-mode replay capture is pending.

### `eriv-arrival` (2026-12-17, wave-3 full-scene restage)

- **Pair:** `captures/parity/eriv-arrival/original/frame_100.png` (640x480 RGB, copy of `captures/original/map-eriv.png`, SHA-256 `19cfcd1452028db3b2d3d1cf651f65529b8ab0d958a40c042c5bed234d0e6067`, post-ferryman-dialogue arrival gameplay view) against `captures/parity/eriv-arrival/reimpl/frame_100.png` (640x480 RGBA, SHA-256 `cc56cb2920f7a1240e40163d4edb54433c40fbf33816a28ad0349be0e0198258`, headless replay frame at tick 100 with wave-3 full scene and `--camera capture`).
- **Input and tick alignment:** The original capture is a static post-dialogue screen capture with no simulation tick clock. Tick 100 is the aligned checkpoint approximation. `parity/inputs/eriv-arrival.txt` sends `skip_speech` at ticks 1-20 and `skip_dialogue` at ticks 21-100 (the old script stopped at tick 21 and left line `Hx0001` active at tick 100, which dimmed the frame and measured 76.3089% with the capture camera). At tick 100, `checkpoint_100.json` reports `dialogue.speaking = false`, `menu_active = false`, `current_line_id = null`, `choices = []`, `menu_exit = true`, player `P` at `(20102, 4464, 240)` with `hp = 100`, gold 6, and four living characters. The approximation is recorded in the manifest notes and script header.
- **Camera calibration:** `--camera capture` selects `render3d::capture_camera()` (eye `(12103.55, 4544.64, 1483.12)`, target `(14877.73, 4526.06, 132.41)`, roll 0, zoom 640), fitted in wave 3 against `captures/original/map-eriv.png` (`docs/notes/render3d-wave3.md`). The save-1 `CAM` (71.95% in wave 2) and default new-level camera (79.47% in wave 2) are not used for this checkpoint.
- **Reimplementation command:**

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
target\debug\opensoulbringer.exe replay `
  --inputs parity/inputs/eriv-arrival.txt --load save-1 --camera capture `
  --checkpoint-dir <staging-dir> --frames-dir <staging-dir> `
  --checkpoint-ticks 100 --parity --seed 0 --ticks 100
```

- **Determinism:** Replay `meta.json` no longer echoes per-run staging paths (`P6-BUG-007` fixed in `src/app/replay.rs`, commit `e999334`). Path-valued flags and arguments are normalized to `<path>`, `replay.inputs`/`replay.frames_dir`/`replay.save`/`replay.save_on_exit` become `<path>`, `snapshot.config_path` becomes `<config>`, and `snapshot.config_sha256` plus the effective settings are preserved. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json` (with `target\debug` prepended to `PATH`) ran two replays in separate staging directories with `replay.runs = 2`, `replay.deterministic = true`, and no meta determinism error. `reimpl/checkpoint_100.json` (SHA-256 `529485ecb1534f55b4dd8fe35ca7f9958e13823713df6eb8a365a291b81b2f3c`) matches the direct replay checkpoint; `meta.json` records profile `default`, `parity_affecting []`, 640x480, seed 0, tick 100, and the `--camera capture` command template. `tests/replay_cli.rs` also asserts byte-identical `meta.json` across two staging directories.
- **Result (restaged 2026-12-17 with the current tree):** 208,190 differing pixels of 307,200 = **67.7702%** at tolerance 2 and threshold 2%, exit 1 (**FAIL**). This matches the wave-3 capture-camera measurement of 67.77% (`docs/notes/render3d-wave3.md`). Progression: 88.8678% (273,002, orthographic preview), 81.0137% (248,874, pre-render3d replay restage), 76.3089% (234,421, capture camera with the old input leaving `Hx0001` active), 67.7702% (208,190, current post-dialogue wave-3 scene). Diff image: `captures/parity/eriv-arrival/diff/frame_100.png`. Metadata check passed (profile `default`, `parity_affecting []`, 640x480).
- **Region breakdown (current 67.7702% frame):**

| Region | Rect | Differing / total | % of region | % of frame |
|---|---|---:|---:|---:|
| Full frame | `(0,0)-(640,480)` | 208,190 / 307,200 | 67.7702% | 67.7702% |
| World viewport | `(0,0)-(536,420)` | 159,756 / 225,120 | 70.9648% | 52.0039% |
| World center | `(150,100)-(450,350)` | 64,031 / 75,000 | 85.3747% | 20.8434% |
| HUD right panel | `(536,0)-(640,420)` | 22,542 / 43,680 | 51.6071% | 7.3379% |
| HUD right upper | `(536,0)-(640,240)` | 14,416 / 24,960 | 57.7564% | 4.6927% |
| HUD right lower | `(536,240)-(640,420)` | 8,126 / 18,720 | 43.4081% | 2.6452% |
| HUD bottom bar | `(0,420)-(640,480)` | 25,892 / 38,400 | 67.4271% | 8.4284% |
| HUD bottom left | `(0,420)-(320,480)` | 14,542 / 19,200 | 75.7396% | 4.7337% |
| HUD bottom right | `(320,420)-(640,480)` | 11,350 / 19,200 | 59.1146% | 3.6947% |

- **Composition check vs wave-3 sample:** The replay frame matches `captures/parity_render3d/eriv_full_capture_camera.png` in all non-snow pixels; 142 low-contrast snow pixels differ (max channel delta 17) because `src/app/terrain.rs::draw_scene` draws snow with alpha 210 while `src/render3d/compose.rs::render_full_frame` uses alpha 225 (`P6-BUG-012`). Both frames have the same 208,190 differing pixels vs the original. No text dialogue overlay is drawn because dialogue is closed.
- **Where mismatches concentrate:** The reimplementation now draws the render3d full scene: level-page terrain, `.ob` objects, character sprites, deterministic snow, and render3d HUD/cursor. Residual world mismatch (70.9648% of region) is driven by camera sub-pixel texel flips on high-frequency cobble/snow, the `Brigand1` player placeholder (`P6-BUG-008`; wave-2 player cluster 98% diff, MAE 25), `.spt` types 1..8 fallback (`P6-BUG-009`, not visible in the capture view), `.ob` lighting/order/UV residual (`P6-BUG-011`), and snow RNG/alpha (`P6-BUG-012`). HUD residual (right 51.6071%, bottom 67.4271%) is driven by gold-border/fill ±1 RGB565-step variants that nearest or bilinear sampling does not reproduce (`P6-BUG-010`, `P6-BUG-006`), plus a 1 px `CUT` glyph height difference and approximate compass/weapon sword. Wave-3 subregions on this frame: road 94.03%, snow 82.36%, house 67.90%, right_mid 40.28%, right_low 45.10%, bottom_m 65.33%. Earlier orthographic preview `captures/world/eriv.png` measured 97.1595% (298,474 / 307,200); it is not staged as parity.

### `tpalace-preview` (2026-12-17)

- **Reimpl staged:** `captures/parity/tpalace-preview/reimpl/frame_0.png`, `checkpoint_0.json`, and `meta.json` from headless replay `--map tpalace --ticks 0 --checkpoint-ticks 0 --parity --seed 0`.
- **Original pending:** `captures/parity/tpalace-preview/original/frame_0.png` is missing. No original tpalace capture exists locally. The checkpoint fails on the missing original capture. No original was fabricated. `captures/world/tpalace.png` remains a Phase 4.1 diagnostic preview only.

## Capture recipes and local staging commands

All staged files are local and gitignored under `captures/parity/`.

### 1. `main-menu` staging

```powershell
New-Item -ItemType Directory -Force captures/parity/main-menu/original,captures/parity/main-menu/reimpl | Out-Null
python -c "from PIL import Image; im=Image.open('captures/original/main-menu-windowed.png').convert('RGB'); im.crop((8,31,648,511)).save('captures/parity/main-menu/original/frame_0.png')"
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo run --quiet --example text_demo -- --data 'E:\SteamLibrary\steamapps\common\Soulbringer\data' --out captures/text
Copy-Item captures/text/main_menu.png captures/parity/main-menu/reimpl/frame_0.png -Force
```

`captures/parity/main-menu/meta.json` records the crop recipe, example command, profile `default`, `parity_affecting []`, dimensions 640x480, seed 0, tick 0, and capture notes. The original window grab is 656x519. Only the 640x480 client crop is the comparison frame, and no scaling or filtering is applied.

### 2. `eriv-arrival` staging

```powershell
New-Item -ItemType Directory -Force captures/parity/eriv-arrival/original,captures/parity/eriv-arrival/reimpl | Out-Null
Copy-Item captures/original/map-eriv.png captures/parity/eriv-arrival/original/frame_100.png -Force
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
$env:PATH = (Resolve-Path target\debug).Path + ';' + $env:PATH
python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity `
  --only eriv-arrival --run-replay --verify-determinism --write-diff --json `
  --report-out captures/parity/eriv-replay-report.json
# Run one direct replay into a temp dir to refresh reimpl/checkpoint_100.json:
target\debug\opensoulbringer.exe replay --inputs parity/inputs/eriv-arrival.txt --load save-1 `
  --camera capture --checkpoint-dir <temp> --frames-dir <temp> `
  --checkpoint-ticks 100 --parity --seed 0 --ticks 100 --quiet
Copy-Item "<temp>\checkpoint_100.json" captures/parity/eriv-arrival/reimpl/checkpoint_100.json -Force
```

`captures/parity/eriv-arrival/meta.json` is the normalized replay metadata staged by the harness from run 1 (no manual extra fields). The validator accepts it (profile `default`, `parity_affecting []`, 640x480, seed 0, tick 100, requested_ticks 100). The original frame is the unchanged copy of `captures/original/map-eriv.png` (SHA-256 `19cfcd1452028db3b2d3d1cf651f65529b8ab0d958a40c042c5bed234d0e6067`).

### 3. `tpalace-preview` staging

```powershell
$tp='C:\Users\Lemis\AppData\Local\Temp\opencode\tpalace_run1'
New-Item -ItemType Directory -Force captures/parity/tpalace-preview/reimpl,$tp | Out-Null
target\debug\opensoulbringer.exe replay --inputs parity/inputs/tpalace-preview.txt --map tpalace --checkpoint-dir $tp --frames-dir $tp --checkpoint-ticks 0 --parity --seed 0 --ticks 0
Copy-Item "$tp\frame_0.png" captures/parity/tpalace-preview/reimpl/frame_0.png -Force
Copy-Item "$tp\checkpoint_0.json" captures/parity/tpalace-preview/reimpl/checkpoint_0.json -Force
Copy-Item "$tp\meta.json" captures/parity/tpalace-preview/meta.json -Force
```

`original/frame_0.png` stays missing on purpose.

### 4. Harness determinism check finding

The command below was run against a temp parity directory that contained only the original frame:

```powershell
target\debug\opensoulbringer.exe replay ... (via --replay-cmd) ...
python tools/parity_run.py --parity-dir <temp> --only eriv-arrival --run-replay --verify-determinism --replay-cmd "target\debug\opensoulbringer.exe replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}" --json
```

Result: exit 1. `replay.runs = 2`, `replay.deterministic = false`, error: `nondeterministic replay output for 'eriv-arrival': differing files between repeated runs: meta.json`. Frame and checkpoint JSON hashes matched. Recorded as `P6-BUG-007`. Resolved in commit `e999334`: the replay metadata normalization was re-verified on 2026-12-17 with the updated input and `--camera capture`; `replay.runs = 2`, `replay.deterministic = true`, no `meta.json` difference.

## Staged local files

- `captures/parity/report.json`
- `captures/parity/eriv-replay-report.json` (determinism/staging report for `eriv-arrival`)
- `captures/parity/main-menu/original/frame_0.png`
- `captures/parity/main-menu/reimpl/frame_0.png`
- `captures/parity/main-menu/meta.json`
- `captures/parity/main-menu/bug-ids.txt`
- `captures/parity/main-menu/diff/frame_0.png`
- `captures/parity/eriv-arrival/original/frame_100.png`
- `captures/parity/eriv-arrival/reimpl/frame_100.png`
- `captures/parity/eriv-arrival/reimpl/checkpoint_100.json`
- `captures/parity/eriv-arrival/meta.json`
- `captures/parity/eriv-arrival/bug-ids.txt`
- `captures/parity/eriv-arrival/diff/frame_100.png`
- `captures/parity/tpalace-preview/reimpl/frame_0.png`
- `captures/parity/tpalace-preview/reimpl/checkpoint_0.json`
- `captures/parity/tpalace-preview/meta.json`
- `captures/parity/tpalace-preview/original/` exists but `frame_0.png` is missing

## Open bugs

| ID | Severity | Status | Checkpoint | Owner | Summary |
|---|---|---|---|---|---|
| `P6-BUG-001` | blocker (gate failure) | open | `eriv-arrival` | P6.3 | `eriv` arrival frame differs 67.7702% (208,190 / 307,200) on the wave-3 full scene at the capture camera; world 70.9648%, world center 85.3747%. Earlier baselines 88.8678% (orthographic) and 81.0137% (pre-render3d restage). |
| `P6-BUG-002` | blocker | fixed | `eriv-arrival`, `dialogue-ferryman` | P6.8, P6.1 | Replay capture, deterministic frame, checkpoint JSON, and normalized meta staged for `eriv-arrival`; post-dialogue input closes dialogue at tick 100. `dialogue-ferryman` original still pending. |
| `P6-BUG-003` | blocker | verified | `main-menu` | P5.1, P6.7 | Launcher prints engine command and engine accepts `--config/--data-root/--profile` (exit 0). |
| `P6-BUG-004` | blocker (gate failure) | open | `main-menu` | P6.1 | Menu label/copyright geometry, space advance, RGB565 colour, and right-edge alignment improved; main-menu frame 41.7256% -> 35.0312% -> 33.9951%. Per-pixel text colour variance remains. |
| `P6-BUG-005` | blocker (gate failure) | open | `main-menu` | P6.3, P6.1 | Pre-composed vertex-anchored RGB565 tile background; main-menu frame 41.7256% -> 35.0312% -> 33.9951%. Residual edge texel-selection differences remain. |
| `P6-BUG-006` | blocker (gate failure) | open | `eriv-arrival` | P6.1 | HUD right action panel and bottom bar mismatch; current frame 67.7702%, right panel 51.6071% of region, bottom bar 67.4271% of region. |
| `P6-BUG-007` | blocker (spec break) | fixed | `eriv-arrival` | P6.8, P5.1 | Replay `meta.json` path echoes normalized to `<path>`/`<config>` (commit `e999334`); two-run harness determinism passes (`deterministic = true`). Other replay checkpoints not rerun yet. |
| `P6-BUG-008` | major | open | `eriv-arrival` | P6.3 | Player/character sprite uses the `Brigand1` placeholder profile/pose; reference player palette/pose unresolved (wave-2 player cluster 98% diff, MAE 25). |
| `P6-BUG-009` | minor | open | `eriv-arrival` | P6.3 | `.spt` shape types 1..8 fall back to the normal terrain quad (11 skipped on default camera; not visible in capture view). |
| `P6-BUG-010` | blocker (gate failure) | open | `eriv-arrival` | P6.1, P6.3 | HUD gold borders/fills contain ±1 RGB565-step variants; nearest/bilinear filter path does not reproduce them; `CUT` glyph height 1 px short; compass/sword approximate. |
| `P6-BUG-011` | major | open | `eriv-arrival` | P6.3 | `.ob` object pass residual lighting (`0x0041e028`), order-table ties, and wall UV/brightness offsets. |
| `P6-BUG-012` | minor | open | `eriv-arrival` | P6.3 | Snow generator differs from original `CueSnow` RNG; app snow alpha 210 vs composer 225 yields 142 differing snow pixels vs the wave-3 sample. |

## Pending work and next actions

1. `P6-BUG-007` is fixed in `e999334`; keep replay staging on the manifest `reimpl_command` (prepend `target\debug` to `PATH` or add a runner-default binary lookup if desired). `eriv-arrival` now stages cleanly through `--run-replay --verify-determinism`; `main-menu` still uses the interim example capture.
2. Triage the main-menu visual failure in P6.1 and P6.3. Fix per-pixel text colour variance (`P6-BUG-004`) and residual background/button texel-selection differences (`P6-BUG-005`). Rerun `main-menu` after each change; current 33.9951%.
3. Reduce the `eriv-arrival` world residual (`P6-BUG-001` and sub-bugs): resolve the player `.ty7` profile/part assembly and palette/pose (`P6-BUG-008`), reconstruct `.spt` types 1..8 (`P6-BUG-009`), refine `.ob` lighting/order-table/wall UVs (`P6-BUG-011`), and align snow RNG/alpha (`P6-BUG-012`). Rerun `eriv-arrival` after each change.
4. Reduce the `eriv-arrival` HUD residual (`P6-BUG-006`, `P6-BUG-010`): identify the original HUD colour/filter/modulation or dither path for gold borders, gauge fills, and labels; fix the 1 px `CUT` glyph height; refine compass/weapon sword and enemy-bar selection. A green `eriv-arrival` needs both world and HUD below the 2% gate.
5. Replace the interim `main-menu` example frame with a headless replay/menu capture when the P6.1 menu replay path lands. Capture the `dialogue-ferryman` original frame and replay frame to finish the `P6-BUG-002` blast radius and move it to `verified`.
6. Capture a real original `tpalace-preview` frame with the windowed/soundless recipe. Do not fabricate an original. The reimplementation replay frame is already staged.
7. Capture original reference frames for `hud-static`, `inventory-open`, `combat-basic`, `save-roundtrip`, `options-menu`, and `journal-open`. Record `meta.json` and required state snapshots. Add replay events as P6.1/P6.4 input support lands. Use `--camera capture` for the arrival view and document the camera choice for each checkpoint.
8. Run `python tools/parity_run.py --run-replay --verify-determinism --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json` at each part boundary (checkpoints without `reimpl_command` still fail on missing replay command; keep `--run-replay` to replay-enabled subsets or add commands when captures land). Missing captures and nondeterministic replays fail.
9. Triage and close open blocking bugs in owning parts. Rerun each bug's checkpoint and blast radius before moving a bug to `verified`. Aim for the stage-exit set of at least 10 passing checkpoints.
10. Run the manual checks: launcher flow to window and main menu, full main path, every menu, combat, transitions, dialogue, audio, cutscene, save, exit, and reload. Record results here and complete the release checklist.

## Update 2026-12-17: main-menu partial parity and replay meta determinism

- `main-menu` restaged and re-measured: **35.0312%** (107,616 / 307,200), down from 41.7256% (128,181 / 307,200). `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json` passes metadata validation and fails only on the frame diff. Diff image refreshed at `captures/parity/main-menu/diff/frame_0.png`. Bugs `P6-BUG-004` and `P6-BUG-005` remain open with updated evidence.
- `P6-BUG-007` fixed: replay metadata path echoes are normalized to `<path>`/`<config>` in `src/app/replay.rs`. `python tools/parity_run.py --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json --replay-cmd "target\debug\opensoulbringer.exe replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}"` reported `replay.runs = 2`, `replay.deterministic = true`, and staged the replay outputs. The restaged `eriv-arrival` frame measured 81.0137% (248,874 / 307,200) on the current working tree; its frame failure stays with `P6-BUG-001` and `P6-BUG-006`.
- Tests verified: `cargo test --test text` 16 passed; `cargo test --test text_real_data -- --ignored` 2 passed; `cargo test --test replay_cli` 5 passed; `cargo test --test qol_parity` 2 passed; `python tools/test_frame_diff.py` 20 tests passed.

## Update 2026-12-17: wave-3 full-scene eriv restage with capture camera and post-dialogue input

- `parity/inputs/eriv-arrival.txt` now closes the ferryman dialogue and holds it closed with `skip_speech` at ticks 1-20 plus `skip_dialogue` at ticks 21-100. At tick 100 `checkpoint_100.json` reports `speaking = false`, `menu_active = false`, `current_line_id = null`, `choices = []`, `menu_exit = true`. The old script stopped at tick 21 and left line `Hx0001` active at tick 100 (76.3089%, 234,421 / 307,200 with the capture camera).
- `parity/checkpoints.toml` `eriv-arrival` `reimpl_command` now includes `--camera capture`; the manifest notes document the wave-3 camera calibration, post-dialogue input contract, and updated baseline.
- `main-menu`: **33.9951%** (104,433 / 307,200), metadata ok, FAIL; diff refreshed at `captures/parity/main-menu/diff/frame_0.png`.
- `eriv-arrival`: **67.7702%** (208,190 / 307,200), metadata ok, FAIL; diff refreshed at `captures/parity/eriv-arrival/diff/frame_100.png`. Region breakdown: world 70.9648%, world center 85.3747%, HUD right 51.6071% (upper 57.7564%, lower 43.4081%), HUD bottom 67.4271% (left 75.7396%, right 59.1146%). Matches wave-3 capture-camera measurement 67.77%; replay frame equals the wave-3 composition except 142 snow pixels from app alpha 210 vs composer alpha 225 (`P6-BUG-012`).
- Determinism: `python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --only eriv-arrival --run-replay --verify-determinism --write-diff --json --report-out captures/parity/eriv-replay-report.json` (with `target\debug` prepended to `PATH`) reported `replay.runs = 2`, `replay.deterministic = true`, `replay.errors = []`. Repeated frame/checkpoint/meta hashes matched; `reimpl/frame_100.png` SHA-256 `cc56cb2920f7a1240e40163d4edb54433c40fbf33816a28ad0349be0e0198258`, `reimpl/checkpoint_100.json` SHA-256 `529485ecb1534f55b4dd8fe35ca7f9958e13823713df6eb8a365a291b81b2f3c`.
- New bug entries: `P6-BUG-008` (player `Brigand1` placeholder), `P6-BUG-009` (`.spt` types 1..8 fallback), `P6-BUG-010` (HUD gold-border RGB565/filter residual), `P6-BUG-011` (`.ob` shading/order/UV residual), `P6-BUG-012` (snow RNG/alpha residual). `P6-BUG-001` and `P6-BUG-006` updated to the current measurements; `P6-BUG-007` remains fixed with commit `e999334` recorded.
- Commands verified: `python tools/parity_run.py --parity-dir captures/parity --only main-menu,eriv-arrival --write-diff --json --report-out captures/parity/report.json` exit 1 (0 passed, 2 failed); `python tools/parity_run.py --parity-dir captures/parity --list` (2 ready, 8 missing); `python tools/test_parity_run.py` 28 passed; `python tools/test_frame_diff.py` 20 passed.
