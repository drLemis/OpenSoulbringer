# Game Loop Implementation (Phase 5.1, Issue #34)

Status: implemented, 2026-12-17. The `opensoulbringer` binary is now a
runnable engine front end with:

- a shared-config CLI (`play`, `replay`, `inspect`, help/version);
- a deterministic headless replay mode with input scripts, checkpoint JSON,
  PNG frames, `meta.json`, and save-on-exit;
- a windowed `winit` + `wgpu` game loop with a main menu, top-down world view,
  HUD/dialogue overlays, movement, dialogue selection, pause/quit confirm, and
  save-on-exit;
- a headless `play --headless` mode and a `NullSoundBackend` audio runtime.

The original game was not launched and no original installation file was
modified. Tests that use the original data root are `#[ignore]`d and gated on
`SOULBRINGER_GAME_DIR`; manual window runs used a temporary `--save-dir`.

## Windowed presentation interpolation

Windowed play decouples rendering from the fixed 100 ms tick without changing
simulation, saves, replays, headless frames, or `--parity` output. See
`docs/notes/presentation-interpolation.md` for the `PresentationTimeline`
(previous/current samples, accumulator alpha, persistent game-over snap),
transient per-character/global discontinuity serials, snap rules, pointer
hit-test consistency, and measured release camera rebuild cost (~1.57 ms
average ~1.55 ms on real `eriv` at 640x480). Camera-mesh rebuild failure falls back to
the exact cached camera/meshes and live state; modal/paused frames refresh the
live session and resolved arbiter camera instead of using stale snapshots.

## Files

| Path | Role |
|---|---|
| `src/app/mod.rs` | Module exports and `run` entry point used by `src/lib.rs` |
| `src/app/cli.rs` | Engine CLI parser, usage text, `play`/`replay` argument structs, dispatch |
| `src/app/common.rs` | Config/root resolution, session creation, save-target loading/writing, UI asset fallback, HUD/dialogue view builders, audio runtime, headless frame renderer |
| `src/app/replay.rs` | Headless replay loop, checkpoints, PNG capture, `meta.json`, save-on-exit |
| `src/app/replay_input.rs` | Line-based replay input script parser and unit tests |
| `src/app/window.rs` | `winit` application handler, window/GPU bootstrap, menu/game render paths, input, fixed-tick loop, pause/quit, save-on-exit |
| `src/lib.rs` | Declares `pub mod app;` and delegates `run`/`usage` |
| `src/session/mod.rs` | Added `GameSession::move_player(dx, dy)` with walkability/height checks and AI sync |
| `src/world/render.rs` | Added `draw_world_snapshot_view` for caller-supplied `WorldView`; `draw_world_snapshot` delegates to it |
| `src/world/mod.rs` | Re-exports `draw_world_snapshot_view` |
| `src/save/paths.rs`, `src/save/mod.rs` | Added `configured_save_root`, `configured_save_dat_path`, `configured_slot_paths` for non-empty `[save] dir` |
| `src/renderer/mod.rs`, `src/renderer/windowed.rs` | Exposed `gpu` to the crate; added `WindowPresenter::new_with_vsync` (FIFO vs `AutoNoVsync`) |
| `tests/replay_cli.rs` | 4 default tests: synthetic replay determinism/artifacts/save reload, move/collision replay input, CLI/error matrix, help |
| `tests/app_cli.rs` | 2 default tests: headless play save-on-exit, play option/startup errors |
| `tests/app_window.rs` | 1 ignored manual window smoke test (synthetic fixture, `--auto-quit-after-ticks`) |
| `tests/replay_real_data.rs` | 2 ignored original-data tests (`eriv` 60 ticks + `save-1` load) |

Existing `tests/cli.rs` and `tests/inspect_cli.rs` remain unchanged and green.
`examples/app_*` was not needed; the existing `text_demo` and `render_world`
examples remain valid.

## CLI reference

### Commands

```powershell
opensoulbringer --help
opensoulbringer --version
opensoulbringer inspect [OPTIONS]
opensoulbringer [play] [OPTIONS]
opensoulbringer replay [OPTIONS]
```

`opensoulbringer` with no arguments still prints usage and exits 0.
`opensoulbringer inspect` is unchanged. `--help`, `--version`, and unknown
arguments keep the existing behavior (`unknown argument: ...` plus usage on
stderr, exit 2).

### Shared launch/config flags (`play` and `replay`)

| Flag | Effect |
|---|---|
| `--config <PATH>` | Explicit config TOML. A missing explicit config is an error. |
| `--portable` | Use `<exe_dir>\config.toml`. Mutually exclusive with `--config`. |
| `--profile <NAME>` | Active config profile. |
| `--data-root <DIR>` | Game root or `data` folder. Normalized with `config::normalize_root`. Overrides config/env. |
| `--set <key=value>` | Repeatable dotted setting override (validated by `config::apply_set`). |
| `--backend <auto|d3d12|vulkan>` | Renderer backend preference. |
| `--width <N>` / `--height <N>` | Play: initial window/render size. Replay: captured frame size (default 640x480). |
| `--save-dir <DIR>` | Overrides `[save] dir`. Layout is `<dir>\save.dat` and `<dir>\save\save<slot>`. |
| `--parity` | Rejects any non-default parity-affecting option before data load/GPU init. |

`play` also accepts `--windowed`, `--headless`, `--language`, `--map <ID>`,
`--load <SLOT|DIR>`, `--seed <N>`, and `--auto-quit-after-ticks <N>`.

`replay` also accepts `--map <ID>`, `--load <SLOT|DIR>`, `--seed <N>`,
`--ticks <N>`, `--checkpoint-ticks <t1,t2,...>`, `--checkpoint-dir <DIR>`,
`--frames-dir <DIR>`, `--render`, `--inputs <FILE>`,
`--save-on-exit <DIR>`, `--save <DIR>`, and `--quiet`.

Settings resolution uses `Config::resolve(ResolveRequest { cli, env: ConfigEnv::from_process() })`.
Value precedence is defaults < base config < active profile < environment
(`SOULBRINGER_GAME_DIR`, `OPENSOULBRINGER_CONFIG`) < CLI typed flags/`--set`.
`--parity` returns `ConfigError::ParityBlocked` listing active `key=value`
entries. The resolved `EffectiveSettings` drives backend, render/display
dimensions, output mode, VSync/frame limit, audio volumes, save directory,
language/voice selection, and `[qol]` values.

Exit codes:

- `0`: success.
- `2`: CLI/parse error, missing/invalid config/root, invalid option, or
  `--parity` rejection.
- `1`: runtime failure (unknown map, bad script/session startup, renderer
  failure, bad save target, replay/save I/O failure).

All errors print a single `error: ...` line to stderr with no panics.

### Headless play (`play --headless` or `[render] output = "headless"`)

Normal play uses the windowed loop. If `--headless` is passed (or the resolved
config sets `render.output = "headless"`), `play` skips the window/GPU:

1. Loads `--load` (then optional `--map`) or loads `--map`/default `eriv`.
2. Advances `--auto-quit-after-ticks <N>` ticks (default 0).
3. Saves on exit to the loaded menu slot `0..=4`, otherwise auto slot `-1`,
   under the configured save location.

It prints `play(headless): map=... ticks=... slot=... saved=...`.

## Replay input script format

`--inputs <FILE>` reads UTF-8 text, one command per line. Blank lines and lines
starting with `#` or `//` are ignored. Negative or non-integer ticks fail with
the source line number.

```text
# Comments start with # or //
tick 3                        # set the scheduling tick for following events
tick 0 post_message iPing     # schedule one event at an exact tick
wait 5                        # advance the scheduling tick by 5 (default 1)
choose 1                      # scheduled at the current scheduling tick
choose_declared 0
move 0.5 0
quit
```

Scheduling semantics: an event scheduled at tick `n` is applied after `n`
simulation ticks have completed and before tick `n + 1` advances. Tick `0`
events run before the first tick. Events at the same tick keep file order.

Supported events:

| Event | Behavior |
|---|---|
| `choose <row>` / `choose_row <row>` | `GameSession::choose_row(row)` (0-based display row). |
| `choose_declared <n>` / `choose_index <n>` | `GameSession::choose_declared(n)` (`0..=255`). |
| `post_message <text>` / `postmsg <text>` | `GameSession::post_message(text)`; optional surrounding quotes are stripped. |
| `move <dx_cells> <dy_cells>` / `move_cells ...` | Move player `P` by cells (float accepted, scaled by 256, rounded). |
| `move_fixed <dx> <dy>` | Move player `P` by raw 24.8 fixed world units. |
| `skip_speech` | `GameSession::skip_speech()`. |
| `skip_dialogue` | `GameSession::skip_dialogue()`. |
| `cancel_choice` | `GameSession::cancel_choice()`. |
| `quit` | Stop after events at that tick are applied. |

`wait` advances only the scheduling tick context; it does not advance the
session directly. If `--ticks` is omitted, the end tick is the maximum of
checkpoint ticks, input event ticks, and quit ticks (0 when none). If `--ticks`
is supplied, any input event or checkpoint tick beyond it fails before
execution. A checkpoint tick after the earliest `quit` tick also fails clearly.

`move_player(dx, dy)` checks map bounds and `WorldMap::walkable_at` (hard
collision `hcoll == 0`), updates height from `height_at`, sets facing, and syncs
the AI actor bridge. Blocked moves are silent no-ops in replay input.

## Replay outputs and determinism

Command shape:

```powershell
opensoulbringer replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --map eriv --seed 7 --ticks 60 `
  --checkpoint-ticks 1,30,60 --frames-dir captures\game_loop\eriv_replay `
  --save-on-exit captures\game_loop\eriv_save --parity --quiet
```

Outputs:

- `checkpoint_<tick>.json` at each requested checkpoint tick.
- `frame_<tick>.png` at each requested checkpoint tick when `--frames-dir` or
  `--render` is set. If frames are requested without checkpoint ticks, one
  frame is captured at the end tick.
- `meta.json` in `--checkpoint-dir` (or `--frames-dir` if no checkpoint dir;
  `.` when `--parity` is set and neither dir is given).
- Save bundle `s_main.sav`, `s_script.sav`, `s_ai.sav` in `--save-on-exit` /
  `--save` directory.

Default directories: `--checkpoint-ticks` without `--checkpoint-dir` uses
`--frames-dir` when given, otherwise `checkpoints`. `--render` without
`--frames-dir` writes frames to `--checkpoint-dir` when given, otherwise
`replay_frames`.

Checkpoint JSON fields:

```json
{
  "tick": 60,
  "seed": 7,
  "map": "eriv",
  "map_width": 128,
  "map_height": 128,
  "dimensions": { "width": 640, "height": 480 },
  "persistent_snapshot_sha256": "<64-hex>",
  "rng_state": 0,
  "last_random": 0,
  "entities": {
    "character_count": 4,
    "object_count": 8,
    "door_count": 4,
    "characters": [
      { "name": "P", "x": 20102, "y": 4464, "z": 240, "hp": 100, "max_hp": 100, "gold": 0, "alive": true }
    ]
  },
  "inventory": {
    "item_slots": 184,
    "item_active": 184,
    "item_pool_error": null,
    "characters": [ { "name": "P", "gold": 0, "backpack_used": 0, "backpack_capacity": 25 } ],
    "shop_count": 0
  },
  "dialogue": {
    "speaking": false,
    "menu_active": false,
    "current_line_id": null,
    "current_text": null,
    "speaker": null,
    "choices": [],
    "selected_row": null,
    "last_choice": 0,
    "menu_exit": false
  },
  "flags": { "gg_setup": 1 },
  "scripts": {
    "script_count": 1,
    "parse_issue_count": 0,
    "error_count": 0,
    "current_script": "demo.s",
    "pending_job": null,
    "pending_block": null,
    "pending_wait": null,
    "global_setup_done": true,
    "level_setups_run": ["demo"]
  }
}
```

`persistent_snapshot_sha256` is `sha256_hex(format!("{:?}",
session.game_snapshot().persistent_snapshot()).as_bytes())`. The snapshot
types contain ordered maps/vectors, so the digest is deterministic for the same
seed and input sequence (verified across repeated subprocess runs).

`meta.json` fields (aligned with `docs/notes/stage-6-plan.md` section 5 where
practical):

- `mode`: `"replay"`.
- `snapshot`: full `SettingsSnapshot` (`effective`, `parity_affecting`,
  `config_path`, `config_sha256`, `profile`, `schema_version`).
- `seed`, `map`, `tick`, `dimensions: {width,height}`.
- `commands`: process argv tokens.
- `replay`: requested ticks, checkpoint ticks, inputs, frames dir, save paths.
- `parity_affecting`: resolved active parity-affecting entries.

Determinism contract: same data root, config, seed, inputs, and dimensions
produce byte-identical `checkpoint_*.json` and `frame_*.png` files across runs.
Frames are drawn in one headless `Renderer` frame from the world snapshot
(`draw_world_snapshot`, full-map orthographic fit) followed by HUD and active
dialogue overlays when `TextUiAssets::load` succeeds. Missing fonts/pages skip
overlays with a warning (unless `--quiet`) rather than failing the replay. Bad
save targets, unwritable output dirs, renderer init/upload/frame failures, bad
replay input, missing input files, and checkpoint/quit tick mismatches all fail
cleanly with nonzero status.

## Windowed loop

Entry: `opensoulbringer [play] ...` (without `--headless`). Startup resolves
settings/root, creates `GameSession` (loads scripts and runs global setup),
initializes the audio runtime, then opens a `winit` window and `wgpu` surface
using the configured backend order. Default window client size is 640x480
(`[render]`/`[display]` defaults). `--width`/`--height` override the initial
window size. `display.mode = borderless/fullscreen` uses a borderless fullscreen
window; exclusive fullscreen is not requested. `display.vsync` selects FIFO or
`AutoNoVsync` in `WindowPresenter`. `display.frame_limit` throttles redraw via
`ControlFlow::WaitUntil` (0 = `Poll` + FIFO vsync).

### Main menu

- Uses `MainMenuState` and `draw_main_menu_screen` with real fonts/glyphs/
  localization/`.b16` menu tiles from `<data-root>/data` when loadable.
- If UI assets cannot load (for example a synthetic fixture without fonts or
  `RPG.PAL`), draws a deterministic placeholder menu with the same hit
  rectangles and a warning; the game remains playable.
- Mouse: move updates hover; left click activates. New Game, Load Game,
  Options, Credits, Quit; Quit opens the Yes/No confirmation.
- Keyboard: Up/Down (also W/S) selects, Left/Right (also A/D) toggles the quit
  prompt choice, Enter activates, Escape/Backspace cancels the quit prompt or
  clears status.
- New Game loads `--map` when provided, otherwise `eriv`.
- Load Game loads `--load <slot-or-dir>` when provided, otherwise the first
  populated slot directory (`0..=4`, then `-1`) under the configured save root.
  Slot numbers, slot names (`save-1`, `save0`), and directory paths are
  accepted. With `--save-dir`, lookup checks the override first and falls back
  to the original `<data-root>\data\save` read-only.
- A failed New Game/Load Game stays on the menu and shows a clear status line
  (drawn with the Interface font when assets exist; printed for headless/auto
  smoke failures) instead of crashing or exiting.
- Options shows a placeholder status line pointing at the launcher config; QoL
  options are not edited in-engine. Credits shows the engine version line.

### In-game view and input

- Draws the active `WorldSnapshot` with `draw_world_snapshot_view` using level
  `.b16` pages when loadable and color-coded fallback cells otherwise.
- Camera: orthographic top-down, focus centered on player `P`, clamped to map
  bounds, scale `max(fit-to-frame, 16 pixels/cell)` so small maps fit and large
  maps scroll with the player. A gold/blue player marker is drawn at `P`.
- HUD overlay: `draw_hud_screen` with player HP fraction, mana fraction from
  `secondary[0]/secondary[1]` (1.0 when max is 0), optional first living
  non-player enemy health, no message box yet.
- Dialogue overlay: `draw_dialogue_screen` when `speaking` with text or
  `menu_active`; text uses the resolved dialogue line text and choice texts.
  Portrait textures are not uploaded yet (placeholder portrait box).
- Movement: held Arrow keys or WASD move `P` each simulation tick through
  `GameSession::move_player` (respects hard collision/walkability). Step is 96
  fixed units/tick (0.375 cell/tick, ~3.75 cells/s), diagonal normalized.
- Dialogue input: Digit1..9 / Numpad1..9 select rows 0..8; left mouse click hit
  tests the 640x480 dialogue choice row rectangles from `UI_LAYOUT.dialogue`
  (canvas coordinates derived from current renderer output size). Space skips
  the active speech line.
- Escape opens the pause/quit confirm and clears held keys. While paused the
  simulation accumulator stops. Left/Right/Up/Down/Tab toggles Yes/No;
  Enter/NumpadEnter activates Yes (save and quit) or No (resume); Y quits and
  saves; N or Escape resumes. Mouse clicks hit the Yes/No boxes.
- `--auto-quit-after-ticks` makes startup smoke tests deterministic: `--map`
  starts that map directly, `--load` starts that save directly, and if neither
  is supplied the runner starts New Game on `eriv`. A failed automatic start
  exits nonzero with the status text.

### Tick order and timing

The window loop uses a fixed 100 ms simulation tick accumulator (Real time dt
capped at 250 ms per update; at most 10 ticks processed per update to avoid a
spiral). For each simulation tick while in game and not paused:

1. Apply held-key movement to player `P` (`move_player`).
2. Advance `AudioRuntime` by 100 ms and route new dialogue lines to the voice
   hook; discard recorded null-backend events.
3. Call `GameSession::tick()` (dialogue waits/choices, AI phase, combat phase,
   entity tick, VIG polling/message dispatch, event collection).
4. Increment in-game tick counter; auto-quit when
   `--auto-quit-after-ticks` is reached (triggers save-and-exit).

Rendering runs on `RedrawRequested` between updates, independent of tick
count, so window frame rate never changes simulation tick order. Input events
(menu activation, dialogue choices, movement key state) are collected between
fixed ticks.

### Menu -> game -> save flow

```text
CLI parse -> Config::resolve -> normalize_root -> GameSession::new
  -> (headless? run_headless_play)
  -> AudioRuntime::new -> winit window -> wgpu Renderer -> WindowPresenter
  -> load TextUiAssets (fallback placeholders on failure)
  -> [--map: New Game directly] / [--load: Load Game directly] / main menu
  -> menu action -> load_map or load_from_path -> world texture upload
  -> fixed 100 ms tick + render loop (movement/dialogue/audio/HUD)
  -> Esc pause/confirm or window close or auto-quit
  -> save_on_exit to loaded menu slot 0..=4 else auto slot -1
  -> release UI/world textures -> exit
```

Save-on-exit uses the configured save root:

- No `[save] dir`/`--save-dir`: `GameSession::save_slot` /
  `save_slot_with_metadata` under `<data-root>\data\save\save<slot>` and
  `save.dat`.
- Non-empty save dir: `<dir>\save\save<slot>` for files; menu-slot metadata
  (when supplied) updates `<dir>\save.dat`. Replay `--save-on-exit <dir>` uses
  `GameSession::save_to_path` directly into `<dir>`.
- Save failures print a clear error, set a nonzero exit outcome, and close the
  window rather than continuing silently.

## Audio wiring

- `AudioRuntime::new` loads `flags.dat` (`SFX`/`MUSIC` gates; missing file
  means gates off), applies `EffectiveSettings::to_audio_volumes()`
  (master/music/SFX/voice), loads `wavs.dat` when present, and sets the voice
  language (explicit `[language] current` or `lang.dat` auto).
- Uses `AudioEngine<NullSoundBackend>` and `AudioAssets::new(game_root)`. No
  audio device is opened; failures are ignored so audio never blocks play.
- On each window tick, advances the audio clock by 100 ms and routes a newly
  observed dialogue line/part (`DialogueView.current_line`) through
  `say`/`start_voice_part` with the deterministic part duration. SFX/music
  script commands still return recorded unsupported errors in `GameSession`.
- Cutscene intro (`intro.bik`) is skipped by default: no cutscene is opened or
  presented and `FRONTEND` is not honored for playback yet (Phase 6 P6.5).
- `audio.mute_on_focus_loss` is the only focus-loss audio behavior wired: when
  enabled, focus loss sets master volume 0 and focus gain restores the
  configured master. Default is off.

## QoL and parity wiring

All `[qol]` defaults remain off/original. In Phase 5.1:

- `qol.number_choices` is read by the windowed overlay only (prefixes choices
  with `N. `); replay always passes `false`, so it can never change headless
  output.
- `qol.dialogue_log`, `qol.key_rebinding`, `qol.mouse_sensitivity`,
  `qol.invert_x`, `qol.invert_y`, `qol.pointer_capture`, `qol.subtitle_contrast`,
  `qol.inventory_sort`, `qol.inventory_filter`, and `qol.item_tooltips` are
  parsed/validated/persisted and guarded by `--parity` when parity-affecting,
  but have no engine hooks yet.
- Present-pass display QoL (`display.keep_aspect`, `display.integer_scale`,
  `display.sharp_bilinear`, `display.window_persist`) are not implemented in
  the presenter; headless `Renderer::end_frame` never reads them.
- Display basics wired: backend preference, windowed/borderless/fullscreen
  window mode, initial size, VSync, and frame limit approximation.
- `--parity` fails before session/data/GPU work when any parity-affecting key
  differs from default and records the active list in replay `meta.json`.

## Windowed limitations and known gaps

- **World parity:** the in-game view is the Phase 4/5.1 orthographic top-down
  preview (color-coded or level-page cells plus simple markers), not the
  original oblique 3D camera/projection, terrain slopes, object models,
  sprites, lighting, or order-table buckets. The documented ~97% `eriv` frame
  diff remains Phase 6 P6.3 work.
- **UI parity:** menu/HUD/dialogue layouts come from the Phase 5.1 approximation
  notes; exact colors, glyph placement, cursor sprite, and hover feedback are
  incomplete. Update 2026-12-19: screen states were later expanded in the
  P6.1 follow-up and #77/#81/#76 notes (Shop, Journal with `qst` layout, Spell
  screen with `spel`/`SPELLEX`, interactive Inventory/Character). Exact pixel
  parity and several panel art/flow details remain open.
- **UI pause overlay:** text order/geometry is a minimal placeholder and the
  pause overlay is not localized.
- **Input:** no action-based input layer, key rebinding, mouse sensitivity/
  invert-Y, pointer capture, or controller support; default arrow/WASD and
  digit/mouse bindings only. Menu key repeat is ignored.
- **Saves:** untouched original saves round-trip byte-identically in the save
  module, but live mutated save state still omits character positions/facing,
  AI state, and `s_ai.sav` live data (P6.6). Therefore a save-on-exit after 60
  live `eriv` ticks loads coherently and byte-valid, but its reloaded
  `persistent_snapshot` digest is not guaranteed to equal the final live
  checkpoint digest. Synthetic fixtures without live entity position mutation
  do match (tested).
- **Save hardening:** `[save] atomic` and `[save] backups` are parsed and
  validated but native save writes in the loop still use the save module's
  direct writes; atomic/backup hardening is P6.6/P6.7.
- **Audio/cutscenes:** Null backend only; no real device, ambient `wsfx.dat`
  scheduling, cutscene decode/present, or audio-video sync. Intro is always
  skipped.
- **Window robustness:** no device-loss/surface recreation recovery, no
  exclusive fullscreen, no monitor/window-position persistence, and frame limit
  is approximate.
- **Headless frames:** replay frames are full-map orthographic world + HUD/
  dialogue overlays (when assets load); there is no camera/player marker in the
  replay frame path (windowed path adds the focused camera and player marker).
- **Replay meta:** `meta.json` `commands` records process argv; repeated runs
  into different directories differ in that field, while checkpoint JSON and
  PNG bytes are deterministic.

## Tests and results

Environment: Windows, MSVC, Rust 1.100.0, `wgpu` 31.0.1 D3D12 default. Original
data root for ignored tests: `E:\SteamLibrary\steamapps\common\Soulbringer`.

| Command | Result |
|---|---|
| `rustfmt --edition 2024` on new/changed Rust files | clean |
| `cargo test --test cli --test inspect_cli` | existing CLI 4 passed + inspect 9 passed |
| `cargo test --test replay_cli --test app_cli` | new synthetic 4 + 2 passed |
| `cargo test --test replay_cli` | includes repeated-run byte-identical checkpoints/PNGs, save-on-exit reload digest match, parity/error matrix |
| `cargo test --test app_cli` | headless play ticks/save-on-exit and startup/option errors |
| `cargo test --test app_window -- --ignored` | 1 passed; opened a 320x240 window on synthetic `demo`, auto-quit after 3 ticks, wrote `save_out\save\save-1\s_*.sav` |
| `SOULBRINGER_GAME_DIR=... cargo test --test replay_real_data -- --ignored` | 2 passed: `eriv` 60 ticks at checkpoints 1/30/60 deterministic across two runs + save-on-exit load; `save-1` load by name and numeric `-1` |
| `cargo test -- --test-threads=1` (default suite) | all tests passed, 0 failed; existing ignored original-data tests remain skipped. A parallel `cargo test` run on this machine intermittently hit `STATUS_HEAP_CORRUPTION` in pre-existing GPU tests (`tests/d3d7.rs`/`tests/renderer_extensions.rs`); those tests pass alone and serialized. |
| `cargo build --features launcher --bin opensoulbringer-launcher --bin opensoulbringer` | succeeded |
| `cargo run -- --help` | usage lists `play`, `replay`, `inspect`, help/version |

Real-data replay sample (exit 0):

```powershell
cargo run --quiet --bin opensoulbringer -- replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --map eriv --seed 7 --ticks 60 --checkpoint-ticks 1,30,60 `
  --frames-dir captures\game_loop\eriv_replay `
  --save-on-exit captures\game_loop\eriv_save --parity --quiet
```

Produced:

- `captures/game_loop/eriv_replay/checkpoint_1.json` (6,056 bytes)
- `captures/game_loop/eriv_replay/checkpoint_30.json` (6,514 bytes)
- `captures/game_loop/eriv_replay/checkpoint_60.json` (6,710 bytes)
- `captures/game_loop/eriv_replay/frame_1.png`, `frame_30.png`, `frame_60.png`
  (640x480 RGBA PNGs, 323,949 bytes each)
- `captures/game_loop/eriv_replay/meta.json` (2,408 bytes, parity list empty)
- `captures/game_loop/eriv_save/s_main.sav` (198,691 bytes), `s_script.sav`
  (4,554 bytes), `s_ai.sav` (3,296 bytes)

Manual real-data window smoke (exit 0, window closed):

```powershell
cargo run --quiet --bin opensoulbringer -- play `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --map eriv --seed 3 --width 320 --height 240 `
  --auto-quit-after-ticks 5 --save-dir captures\game_loop\window_smoke_save
```

Produced `captures/game_loop/window_smoke_save/save/save-1/s_main.sav`
(197,155 bytes), `s_script.sav` (4,039 bytes), `s_ai.sav` (3,296 bytes).
No window process was left running.

Window load smoke (exit 0, temporary save dir):

```powershell
cargo run --quiet --bin opensoulbringer -- play `
  --config C:\temp\osb\config.toml `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --load save-1 --seed 0 --width 320 --height 240 `
  --auto-quit-after-ticks 2 --save-dir C:\temp\osb\saves
```

It resolved the original `save-1` read-only from
`<data-root>\data\save\save-1` and saved on exit into the override directory.

Default suite coverage added by `tests/replay_cli.rs`:

- Synthetic fixture (demo map, script SETUP/VIG flags, `.uni` dictionary, two
  synthetic `.b16` pages): commands at ticks 0/5, checkpoints 0/10/12, frames
  640x480, repeated subprocess byte equality for checkpoint JSON and PNGs,
  checkpoint schema fields, `meta.json` fields, save-on-exit files and
  reloaded persistent snapshot digest equality.
- Error cases: missing data root, unknown map, invalid option (exit 2 +
  usage), bad config TOML, `--parity` violation by QoL and width, missing and
  malformed input files, checkpoint tick after replay end tick, save failure,
  and broken script file name.
- Move input: `move 0 -0.5` moves the player from `(182, 282)` to `(182, 154)`;
  `move 0.5 0` into a hard-collision cell leaves `(182, 282)` unchanged.

Default suite coverage added by `tests/app_cli.rs`:

- `play --headless --map demo --seed 5 --auto-quit-after-ticks 4 --save-dir`
  exits 0, prints ticks/map, writes override save files.
- Unknown map, `--parity` violation, `--headless --windowed` conflict, and
  missing data root fail nonzero with clear stderr.

## Remaining work for Phase 6 parity

1. **P6.1:** real menu screens (load/save slots via `save.dat`, options,
   inventory, equipment, containers, journal, credits, error dialogs), action
   input layer with rebinding and pointer capture, map transitions through the
   original path, dialogue/HUD/portrait integration, window robustness
   (focus/device loss, persistence), save-on-exit validation.
2. **P6.2:** script command/predicate closure, exact VIG/timer/Wait semantics,
   `EnteringMap`/`TempSetup`, quest/macro/hexstone state, all-scripts audits.
3. **P6.3:** oblique camera/projection, terrain geometry/UVs/slope/textures,
   lighting, object models/sprites/animation, order-table/bucket parity, UI
   pixel parity; replace the top-down preview and closed checkpoint frames.
4. **P6.4:** AI controller/pathfinding fidelity, combat hit geometry/timing,
   inventory/shop/dialogue fidelity, exact tick order.
5. **P6.5:** real sound backend, `wsfx.dat` ambient/emitter scheduling, Bink
   cutscene decode/present/sync/skip, intro gate, focus-loss mute verification.
6. **P6.6:** live-state save mapping (`s_ai.sav`, positions/AI), fresh save
   generation, corrupt-save validation, atomic writes/backups, all original
   slot compatibility, mutated-save reload equivalence.
7. **P6.7:** wire every config/QoL option (present-pass scaling/aspect/filters,
   input rebinding, audio sliders/mute, dialogue log/contrast, inventory
   view-only sort/filter/tooltips, quicksave slot, window persistence) while
   keeping defaults parity-safe and `--parity` rejecting active options.
8. **P6.8:** checkpoint manifest, capture recipes, parity runner over headless
   replay + `frame_diff.py --threshold 2 --tolerance 2`, bug log, and the
   full manual/automated parity campaign.

## P6.7a follow-up: display/present, frame pacing, language, and audio wiring

Status: implemented in the first P6.7 batch; see `docs/notes/qol-implementation.md`
for the option-to-behavior table, parity notes, and remaining P6.7b hooks.

- **Present pass:** `WindowPresenter` now supports `PresentOptions`
  (`keep_aspect`, `integer_scale`, `sharp_bilinear`) through pure
  `present_rect` / `present_uv` helpers and linear/sharp-bilinear WGSL blit
  pipelines. Default options keep the exact historical full-surface linear
  stretch. Window resizing reconfigures only the swap-chain surface; the
  offscreen `Renderer` target stays at the configured `render.width`/height
  (default 640x480), so present options never change offscreen/replay frames.
  The windowed loop passes resolved display options and maps pointer
  coordinates through the same content rectangle.
- **Frame pacing:** `display.vsync` selects FIFO or `AutoNoVsync`;
  `display.frame_limit` maps `0` to uncapped `Poll` and positive FPS to a
  nanosecond `WaitUntil` interval. The fixed 100 ms simulation accumulator is
  unchanged, and replay/headless frames ignore display pacing options.
- **Window persistence:** `[display] window_persist` restores/saves a validated
  `WindowPlacement` sidecar `<config>.window.json` beside the active user
  config (monitor bounds checked and clamped; windowed mode only; skipped when
  the sidecar would be inside the game root). Original install files are not
  written.
- **Language and save dir:** `[language] current` now selects the session
  dialogue dictionary, window/replay UI localizer (`<lang>/<prefix>_panel.uni`,
  `<prefix>_stage1.uni`), and audio voice language; `auto` follows
  `data/lang.dat` without writing it. `[save] dir` continues to route save
  slots and `save.dat` through the configured override.
- **Audio:** `AudioRuntime` applies all four resolved volumes to
  `AudioEngine<NullSoundBackend>`, records `VolumesSet`/engine events, and
  handles `audio.mute_on_focus_loss` via `set_window_focus` (zero master on
  focus loss, restore configured master on focus gain, no device opened).
  The windowed loop also applies the resolved volumes/language to the
  session-owned audio engine (`configure_session_audio`) and routes dialogue
  voice lines there; script audio commands use that engine. Replay/headless
  session audio stays at deterministic defaults. A real backend, ambient
  `wsfx.dat` scheduling, and cutscene playback remain P6.5/P6.7b.

Earlier statements in this note that display present options, window
persistence, language selection, or audio volume/focus wiring were unwired
are superseded by this follow-up. Input rebinding, dialogue log/contrast, and
inventory view QoL hooks remain open for P6.7b.

## P6.5 app integration: real backend, intro playback, and forwarding

Status: implemented in `src/app/**` and `tests/app*.rs`; `src/audio/**`,
`src/session/**`, `src/config/**`, `src/launcher/**`, and `Cargo.toml` are
unchanged. Default tests, headless play, and replay remain on
`NullSoundBackend` with no device dependency. No original game file was
modified and the original game was not launched.

### CLI and backend wiring

- `play --skip-intro` is new (`PlayArgs.skip_intro`, listed in `--help`). It
  skips `data\intro.bik` even when `flags.dat` has `FRONTEND=1`.
- Windowed `AudioRuntime` now uses `AudioEngine<SelectedSoundBackend>`.
  `select_audio_backend(flags, OPENSOULBRINGER_AUDIO)` chooses `RealOrNull`
  when `SFX` or `MUSIC` is non-zero (or the env forces real) and `Null`
  otherwise; env `null|off|none|disabled|0` forces Null and `real|winmm|on|1`
  forces RealOrNull. Headless/replay never construct `AudioRuntime`, so they
  never read the env var or open a device.
- Real open failure logs one warning and falls back to the recording Null
  backend; diagnostics stay available via `AudioRuntime::backend_diagnostic`,
  `backend_selection`, and `is_real_backend`. Missing files/tables remain
  tolerated and never block launch.
- Configured `[audio]` master/music/sfx/voice volumes seed the engine and the
  selected backend (including the Null fallback's recorded `VolumesSet`).
  `AudioRuntime::set_window_focus` mutes/unmutes master, pauses/resumes the real
  mixer when `mute_on_focus_loss` is on, and the window mirrors the same gains
  to the session Null engine. `AudioRuntime::shutdown` closes the cutscene child
  and joins/closes the winmm device on window exit (idempotent, also covered by
  `Drop`).
- Windowed play forwards new `GameSession::audio_events()` (script SFX/music
  commands and dialogue voice starts/stops) into `AudioRuntime.engine` after
  `session.tick()`, after map/save load, and after quickload. Volume,
  attached-SFX, gate, and cutscene events are not forwarded. Exactly what plays
  is tabulated in `docs/notes/audio-backend.md` section 6.2.

### Intro cutscene flow

- After window/renderer creation, `GameWindowApp::begin_intro_or_start` calls
  `decide_intro(flags, intro_played, --skip-intro, headless, intro_path)`.
  `FRONTEND=1` with existing `data\intro.bik` and no skip plays before the main
  menu or direct `--map`/`--load` start; `FRONTEND=0`, missing asset, missing
  FFmpeg/decode error, `--skip-intro`, and headless/replay skip without
  blocking.
- Playback uses the engine-owned `CutscenePlayer` + `FfmpegVideoSource` via
  `AudioRuntime::start_intro` / `advance_cutscene` / `skip_cutscene` /
  `clear_cutscene`. `about_to_wait` advances the cutscene with real elapsed dt
  (250 ms cap) and redraws instead of running game ticks/menu input.
- `present_rgba_frame` uploads/updates the current 320x240 RGBA8 frame into a
  texture and draws it through `fit_frame_rect` (linear filtered UI quad,
  centered fit; 320x240 fills 640x480 at 2x) into the offscreen frame, then the
  existing `WindowPresenter` presents it unchanged. Any pressed key (non-repeat)
  or mouse button skips; the same input is consumed by the intro. Finish, skip,
  or error releases the texture, clears the cutscene (killing/joining FFmpeg),
  sets `intro_played = true`, logs errors clearly, and continues to the menu or
  configured initial content. Replay/headless frames and checkpoints are
  untouched.

### Tests and results

- `cargo test --test app_audio_cutscene --test app_settings --test app_cli --test replay_cli -- --test-threads=1`: `app_audio_cutscene` 7 passed (1 ignored real-data), `app_settings` 8 passed, `app_cli` 2 passed, `replay_cli` 5 passed; 0 failed.
- `SOULBRINGER_GAME_DIR=... cargo test --test app_audio_cutscene intro_decision_and_metadata_with_real_data -- --ignored --test-threads=1`: 1 passed (original `flags.dat` FRONTEND=1, `data/intro.bik`, 320x240, 2461 frames, 640x480 fit rect).
- `cargo test --test app_window -- --ignored --test-threads=1`: 5 passed, including new audio-enabled `--skip-intro` smoke with `OPENSOULBRINGER_AUDIO=real` and invalid-intro fallback smoke; no process or device left running.
- `cargo test --lib --tests -- --test-threads=1`: all enabled tests passed, 0 failed (ignored original-data and manual-device tests remain ignored).
- `rustfmt --edition 2024` on touched Rust files: clean.

Remaining gaps: ambient `wsfx.dat` scheduling, cutscene audio/video sync (Bink
audio is not mixed), 3D pan/attenuation and EAX reverb, attached SFX forwarding,
and synchronous FFmpeg decode on the UI thread.

## P6.3 wave 1 app integration: render3d camera and terrain view

Status: implemented, 2026-12-17. The in-game world view in both windowed play
and headless replay/frame capture now uses the `src/render3d` oblique camera and
terrain renderer instead of the orthographic top-down world preview. Main menu,
intro cutscene, HUD/dialogue overlays, and the replay/save schemas are
unchanged. No file under `src/render3d/**`, `src/text/**`, `src/renderer/**`,
`src/config/**`, or `Cargo.toml` was modified, and no original game file was
written or launched.

### Files touched

| Path | Change |
|---|---|
| `src/app/terrain.rs` | New `CameraPreference`/`CameraSource`/`CameraDecision`, pure `select_camera`/`camera_from_save_section`, and `TerrainView` (per-map mesh + `TextureCache`, upload via the app `Renderer`, draw, release) |
| `src/app/cli.rs` | `--camera <save|default>` on `play` and `replay` (`PlayArgs.camera`, `ReplayArgs.camera`), help text, parse errors |
| `src/app/common.rs` | `render_session_frame` accepts `Option<&TerrainView>`; draws terrain on black clear when present, else legacy world preview; overlays unchanged |
| `src/app/replay.rs` | Builds terrain on map load, logs fallback, uploads old b16 pages only on fallback, releases terrain at exit |
| `src/app/window.rs` | Holds `terrain: Option<TerrainView>`, refreshes/releases it on map/save/quickload/exit, draws terrain and keeps overlays/pause/menu unchanged; old preview marker only on fallback |
| `src/app/mod.rs` | Exports `terrain` module |
| `src/session/mod.rs` | Additive accessor `GameSession::loaded_camera_section()` for the baseline save `CAM` when its area matches the active map |
| `tests/app_terrain.rs` | New default tests for camera selection, session CAM lookup, renderer-reuse pixel equality with `render_terrain`, palette/page failure, CLI flags, terrain/fallback frames |
| `tests/replay_cli.rs` | Synthetic fixture now supplies `data/RPG.PAL`, `tpage0.bin`, and `tpage1.bin` so existing synthetic replay determinism tests exercise the terrain path |
| `tests/replay_real_data.rs` | New ignored `save-1` terrain determinism and camera-difference test |

### Integration design

- `TerrainView::prepare` runs when a map loads (replay startup, New Game, Load
  Game, quickload). It selects the camera, calls `build_terrain` at the
  renderer output size (default 640x480; `--width`/`--height` honored), loads
  `data/RPG.PAL` with `TextureCache`, and pre-uploads every referenced
  `tpageNN.bin` page into the existing app `Renderer`. The mesh and uploaded
  page handles live for the loaded map and are reused each present/tick; map
  changes, quickloads, and exit call `release`.
- Rendering order in one frame: `begin_frame` -> clear (black for terrain) ->
  terrain world triangles -> existing HUD/dialogue/inventory/pause overlays ->
  `end_frame`. The replay path uses the same `TerrainView::draw` through
  `render_session_frame`. Menu and intro paths are untouched.
- Fallback: if palette/page load or renderer upload fails, partial uploads are
  released, a clear warning is logged
  (`warning: render3d terrain unavailable for map '<map>': <reason>; falling
  back to orthographic world preview`), and the old `WorldTilePages` /
  `draw_world_snapshot` preview (with player marker in the window) is used.
  Existing synthetic fixtures without `RPG.PAL` therefore keep working.
- The terrain path intentionally omits the old gold/blue player marker; the
  original player sprite/objects arrive with render3d wave 2.

### Camera behavior

- `--camera save|default` is optional on `play` and `replay`; invalid values
  are CLI errors (exit 2). Absence means `Auto`: use a usable save `CAM` when a
  save is loaded, otherwise the verified `default_camera(&world)` new-level
  camera.
- `loaded_camera_section()` returns the loaded/saved baseline `CAM` only when
  the baseline save area matches the active map, so a `--load` followed by a
  different `--map` does not reuse another area's camera. P6.1 treats `CAM` as
  usable only when eye/target are finite and distinct; all-zero synthetic
  saves fall back to default.
- `--camera default` always uses `default_camera(&world)`. Explicit
  `--camera save` with no usable `CAM` loads falls back to default and logs
  `warning: --camera save requested but no usable save CAM section is loaded;
  using default camera` (suppressed by `--quiet` in replay).
- Roll comes from the save `CAM` tail through `Camera::from_camera_section`.
  The selected camera is fixed for P6.1: script camera cut/pan/centre commands,
  `cam.dat` presets, and player-follow movement are not wired yet. Player
  movement changes simulation position but not the terrain camera; this is
  documented P6.1 behavior, not an accidental omission.

### Replay and test changes

- Synthetic replay frames now render terrain using the synthetic palette/pages
  and remain byte-identical across repeated runs. No exact pixel fixture is
  asserted for those frames; `tests/app_terrain.rs` proves the app draw path is
  pixel-identical to `render3d::render_terrain` for the same synthetic map and
  camera, proves the terrain frame differs from the legacy fallback frame, and
  checks fallback warning text, `--camera` parsing/warnings, and save/default
  selection.
- Windowed real-data smoke (`play --load save-1 --auto-quit-after-ticks 2
  --save-dir <temp>`) exited 0 with no terrain fallback warning; the existing
  ignored synthetic window smoke still passes through the fallback path.

### Samples, commands, and measured diffs

Sample commands (original data root, outputs under `captures/game_loop/`):

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'

cargo run --quiet --bin opensoulbringer -- replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --load save-1 --seed 0 --ticks 1 --checkpoint-ticks 1 `
  --frames-dir captures\game_loop\eriv_terrain_save1 --quiet

cargo run --quiet --bin opensoulbringer -- replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --load save-1 --seed 0 --ticks 1 --checkpoint-ticks 1 --camera default `
  --frames-dir captures\game_loop\eriv_terrain_save1_default_camera --quiet

cargo run --quiet --bin opensoulbringer -- replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --map eriv --seed 7 --ticks 1 --checkpoint-ticks 1 `
  --frames-dir captures\game_loop\eriv_terrain_map_default --quiet
```

Produced samples (640x480 RGBA PNGs with HUD/dialogue overlay assets loaded):

- `captures/game_loop/eriv_terrain_save1/frame_1.png` (save-1 `CAM` default
  selection), plus `checkpoint_1.json` and `meta.json`.
- `captures/game_loop/eriv_terrain_save1_default_camera/frame_1.png`
  (`--load save-1 --camera default`), plus checkpoint/meta.
- `captures/game_loop/eriv_terrain_map_default/frame_1.png` (`--map eriv`
  default camera), plus checkpoint/meta.

Honest `tools/frame_diff.py --tolerance 2` measurements against
`captures/original/map-eriv.png` (307,200 pixels):

| Frame | Differing pixels | Diff |
|---|---:|---:|
| Previous orthographic preview `captures/game_loop/eriv_replay/frame_1.png` | 273,002 | 88.8678% |
| New terrain, `--load save-1`, save-1 `CAM` | 226,649 | 73.7790% |
| New terrain, `--load save-1 --camera default` | 248,434 | 80.8704% |
| New terrain, `--map eriv` default camera | 248,434 | 80.8704% |

Cross-checks confirm the rendered scene visibly changed: old preview vs new
`--map eriv` default terrain differs by 220,249 pixels (71.6956%), and old
preview vs new save-1 terrain differs by 214,865 pixels (69.9430%). The save-1
terrain frame has 196,444 non-black pixels; the default-camera frame has
237,892. The remaining large diff is expected because wave 1 is terrain-only;
the comparison frame includes `.ob` objects, `.ty7` sprites, snow, cursor, and
HUD, and the save-1 camera looks at the jetty while the reference capture is the
Allis-hut scene (see `docs/notes/render3d-implementation.md`). No 2% parity gate
is passed.

### Tests and results

| Command | Result |
|---|---|
| `rustfmt --edition 2024` on touched Rust files | clean |
| `cargo test --test app_terrain -- --test-threads=1` | 7 passed, 0 failed |
| `cargo test --test app_cli --test app_settings --test app_audio_cutscene --test replay_cli -- --test-threads=1` | 2 + 8 + 7 (+1 ignored real-data) + 5 passed, 0 failed |
| `SOULBRINGER_GAME_DIR=... cargo test --test replay_real_data -- --ignored --nocapture --test-threads=1` | 3 passed, 0 failed (60-tick `eriv` determinism, `save-1` load, new terrain `save-1` camera determinism) |
| `cargo test --lib --tests -- --test-threads=1` | all enabled tests passed, 0 failed (original-data tests remain ignored) |
| `cargo test --test app_window windowed_play_synthetic_map_auto_quits_and_saves_on_exit -- --ignored --test-threads=1` | 1 passed |
| Manual real-data windowed smoke `play --load save-1 --width 320 --height 240 --auto-quit-after-ticks 2 --save-dir <temp>` | exit 0; `window: loaded save ...save-1`, saved on exit, no terrain fallback warning |

### Remaining gaps

- **Wave 2 rendering:** objects (`.ob`), character sprites (`.ty7`), wave-2
  draw order/buckets, snow/effects, and original HUD/cursor composition are not
  yet drawn over terrain, so the full-frame diff remains large.
- **Camera controls:** script camera commands, `cam.dat` presets, smooth
  camera transitions, and player-follow are not wired; P6.1 uses a fixed save
  or default new-level pose per loaded map. The old right-drag pan only affects
  the fallback preview.
- **Save CAM on write:** save-on-exit preserves the loaded baseline `CAM` (or
  the zero default for new games); live camera state is not written back yet.
- **Map/resource lifecycle:** terrain resources are rebuilt on map load rather
  than incrementally cached across reloads, and the renderer output size remains
  the configured scene size; window surface resizes still affect presentation
  only.
- **UI parity and adapter gaps:** menu/HUD/dialogue pixel parity remains P6.1/
  P6.3 wave 2, and the render3d adapter/terrain gaps listed in
  `docs/notes/render3d-implementation.md` (special types 1..8, texture wrap,
  exact lighting/shade) remain open.

## P6.1 UI screens follow-up

Status: implemented, 2026-12-17; updated 2026-12-19 after #77 shop, #81
journal, and #76 spell screens. See `docs/notes/ui-screens.md`,
`docs/notes/shop-ui.md`, `docs/notes/journal-ui.md`, and
`docs/notes/magic-implementation.md` for the full screen map, controls,
rendering approximations, save integration, and screenshots.

- **Screen state machine (`src/app/screens.rs`):** deterministic modal stack
  with LoadGame, SaveGame, interactive Options, Inventory overlay (use, equip,
  unequip, drop, examine, filter), Character panel, live Journal, Combo editor,
  Shop, Spell, Pause menu with quit confirmation, Credits/About, Game Over,
  and Message/error popup states. Journal reads live `quest_log()` entries
  with active/completed counts, wrapped body scrolling, and completed
  strike-through. Spell state is driven by one-shot `SpellPanel` requests and
  casts through `cast_spell`. `ScreenInput` maps existing `InputAction`s
  (Escape/Back, Enter, arrows/WASD, digits, Y/N/Tab) and mouse hover/click
  uses shared layout rectangles. New default action `ToggleJournal` (`J`)
  opens or closes the Journal.
- **Rendering (`src/text/screens.rs`, `src/text/spell_screen.rs`,
  `src/text/render.rs`):** full-screen Load/Save/Options/Credits and the
  Inventory/Pause/Message overlays use the styled dark panels and loaded fonts.
  Shop, Journal, and Spell use original `trd`, `qst`, and `spel` tile
  backgrounds when present, plus the `data/ports` shop portrait and optional
  `SPELLEX.BIN` spell examine sheet. Missing tiles use deterministic dark/gold
  fallbacks. Original panel art is not modeled for the remaining screens.
  Default in-game frames with no screen open and headless replay/headless play
  output are unchanged.
- **Window loop (`src/app/window.rs`):** Esc opens Pause, `I`/`J`/`C`/`M` open
  their panels, Pause items open Save/Load/Options/Credits, Shop and Spell
  open from one-shot script panel requests, and the main menu
  Load/Options/Credits actions open their screens. Any open screen pauses
  fixed-tick simulation and held-key movement; closing resumes. Mouse
  hover/click is routed to the screen stack; loading a valid slot enters the
  game and clears the stack, failed loads push an error popup and leave the
  session unchanged.
- **Save integration:** Load Game lists menu slots `0..=4` from configured
  `save.dat` metadata plus the quicksave row when enabled and present, with
  full hardened bundle validation and `valid`/`empty`/`missing`/`corrupt`
  statuses. Save Game uses existing hardened slot writes and metadata updates
  with overwrite confirmation and metadata refresh. Corrupt/empty/missing
  slot activation shows the hardened error popup instead of exiting.
- **Tests and samples:** `tests/cases/ui_text_cli/ui_screens.rs` adds 5 default
  synthetic tests (state transitions/hit testing, overwrite flow, slot
  validation and load/save error safety with temp `save.dir` + `save.dat`,
  view-only rendering determinism). Later focused tests cover journal
  (`journal_ui.rs`, 3), spell screen (`spell_ui.rs`, 7), shop (`shop_ui.rs`,
  5), and ignored real-data journal/spell/tile renders.
  `examples/ui_screens_demo.rs` renders 9 real-data PNGs under `captures/ui/`
  (`load_game.png`, `save_game_overwrite.png`, `options.png`,
  `inventory.png`, `journal.png`, `pause.png`, `pause_quit_confirm.png`,
  `credits.png`, `message_error.png`); inventory uses original save-1 content
  read-only, and the journal seeds one active and one completed long quest
  entry with `QLAdd`/`QLRemove` when absent.
- **Remaining gaps:** exact original panel art/layout/localization for the
  styled fallback screens, journal search/tracking/timestamps and capture
  parity, spell icon/highlight parity and exact retail magic formulas, item
  icons/containers/bags, save previews/rename, and windowed manual GPU smoke
  in this batch.

## P6.3 wave 2 app integration: full scene and capture camera

Status: implemented, 2026-12-17. The in-game view in headless replay and
windowed play now draws the `src/render3d` wave-2 full scene: level-page
terrain, `.ob` objects, character sprites, snow, and render3d HUD/cursor.
Earlier statements in the P6.3 wave 1 section that wave-2 objects, sprites,
snow, and HUD were not drawn are superseded by this section. No file under
`src/render3d/**` was edited.

### What changed

- `src/app/terrain.rs` (`TerrainView`):
  - Uses `TextureCache::for_level(data_root, world.level_dir(), false)` so
    level `bins.bin` pages override global `tpageNN.bin` pages.
  - Builds the terrain mesh, `.ob` object mesh (`build_objects` with retail
    shade and no backface cull), and the documented wave-2 character
    placeholder profile (`Brigand1` under the first level code directory that
    has it, matching `examples/render3d_scene.rs` defaults: anchor
    `(267, 293)`, height 64 px, rotation 0, elevation 1.9635).
  - Loads `HudAssets` and draws the render3d HUD/cursor with
    `draw_hud`. Health and mana come from the live session player. The enemy
    bar is suppressed (`None`) because the arrival reference has no enemy bar
    and the exact original enemy-bar rule is still open.
  - Draws terrain batches, objects (`draw_object_mesh`), cached character
    sprites (`SpriteCache::draw_quads`), deterministic snow
    (`SnowOptions` seed 0, count 140, tick = session tick), and HUD in the
    wave-2 composition order.
  - Terrain/page failures still return `Err` and use the existing legacy
    orthographic fallback with a warning. Object, character, or HUD asset
    failures degrade non-fatally and are reported through
    `TerrainView::warnings()` (for example synthetic fixtures without `.ob`
    files or HUD pages draw terrain + snow and keep the text HUD overlay).
- `src/app/common.rs`: `render_session_frame` draws the full scene on a black
  clear. When render3d HUD assets loaded, only the text dialogue overlay draws
  on top so the text HUD does not double-draw. When render3d HUD assets are
  missing, the existing text HUD + dialogue overlay path is used. Headless
  frames receive `quantize_rgb565_buffer` output quantization after
  `end_frame`, matching the reference 16-bit surface.
- `src/app/window.rs`: the windowed loop uses the same `TerrainView::draw_scene`
  and dialogue-only text overlay when render3d HUD is active. Existing P6.1
  screens (`Pause`, `Inventory`, `Journal`, `Save`/`Load`, `Options`,
  `Credits`, message popups), status line, dialogue log, and intro/main menu
  remain on top and unchanged. The windowed path does not apply CPU RGB565
  quantization because `WindowPresenter` presents the GPU target directly.
- `src/app/cli.rs`: `--camera <save|default|capture>` on `play` and `replay`.
  Absence is still `Auto` (save `CAM` when loaded and usable, else default
  new-level camera). `--camera save` and `--camera default` are unchanged.

### Camera usage for parity checkpoints

`--camera capture` uses `render3d::capture_camera()` (eye
`(12102.3, 4545.9, 1485.0)`, target `(14883.8, 4525.7, 128.7)`, roll 0,
zoom 640). `parity/checkpoints.toml` `eriv-arrival` should add
`--camera capture` to its `reimpl_command`; the full recipe is:

```powershell
opensoulbringer replay `
  --inputs parity/inputs/eriv-arrival.txt `
  --load save-1 --camera capture `
  --checkpoint-dir <out_dir> --frames-dir <out_dir> `
  --checkpoint-ticks 100 --parity --seed 0 --ticks 100
```

`parity/inputs/eriv-arrival.txt` does not change. At the current tree state
(P6.4 dialogue changes), the existing script leaves line `Hx0001` active at
tick 100, so the text dialogue overlay is shown over the frame. The samples
below use
`captures/game_loop/eriv-arrival-quiet.txt`, which is the parity input plus
`skip_dialogue` at ticks `22..=100` to reach the post-dialogue reference state.
When the parity script/state closes dialogue at tick 100, the command above
matches directly.

### Samples and measured diffs

Commands used (original data root, `captures/game_loop/eriv-arrival-quiet.txt`,
640x480, parity profile, seed 0, tick 100):

```powershell
opensoulbringer replay `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer `
  --inputs captures\game_loop\eriv-arrival-quiet.txt `
  --load save-1 --camera capture --seed 0 --ticks 100 `
  --checkpoint-ticks 100 `
  --checkpoint-dir captures\game_loop\eriv_scene_capture `
  --frames-dir captures\game_loop\eriv_scene_capture `
  --parity --quiet
```

The same command with `--camera save` and `--camera default` produced the
other two samples. New samples (each has `frame_100.png`, `checkpoint_100.json`,
and `meta.json`):

- `captures/game_loop/eriv_scene_save1/frame_100.png`
- `captures/game_loop/eriv_scene_default/frame_100.png`
- `captures/game_loop/eriv_scene_capture/frame_100.png`

Honest `tools/frame_diff.py --threshold 2 --tolerance 2 --json` results against
`captures/original/map-eriv.png` (307,200 pixels):

| Frame | Differing pixels | Diff | Gate |
|---|---:|---:|---|
| `eriv_scene_save1` (save-1 `CAM`) | 221,041 | 71.9535% | FAIL |
| `eriv_scene_default` (default camera) | 244,121 | 79.4665% | FAIL |
| `eriv_scene_capture` (capture camera) | 209,408 | 68.1667% | FAIL |

Additional checks:

- `eriv_scene_capture/frame_100.png` vs
  `captures/parity_render3d/eriv_full_capture_camera.png`: 0 differing pixels
  at tolerance 0 (the app composition matches the wave-2 full-frame example).
- `eriv_scene_save1/frame_100.png` vs
  `captures/parity_render3d/eriv_full_save1_camera.png`: 0 differing pixels at
  tolerance 0.
- Non-black pixels: save-1 175,531; default 236,376; capture 219,094.
- The 2% parity gate is not passed. Residuals are the wave-2 gaps documented
  in `docs/notes/render3d-wave2.md`: fitted capture pose, sprite/profile
  placeholder, HUD sub-pixel/font details, snow RNG, object ordering/filtering,
  and terrain sampling.

### Tests and results

| Command | Result |
|---|---|
| `rustfmt --edition 2024` on touched Rust files | clean |
| `cargo test --test app_terrain --test app_cli --test app_settings --test app_audio_cutscene --test replay_cli -- --test-threads=1` | `app_terrain` 7, `app_cli` 2, `app_settings` 8, `app_audio_cutscene` 7 (+1 ignored), `replay_cli` 5 passed, 0 failed |
| `SOULBRINGER_GAME_DIR=... cargo test --test replay_real_data -- --ignored --nocapture --test-threads=1` (ran twice) | 4 passed, 0 failed both runs (~26.6 s each), including new `original_save_1_capture_camera_replay_is_deterministic` with 100-tick capture frame byte equality |
| `cargo test --test app_window windowed_play_synthetic_map_auto_quits_and_saves_on_exit -- --ignored --test-threads=1` | 1 passed (fallback path) |
| Manual real-data window smoke `play --load save-1 --width 320 --height 240 --skip-intro --auto-quit-after-ticks 2 --save-dir <temp>` | exit 0, full scene path, no terrain fallback warning, save files written |
| `cargo test --lib --tests -- --test-threads=1` | All enabled tests passed, 0 failed (174 lib tests plus integration targets; original-data tests remain ignored). Two early attempts failed while another agent was mid-edit in `src/session/**` and `src/ai/**`; the final retry compiled and passed. |

New/updated tests:

- `tests/app_terrain.rs`: `--camera capture` selection/parsing/help/error text;
  capture vs default frame difference; `draw_scene` + RGB565 quantization
  matches `render3d::render_full_frame` on the synthetic fixture; fallback and
  warning behavior unchanged.
- `tests/replay_real_data.rs`: 100-tick `eriv-arrival` capture-camera replay
  twice, byte-identical frames, non-black coverage, checkpoint map/tick.

### Remaining gaps

- **Windowed RGB565 output:** headless replay/play frames quantize to RGB565.
  The windowed presenter shows the unquantized render target, so colors can
  differ by the RGB565 rounding step.
- **HUD state:** health/mana come from the session player, but the enemy bar is
  suppressed and other HUD state is still the reference-arrival layout. The
  windowed path draws the software cursor at the canvas pointer position; the
  headless capture uses the reference cursor position `CURSOR_DEST`.
- **Character and snow fidelity:** character sprites use the documented
  `Brigand1` placeholder. Snow uses the deterministic generator with session
  tick, not original `CueSnow` state.
- **Parity input alignment:** current `parity/inputs/eriv-arrival.txt` leaves
  a dialogue line active at tick 100 in the current shared tree; samples use
  the extended quiet input to represent the post-dialogue reference frame.
- **Camera controls:** camera commands, `cam.dat` presets, and player-follow
  remain unwired. The selected pose is fixed per loaded map.
- **Wave-2 render residuals:** full-frame diff remains ~68% at capture camera,
  far above the 2% gate, for the reasons listed in
  `docs/notes/render3d-wave2.md`.

## Debug console window integration (#129)

Status: implemented 2026-12-19. The windowed app owns
`console: DebugConsoleState` (`src/app/console.rs`). Headless replay and
`play --headless` do not create it. No replay event or CLI flag exposes it.
Default frames, replay frames, checkpoints, and saves stay unchanged while the
console is closed. See `docs/notes/debug-console.md` for commands, limits, and
state rules.

### Key routing and lifecycle

- `handle_key` consults the console before the input-grace and gameplay skip
  gates. `console_dispatch_allowed(in_game, console_open)` allows dispatch
  only in game or while the console is already open.
- A closed console opens only on a non-repeat physical
  `KeyCode::Backquote` in game. Other closed-console keys return false and do
  not change state. An open console consumes every key.
- `DebugConsoleState::handle_key` starts paused on open. It handles
  non-repeat `Backquote` and non-repeat `Escape` close, `Enter`/`NumpadEnter`
  submit, `Backspace` edit, `ArrowUp`/`ArrowDown` history,
  `PageUp`/`PageDown` scroll, and printable ASCII input. All other keys are
  consumed with no effect. Repeated `Escape` does not close the console.
- On an open/close transition, `after_console_key` clears held keys, mouse
  button state, click-move/run state, click sparkle, camera zoom, hover state,
  and status text. It refreshes pointer capture, suppresses the opening or
  closing key (`Backquote`, or `Escape` when closing) until release so repeat
  cannot retoggle the console or reach combo-editor/name-entry/skip handling,
  and requests a redraw. While the console stays open on a key event,
  `held_keys` and hover state are cleared so movement and hover cannot leak.
- After any non-empty submit, `DebugConsoleState` sets a one-shot
  `command_submitted` flag drained by `take_command_submitted`. The window's
  `refresh_after_console_command` runs when `console_submit_refresh_required`
  is true and handles non-tick world/camera sync while the console stays
  paused. It observes the map model, refreshes world resources when needed,
  syncs camera pose, updates status, refreshes sidebar/world target, and
  requests a redraw. Whitespace-only submits do not set the flag. The flag
  survives open/close until drained.
- `enter_game` closes the console on New Game/load. `apply_quickload` and
  `request_quit` also close it. Map travel does not call `enter_game`, so the
  console stays open across map travel.

### Tick, audio, and pause gating

- Normal fixed-tick accumulation in `about_to_wait` uses
  `debug_gameplay_tick_active(in_game, screens_empty, console_open,
  console_paused)`. Its condition is `in_game && screens_empty &&
  !(console_open && console_paused)`.
- An open paused console stops normal simulation and audio advancement. An
  open resumed console continues the normal tick and audio loop behind the
  overlay. `modal_paused` also treats an open console as paused for pointer
  capture and window state.
- `step_game_tick` still rejects combo-editor and modal screen states. The
  window's fixed-tick path does not step while a modal screen is open.
- `DebugConsoleState` stores a pending step count. `submit` adds a
  `DebugConsoleEffect::Step(n)` with saturating arithmetic. Pending counts
  survive open, close, and unrelated submits until `take_step_request` drains
  them.
- `run_console_step_request` drains the pending count after a console-handled
  key event. It clears the request even outside gameplay. In game, it calls
  `advance_game_tick` up to N times while
  `console_step_can_tick(in_game, screens_empty, combo_open)` is true. Steps
  stop early if a modal screen or combo editor opens.
- `advance_game_tick` is the full regular tick path: input movement and
  click-move handling, audio `advance_tick`, `session.tick`, click sparkle
  advance, game-over and shop/spell panel polling, journal sync, cursor sync,
  audio event sync, world observation/resource refresh or camera sync,
  combo-stop feedback, action sidebar refresh, and world target refresh. After
  stepping, the window resets accumulated timing and requests a redraw.
- `step` works while the console pause flag is set. It does not bypass modal
  screen or combo editor gates.

### Pointer and cursor handling

- `console_blocks_pointer(console_open)` stops gameplay pointer routing while
  the console is open. Left/right mouse press handlers ignore gameplay state,
  `handle_mouse_click` resets click-move and returns, and `update_cursor_hover`
  clears dialogue/world hover.
- RMB camera drag and device mouse motion check the console block. Pointer
  capture is refreshed inactive while the console is open via `modal_paused`.
- `software_cursor_drawn` hides the in-game software cursor while the console
  is open so the OS cursor stays available. `render_frame` also disables the
  HUD click sparkle and does not pass the software cursor position to the game
  frame while the console is open.
- `after_console_key` clears stale pointer/click/zoom state on transitions.
  Typing while already open still clears held keys.

### Rendering order and fallback

- `render_frame` draws the normal game frame (screen stack included), then
  `draw_fade_overlay`, then the console overlay when `console.is_open()`. The
  console overlay is therefore visible above the world, HUD/screens, and fade
  overlay.
- When `self.ui` is present, the window calls
  `draw_console_overlay(renderer, assets, &self.console.view())`. Missing
  fonts skip text without failing. The overlay draws the bottom panel and
  visible output/input/footer.
- When `self.ui` is absent, the window calls
  `draw_console_fallback_overlay(renderer)`. It draws only the bottom panel
  from shared `CONSOLE_PANEL_RECT`, `CONSOLE_PANEL_FILL`, and
  `CONSOLE_PANEL_BORDER` constants in `src/text/console.rs`, without text or
  input.
- A closed console draws nothing and does not change the game frame or replay
  path. Console overlay state does not enter save data or session snapshots.

### Tests

- `tests/cases/ui_text_cli/debug_console.rs` covers `DebugConsoleState`
  transitions, input caps/history/scroll/clear, pause/resume effects, step
  request accumulation, representative backend commands, submitted-command
  refresh flags, and deterministic overlay rendering with fonts, missing fonts,
  and synthetic assets.
- `src/app/window.rs` unit tests cover `debug_gameplay_tick_active`,
  `console_blocks_pointer`, `console_step_can_tick`, console dispatch scope,
  input-grace priority, software cursor hiding, state-change detection,
  Backquote/Escape suppression, submit-refresh helpers, hover visibility, and
  the shared fallback panel pixels.
- The notes for `docs/notes/debug-console.md` list backend and ignored
  real-data coverage.
