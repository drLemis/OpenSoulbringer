# Replay Events and Menu-Mode Capture (Phase 7 P7.2, Issue #49)

Status: implemented 2026-12-17. Deterministic replay input now covers app
screens/menus, save/load slot actions, and player item use/equip, and replay can
start directly in menu mode to capture the real main menu and screen stack at
640x480 RGBA with the default profile.

Files touched:

- `src/app/replay_input.rs`: new `ReplayEvent` variants, `ScreenName`, parser
  validation, and error messages.
- `src/app/replay.rs`: replay UI/screen state, event effects, deterministic
  save/load refresh, menu-mode capture, checkpoint `screens` summary, `meta.json`
  `profile`/`menu_mode` fields.
- `src/app/cli.rs`: `--menu` and `--menu-screen <name>` replay flags and help.
- `src/app/window.rs`: small crate-private render hooks
  (`render_replay_frame`, `render_menu_frame`) that reuse the existing window
  menu/screen/game draw paths.
- `tests/replay_events.rs`: parser, screen/session API, tick-boundary, item,
  save/load, and two-run menu-mode determinism tests.
- `tests/replay_cli.rs`: help assertion for `--menu-screen`.
- `docs/notes/parity-harness.md`: input-events table and menu-mode note.

No file under `src/render3d/**`, `parity/**`, `docs/BUGS.md`,
`docs/notes/parity-report.md`, or `docs/STATUS.md` was modified.

## Input script semantics

One command per line; blank lines and lines starting with `#` or `//` are
ignored. `tick <n>` sets the scheduling tick for following events, `tick <n>
<event> [args]` schedules one event at tick `n`, and `wait [n]` advances the
scheduling tick by `n` (default 1). Events at tick `n` are applied after `n`
completed simulation ticks and before tick `n + 1` advances; events at the same
tick keep file order. Tick `0` events run before the first tick.

All pre-existing events and aliases remain unchanged:

| Event | Meaning |
|---|---|
| `choose <row>` / `choose_row <row>` | `GameSession::choose_row(row)` (0-based). |
| `choose_declared <n>` / `choose_index <n>` | `GameSession::choose_declared(n)` (`0..=255`). |
| `post_message <text>` / `postmsg <text>` | `GameSession::post_message(text)`. |
| `move <dx_cells> <dy_cells>` / `move_cells` | Move player `P` in cells (float accepted). |
| `move_fixed <dx> <dy>` | Move player `P` by raw 24.8 fixed units. |
| `skip_speech`, `skip_dialogue`, `cancel_choice` | Dialogue skip/cancel inputs. |
| `quit` | Stop after events at that tick are applied. |

New events:

| Event | Arguments | Behavior |
|---|---|---|
| `open_screen <name>` | `main`, `load`/`load_game`, `save`/`save_game`, `options`, `inventory`, `journal`/`quest_log`, `pause`, `credits`/`about` | Pushes the named screen using `app::screens` state; `main` clears the screen stack. |
| `open_inventory`, `open_journal`, `open_options`, `open_load`, `open_save`, `open_pause`, `open_credits` | none | Shortcuts for `open_screen`. |
| `close_screen` | none | Pops the top screen; errors when no screen is open. |
| `screen_move <dx> <dy>` | two integers (magnitude <= 1024) | Delivers `Left`/`Right` `abs(dx)` times, then `Up`/`Down` `abs(dy)` times to `ScreenStack::handle_input`. |
| `screen_next` / `screen_prev` (also `screen_down`/`screen_up`) | none | `screen_move 0 1` / `screen_move 0 -1`. |
| `screen_activate` / `screen_confirm` / `screen_enter` | none | `ScreenInput::Confirm`. |
| `screen_back` / `screen_cancel` / `screen_escape` | none | `ScreenInput::Back`. |
| `screen_yes`, `screen_no`, `screen_toggle` | none | `ScreenInput::Yes`, `No`, `Toggle` for prompts/overwrite/quit confirmation. |
| `menu_move <dx> <dy>` | two integers (magnitude <= 1024) | Main-menu `key_down`/`key_up` by `dy`; horizontal toggles an open Quit confirm. Requires the main menu with no screen open. |
| `menu_next` / `menu_prev` (also `menu_down`/`menu_up`) | none | `menu_move 0 1` / `menu_move 0 -1`. |
| `menu_activate` / `menu_confirm` / `menu_enter` | none | Main-menu `key_enter`: New Game, Load Game, Options, Credits, or Quit confirmation. |
| `menu_back` / `menu_cancel` | none | Cancels the main-menu quit prompt and clears status. |
| `save_slot <slot-or-name>` | `0..=4`, `-2..=4`, `save<N>`, or `save.dat` slot display name | Saves with deterministic timestamp `0` and menu metadata for slots `0..=4`. Requires `--save-dir <scratch>`; without it the event fails rather than writing the game root. `quicksave` is rejected because its metadata uses wall-clock time. |
| `load_slot <slot-or-name>` / `load <target>` | slot number, folder name (`save-1`, `save0`), or directory | Loads through `AppContext::load_save_target`, refreshes terrain/world resources, and enters game state. |
| `use_item <id-or-name>` | quoted or unquoted item object id or instance name | Resolves in player `P` backpack (recursive containers), calls `GameSession::use_item`. Fails clearly when the item is absent or has no item-use action. |
| `equip <id-or-name>` / `equip_item <id-or-name>` | item object id or instance name | Resolves the player backpack `ItemId` and calls `GameSession::equip_item`. Fails clearly when absent or not equippable. |
| `fade <target> [duration_ticks]` | target opacity (`0..=100`) and optional positive tick duration (default 1) | Calls `GameSession::start_fade` (P8.2.2 fade overlay). |
| `palfade [black\|rpg\|<level>]` | optional palette fade argument | Runs the script `PalFade` command through `GameSession::execute_action`. |

Unknown or unsupported commands fail at parse time with the source line number
and the supported-event list. Unsupported examples: `attack`, `attack_nearest`,
`cast`, `use_skill`, and shop/container events.

Screen outcomes match the window loop: loading a valid slot enters the game and
clears the stack; failed loads/saves push a Message popup and leave the session
unchanged; Save Game refreshes slots, clears overwrite, and sets a saved status;
Pause Quit confirmation and main-menu Quit confirm set the replay quit flag.
While in game, the simulation tick is paused while any screen is open, and
resumes after the stack becomes empty. Menu mode skips `session.tick()` entirely
until a New Game/load enters game state.

Checkpoint JSON now includes a `screens` summary (`in_game`, `menu_selection`,
`menu_quit_confirm`, `open_screens`, `top_selection`, `status`). `meta.json` now
includes top-level `profile` and `menu_mode` in addition to the existing
`mode`, `snapshot`, `seed`, `map`, `tick`, `dimensions`, `commands`,
`replay`, and `parity_affecting` fields.

## Menu-mode CLI

New replay flags:

- `--menu`: start in menu mode on the main menu with the default New Game
  selection (`MainMenuState::with_selected(0)`), frozen simulation, default
  profile.
- `--menu-screen <main|load|save|options|inventory|journal|pause|credits>`:
  imply menu mode and open that screen immediately.

Rules:

- `--menu`/`--menu-screen` cannot be combined with `--load` (exit 2 with a
  clear usage error). `--map <ID>` is allowed in menu mode and becomes the New
  Game target when a `menu_confirm` event activates New Game; it is not loaded
  at startup.
- Menu frames draw `Color::rgb(8, 8, 12)` clear, `draw_menu_frame` (real
  `draw_main_menu_screen` with loaded UI assets or the deterministic fallback),
  then the real `draw_screen_stack`. Gameplay frames with screens/status use
  the same world/overlay/screen order as the windowed loop; gameplay frames
  with no screen/status still delegate to the previous `render_session_frame`
  path so existing replay bytes stay unchanged.
- Capture flags `--checkpoint-ticks`, `--checkpoint-dir`, `--frames-dir`,
  `--ticks`, `--seed`, `--width`, `--height`, `--parity`, `--save-dir`,
  `--quiet` work as before. Menu frames write `frame_<tick>.png` (640x480
  RGBA), `meta.json`, and `checkpoint_<tick>.json`.

Example commands (synthetic fixture or real data root as appropriate):

```powershell
# Main menu at tick 0, default profile, parity checked, frozen simulation.
opensoulbringer replay --menu --inputs parity/inputs/main-menu.txt `
  --seed 0 --ticks 0 --checkpoint-ticks 0 `
  --checkpoint-dir captures\parity\main-menu\reimpl `
  --frames-dir captures\parity\main-menu\reimpl --parity --quiet

# Static Options screen at tick 10.
opensoulbringer replay --menu-screen options --seed 0 --ticks 10 `
  --checkpoint-ticks 10 --checkpoint-dir captures\parity\options-menu\reimpl `
  --frames-dir captures\parity\options-menu\reimpl --parity --quiet

# Event-driven menu navigation: move to Options at tick 0, confirm at tick 1,
# go back at tick 2 (writes checkpoints/frames for every requested tick).
opensoulbringer replay --menu --inputs menu-nav.txt --seed 0 --ticks 2 `
  --checkpoint-ticks 0,1,2 --checkpoint-dir out --frames-dir out --parity --quiet
# menu-nav.txt:
#   tick 0 menu_move 0 2
#   tick 1 menu_confirm
#   tick 2 screen_back

# Gameplay inventory/journal screens (script needs active events, not comments):
#   tick 70 open_inventory
#   tick 80 open_journal
opensoulbringer replay --load save-1 --inputs script.txt --seed 0 --ticks 80 `
  --checkpoint-ticks 80 --checkpoint-dir out --frames-dir out --parity --quiet

# Deterministic slot save/load into a scratch save directory.
opensoulbringer replay --map demo --save-dir saves --inputs save.txt `
  --seed 1 --ticks 1 --checkpoint-ticks 1 --checkpoint-dir out --quiet
# save.txt: tick 0 save_slot 0

opensoulbringer replay --menu-screen load --save-dir saves --inputs load.txt `
  --seed 1 --ticks 1 --checkpoint-ticks 0,1 --checkpoint-dir out `
  --frames-dir out --parity --quiet
# load.txt: tick 0 screen_confirm
```

## Parity checkpoint impact

- `main-menu`: can now be captured through the real binary with
  `--menu --ticks 0 --checkpoint-ticks 0 --parity` (the manifest
  `reimpl_command`/input script still need updating by the manifest owner). The
  frame uses `src/app/window.rs` `draw_menu_frame` + `draw_main_menu_screen`
  and writes default-profile `meta.json`.
- `options-menu`: can now be captured with `--menu-screen options --ticks 10
  --checkpoint-ticks 10 --parity`, or by adding `menu_move`/`menu_confirm`
  events to the input script. The existing `parity/inputs/options-menu.txt`
  has only comments and needs the CLI flag or events.
- `inventory-open` and `journal-open`: gameplay replay now supports
  `open_inventory` / `open_journal` and overlays the real screen stack in
  frames; scripts currently keep those lines commented and need the active
  event lines added.
- `save-roundtrip`: `save_slot`/`load_slot` events exist and use deterministic
  menu metadata with a required scratch `--save-dir`; the checkpoint still has
  no active save/load script events.
- `eriv-arrival`, `hud-static`, `dialogue-ferryman`, `tpalace-preview`: replay
  commands and existing events remain backward compatible; new `screens` field
  is additive and deterministic.
- `combat-basic`: blocked. `GameSession` has no public deterministic player
  attack/cast/skill action API; `CombatState::issue_attack_request` needs the
  private `SessionCombatWorld`, and `attack`/`cast`/`use_skill` are rejected at
  parse time instead of being ignored.

## Remaining gaps

- No `attack`, `use_skill`, `cast`, or `attack_nearest` event. Exposing a
  session-level player action method is needed before combat replay can be
  deterministic.
- No shop, container, drop, spell-target, quest, or dialogue-log event; journal
  and inventory remain read-only views. `use_item`/`equip` cover only the
  existing `GameSession` APIs.
- No quicksave/quicksave-load movement event because quicksave metadata uses
  wall-clock time; menu Save Game slots `0..=4` are supported deterministically.
- Screen keyboard/mouse pointer coordinates are not scripted separately; screen
  navigation uses logical `Up/Down/Left/Right/Confirm/Back/Yes/No/Toggle`
  inputs.
- Menu-mode main-menu default selection uses `with_selected(0)` for capture;
  the windowed app still starts with `MainMenuState::new()` (no initial
  highlight), which was not changed in this batch.

## Debug console (#129)

The debug console is windowed-only and has no replay events. `src/app/replay.rs`
and `src/app/replay_input.rs` do not create `DebugConsoleState` or parse
console open, submit, pause, resume, or step events. `--menu-screen` does not
open the console. The `step` effect is returned by the session backend and
drained only by the window loop after a console-handled key event.

With the console closed, default windowed frames and replay/checkpoint output
are unchanged. Headless replay never constructs console state. An open console
changes the windowed frame with its bottom overlay, and its commands mutate the
live session and save state. There is no config key or `--parity` gate for the
console. Keep it closed and do not run its commands in parity captures. See
`docs/notes/debug-console.md`.

## Tests and results

| Command | Result |
|---|---|
| `cargo test --test replay_cli --test replay_events --test ui_screens` | 5 + 5 + 5 passed, 0 failed |
| `cargo test --lib replay` | 2 passed, 0 failed (replay_input unit tests) |
| `cargo build --bin opensoulbringer` | succeeded |
| `rustfmt --edition 2024 --check src/app/replay_input.rs src/app/replay.rs src/app/cli.rs src/app/window.rs tests/replay_events.rs tests/replay_cli.rs` | clean |
| `cargo fmt --check` | failed only on another agent's untracked `tests/content_playthrough_real_data.rs`; our touched files are clean |

Notes on other agents' working-tree changes observed (not modified or reverted
by this task): `docs/notes/distribution.md`, `scripts/build_dist.ps1`,
`src/bin/opensoulbringer-launcher.rs`, `src/launcher/mod.rs`, `src/lib.rs`,
`src/main.rs`, `src/render3d/pages.rs`, plus untracked distribution/launcher/
diagnostics files and `tests/content_playthrough_real_data.rs`.
