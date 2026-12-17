# Final verification sweep - 2026-12-17

## Environment

- OS: Microsoft Windows 10 Pro, version 10.0.19045
- GPU: NVIDIA GeForce GTX 1660 SUPER, driver 32.0.16.1742
- Toolchain: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, `cargo 1.100.0 (3acc79c0c 2026-11-05)`
- Python: 3.14.0
- Renderer dependency: wgpu 31.0.1 (from `Cargo.lock`)
- Commit: `ffee122` (`Phase 6: Match original 8-bit-to-RGB565 main-menu color path and reduce diff to 34%`)
- Original data root: `E:\SteamLibrary\steamapps\common\Soulbringer`
- Working directory: `E:\Code\OpenSoulbringer`

This sweep was read-only for code and other docs. It created only this file. It did not commit and did not launch the original game.

## Command results

| # | Command | Exit | Result | Notes |
|---|---|---|---|---|
| 1 | `cargo fmt --check` | 0 | Pass | No output and no formatting diffs. |
| 2 | `cargo test --lib --tests` | 101 | Fail | Default parallel run stopped at `tests\app_terrain.rs`. Before the stop: 234 passed, 1 failed, 5 ignored. Duration 22.9s. |
| 2a | `cargo test --test app_terrain` (rerun 1) | 101 | Fail | 6 passed, 1 failed. Same failing test. Duration 4.63s. |
| 2b | `cargo test --test app_terrain` (rerun 2) | 101 | Fail | 6 passed, 1 failed. Same failing test. Duration 4.93s. Not flaky. |
| 2c | `cargo test --lib --tests --no-fail-fast` | 101 | Fail | Full run across 69 targets: 604 passed, 1 failed, 56 ignored. Duration 31.0s. The only failure is `terrain_view_reuses_renderer_and_matches_render_full_frame_pixels` in `tests/app_terrain.rs`. |
| 3 | 17 original-data test targets with `SOULBRINGER_GAME_DIR` | 0 (all 17) | Pass | 43 passed, 0 failed. See the target table below. |
| 3a | `cargo test --lib -- --ignored --test-threads=1` | 0 | Pass | 2 passed, 0 failed. `parse_all_original_scripts` and `offscreen_present_blit_letterboxes_and_integer_scales`. |
| 3b | Extra ignored data/headless targets | 0 (all 4) | Pass | 4 passed, 0 failed. Targets: `app_audio_cutscene`, `inspect_real_data`, `script_validation`, `renderer`. |
| 4a | `python tools/test_frame_diff.py` | 0 | Pass | 20 tests passed (10.742s). |
| 4b | `python tools/test_parity_run.py` | 0 | Pass | 28 tests passed (42.666s). The `manifest not found ...nope.toml` line is expected test output. |
| 5a | `cargo build --bin opensoulbringer` | 0 | Pass | Fresh build, 0.7s. 1 warning. |
| 5b | `cargo build --bin opensoulbringer-launcher` | 0 | Pass | Fresh build, 0.7s. 1 warning. |
| 5c | `cargo build --features launcher --bin opensoulbringer-launcher` | 0 | Pass | Rebuild, 25.9s. 1 warning. |
| 6a | `target\debug\opensoulbringer.exe --help` | 0 | Pass | Printed usage text. |
| 6b | `target\debug\opensoulbringer.exe --version` | 0 | Pass | Printed `opensoulbringer 0.1.0`. |
| 6c | Headless replay smoke (exact 5-tick command with inputs) | 2 | Fail (argument mismatch) | Stderr: `error: replay input event at tick 100 is after --ticks 5`. No output files. See the replay smoke section. |
| 6d | Headless replay smoke (adjusted to 100 ticks with inputs) | 0 | Pass | 2.66s. Wrote `checkpoint_100.json`, `meta.json`, and `frame_100.png`. |
| 6e | Headless replay smoke (5 ticks, `--map eriv`) | 0 | Pass | 2.67s. Wrote `checkpoint_5.json`, `meta.json`, and `frame_5.png`. |
| 6f | `target\debug\opensoulbringer-launcher.exe --validate-root E:\SteamLibrary\steamapps\common\Soulbringer` | 0 | Pass | 0.21s. Valid root, `blocking: false`. |
| 7a | `python tools/parity_run.py --list` | 0 | Pass | 10 checkpoints: 2 ready, 8 missing. |
| 7b | `python tools/parity_run.py --only main-menu,eriv-arrival` | 1 | Fail (parity gate) | 0 passed, 2 failed, 2 total. Details below. |

## Default test failure

`tests/app_terrain.rs::terrain_view_reuses_renderer_and_matches_render_full_frame_pixels` fails deterministically in three runs.

- Assertion at `tests\app_terrain.rs:253`: `app wave-2 scene draw must match render3d render_full_frame pixels`
- Failed pixels: 146 of 307,200 (427 differing RGBA bytes).
- Sample difference at pixel `(255, 0)`: app value `[132, 130, 132]` and `render3d` value `[140, 142, 140]`.
- Sample difference at pixel `(239, 2)`: app value `[140, 142, 140]` and `render3d` value `[148, 150, 148]`.
- The app values are 8 lower in each RGB channel at the differing pixels. The pixels are sparse snow pixels. This failure may be related to the known app-vs-composer snow alpha mismatch in `P6-BUG-012`.
- The sweep was read-only, so this test failure remains open.

## Original-data ignored suites

All commands used `$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'` and `cargo test --test <target> -- --ignored --test-threads=1`.

| Target | Exit | Passed | Failed | Duration |
|---|---|---|---|---|
| `world_real_data` | 0 | 4 | 0 | 3.9s |
| `session_real_data` | 0 | 2 | 0 | 1.4s |
| `session_closure_real_data` | 0 | 6 | 0 | 6.0s |
| `session_closure_p1_real_data` | 0 | 4 | 0 | 7.5s |
| `session_fidelity` | 0 | 2 | 0 | 1.5s |
| `session_ai_combat` | 0 | 2 | 0 | 1.8s |
| `save_original_data` | 0 | 1 | 0 | 0.6s |
| `save_hardening_original_data` | 0 | 1 | 0 | 0.7s |
| `inventory_real_data` | 0 | 2 | 0 | 0.6s |
| `inventory_wave1_real_data` | 0 | 2 | 0 | 0.8s |
| `dialogue_real_data` | 0 | 1 | 0 | 0.6s |
| `ai_nav` | 0 | 2 | 0 | 1.4s |
| `audio_real_data` | 0 | 4 | 0 | 2.1s |
| `render3d_real_data` | 0 | 3 | 0 | 12.3s |
| `replay_real_data` | 0 | 4 | 0 | 26.1s |
| `text_real_data` | 0 | 2 | 0 | 3.3s |
| `config_root` | 0 | 1 | 0 | 0.6s |
| **Total (17 required targets)** | **0** | **43** | **0** | |

Additional ignored passes:

| Target | Exit | Passed | Failed | Duration |
|---|---|---|---|---|
| `lib -- --ignored` | 0 | 2 | 0 | 1.6s |
| `app_audio_cutscene` | 0 | 1 | 0 | 0.6s |
| `inspect_real_data` | 0 | 1 | 0 | 3.7s |
| `script_validation` | 0 | 1 | 0 | 0.8s |
| `renderer` | 0 | 1 | 0 | 1.2s |
| **Total additional** | **0** | **6** | **0** | |

The `audio_real_data` ffmpeg decode test passed on this machine.

## Builds

| Build | Exit | Time | Output |
|---|---|---|---|
| `cargo build --bin opensoulbringer` | 0 | 0.7s | `target\debug\opensoulbringer.exe` (22,148,608 bytes, timestamp 2026-12-17 21:33:39) |
| `cargo build --bin opensoulbringer-launcher` | 0 | 0.7s | Fresh default-feature launcher artifact. |
| `cargo build --features launcher --bin opensoulbringer-launcher` | 0 | 25.9s | `target\debug\opensoulbringer-launcher.exe` (31,394,304 bytes, timestamp 2026-12-17 21:41:48) |

All three builds emitted one warning:

```text
warning: method `bind_group_layout` is never used
    --> src\renderer\mod.rs:1024:19
warning: `opensoulbringer` (lib) generated 1 warning
```

The default test build emitted the same warning for the library and library test targets.

## CLI smoke results

### Help and version

- `target\debug\opensoulbringer.exe --help`: exit 0. Printed the play, replay, and inspect usage.
- `target\debug\opensoulbringer.exe --version`: exit 0. Printed `opensoulbringer 0.1.0`.

### Headless replay smoke

Exact requested command with fresh temp directories outside the repo:

```powershell
target\debug\opensoulbringer.exe replay --load save-1 --camera capture --ticks 5 --checkpoint-ticks 5 --checkpoint-dir <temp>\checkpoints --frames-dir <temp>\frames --parity --seed 0 --inputs parity/inputs/eriv-arrival.txt --quiet
```

Result: exit 2, duration 0.1s, stderr `error: replay input event at tick 100 is after --ticks 5`. The input file schedules events through tick 100. No output files were written.

Adjusted run with the same inputs and save load:

```powershell
target\debug\opensoulbringer.exe replay --load save-1 --camera capture --ticks 100 --checkpoint-ticks 100 --checkpoint-dir <temp>\checkpoints --frames-dir <temp>\frames --parity --seed 0 --inputs parity/inputs/eriv-arrival.txt --quiet
```

Result: exit 0, duration 2.66s, no stdout or stderr output.

- `checkpoints\checkpoint_100.json`: 5,952 bytes
- `checkpoints\meta.json`: 2,181 bytes
- `frames\frame_100.png`: 257,342 bytes

Short replay fallback without the input file:

```powershell
target\debug\opensoulbringer.exe replay --map eriv --camera capture --ticks 5 --checkpoint-ticks 5 --checkpoint-dir <temp>\checkpoints --frames-dir <temp>\frames --parity --seed 0 --quiet
```

Result: exit 0, duration 2.67s, no stdout or stderr output.

- `checkpoints\checkpoint_5.json`: 5,956 bytes. Valid JSON with `tick = 5`.
- `checkpoints\meta.json`: 2,134 bytes
- `frames\frame_5.png`: 258,071 bytes

Temp directories were under `C:\Users\Lemis\AppData\Local\Temp\osb_final_smoke*` and stayed outside the repository.

### Launcher root validation

`target\debug\opensoulbringer-launcher.exe --validate-root E:\SteamLibrary\steamapps\common\Soulbringer` exited 0 in 0.21s.

- Flavor: `gog`. Evidence: GOG-patched files `patch.dll` and `SoulbringeVCnoeax.exe`.
- `blocking: false` and `error: null`.
- Required entries all `ok`: `data\nwobj.dat` (611 placed objects, 103 contained items), `data\maps.dat` (58 map entries), `data\script\*.s` (69 script files), `levels\` (58 level directories).
- Optional entries all `ok`, including `flags.dat`, `data\lang.dat`, language directories, `data\soul.opt`, `data\save.dat`, save slots, `data\intro.bik`, and `data\wavs\`.

## Parity command results

`python tools/parity_run.py --list`: exit 0.

```text
Parity list: manifest=parity\checkpoints.toml parity_dir=captures\parity
Total: 10 checkpoint(s) (ready: 2, missing: 8)
```

Ready: `main-menu`, `eriv-arrival`.

Missing: `tpalace-preview`, `hud-static`, `dialogue-ferryman`, `inventory-open`, `combat-basic`, `save-roundtrip`, `options-menu`, `journal-open`.

`python tools/parity_run.py --only main-menu,eriv-arrival`: exit 1.

```text
Parity run: manifest=parity\checkpoints.toml parity_dir=captures\parity threshold=2% tolerance=2
ID                   PART    RESULT DIFF        STATE  META  BUGS
main-menu            P6.1    FAIL   33.9951%    n/a    ok    P6-BUG-003,P6-BUG-004,P6-BUG-005
eriv-arrival         P6.3    FAIL   67.7702%    n/a    ok    P6-BUG-001,P6-BUG-002,P6-BUG-006

Failures:
  main-menu: frame_0.png: 33.9951% differing pixels >= 2% threshold (frame_diff exit 1)
  eriv-arrival: frame_100.png: 67.7702% differing pixels >= 2% threshold (frame_diff exit 1)

Summary: 0 passed, 2 failed, 2 total (threshold < 2%, tolerance 2)
```

These are open parity gate failures. They match the current figures in `docs/BUGS.md`. A concurrent parity subagent may update captures, `parity/checkpoints.toml`, or `parity/inputs/eriv-arrival.txt`.

## Totals

| Area | Passed | Failed | Ignored / skipped |
|---|---|---|---|
| Default Rust suite (`--no-fail-fast`, 69 targets) | 604 | 1 | 56 |
| Required original-data ignored suites (17 targets) | 43 | 0 | 0 |
| Additional ignored data/headless tests (lib 2, extra targets 4) | 6 | 0 | 0 |
| Manual windowed/audio ignored tests | 0 | 0 | 7 skipped |
| Python tool tests | 48 (20 + 28) | 0 | 0 |
| Builds (`cargo build`, 3 commands) | 3 | 0 | 0 |
| Parity ready checkpoints | 0 | 2 | 8 missing captures |

Default Rust suite details: 604 passed and 56 ignored in the full `--no-fail-fast` run. The plain `cargo test --lib --tests` command stops early at `app_terrain` with 234 passed, 1 failed, and 5 ignored.

Original-data details: 49 ignored tests passed in total (43 in the required suites, 2 in the library, 4 in extra targets). No ignored test failed.

## Skipped manual tests

These tests remain manual and were not run:

- `tests/app_window.rs`: 5 ignored windowed play tests
  - `windowed_play_synthetic_map_auto_quits_and_saves_on_exit`
  - `windowed_play_present_qol_options_and_window_persistence_smoke`
  - `windowed_play_borderless_option_auto_quits_after_ticks`
  - `windowed_play_audio_enabled_and_skip_intro_smoke`
  - `windowed_play_invalid_intro_falls_back_to_map`
- `tests/audio_backend.rs`: 1 manual waveOut device test
  - `audio_winmm_real_device_manual_smoke`
- `tests/renderer_windowed.rs`: 1 manual window test
  - `renderer_windowed_smoke_exits_after_requested_frames`

No original game process was launched.

## Failures and remaining risks

1. Default test suite failure: `tests/app_terrain.rs::terrain_view_reuses_renderer_and_matches_render_full_frame_pixels`. It is deterministic and not flaky. The app scene and `render_full_frame` differ by 8 in each RGB channel on 146 snow pixels. The root cause remains uninvestigated by this read-only sweep. It is likely related to `P6-BUG-012`.
2. Parity gate failure: `main-menu` differs by 33.9951% and `eriv-arrival` differs by 67.7702%, against a 2% threshold. 8 of 10 checkpoints still lack captures.
3. Headless replay smoke with `--inputs parity/inputs/eriv-arrival.txt` requires at least 100 ticks. A 5-tick run with that input file exits 2 by design. The requested exact command therefore fails, while the adjusted 100-tick command and the 5-tick `--map eriv` command pass.
4. Compiler warning: dead-code warning for `Renderer::bind_group_layout` at `src\renderer\mod.rs:1024`. It appears in all builds and tests and was not changed.
5. Untested manual paths: windowed app, borderless mode, window persistence, audio device output, and windowed renderer present path. The headless offscreen GPU present test in the library did pass.
6. Concurrent uncommitted work exists in the tree. `git status --short` at the end of the sweep showed modified files `docs/BUGS.md`, `parity/checkpoints.toml`, and `parity/inputs/eriv-arrival.txt`, plus the new file `docs/notes/final-verification.md`. No other agent work was reverted or changed.
## Fix after verification

- Root cause: `TerrainView::draw_scene` in `src/app/terrain.rs` drew snow particles with alpha `210`, while `src/render3d/compose.rs::render_full_frame` uses alpha `225` (P6-BUG-012). The 146 differing synthetic pixels (the ~110 snow specks, including 2x2 specks) were 8 levels lower in each RGB channel after RGB565 quantization.
- Fix: set the app snow alpha to `225` with a comment tying it to `render3d::render_full_frame`. Remove the unused `Renderer::bind_group_layout` accessor at `src/renderer/mod.rs` to silence the dead-code warning.
- Output effect: `render_full_frame` output is unchanged. The app/replay snow pixels move to the composer's alpha `225`, so replay frames now match `render_full_frame` and the reference snow overlay (`captures/parity_render3d/eriv_full_capture_camera.png`) more closely; no other pixels change.
- Result:
  - `cargo test --test app_terrain`: 7 passed, 0 failed.
  - `cargo test --test render3d`: 18 passed, 0 failed.
  - `cargo test --lib --tests`: 0 failed (all default tests pass; previously 604 passed, 1 failed, 56 ignored; the one failure is now fixed).
  - `cargo test --test replay_cli --test qol_parity`: 5 + 2 passed, 0 failed.
  - `cargo fmt --check`: pass.
  - Build/test output no longer emits the `bind_group_layout` dead-code warning.
