# Test Suite Cleanup Audit

Date: 2026-12-18. Baseline commit: `a428345`. Scope: `tests/`, inline `src/**` unit tests, and `Cargo.toml` test targets. This audit was read-only. Measurements used the existing `target/` tree and temporary logs outside the repo.

## Baseline measurements

| Item | Measured value |
|---|---|
| Files in `tests/` | 89 files, 49,038 lines |
| Integration tests | 584 active, 92 ignored (88 test-bearing files plus `world_common.rs`) |
| Inline `src` unit tests | 198 tests in 32 files: 196 active, 2 ignored |
| Full default result | 780 passed, 0 failed, 94 ignored across 92 test executables |
| Lib unit test execution | 0.24 s (`cargo test --lib`) |
| Cold test rebuild | 38.6 s for `cargo test --lib --tests --no-run` (lib plus 89 integration targets); no-op run 1.78 s |
| Integration exe size | 564.2 MB across 89 exes under `target/debug/build/.../out` |
| Default single-thread run | 150 s wall for `cargo test --lib --tests -- --test-threads=1` |
| Test-report sum | 140.7 s of test time plus about 9 s cargo/process startup overhead |

`docs/STATUS.md` still records 605 passed and 56 ignored. Update that text after cleanup.

## Inventory findings

### Test shape and duplication

- The largest files are `inventory.rs` (2,135 lines), `audio.rs` (2,131), `entity.rs` (1,960), `content_playthrough_real_data.rs` (1,439), `combat.rs` (1,415), `dialogue.rs` (1,402), `render3d.rs` (1,392), `playable_follow.rs` (1,375), `d3d7.rs` (1,307), and `save_live_state.rs` (1,287).
- `tests/world_common.rs` has 466 lines and 35 test files include it with `#[path = "world_common.rs"]`. Cargo also builds it as an empty test target. Core fixture code and helpers are compiled many times.
- Helpers are copied across files:
  - `write_synthetic_terrain_assets`: 6 copies (`app_terrain`, `camera_arbiter`, `playable_follow`, `replay_cli`, `world_presentation`, `water`), plus a variant in `replay_events`.
  - `terrain_fixture`: 4 copies. `session_with_demo`: 6 copies. `render_scene`: 4 copies.
  - `binary`: 7 copies. `run_replay`: 8 copies. `stderr`: 9 copies. `png_dimensions`: 5 copies. `utf16le_bom`: 7 copies.
  - `write_inputs`: 3 copies. `synthetic_fixture`: 3 copies. `put_u32` / `synthetic_bink_bytes` / `synthetic_metadata` / `next_frame` / `seek`: 3 copies each.
  - `build_test_font`: 2 copies. `make_session`: 3 copies. `spawn_character`: 9 copies. `drive_job`: 3 copies.
- Phase- or wave-named suites: `ai_fidelity_wave2.rs` (P7.4), `combat_attack_timing.rs` (P6.4 wave 1), `inventory_wave1.rs` and `inventory_wave1_real_data.rs`, `session_closure.rs`, `session_closure_p1.rs`, `session_closure_real_data.rs`, `session_closure_p1_real_data.rs`, `manual_parity.rs`, and `qol_parity.rs`.
- Broad assertion blocks that are likely to churn: `session_closure.rs` tests with 50+ asserts, `session_closure_p1.rs` `p1_g*` tests with 40-50 asserts, `inventory.rs` parser field dumps, `world.rs` `world_loads_synthetic_map_and_parses_all_files` (139 asserts), and `entity_save.rs` raw record tests (118 asserts). Byte-format round-trip and original save identity tests are not the same risk: those protect format compatibility and must stay.
- Ignored/stale or manual tests:
  - 92 ignored integration tests sit in 30 files. Fourteen test binaries are entirely ignored: `app_window`, `audio_real_data`, `content_playthrough_real_data`, `dialogue_real_data`, `inventory_real_data`, `inventory_wave1_real_data`, `playable_traversal`, `render3d_real_data`, `replay_real_data`, `session_closure_p1_real_data`, `session_closure_real_data`, `session_real_data`, `text_real_data`, and `world_real_data`.
  - `tests/renderer.rs::renderer_sample_png_ignored` only writes a sample PNG. It duplicates `renderer_png_capture_to_temp`.
  - `src/script/parser.rs::parse_all_original_scripts` duplicates real-data script coverage in `tests/script_validation.rs` and `tests/content_playthrough_real_data.rs`.
  - `tests/app_window.rs` (7 tests) and `tests/renderer_windowed.rs` (1) are manual window smokes. `tests/audio_backend.rs::audio_winmm_real_device_manual_smoke` and `src/renderer/windowed.rs::offscreen_present_blit_letterboxes_and_integer_scales` are manual device or GPU smokes.

### Slowest suites and causes

Measured in the single-threaded full run.

| Suite | Tests | Ignored | Time |
|---|---:|---:|---:|
| `app_terrain.rs` | 7 | 0 | 16.88 s |
| `d3d7.rs` | 13 | 0 | 16.53 s |
| `replay_events.rs` | 5 | 0 | 14.99 s |
| `playable_follow.rs` | 20 | 3 | 11.72 s |
| `renderer.rs` | 14 | 1 | 8.24 s |
| `replay_cli.rs` | 5 | 0 | 7.98 s |
| `world_presentation.rs` | 9 | 0 | 7.54 s |
| `render3d.rs` | 26 | 0 | 5.99 s |
| `qol_parity.rs` | 2 | 0 | 5.61 s |
| `fade_transitions.rs` | 5 | 0 | 4.79 s |
| `renderer_extensions.rs` | 5 | 0 | 4.27 s |
| `save_live_state.rs` | 13 | 3 | 3.92 s |
| `text.rs` | 16 | 0 | 3.10 s |
| `ui_scaling.rs` | 3 | 0 | 2.83 s |

Warm per-test timing identified the main hot spots: `replay_events::menu_mode_replay_is_deterministic_and_renders_screens` (5.73 s), `replay_events::save_and_load_slot_events_use_scratch_save_dir_and_load_screen` (4.91 s), `app_terrain::replay_camera_flag_default_and_explicit_save_fallback_are_deterministic` (4.74 s), `save_live_state::replay_checkpoints_remain_deterministic_with_live_sidecar_save` (4.27 s), `replay_events::gameplay_screen_events_obey_tick_boundaries_and_item_events_apply` (4.10 s), `qol_parity::parity_guard_rejects_parity_affecting_qol_options_and_allows_non_parity_ones` (3.05 s), `playable_follow::replay_camera_follow_is_accepted_and_deterministic` (2.85 s), `app_terrain::replay_terrain_frames_are_deterministic_and_differ_from_orthographic_fallback` (2.73 s), `fade_transitions::replay_fade_command_is_deterministic_and_default_frames_stay_unchanged` (2.72 s), `replay_cli::replay_synthetic_deterministic_checkpoints_frames_and_save_reload` (2.59 s), and `replay_cli::present_pass_qol_options_do_not_change_headless_replay_output` (2.21 s).

Main causes:

1. **Many small test binaries.** Cargo links 92 test executables (89 integration, lib, main, launcher). A full test rebuild takes 38.6 s and creates 564 MB of integration exes. Main and launcher unit targets contain zero tests but still link.
2. **Repeated CLI replay subprocesses.** One default run executes about 18 replay processes from `qol_parity`, 14 from `replay_events`, 19 calls from `replay_cli`, 11 from `app_terrain`, plus `fade_transitions`, `playable_follow`, and `save_live_state`. Each process renders PNG frames and writes saves. Several of these tests repeat full determinism checks already covered in sibling suites.
3. **Fresh GPU device/renderer per test.** `d3d7` creates 13 adapters and `renderer` creates 13 headless renderers. `world_presentation` renders full 640x480 scenes in 8 tests. `playable_follow` compares full scene frames across many animation tests. Device setup and software debug rendering dominate this group.
4. **Ignored real-data binaries still compile and link.** Fourteen all-ignored binaries and 16 mixed ignored suites add link cost and test-run noise while contributing zero default coverage.
5. **Duplicate real-data assertions.** Six functions in six files assert original save-1 byte identity after resave (`save_original_data`, `save_hardening_original_data`, `session_real_data`, `session_fidelity`, `session_ai_combat`, `save_live_state`). Three places validate all original scripts (`script_validation`, `content_playthrough_real_data`, and the ignored parser unit test).

## Cleanup recommendations

### 1. Low-risk deletions and merges

- Rename `tests/world_common.rs` to `tests/common/mod.rs` (or split into `common/{world,cli,media,ui}.rs`). Cargo ignores subdirectories, so the empty test target disappears. Move the repeated helpers above into `common` and call them from each suite.
- Delete `tests/renderer.rs::renderer_sample_png_ignored`. Keep `renderer_png_capture_to_temp`.
- Delete `src/script/parser.rs::parse_all_original_scripts` or keep only one real-data script validation test in `tests/script_validation.rs`. Do not keep all three.
- In `tests/qol_parity.rs`:
  - Replace the 16-process loop in `parity_guard_rejects_parity_affecting_qol_options_and_allows_non_parity_ones` with an in-process test of the config/parity guard. Keep one CLI rejection and one allowed case as smoke tests.
  - Merge `default_config_and_all_qol_toggles_produce_identical_replay_frames_and_checkpoints` with `replay_cli::present_pass_qol_options_do_not_change_headless_replay_output` into one replay parity test. Expected saving: about 4 s.
- In `tests/world_presentation.rs`, delete `opening_existing_fixture_door_changes_frame` because `opening_door_changes_closed_ratio_visible_state_and_frame` covers the same door result. Convert cue, rain/fire/FX, dove/light, marker-scale, and swap tests to state or geometry assertions plus one or two before/after frame checks. Keep one full-frame smoke test for presentation markers. Expected saving: about 4-5 s.
- In `tests/replay_events.rs`, keep the pure parser and session API tests. Combine the three CLI tests (`menu_mode_replay...`, `gameplay_screen_events...`, `save_and_load_slot_events...`) into one or two scenarios with fewer replay invocations. Keep tick-boundary, screen transition, item event, and save/load assertions. Expected saving: about 8-10 s.
- In `tests/replay_cli.rs`, keep core replay determinism, move input, and help coverage. Replace the 11-spawn error matrix in `replay_errors_are_clear_and_nonzero` with one or two representative CLI errors plus parser unit coverage. Merge the QoL replay parity test as noted above. Expected saving: about 4-5 s.
- In `tests/app_terrain.rs`, keep `camera_selection_prefers_usable_save_cam_and_falls_back_to_default` and the missing-asset prepare error. Reduce `replay_camera_flag_default_and_explicit_save_fallback_are_deterministic` and `replay_terrain_frames_are_deterministic_and_differ_from_orthographic_fallback` to one camera-selection smoke and one terrain/fallback replay smoke. Convert `terrain_view_reuses_renderer_and_matches_render_full_frame_pixels` from exact cross-layer pixel equality to terrain stats and sampled pixel invariants, or keep one explicit parity test outside the default loop. Expected saving: about 8-10 s.
- In `tests/playable_follow.rs`, keep follow camera geometry, follow position, profile selection, input binding, and player attack/interact tests. Merge the two on-screen animation clip tests and replace repeated full-frame comparisons with pose/skeleton or quad-change checks. Move `replay_camera_follow_is_accepted_and_deterministic` into the shared replay camera smoke. Move the 3 real-data tests to the real-data suite. Expected saving: about 6-8 s.
- In `tests/render3d.rs`, merge `deterministic_frame_is_byte_identical_across_runs` and `full_frame_without_hud_is_deterministic_and_rgb565_quantized` into one determinism test. Avoid duplicate double renders where a stats assertion is enough. Expected saving: about 2-3 s.
- In `tests/fade_transitions.rs`, delete the standalone replay determinism test after the shared replay smoke covers default and fade frames. Keep pixel luminance and UI toggle tests. In `tests/save_live_state.rs`, keep sidecar round-trip, corruption, legacy schema, and save/load restoration. Trim `replay_checkpoints_remain_deterministic_with_live_sidecar_save` to a small checkpoint run or cover the sidecar through direct save/load equivalence. Expected saving: about 4-5 s.
- In `tests/d3d7.rs` and `tests/renderer.rs`, keep adapter and renderer behavior coverage, but combine tests that can share one adapter or renderer per test function where state isolation is practical. Remove only duplicate determinism assertions across layers. Do not remove blend, clip, alpha-test, error, readback, or Vulkan fallback tests. Expected saving: about 5-8 s.

### 2. Phase-named and implementation-detail cleanup

- `tests/ai_fidelity_wave2.rs`: merge into `ai_nav.rs`, `ai_collision.rs`, and `ai_engine.rs`. Delete `nav_surface_cell_struct_preserves_api`; compilation already checks public API shape. Merge `attack_wrapper_constants_match_ai_dll` with the single combat constants test. Merge `busy_guard_formula_includes_actor_root_field` with `ai_collision::controller_wrapper_fields_and_busy_guard_formula`. Merge `pathfind_record_views_decode_b_and_c_fields` and `pathfind_tyz_edge_views_and_table` with the stronger `ai_nav` TYY/TYZ parsers. Keep path-failure, leash, line-of-sight, special-cell, and direct-segment behavior tests because those catch real bugs.
- `tests/combat_attack_timing.rs`: merge into `combat.rs` or a `combat_timing` group. Keep timing transitions and special death flag coverage. Keep only one copy of the wrapper constants assertion.
- `tests/inventory_wave1.rs`: merge into `inventory.rs` or an `inventory_effects` group. Keep parser rejection and effect-runtime tests. Convert `actions_parser_reads_verified_fields_flags_and_preserves_opaque_tokens` from a wide field dump to key field, flag, and round-trip assertions.
- `tests/session_closure.rs` and `tests/session_closure_p1.rs`: keep unique invariants for wait/timer order, map hooks, macro/hex/charset, typed save sections, invalid arguments, and script sequences. Remove duplicated presentation, UI panel, cart, predicate, and control assertions already covered by `fade_transitions`, `world_presentation`, `traversal_wiring`, `manual_parity`, and `ui_screens`. Split or trim the mega-tests `p1_g1`, `p1_g6`, `p1_g8_g9`, `presentation_commands_update_typed_state_and_blocking_waits`, and `capture_notifications_sword_quest_controls_and_sequences` so one field rename does not break dozens of unrelated checks.
- `tests/session_fidelity.rs::session_use_item_applies_immediate_effects_and_consumption` duplicates `session_item_effects` and `inventory_wave1` item-use coverage. Keep one integration smoke. Keep update ordering, combat relation, EP/XP, and profile checks.
- `tests/qol.rs` and `tests/manual_parity.rs`: remove duplicate binding, target-arrow, and options-control assertions in `manual_parity` (`original_bindings_cover_manual_shortcuts_while_preserving_originals`, `target_arrow_conflict_is_explicit_and_policy_scoped`, `options_panel_has_eight_controls_and_editable_values`). Keep the model tests for character panel, combo editor, sidebar, journal, cursor, and save/load flows because Phase 8 consumes those models.
- Convert broad snapshot assertions to focused invariants. Keep byte-exact assertions where the format is the contract: original save identity, save round-trip, and parser round-trip tests. Keep one determinism test per renderer layer instead of one per CLI mode.

### 3. Real-data and manual suites

- Consolidate all ignored original-data tests into one `tests/real_data.rs` binary with submodules, or two binaries (`real_data_core` and `real_data_media`). Optionally set `required-features = ["real-data"]` on the target so default `cargo test` does not compile them. Document `cargo test --features real-data --test real_data -- --ignored`.
- Deduplicate original save-1 byte identity. Keep `save_original_data::original_save_round_trips_byte_identically` and `save_hardening_original_data::original_save_hardened_load_resave_and_corrupt_copy`. Keep one no-sidecar check in `save_live_state`. Remove the repeated resave byte assertions from `session_real_data`, `session_fidelity`, and `session_ai_combat`, or fold them into one combined save/load scenario.
- Keep one all-script validation test and remove the other two copies.
- Move slow all-map audits and gap diagnostics (`content_playthrough_real_data` all-map/content/asset audits and `session_closure_p1_real_data::original_all_maps_load_audit_p1_histogram`) into a separate audit binary or tools script that runs manually. Keep the deterministic eriv arrival/talk/save segment and the essential eriv load, ferry, Allis, save, render, text, dialogue, and audio real-data tests.
- Keep `playable_core` and `playable_traversal` real-data tests for pier walkability, map travel, doors, and carts. They cover real map semantics that synthetic fixtures do not.
- Move window and device smokes (`app_window`, `renderer_windowed`, winmm manual smoke) into one ignored `tests/manual.rs` target. Keep `src/renderer/windowed.rs::offscreen_present_blit_letterboxes_and_integer_scales` ignored with its existing GPU note.

### 4. Reduce test binary count

- Keep test source files, but group them under suite roots and disable automatic discovery in `Cargo.toml`: set `autotests = false` under `[package]` and add explicit `[[test]]` targets. Move case files into `tests/cases/` subdirectories, then declare `mod ...;` in each suite root. Declare `mod common;` once per suite root.
- Proposed groups, about 8 binaries:
  1. `core_data`: world, entity, inventory, dialogue, animation, script, combat, ai, config.
  2. `core_session`: session files, closure files, save module and live state, qol.
  3. `render_gpu`: renderer, renderer extensions, d3d7, render3d, world render, world presentation, water, camera arbiter, ui scaling, app terrain, playable follow, fade transitions.
  4. `ui_text_cli`: text, ui screens, manual parity, app CLI, app settings, cli, inspect CLI, launcher files, release diagnostics, replay CLI/events.
  5. `media_runtime`: audio, audio backend, audio cutscene, audio ffmpeg, cutscene discovery, app audio cutscene.
  6. `real_data`: all ignored original-data tests.
  7. `manual`: windowed and device manual smokes.
  8. Optional `research_audit`: slow all-map and gap diagnostics.
- Add `test = false` to the main and launcher `[[bin]]` targets, or otherwise skip their empty test harnesses.
- Expected rough benefits after grouping and Phase 1-2 trims: test rebuild 38.6 s -> about 10-15 s, integration exe footprint 564 MB -> about 80-140 MB, process launches 92 -> about 8-10, single-thread runtime 150 s -> about 80-100 s. Re-measure before recording these numbers in docs.

## Preserve essential coverage

Do not delete these invariants. Merge tests only if at least one focused test per invariant remains.

- Save hardening: atomic writes, temp cleanup, rolling backups, corrupt/truncated rejection, quicksave isolation, original save-1 byte identity, sidecar schema and rejection.
- Session and script behavior: tick/RNG determinism, wait/timer order, VIG poll order, map hooks, dialogue choices/voice, script errors, action command routing.
- Combat and AI: damage and resistance math, RNG streams, attack timing/cooldown/busy guards, death codes, nav grids, pathfinding, line of sight, collision filters, leash and path-failure recovery.
- Inventory and world interaction: OBJ/IOBJS parsing, stacks, equipment, shops, item-use effects, pickup/drop/examine, containers, keys, doors, carts, persistence.
- Rendering: D3D12/Vulkan headless init, clear/readback, textures, alpha, clipping, blend state, depth/UI order, D3D7 adapter compatibility, terrain/camera/water/sprite/HUD geometry, one determinism check per layer.
- Runtime and tooling: config precedence/schema/migration, launcher root validation/print-command, CLI help and exit codes, audio mixer/backend fallback/WAV/Bink/cutscene timing, FNT/localization/UI layout, release diagnostics.
- Phase 8 regressions: inventory equip/use/drop, world interaction, traversal/cart, camera/follow/fade, live save/load, actor animation clips and profile sprites, HUD feedback, cutscene audio, UI panel models.
- Unit tests in `src/**`: 198 fast tests in 0.24 s are high value. Keep them. Only resolve the duplicate ignored parser test.

## Phased checklist

### Phase 1: Mechanical fixture and dead-test cleanup (low risk)

- [ ] Move `tests/world_common.rs` to `tests/common/mod.rs` and add shared terrain, CLI, media, and UI helpers.
- [ ] Delete `renderer_sample_png_ignored` and one duplicate all-script real-data test.
- [ ] Merge the three duplicate helper families into `common`: terrain assets/pages, CLI `binary`/`run_replay`/`stderr`/`png_dimensions`, and synthetic bink/font helpers.
- [ ] Replace duplicate `make_session`, `spawn_character`, and `drive_job` helpers in affected files.

### Phase 2: Cut duplicate CLI and GPU work (main runtime win)

- [ ] Merge or convert `qol_parity`, `replay_events`, `replay_cli`, and `app_terrain` as listed above.
- [ ] Merge `world_presentation` duplicate door test and convert marker-age tests to state checks.
- [ ] Trim `playable_follow` animation rendering and `render3d` duplicate determinism tests.
- [ ] Merge `fade_transitions` and `save_live_state` replay duplicates into one shared replay smoke.
- [ ] Merge `d3d7` and `renderer` tests where one adapter or renderer can serve multiple checks.
- [ ] Verify: `cargo test --lib --tests -- --test-threads=1`; confirm zero failures and record new single-thread time.

### Phase 3: Refactor broad and phase-named suites

- [ ] Merge `ai_fidelity_wave2`, `combat_attack_timing`, and `inventory_wave1` into their domain suites and remove duplicate constants/API tests.
- [ ] Trim `session_closure` and `session_closure_p1` mega-tests to unique focused invariants.
- [ ] Remove duplicate `manual_parity` binding/target/options tests and keep unique Phase 8 model tests.
- [ ] Preserve the essential coverage list above during every merge.

### Phase 4: Real-data/manual split and binary grouping

- [ ] Consolidate ignored real-data tests into `tests/real_data.rs` and optional audit target. Remove duplicate save-1 and all-script assertions.
- [ ] Move manual window/device smokes into `tests/manual.rs`.
- [ ] Set `autotests = false`, define about 8 `[[test]]` suite roots, and disable empty bin test targets.
- [ ] Verify with `cargo test --lib`, then `cargo test --lib --tests -- --test-threads=1`.
- [ ] Run essential ignored real-data suites with `SOULBRINGER_GAME_DIR` set: save identity/hardening, eriv session/load/flow, render3d/text/dialogue/audio asset suites.
- [ ] Re-measure rebuild time, executable count/size, and single-thread run time. Update `docs/STATUS.md` counts.

## Cleanup result (2026-12-18)

Implemented on branch `wave2-test-cleanup` from current main (`13e6ecc`).
Measurements used temporary logs outside the repository.

### Structure

- `tests/common/mod.rs` replaces `tests/world_common.rs` and holds the shared
  fixture plus terrain, session, render, CLI, font, and BOM helpers.
- Default `autotests = false`. Six integration targets are declared:
  `core_data`, `core_session`, `render_gpu`, `ui_text_cli`, `media_runtime`,
  and `manual`. The main and launcher binaries set `test = false`.
- `tests/cases/real_data/` and `tests/cases/research_audit/` hold the
  original-data tests behind `required-features = ["real-data"]`. The feature
  is declared as `real-data = []`. Run ignored original-data tests with
  `cargo test --features real-data --test real_data -- --ignored`, and manual
  audits with `cargo test --features real-data --test research_audit -- --ignored`.
- All previously mixed ignored original-data tests moved from active domain
  files into `real_data`. Manual window, winmm, and cutscene-device smokes moved
  into `tests/cases/manual/audio_device_smokes.rs` and `app_window.rs`.
- Phase-named suites were removed: `ai_fidelity_wave2` was split into
  `ai_nav`, `ai_collision`, and `ai_engine`; `combat_attack_timing` became
  `core_data/combat_timing.rs`; `inventory_wave1` became
  `core_data/inventory_effects.rs`; `inventory_wave1_real_data` became
  `inventory_effects_real_data.rs`.
- Dead and duplicate tests removed: `renderer_sample_png_ignored`, the content
  all-script duplicate, the parser unit all-script duplicate, the duplicate
  existing-door presentation test, and the three duplicate `manual_parity`
  binding/target/options tests. Duplicate save-1 resave byte checks were
  removed from `session_real_data`, `session_ai_combat`, and `session_fidelity`.
- Slow all-map content/asset/gap diagnostics moved from
  `content_playthrough_real_data` to `research_audit/content_audit.rs`.
  `session_closure_p1_real_data::original_all_maps_load_audit_p1_histogram`
  moved to `research_audit/session_closure_p1_audit.rs`.

### Runtime trims

- `qol_parity` uses the in-process config parity guard for the full option
  matrix and one accepted and one rejected CLI smoke. The QoL and present-pass
  replay parity check is one two-process test in `replay_cli`.
- `replay_cli` error matrix reduced to two representative startup errors.
- `replay_events` reduced from nine CLI test functions (22 replay processes) to
  five focused tests with 12 replay processes. Screen, item, save/load, and
  manual save/load assertions remain.
- `fade_transitions` and `save_live_state` replay determinism duplicates were
  removed. Fade replay coverage lives in the combined `replay_cli` parity run.
- `app_terrain` uses two terrain/fallback replay processes and four camera
  selection/fallback processes. The camera help assertion moved to the shared
  CLI help test.
- `world_presentation` dropped the duplicate door test, trimmed repeated snow
  renders, and converted liquid/fire/FX and ambient/dove/light checks to state
  assertions. It keeps one rain full-frame check, door/cart/swap before-after
  checks, and the projected fire-marker geometry check.
- `playable_follow` dropped its replay camera test (shared camera smoke now
  covers `--camera follow`), removed renderer setup from the pose test, and
  merged the two on-screen clip tests into one test that checks one rendered
  idle-frame change plus animation snapshots for the other clips.
- `render3d` merged the terrain and full-frame determinism checks into one
  full-frame determinism test.
- `d3d7` merged three primitive/indexed/order-variant tests onto one adapter.
  `renderer` merged three texture, three blend/clip, and two world-render tests
  onto shared renderers.

### Before and after measurements

| Item | Before (current main) | After (default build) |
|---|---:|---:|
| Default result | 818 passed, 0 failed, 97 ignored | 796 passed, 0 failed, 11 ignored |
| Test executables from `cargo test --lib --tests --no-run` | 97 (94 integration plus lib/main/launcher) | 7 (6 integration plus lib) |
| Executable size from the same build log | 627.76 MB | 115.73 MB (integration 100.33 MB) |
| No-op `cargo test --lib --tests --no-run` | 0.90 s | 0.88 s |
| `src/lib.rs` touch rebuild (`--no-run`) | 30.01 s | 10.77 s |
| Default single-thread run (`cargo test --lib --tests -- --test-threads=1`) | 112.86 s | 79.13 s |

A fresh package-only build after `cargo clean -p opensoulbringer` with cached
dependencies took 48.55 s and produced the same 7 executables / 115.73 MB. The
initial before build in this clean worktree took 135.94 s including dependency
compilation.

Per-suite single-thread times after cleanup: `core_data` 3.43 s,
`core_session` 7.27 s, `media_runtime` 0.99 s, `render_gpu` 45.43 s,
`ui_text_cli` 20.98 s, and library tests 0.17 s. The default ignored count is
the ten manual smokes plus one library GPU smoke.

### Real-data validation

`cargo test --features real-data --tests --no-run` passed for the eight
feature-build test executables. Sixteen representative ignored tests ran with
`SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`: 13 passed,
including moved tests from `ai_nav`, `world_interaction`, `inventory_loop`,
`water`, `config_root`, and `save_live_state`, plus save sidecar, eriv load,
ferry, arrival segment, text, dialogue, audio, inventory, and save-1 untouched
resave checks.

Three representative tests failed against the existing local original save-1
state: `save_original_data::original_save_round_trips_byte_identically`
(`last_teleport.declared_length` was 0, expected 8),
`save_hardening_original_data::original_save_hardened_load_resave_and_corrupt_copy`
(a `backup` directory already exists beside save-1), and
`render3d_real_data::eriv_cameras_match_research_projection` (save-1 CAM
section is all zeros). The local save-1 directory already contains `s_live.json`
and `backup` from 2026-12-18 10:55, before this cleanup session. The moved test
code is unchanged in behavior.

### Left unchanged on purpose

- `spawn_character` variants with different signatures remain where their
  callers need different profiles, positions, and HP handling.
- Audio synthetic Bink/WAV mock helpers remain local because their fake video
  sources differ by frame/error behavior.
- `src/audio` and other unit tests remain inline. Only the duplicate ignored
  parser test was removed.
- `src/renderer/windowed.rs::offscreen_present_blit_letterboxes_and_integer_scales`
  stays ignored with its existing GPU note.
