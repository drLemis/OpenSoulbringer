# QoL Implementation (Phase 6 P6.7 — Display/Present and Audio Batch)

Status: P6.7 first batch (part 1: display/present, frame pacing, language,
window persistence, and audio wiring) implemented. Defaults remain original
behavior and every QoL option is off by default. The original game was not
launched and no original installation file was modified.

Scope note: this batch covers `src/app/**`, `src/renderer/windowed.rs`, additive
renderer re-exports, `tests/app*.rs`, `tests/replay*.rs`, and
`tests/config*.rs`. `src/config/**` and `src/launcher/**` are unchanged;
their existing schema, validation, and `--parity` guard are consumed by the
engine. Other P6.7b hooks (input rebinding layer, dialogue log/contrast UI,
inventory view sorting/filtering/tooltips, quicksave/quickload, save hardening
controls) remain open and are listed at the end.

## Wired options

| Config key | Default | Engine behavior | Parity impact |
|---|---|---|---|
| `render.backend` | `auto` | `AppContext` resolves to `RenderConfig.backend`; windowed and replay paths try D3D12 then Vulkan on Windows, Metal on macOS, and Vulkan on Linux (or require the explicit backend). | None (non-parity-affecting). |
| `render.output` | `windowed` | `windowed` opens the window loop; `headless` / `--headless` runs the deterministic headless play loop with no window or GPU. | Low (non-parity-affecting). |
| `render.width` / `render.height` | `640` / `480` | Offscreen `Renderer` output size for windowed and replay paths (replay keeps its default 640x480 capture frame; `--width`/`--height` override replay capture size). | Low for `render.width`/`render.height`, guarded by `--parity`. |
| `display.mode` | `windowed` | `windowed` creates a normal resizable window; `borderless` and `fullscreen` use borderless fullscreen (`Fullscreen::Borderless(None)`), never exclusive fullscreen. | Low (non-parity-affecting). |
| `display.width` / `display.height` | `640` / `480` | Initial client size for a windowed window (logical pixels). Not used for borderless/fullscreen, where the desktop monitor size applies. | Low (non-parity-affecting). |
| `display.keep_aspect` | `false` | Present pass fits the offscreen aspect ratio into the window surface and centers it with black bars (letterbox/pillarbox). | Low, blocked by `--parity` when on. |
| `display.integer_scale` | `false` | Present pass uses the largest whole-number scale that fits the surface (at least 1x; falls back to aspect-fit when the surface is smaller than the source) and centers the result. Implies aspect preservation. | Low, blocked by `--parity` when on. |
| `display.sharp_bilinear` | `false` | Present pass selects the sharp-bilinear fragment shader variant; default keeps the original linear full-surface blit. | Low, blocked by `--parity` when on. |
| `display.vsync` | `true` | `true` selects `PresentMode::Fifo`; `false` selects `PresentMode::AutoNoVsync`. | Medium, blocked by `--parity` when non-default. |
| `display.frame_limit` | `0` | `0` uses `ControlFlow::Poll` (uncapped/original pacing). `1..=1000` throttles redraws with `ControlFlow::WaitUntil(now + 1s / limit)` using nanosecond intervals. Simulation still advances only on the fixed 100 ms tick accumulator. | High, blocked by `--parity` when non-zero. |
| `display.window_persist` | `false` | Restores a validated window position/size from the sidecar beside the active config and saves it on normal exit (windowed mode only, and only when the sidecar is not inside the game root). | Low (non-parity-affecting; frames unchanged). |
| `audio.master` | `1.0` | Configured into `AudioEngine<NullSoundBackend>` at startup. | None (non-parity-affecting). |
| `audio.music` / `audio.sfx` / `audio.voice` | `0.75` / `1.0` / `0.75` | Configured into the engine's four volume buses at startup (values sanitized to `0.0..=1.0`). | None (non-parity-affecting). |
| `audio.mute_on_focus_loss` | `false` | When on, window focus loss sets master gain to `0.0` (zeroing effective SFX/music/voice gain) and focus gain restores the configured master. Repeated identical focus states emit no duplicate volume events. | None (non-parity-affecting). |
| `save.dir` | `""` | Already wired by P5.1: non-empty override drives `configured_slot_paths` / `configured_save_dat_path` and save-on-exit; replay `--save-on-exit` writes directly. | Low (non-parity-affecting). |
| `language.current` | `auto` | `auto` follows `<data>/lang.dat` for dialogue dictionary, UI localizer, and voice language. Explicit languages select `data/lang/<language>` `.uni` files for the session dialogue dictionary and window/replay localizer, and the audio voice directory, without writing `lang.dat`. | Medium, blocked by `--parity` when non-auto. |
| `qol.number_choices` | `false` | Windowed dialogue overlay prefixes choice rows with `N. `; replay/headless always passes `false`. | Low, blocked by `--parity` when on. |
| `[qol]` input/dialogue/inventory keys | off/original | Parsed, validated, persisted, and `--parity` guarded; engine hooks remain P6.7b (see below). | Per registry; parity-affecting where listed. |

## Renderer present pass

`src/renderer/windowed.rs` now owns pure, unit-tested present geometry and
shader-parameter helpers plus the presenter wiring:

- `PresentOptions { keep_aspect, integer_scale, sharp_bilinear }` with
  `Default` = all `false` and `is_default()`.
- `present_rect(source_w, source_h, surface_w, surface_h, options) -> PresentRect`
  computes the centered destination rectangle in surface pixels. Default
  options return the full surface, preserving the historical linear stretch.
  `keep_aspect` computes an aspect-fit rectangle; `integer_scale` computes
  `floor(min(surface/source))` and centers the whole multiple (falling back to
  aspect-fit if the surface is smaller than the source).
- `present_uv(uv, source_size, dest_size, options)` mirrors the sharp-bilinear
  fragment remap. At 1:1 scale it is identity; at integer scales it snaps
  output samples to source texel centers; at non-integer scales it blends
  linearly only near texel boundaries.
- `WindowPresenter::new_with_options(surface, renderer, width, height, vsync, options)`
  creates a dedicated present bind group layout (source texture, linear
  sampler, 16-byte source/destination size uniform), a linear blit pipeline
  (`fs_linear`), and a sharp-bilinear blit pipeline (`fs_sharp_bilinear`).
  `present()` writes the source/destination uniform, sets the render-pass
  viewport and scissor to `present_rect`, clears the full surface black (so
  letterbox bars are black), chooses the pipeline from `sharp_bilinear`, and
  presents.
- Default behavior is byte-for-byte the same linear full-surface stretch as
  the previous `WindowPresenter`.

### Offscreen frame boundary

In windowed play, the `Renderer` target stays at the configured
`render.width x render.height` (default 640x480). Window resizes reconfigure
only the swap-chain surface and presenter; they do not resize the offscreen
target. Present-pass options (`keep_aspect`, `integer_scale`,
`sharp_bilinear`) affect only the window-surface blit. `Renderer::end_frame`
output, replay frames, checkpoints, snapshots, and save bytes never read the
display present options. Replay/headless capture creates no `WindowPresenter`.

Cursor-to-canvas hit testing uses `cursor_to_canvas`, which maps window client
coordinates through the same `present_rect` content rectangle and clamps into
the fixed 640x480 UI canvas, so letterboxed/scaled windows keep UI hit testing
aligned with the presented content.

## Window position persistence

`src/app/window_state.rs` implements a small JSON sidecar beside the active
config file:

- Path: `<config file name>.window.json` in the same directory as the active
  config (for example `%APPDATA%\OpenSoulbringer\config.toml.window.json` or
  `<config>.toml.window.json` beside an explicit config).
- Contents: physical outer window `x`, `y`, and inner client `width`, `height`.
- Only active when `[display] window_persist = true` and
  `[display] mode = "windowed"`. Borderless/fullscreen modes ignore restore
  and do not write the sidecar.
- Restore validates the saved rectangle against `event_loop.available_monitors()`:
  invalid sizes (`0` or `> 8192`) are rejected; stale positions that do not
  overlap any monitor by at least 64x32 physical pixels (or the window size if
  smaller) are ignored; valid placements are clamped fully inside the selected
  monitor.
- Load ignores missing, unreadable, corrupt, or stale files and falls back to
  the configured window size.
- Save uses atomic temp-file + rename (`config::write_atomic_bytes`) on normal
  exit.
- If the resolved sidecar path falls inside the normalized game root, the
  sidecar is never read or written, keeping original install directories
  read-only. Original game files are never touched.

## Frame pacing and determinism

- Simulation remains on the fixed 100 ms tick accumulator with the 250 ms
  clamp and at most 10 ticks per update; presentation frame rate and present
  options never alter tick order or replay snapshots.
- VSync defaults to `true` (`PresentMode::Fifo`); `display.vsync = false`
  selects `AutoNoVsync`.
- `display.frame_limit = 0` returns `None` from `frame_limit_interval` and uses
  `ControlFlow::Poll` (uncapped/original). Positive limits use `WaitUntil` with
  a nanosecond interval (`1_000_000_000 / limit`), avoiding millisecond
  truncation drift.
- Replay/headless paths do not use window pacing, VSync, present options, or
  window persistence.

## Audio wiring

- `AudioRuntime::new` loads `flags.dat` (`SFX`/`MUSIC` gates) when present,
  sets the four bus volumes from `resolved.to_audio_volumes()` (sanitized),
  sets the deterministic seed, loads `wavs.dat` when present, attaches
  `AudioAssets` for the game root, and selects the voice language (`auto`
  loads `lang.dat`; explicit `[language] current` sets the voice directory).
- `configure_session_audio(session, resolved, data_dir)` (windowed path only)
  applies the same `[audio]` volumes and explicit voice language to the
  session-owned `AudioEngine<NullSoundBackend>`, so script audio commands
  routed by `GameSession` use the configured mix. Replay/headless session
  audio stays at deterministic defaults so replay snapshots and save/reload
  digest checks are unaffected by audio settings.
- `AudioEngine<NullSoundBackend>` remains the only backend. `NullSoundBackend`
  records backend calls (`VolumesSet`, `SfxStart`/`SfxStop`/`SfxFade`,
  `MusicStart`/`MusicStop`/`MusicFade`, `VoiceStart`/`VoiceStop`) and engine
  events (`AudioEvent`) without opening or writing to any audio device.
- Windowed focus handling calls `AudioRuntime::set_window_focus(focused)`.
  With `audio.mute_on_focus_loss` on, focus loss sets master to `0.0`, which
  makes effective SFX/music/voice volumes zero and records a `VolumesSet`
  backend event plus a `VolumesChanged` engine event; focus gain restores the
  configured master. The same muted/restored volumes are mirrored to the
  session audio engine. With the option off, focus events are no-ops.
- The windowed tick routes newly shown dialogue voice lines to
  `AudioEngine::say` / `start_voice_part` on the session audio engine with the
  deterministic part duration. Script SFX/music commands are already routed
  through the session audio engine; ambient `wsfx.dat` scheduling, cutscene
  playback, and a real sound backend remain P6.5/P6.7b.

## Parity safety

- Every present/display/audio option defaults to original behavior;
  `PresentOptions::default().is_default()` is true and `--parity` continues to
  reject active parity-affecting keys by name (`display.keep_aspect`,
  `display.integer_scale`, `display.sharp_bilinear`, `display.vsync`,
  `display.frame_limit`, etc.) before session/data load or GPU init.
- Headless replay ignores display present/frame-limit options by construction:
  `tests/replay_cli.rs` runs a replay with all present options, window
  persist, VSync off, and a frame limit enabled and asserts checkpoint JSON
  and PNG frames are byte-identical to the default run. The same test asserts
  `--parity` rejects each active present option.
- Window persistence writes only the user-side sidecar, never replay output,
  snapshots, or save bytes.

## Tests

- `src/renderer/windowed.rs` unit tests: default full-surface stretch;
  aspect-fit letterbox/pillarbox; integer scaling (1x/2x/4x, small-surface
  fallback); zero-dimension safety; sharp-bilinear UV identity at 1:1, texel
  center snapping at integer scale, and boundary-only blending at 1.5x; one
  ignored offscreen GPU present-pass test (`--ignored`) verifying actual
  blit destination pixels/bars for integer scale and letterbox on a headless
  texture target.
- `tests/app_settings.rs` (8 tests): resolved config -> `AppContext`, render
  config, present options, frame-limit interval, audio runtime/session volumes,
  and save-dir override; focus-loss mute/restore and Null backend event
  recording (plus no-op when disabled); cursor mapping under letterbox/integer
  scale; language selector/session/voice language without writing `lang.dat`;
  window sidecar path/game-root guard, placement
  validation/clamping/stale/corrupt handling and atomic round-trip.
- `tests/replay_cli.rs`: present QoL options leave replay checkpoint JSON and
  frames byte-identical and active present options fail `--parity`.
- `tests/app_window.rs` ignored smoke tests: existing windowed auto-quit save;
  windowed present options + window persistence sidecar save; borderless
  auto-quit.

## Test results

Environment: Windows, MSVC, rustc 1.100.0, `wgpu` 31.0.1 D3D12 default.

| Command | Result |
|---|---|
| `cargo test --lib windowed::tests -- --test-threads=1` | 7 passed, 1 ignored |
| `cargo test --lib offscreen_present_blit -- --ignored --test-threads=1` | 1 passed (offscreen GPU blit bars/content pixels) |
| `cargo test --test app_settings --test app_cli --test replay_cli -- --test-threads=1` | 8 + 2 + 5 passed; 0 failed |
| `cargo test --test config --test config_root -- --test-threads=1` | 16 + 7 passed, 1 ignored original-data test |
| `cargo test --test app_window -- --ignored --test-threads=1` | 3 passed (windowed auto-quit, present options + persistence sidecar, borderless auto-quit); no window left running |
| `cargo test -- --test-threads=1` (full default suite) | all enabled tests and doctest passed, 0 failed; original-data GPU tests remain ignored |
| `cargo build --features launcher --bin opensoulbringer --bin opensoulbringer-launcher` | succeeded |
| `rustfmt --edition 2024` on touched Rust files | clean |

## Remaining hooks for P6.7b

- Input layer: key/mouse rebinding UI and persistence consumption, mouse
  sensitivity, invert X/Y, pointer capture/release (`qol.key_rebinding`,
  `mouse_sensitivity`, `invert_x`, `invert_y`, `pointer_capture`).
- Dialogue/UI QoL: in-memory dialogue history overlay, subtitle contrast
  treatment (`qol.dialogue_log`, `qol.subtitle_contrast`); numbered choices
  only exist in the windowed overlay and are not in replay.
- Inventory view QoL: view-only sorting/filtering and verified-field item
  comparison tooltips (`qol.inventory_sort`, `inventory_filter`,
  `item_tooltips`).
- Save QoL: quicksave/quickload dedicated slot (`save.quicksave`) and engine
  consumption of `[save] atomic`/`backups` hardening options (coordinate with
  P6.6).
- Audio/cutscene: real sound backend, script SFX/music command routing, ambient
  `wsfx.dat` scheduling, cutscene decode/present/sync/skip (P6.5).
- Input rebinding and gamepad/camera options remain out of first-batch engine
  scope.

## P6.7b — input, dialogue, inventory view, and save QoL hooks

Status: implemented in the second P6.7 batch. All options default to original
behavior. Replay/headless frames, checkpoints, and save bytes are unchanged
when any QoL option is toggled. No original game file was modified and the
original game was not launched.

Scope: `src/app/input.rs`, `src/app/inventory_view.rs`, `src/app/common.rs`,
`src/app/window.rs`, `src/app/replay.rs`, `src/dialogue/**`, `src/session/mod.rs`,
`src/text/render.rs`, `src/text/mod.rs`, `tests/qol.rs`, and
`tests/qol_parity.rs`. `src/config/**`, `src/launcher/**`, `src/renderer/**`,
`src/save/**`, and `src/world/**` are unchanged; the existing registry keys and
`--parity` guard are consumed as-is.

### Option -> behavior -> test table

| Config key | Default | P6.7b behavior | Parity impact / tests |
|---|---|---|---|
| `qol.dialogue_log` | `false` | `Dialogue` keeps an in-memory bounded history (`DIALOGUE_HISTORY_CAPACITY = 64`) of `DialogueHistoryEntry { line_id, speaker, text }`, appended whenever `Say`/`QuickSay`/`UnimportantSay` starts a line. `Dialogue::history` / `history_snapshot` / `history_len` / `clear_history` and `GameSession::dialogue_history` / `clear_dialogue_history` expose it. The windowed overlay toggles with the `toggle_dialogue_log` action (default `L`) and draws the last `DIALOGUE_LOG_VISIBLE_ROWS = 12` lines through `draw_dialogue_log_screen` only when the option is on. History is not in `DialogueView`, `GameSnapshot`, `persistent_snapshot`, or save bytes; replay/headless never draws it. It clears on `reset_dialogue_transient` (save load) or `clear_history`. | Medium, blocked by `--parity`. Tests: `tests/qol.rs` (history recording, bound, view/snapshot independence, session accessor, log line formatting); `tests/qol_parity.rs` (replay frames/checkpoints/saves identical, parity rejection). |
| `qol.number_choices` | `false` | `choice_row_label(index, text, numbered)` prefixes `N. ` only when on; the windowed dialogue overlay and fallback path use it. Keyboard digit/numpad `1..=9` (`InputAction::ChoiceRow(0..8)`) selects rows only when the option is on and a choice menu is active. With the default off, choice text/layout is the original click-only frame and digit keys do nothing in the window loop. Replay always passes `false`. | Low, blocked by `--parity`. Tests: `tests/qol.rs` label helper and binding defaults; `src/app/input.rs` choice key mapping; replay parity test. |
| `qol.subtitle_contrast` | `original` | `original` keeps the exact original draw sequence. `outline` draws eight 1-pixel dark glyph offsets before the normal dialogue text. `backing` draws an expanded dark rectangle (`+8` width/height around the measured dialogue text box) before the box. `DialogueRenderOptions` / `dialogue_text_contrast_plan` are applied only by the windowed `draw_session_overlays_with_options` path; `draw_session_overlays`, `draw_dialogue_screen`, and headless replay use the default original path. | Medium, blocked by `--parity`. Tests: `tests/qol.rs` contrast plan/default mapping; `tests/text.rs` and ignored `tests/text_real_data.rs` default dialogue frames; replay parity test. |
| `qol.key_rebinding` | `false` | `src/app/input.rs` defines `InputAction`, `BindingMap`, and `parse_key_name`. Default bindings reproduce the original controls (arrows/WASD, Enter/NumpadEnter, Escape/Backspace, Escape pause, Y/N/Tab/arrows pause prompt, Space skip speech, digits/numpad choices, movement). New actions: `toggle_inventory` (`I`), `inventory_filter_cycle` (`F`), `save` (`F6`), `quicksave` (`F5`), `quickload` (`F9`), `toggle_dialogue_log` (`L`). The window loop routes menu, pause, movement, dialogue, inventory/log, and save actions through the map. When `key_rebinding = true`, optional custom bindings load from the preserved `[qol.bindings]` table (`action = "Key"` or `action = ["Key1", "Key2"]`, for example `confirm = "Space"`, `move_up = ["ArrowUp", "I"]`); unknown actions/keys produce startup warnings. With `false`, defaults are always used. The typed config schema/launcher does not expose a binding table yet; it is stored in the existing `[qol]` unknown-key map and documented here. Replay/headless ignore bindings. | Low, blocked by `--parity`. Tests: `src/app/input.rs` unit tests (defaults, key parser, conflict lookup, custom table load only when enabled); `tests/qol.rs` config TOML round trip through `QolSection.extra`. |
| `qol.mouse_sensitivity` | `1` | `MouseSettings::from_qol` sanitizes to `0.1..=10.0` and `apply_delta` multiplies relative mouse motion. The window loop consumes `DeviceEvent::MouseMotion` only while the right mouse button drags in-game (unpaused) and applies the scaled delta to camera yaw (horizontal) and pitch (vertical) through `CameraArbiter` (`0.002` radians per scaled delta). Default `1.0` is identity. Replay has no mouse delta consumer. | Low, blocked by `--parity`. Tests: `src/app/input.rs`, `src/app/window.rs`, and `tests/qol.rs` sensitivity/invert math; replay parity test. |
| `qol.invert_x` | `false` | Negates the horizontal component of the same relative mouse delta after sensitivity scaling. `apply_delta` inverts X and Y independently. Default `false` is identity. | Low, blocked by `--parity`. Tests: same as `mouse_sensitivity`. |
| `qol.invert_y` | `false` | Negates the vertical component of the same relative mouse delta after sensitivity scaling. `apply_delta` inverts X and Y independently. Default `false` is identity. | Low, blocked by `--parity`. Tests: same as `mouse_sensitivity`. |
| `qol.pointer_capture` | `false` | `PointerCaptureState` captures only when enabled, focused, right-drag camera active, in game, and unpaused. On an inactive->active transition the window requests `CursorGrabMode::Confined`; on release/focus loss/pause/menu it restores `CursorGrabMode::None`. OS-cursor visibility is now governed by `CursorVisibilityState` (hidden whenever the software cursor is drawn in gameplay, restored for menus/dialogue/focus loss/hidden cursor) rather than by this option alone. With the default off, no cursor-grab calls are made. Grab errors are ignored (platform fallback). | Low, non-parity-affecting (allowed under `--parity`). Tests: `src/app/input.rs`, `tests/qol.rs`, and `tests/manual_input.rs` state transitions; `tests/qol_parity.rs` confirms `--parity` accepts it. |
| `qol.inventory_sort` | `original` | `src/app/inventory_view.rs` builds an `InventoryListView` over `InventorySnapshot` + `ItemDatabase` definitions: `original` preserves occupied slot order; `name` sorts case-insensitively by `ItemDef.identified_name_key` (falling back to object id); `category` groups general/weapon/armor. Helpers also support `StackCount` and `Value` sort keys for the same view. Entries always retain their original `slot_index`; the authoritative snapshot and save data are never mutated. The window inventory overlay (toggle `I`) renders the view sorted only when the option is non-default; replay/headless and closed-overlay default frames are unchanged. | Low, blocked by `--parity`. Tests: `tests/qol.rs` default order, name/category/count/value sorting, snapshot immutability, session `persistent_snapshot` invariance; `tests/qol_parity.rs`. |
| `qol.inventory_filter` | `false` | `InventoryFilter { enabled, query, category }` is applied view-only by `build_inventory_view`. With the option on, the window overlay passes `enabled = true` and cycles the category filter (`all` -> `general` -> `weapon` -> `armor`) with the `inventory_filter_cycle` action (`F`); query filtering is available to callers/tests. Default off keeps every occupied slot in original order. | Low, blocked by `--parity`. Tests: `tests/qol.rs` category/query filtering and disabled-filter behavior; replay parity test. |
| `qol.item_tooltips` | `false` | `build_item_tooltip`, `equipped_comparison_target`, `item_tooltip_for_character`, `ItemTooltipData::lines`: tooltip data lists only verified fields (identified/unidentified name keys, category, weight, value, durability, armor rating/coefficient, stack, charges) and deltas against a matching equipped item from `CharacterInventorySnapshot.equipment` + `ItemPoolSnapshot` (same category, and same body slot for armor). No price or effect formulas are invented. The window overlay shows the tooltip for the hovered list row when on. | Low, blocked by `--parity`. Tests: `tests/qol.rs` verified-field tooltip, equipped target lookup, and delta math; replay parity test. |
| `qol.ui_text_scale` | `1` | Finite float in `1.0..=2.0` (recommended `1.0`, `1.25`, `1.5`, `2.0`). `TextUiAssets::load_with_options` stores `TextRenderOptions { scale, contrast }` and applies the scale to loaded `Font` metrics; text layout scales advances, kerning, line steps, wrapping, visible rows/scroll limits, and destination glyph quads while leaving original source UV texels untouched. Screen layouts reflow drawers/hit-testing (`ScreenStack` carries the scale; `JournalState`/`InventoryState`/`SpellState` adjust visible counts; slot rows contain name+detail, spell rows shrink visible rows and wrap name/cost, console capacity is shared by `console_layout_for_scale` and `DebugConsoleState` pagination, main-menu copyright uses wrapped content height, prompts/popups/name-entry hint fit or grow, and shop action fallback boxes align with hit rects). Windowed `TerrainView` HUD assets load through `HudAssets::load_with_options` with the same options, so render3d sidebar/status/message/label text scales and contrasts too. Default `1.0` is byte-identical; replay/headless never load non-default assets. Profile commits persist both readability fields. States store permille scale for hit/scroll (recommended values exact; arbitrary scales round to 0.001). Windowed `create_windowed_renderer` wires both `screens.set_text_scale` and `console.set_text_scale`, and `draw_status_line` uses `status_line_rects_for` to grow wrapped status boxes upward within the canvas (default rect exact at 1.0). | Medium, blocked by `--parity`. Tests: `tests/cases/ui_text_cli/readability.rs` (config/`--set`/parity/profile commit, scaled metrics/UVs, deterministic screens/reflow containment, console paging without skipped lines, prompts/copyright/shop/HUD/status-line box fit, hit-testing), `tests/cases/render_gpu/presentation_interpolation.rs` in-world HUD default/scaled/contrast frames, ignored `tests/cases/real_data/readability_real_data.rs` (real fonts/qst/spel/map/dialogue at 1.5/2.0/contrast with bounds checks). |
| `qol.ui_text_contrast` | `false` | Opt-in `draw_layout_with_options` dark `1`-pixel outline/shadow pass (8 offsets) for `draw_role_text`/all text-layer draws, plus darker journal text tint on the `qst` parchment (fallback dark panel keeps white/selected tints) and dark backing boxes behind main-menu entries. Existing `qol.subtitle_contrast` dialogue outline/backing stays independent; when global contrast is on, its outline already covers `SubtitleContrast::Outline` so legacy shadow copies are skipped while `Backing` still draws. Default `false` records no extra quads; non-default enables sharp-bilinear windowed present filtering via `present_options_from_display_and_qol` (takes precedence over `display.sharp_bilinear = false`). | Medium, blocked by `--parity`. Tests: `tests/cases/ui_text_cli/readability.rs` contrast-only frames differ on journal/HUD/options/menu/dialogue/choices, journal pixels darken, and global contrast deduplicates subtitle outline while preserving backing; ignored real-data contrast frames and darkening. |
| `save.atomic` / `save.backups` | `true` / `true` | `write_options_from_save` maps them to `WriteOptions { atomic, backups, backup_retention: 3 }` (defaults equal `WriteOptions::default()`). `AppContext::save_session_slot` uses `*_with_options` for slot writes and `SaveDat::write_with_options` for slot metadata; `save_quick_session` uses them for quicksave files and `quicksave.json`; replay `--save-on-exit` uses `save_to_path_with_options`. Setting either to `false` disables that hardening layer without changing native save bytes. | None, non-parity-affecting. Tests: `tests/qol.rs` option mapping, backup created when enabled, no backup dir when disabled; `tests/qol_parity.rs` accepts both under `--parity`. |
| `save.quicksave` | `false` | `AppContext::save_quick_session` / `load_quick_session` honor the toggle and the dedicated slot (`save/save-quick` plus `quicksave.json` sidecar; never `save.dat` or original slots). With `[save] dir`, `configured_quicksave_paths` places the bundle under `<dir>/save/save-quick`, writes the same `QuickSaveMetadata` JSON, and validates present metadata on load. Window actions `F5`/`F9` call these methods; disabled or failed loads (empty slot, missing component, corrupt metadata) show a clear status line instead of crashing or exiting. Headless tests call the same `AppContext` methods. | Low, non-parity-affecting (allowed under `--parity`). Tests: `tests/qol.rs` toggle disabled error, round trip, rolling backup, corrupt metadata, missing component, empty slot, save-dir override metadata/round trip; `tests/qol_parity.rs`. |

### Window loop wiring

- Menu, pause, and in-game input dispatch through `BindingMap` actions.
  Movement checks held keys against `MoveLeft/Right/Up/Down` bindings.
- `I` opens the view-only inventory overlay; `F` cycles the optional category
  filter; `L` toggles the dialogue log when enabled; `F6` saves to the loaded
  menu slot `0..=4` or auto slot `-1`; `F5`/`F9` quicksave/quickload when
  `save.quicksave = true`.
- Right-drag records scaled mouse motion and pans the windowed world view
  while freezing the software cursor at its starting point; `qol.pointer_capture`
  confines the OS pointer only during that drag while focused and unpaused.
- Dialogue overlay uses `qol.number_choices` for numbered row labels and
  `qol.subtitle_contrast` for outline/backing; both are presentation-only.
- Headless replay and `play --headless` never call the window input, overlay
  log, present-pass, or inventory view code paths.

### Tests and results

| Command | Result |
|---|---|
| `cargo test --lib app::input` | 5 passed |
| `cargo test --test qol -- --test-threads=1` | 7 passed |
| `cargo test --test qol_parity -- --test-threads=1` | 2 passed |
| `cargo test --test app_settings --test app_cli --test replay_cli --test dialogue --test text -- --test-threads=1` | 8 + 2 + 5 + 17 + 16 passed |
| `cargo test --lib --tests -- --test-threads=1` | all default tests passed (152 lib incl. 5 new input tests; all test targets passed; 0 failed) |
| `SOULBRINGER_GAME_DIR=... cargo test --test replay_real_data --test text_real_data -- --ignored --test-threads=1` | 2 + 2 passed (real-data replay determinism/load and default text/dialogue frames) |
| `rustfmt --edition 2024` on touched Rust files | clean |

The **Remaining hooks for P6.7b** list above is superseded by this section for
input/dialogue/inventory/quicksave items. Remaining gaps are catalogued in
`docs/notes/qol-batch.md`.
