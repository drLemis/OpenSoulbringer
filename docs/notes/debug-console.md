# Debug Console (Issues #129 and #130)

Status: #129 implemented 2026-12-19. #130 command additions implemented
2026-12-19. The windowed app has an in-game developer debug console. It parses
and runs session commands, shows output in a bottom overlay, and can pause,
resume, and step the simulation.

The console is a windowed-only developer tool. Its code is always compiled
into the engine. It works only in game in the windowed app, with no build
feature, config key, or `--parity` gate. Headless replay and `play --headless`
never construct console state and have no console events. With the console
closed, default gameplay frames, replay frames, checkpoints, and saves are
unchanged.

**Warning:** accepted commands mutate live session and save state. They change
items, quests, flags, maps, positions, stats, spells, statuses, characters, and
script state without confirmation or undo. Use a scratch save directory. Do not
open the console or run commands during parity captures. The visual overlay
changes captured frames, and commands change captured state. See
`docs/PLAY_GUIDE.md` section 9 for the short user-facing summary.

## Files

| Path | Role |
|---|---|
| `src/session/debug.rs` | Command table, tokenizer, parser, dispatch, output/effect types, and session command implementations. Includes `GameSession::execute_debug_command` and `GameSession::debug_teleport_player`. |
| `src/session/mod.rs` | Declares `pub mod debug` and re-exports `DebugCommandOutput` and `DebugConsoleEffect`. |
| `src/inventory/item_effects.rs` | Status and affliction storage helpers with capacity checks, refresh/remove/clear operations, and recorded `ItemEffectEvent` values. |
| `src/app/console.rs` | `DebugConsoleState`: open/paused flags, editable input, output transcript, command history, scroll, pending step count, one-shot submitted-command flag, key handling, and local `history` output. |
| `src/text/console.rs` | `ConsoleScreenView`, `CONSOLE_VISIBLE_LINES`, overlay geometry, shared panel fill/border constants, colors, and `draw_console_overlay`. |
| `src/app/window.rs` | Window key routing, input cleanup, pause gate, pointer/cursor blocking, `step` request drain through `advance_game_tick`, map world/camera refresh while paused, overlay draw after the fade overlay, and fallback panel using the shared panel constants when UI assets are absent. |
| `src/app/mod.rs`, `src/text/mod.rs` | Module declarations and public re-exports. |
| `tests/cases/core_session/debug_console.rs` | 15 focused backend tests, registered by `tests/core_session.rs`. |
| `tests/cases/ui_text_cli/debug_console.rs` | 8 focused console state and overlay tests, registered by `tests/ui_text_cli.rs`. |
| `tests/cases/real_data/debug_console_real_data.rs` | 4 ignored real-data tests, registered by `tests/real_data.rs`. |
| `docs/PLAY_GUIDE.md`, `docs/notes/game-loop-implementation.md`, `docs/notes/ui-screens.md`, `docs/notes/replay-events.md` | User summary and integration notes. |

## Controls and state

- **Open and close:** Press the physical `Backquote` key (the backquote/tilde
  key above Tab) without repeat while the window is in game. A closed console
  cannot open on the main menu. Repeating `Backquote` while closed does not
  open it. Press `Backquote` again without repeat or press `Escape` without
  repeat to close. A repeated `Escape` is consumed and does nothing.
- **Opening state:** Opening always sets the console pause flag. It clears
  partial input, the history cursor, and the scroll offset. It keeps the
  output transcript and command history from earlier openings.
- **Closing state:** Closing clears the pause flag, partial input, history
  cursor, and scroll offset. It keeps output and command history for the next
  opening. New Game/load (`enter_game`), quickload, and quit close the console.
  Map travel does not close it.
- **Lifecycle boundaries:** Opening clears held movement keys, left and right
  mouse state, click-to-move destination/run state, click sparkle, camera zoom,
  and transient status text. It releases pointer capture and clears hover
  state. The opening/closing key (`Backquote`, or `Escape` when closing) stays
  suppressed until release, so key repeat cannot retoggle the console or reach
  skip, combo-editor, or name-entry handling. Console key handling runs before
  the input-grace gate and before gameplay skip suppression.
- **While open:** The console consumes every key event. That includes repeated
  keys that do nothing.
  - `Enter` or `NumpadEnter` without repeat submits the trimmed input line.
    Empty or whitespace-only input does nothing.
  - `Backspace` deletes the last input character. Repeat is allowed.
  - Printable ASCII characters `0x20..=0x7e` append to the input, up to
    `CONSOLE_MAX_INPUT_CHARS` (512). Control characters and non-ASCII text are
    ignored.
  - `Up` and `Down` without repeat navigate command history. `Up` moves toward
    older entries and clamps at the oldest. `Down` moves toward newer entries
    and clears the input past the newest.
  - `PageUp` and `PageDown` scroll the output by `CONSOLE_VISIBLE_LINES` (10
    lines). Repeat is allowed. New output resets scroll to the bottom.
  - Input is append-only. There is no left/right caret movement, no clipboard,
    and no tab completion.
- **Pause and resume:** The console starts paused on every open. `pause` and
  `resume` change the console pause flag while the console stays open. While
  paused, the window stops normal simulation/audio ticks. While resumed, normal
  gameplay ticks and audio run behind the overlay. The console still captures
  all keyboard input and blocks gameplay pointer input in both states.
- **Pointer and cursor:** While the console is open, gameplay pointer routing
  is blocked. Left and right mouse presses do not reach world/HUD actions or
  camera drag. Hover state clears. Device mouse motion does not rotate the
  camera. HUD click sparkle is suppressed. The software cursor is hidden, so
  the OS cursor remains available for the window.
- **Step:** `step [ticks]` returns a `Step(n)` effect and prints
  `Stepping N tick(s).` The backend does not advance the session by itself.
  The console accumulates pending step counts with saturating addition up to
  `u32::MAX`. Pending requests survive open, close, and unrelated submits until
  the window drains them with `take_step_request`.
- **Step execution:** After a console-consumed key event, the window drains the
  pending step count. It calls the normal `advance_game_tick` path up to N
  times, even when the console holds simulation paused. Each tick includes
  movement handling, audio advance, `session.tick`, game-over and panel
  polling, journal/camera sync, world observation, and sidebar/world-target
  refresh. Steps stop early if a modal screen or combo editor is open. The
  window resets accumulated timing and requests a redraw. Outside gameplay,
  the window still drains the request so a stale count cannot survive.
- **Main menu and replay:** A closed console cannot open outside gameplay. An
  already-open console still receives a key while not in game so the window
  can close it. Replay and headless play do not use the console.

## Overlay rendering

The console uses a non-fullscreen bottom panel over the 640x480 canvas. Both
`draw_console_overlay` in `src/text/console.rs` and the window fallback
`draw_console_fallback_overlay` share `CONSOLE_PANEL_RECT`,
`CONSOLE_PANEL_FILL`, and `CONSOLE_PANEL_BORDER` from `src/text/console.rs`.

- Panel rectangle: `Rect::new(8.0, 276.0, 624.0, 196.0)`. Fill:
  `Color::rgba(8, 8, 12, 236)` inset 1 px inside
  `UI_PLACEHOLDER_BORDER`. See `docs/notes/ui-screens.md` for exact row
  positions, fonts, colors, and truncation rules.
- Header shows `DEBUG CONSOLE` and status text: `[PAUSED]`, `scroll X/Y`, and
  `^N` hidden lines above.
- Up to `CONSOLE_VISIBLE_LINES` (10) output lines show oldest first. Echo
  lines starting with `> ` use selected color. Lines starting with `error:`
  use the error color. Normal lines use normal text color. Footer key hints
  use muted color.
- The input row draws `> ` plus the input, truncates from the left to keep
  the end visible, and draws a 2 px block caret in selected color.
- Missing fonts skip text and caret drawing, but the panel still draws. When
  UI assets are absent entirely, the window falls back to the same bottom panel
  drawn from the shared panel constants, with no text.
- The overlay draws after the game frame and fade overlay. A closed console
  draws nothing.

## Transcript, history, and limits

| Item | Limit and behavior |
|---|---|
| Output transcript | 500 lines (`CONSOLE_MAX_OUTPUT_LINES`). Oldest lines are dropped first. Closing keeps the transcript. `clear` empties it, including the `clear` echo, and resets scroll. |
| Command history | 100 entries (`CONSOLE_MAX_HISTORY`). Consecutive duplicate commands are not added again. Closing keeps history. |
| Input line | 512 characters (`CONSOLE_MAX_INPUT_CHARS`). Printable ASCII only. |
| Visible output | 10 lines (`CONSOLE_VISIBLE_LINES`). PageUp/PageDown move by one page (10 lines). |
| Non-empty command echo | The console adds `> <command>` before command output. |
| Error output | Every backend or local error line starts with `error: `. |
| Non-empty submit | The console clears input, resets the history cursor, and scrolls to the bottom. |
| Empty submit | Nothing is echoed, run, or added to history. Input clears. |
| Local `history [count]` | Runs in the console UI before backend dispatch. Default count is 20. `0` prints no entries. It lists entries numbered from 1 by retained history position and excludes the current `history` command. It accepts the same quoted tokenizer, for example `history "3"`. Invalid arguments or invalid quoted arguments such as `history ""`, `history "1" 2`, or an unterminated quote after `history` print the local `error: usage: history [count]` line without backend dispatch. |

`clear` is a backend command with a console-side effect. The console echoes
`> clear`, applies `ClearOutput`, and leaves the transcript empty. Command
history still contains `clear`.

## Parsing and command rules

- Command names and subcommand names are case-insensitive. Arguments keep the
  case given by the user.
- Tokens use whitespace separators. Double quotes group text with spaces.
  Inside double quotes, `\"` becomes `"`, `\\` becomes `\`, and other
  backslash pairs keep the backslash. An empty quoted string is a valid empty
  token. Unterminated quotes or a trailing quoted backslash return an
  `error: ` line.
- Usage errors and argument-count errors return `error: usage: <usage>`.
- Commands that take a character default to player `P` unless noted.
- Bounded lists: `item find` and `item list`, `quest list`, `map list`,
  `magic list`, `character list`, and `vig list` show at most 50 lines by
  default and add `... N more` or a narrow-search hint when truncated.
  `item find` accepts an explicit limit from 1 to 200. `flag list` shows at
  most 100 lines and adds `... N more`.
- `events [count]` and `errors [count]` default to 20 entries and accept
  1 to 1024. The session event log is also bounded at 1024 entries.
- Item counts are 1 to 1000 (`DEBUG_MAX_ITEM_COUNT`). `step` ticks are 1 to
  100000 (`DEBUG_MAX_STEP_TICKS`).
- `debug_teleport_player` and `tp --raw` use 24.8 fixed-point world units.
  Tile coordinates convert with `raw = round(tile * 256)`.
- Status and affliction durations default to 100 seconds. Duration must be
  finite, greater than 0, and at most 1,000,000 seconds. Strength defaults to
  1.0 and must be finite and greater than 0. Duration converts to milliseconds
  with rounding and a minimum of 1 ms.
- Output text is plain ASCII/English labels. Console text has no localizer
  keys and no runtime language switching.

## Command reference

### Core

| Command | Usage and behavior |
|---|---|
| `help` | `help [command]`. With no argument, lists all commands by category (`core`, `items`, `quests`, `maps`, `dialogue`, `scripts`, `characters`, `magic`, `flags`) with usage and description. Includes built-in commands and the local `history` command. `help <command>` shows usage, description, and subcommands. `help <group>` lists matching subcommands. Unknown names return `error: `. |
| `clear` | `clear`. Empties the console transcript and returns `ClearOutput`. History stays. |
| `history` | `history [count]`. Local console UI command. See limits above. |
| `pause` | `pause`. Sets the console pause flag and prints `paused simulation`. The console stays open. |
| `resume` | `resume`. Clears the console pause flag and prints `resumed simulation`. Gameplay ticks behind the overlay. |
| `status` | `status`. Prints map level/code/file/entry/size, tick and clock/rng state, script current/loaded/parse issues/paused/abort/messages state, player tile/raw/facing/walkable and HP/max/mana/EP/level/gold, skill points/gold/script error count/VIG trigger count, and pending job/block/wait/cutscene/map-hook count. |
| `pos` | `pos`. Requires a loaded map and player `P`. Prints map level/code/file, tile X/Y and cell, raw X/Y/Z, facing, walkability, and map size. |
| `step` | `step [ticks]`. Default 1, range 1 to 100000. Requires a loaded map. Prints `Stepping N tick(s).` and returns `Step(N)` for window execution. It does not tick directly. |
| `events` | `events [count]`. Default 20, range 1 to 1024. Shows the most recent session events with index and formatted event data. Reports `(no events)` when empty. |
| `errors` | `errors [count]`. Default 20, range 1 to 1024. Shows recent recorded script errors with script, line, block, command, and message. Reports `(no script errors)` when empty. |
| `clear-errors` | `clear-errors`. Clears recorded script errors and prints how many were cleared. |

### Items

All item commands use the item database to canonicalize an object ID. The
default character is `P`. Item counts default to 1 and accept 1 to 1000.

| Command | Usage and behavior |
|---|---|
| `item find` | `item find <text> [limit]`. Case-insensitive substring search of item id, identified name key, and unidentified name key. Default limit is 50. Explicit limit is 1 to 200. Shows id, bucket, index, name key, value, max stack, and durability. |
| `item list` | `item list [character]`. Shows gold and all item references in backpack slots, recursive container children, equipment slots, held, equipped mirror, and left hand. Each line shows item id/object id/name/count/charges/durability. Truncates at 50 entries with `... N more`. |
| `item add` | `item add <object_id> [count] [character]`. Adds units to the character backpack through `AwardOb` with a transaction guard. If the add fails, the item pool, character inventory (including an absent inventory entry), and pending events restore to the pre-command state. Gold items report updated gold. Other items report the resulting count in the backpack. |
| `item remove` | `item remove <object_id> [count] [character]`. Removes matching units from backpack slots and recursive containers, then across equipment slots, held, equipped mirror, and left hand. Full stack removal clears equipment references and deletes the stack. Partial removal decrements the stack. Reports removed units and cleared stacks. |
| `item use` | `item use <object_id> [character]`. Uses a backpack item through the session item-use pipeline. Reports applied state, action ID, consumed units, charge consumed, and effect summary fields: HP/mana restore, mana drain, status name, timed effect counts, and new pending event count. Errors when missing or unusable. |
| `item equip` | `item equip <object_id> [character]`. Finds the item in the backpack (recursive containers included), calls `equip_item`, and reports slot, item id, and displaced item id. Refreshes the action sidebar. |
| `item unequip` | `item unequip <object_id> [character]`. Finds an equipped item in slots, held, mirror, or left hand, calls `unequip_item`, and reports slot, held, and left-hand state. Errors when the item is not equipped. |
| `item drop` | `item drop <object_id> [count] [character]`. Drops backpack units at the character's world position. Top-level stacks can split for a partial count. A partial count from a nested container stack is rejected before mutation with a clear error. Drop the full nested stack or change the count. Reports dropped units, tile/raw position, and stack count. Refreshes sidebar and world target. |

### Quests

| Command | Usage and behavior |
|---|---|
| `quest list` | `quest list`. Shows total, active, and completed counts. Lists entries with id, state, field_b, title, and body character count. Truncates at 50 entries. |
| `quest show` | `quest show <id>`. Shows id, state with field_a/field_b, title, and body. Missing ids return `error: `. |
| `quest add` | `quest add <id> [title] [body]`. Adds an active quest with `field_a=1` and `field_b=0`. A duplicate id updates the entry in place and keeps its order. It reactivates a completed entry. Missing title/body become empty strings. Updates the script hook quest count. |
| `quest addscroll` | `quest addscroll <id> [title] [body]`. Same as `quest add`, but sets `field_b=1`. |
| `quest complete` | `quest complete <id>`. Marks the quest completed in place with `QLRemove` semantics. It keeps order, title, body, and `field_b`. Missing ids return `error: `. Updates the hook count. |
| `quest delete` | `quest delete <id>`. Unlinks the entry with `QLDelete`. Missing ids return `error: `. Updates the hook count. |

### Maps and teleport

| Command | Usage and behavior |
|---|---|
| `map list` | `map list [search]`. Lists map entries with level/code/subdir/map file/entry point and marks the active map. Search matches level, code, map file, entry point, or subdir. Truncates at 50 entries. |
| `map info` | `map info`. Requires a loaded map. Shows map identity, dimensions and cell/area/placement counts, point counts (spos, tele, doors, carts), and player tile/raw/facing/walkability. |
| `map travel` | `map travel <map> [entry]`. Calls `travel_to_map`. Preserves player inventory and player state while loading the target map. Refreshes sidebar, world WSFX, world target, world resources, map model, and camera state while the console remains paused. |
| `map load` | `map load <map>`. Calls `load_map` for a fresh map load and reset. Reports map metadata and player position. Refreshes sidebar, world WSFX, world target, world resources, map model, and camera state while the console remains paused. |
| `goto` | `goto <point_id>`. Finds a named `spos.dat` or `tele.dat` point (case-insensitive), places `P` at the point center using terrain height and point facing, and requires a walkable destination. Fails clearly when missing or blocked. Applies the same cleanup as `tp`. |
| `tp` | `tp <x> <y> [z]`. Tile coordinates are non-negative finite numbers and convert with `raw = round(tile * 256)`. Optional `z` is raw height and clamps to `0..=65535`. Defaults to terrain height at the destination. Rejects missing maps and destinations outside map bounds. Prints a warning when non-walkable, but still moves. Preserves facing. |
| `tp --raw` | `tp --raw <x> <y> [z]`. Raw world coordinates are integers in `0..=65535`. `z` follows the same default and clamp rule as `tp`. |

`tp` and `goto` share placement cleanup. They clear riding-cart state,
transition input lock, interaction/open-container state, and stale world
targets. They record the destination teleport rectangle in the teleport
tracker to prevent an immediate bounce. They synchronize AI, WSFX, animation,
and world-target state.

After any non-empty console submit, the window runs a non-tick world/camera
sync while the console holds simulation paused. It observes the map model,
refreshes world resources if needed, syncs camera pose, updates status, and
refreshes the sidebar and world target. Console map changes such as
`map travel` and `map load`, as well as teleports or map-changing script
actions, are visible immediately without resuming simulation.

### Dialogue, cutscenes, VIGs, and raw script

| Command | Usage and behavior |
|---|---|
| `talk` | `talk <character>`. Uses the normal interaction path (`interact_with`) and posts topic `i<NAME>`. Dialogue starts on the next tick or `step`. Reports missing, dead, or out-of-range targets clearly. `interact <character>` uses the same path. |
| `postmsg` | `postmsg <topic>`. Queues a dialogue message topic through `post_message`. |
| `choose` | `choose <row>`. Selects the 0-based visible choice row. |
| `choose-declared` | `choose-declared <index>`. Selects a choice by declared index byte (`0..=255`). |
| `cancel-choice` | `cancel-choice`. Cancels an active choice menu. Reports `no active choice menu` when none is active. |
| `skip-speech` | `skip-speech`. Skips active speech. Reports `no active speech` when none is active. |
| `skip-cutscene` | `skip-cutscene`. Fast-forwards the active cutscene/sequence script, capture callbacks, and finite transforms to completion, then clears cutscene presentation state. Reports `skipped active cutscene` when something was active and `no active cutscene` when none is active. |
| `vig list` | `vig list [search]`. Lists only active registered VIGs from the current map table. Search matches name, script, or readable condition text. Shows script:line, display/source name, and readable condition syntax. Sorts by name and truncates at 50. Duplicate active definitions produce a warning with all active positions and the registered winner (last definition wins). |
| `vig run` | `vig run <name>`. Runs a registered VIG immediately and ignores its condition. Reports unknown VIGs and action failures as errors. Adds a pending state line when a job or wait remains active. |
| `vig try` | `vig try <name>`. Evaluates the registered VIG condition first. Runs it only when true. Reports a false condition separately from an unknown VIG. Adds a pending state line when a job or wait remains active. |
| `script` (alias `exec`) | `script <Command> [args...]` or `exec <Command> [args...]`. Runs one raw script action through the session action host. Preserves quoted arguments. Prints `ok` and an optional pending job/wait summary. Refreshes AI, sidebar, WSFX, and world target. It does not parse another console command line. Script errors return `error: `. |

### Characters, stats, combat, statuses, and afflictions

| Command | Usage and behavior |
|---|---|
| `character list` | `character list [search]`. Lists characters with script id, entity id, profile, HP/max, alive state, tile and raw position. Search matches script id, profile, or entity id. Truncates at 50. |
| `character info` | `character info [name]`. Defaults to `P`. Shows name/id/profile/alive, HP/max/mana/EP/level/gold, five panel stats, tile/raw/facing/walkable position, active statuses and afflictions, and AI target. |
| `character spawn` | `character spawn <name> <profile> [x y]`. Validates name characters (ASCII letters, digits, `_`, `-`, `.`), non-empty profile, and unique name. With coordinates, requires both tile X and Y, checks map bounds, warns on non-walkable cells, and spawns at terrain height. Without coordinates, picks a deterministic nearest walkable adjacent tile near the player, or falls back to the player position with a warning. Registers the dialogue profile, creates a placeholder profile when absent, ensures inventory, and syncs AI/WSFX/target. Dialogue profile registration failure despawns the new entity. |
| `character kill` | `character kill <name>`. For `P`, uses the normal damage/death pipeline. For other characters, executes `KillC`. Errors when missing or already dead. |
| `character remove` | `character remove <name>`. Despawns a non-player character through `RemoveC`. Rejects removing `P` with a clear error. |
| `set` | `set <target> hp|mana|ep|level|gold <value>`. Sets one field and reports old and new values. `hp` clamps to `0..=max_hp`. Lethal HP on a living character uses the shared damage/death pipeline, including player respawn-on-zero and skip/rejection handling. If a living-to-zero transition is skipped, the command returns an error. If the pipeline triggers player respawn-on-zero, revive cleanup runs at the respawned HP and the output includes `(respawned)`. Reviving clears death and hurt animation state, the damaged bit and damaged flags, game-over state, combat slots/targets, AI controllers, and AI target state, and keeps the requested HP. `mana` clamps to `i16`. `ep` accepts `0..=u32::MAX`. `level` accepts `0..=41`. `gold` accepts `0..=u32::MAX` and syncs character and inventory gold. Clamped values include `(clamped from <value>)`. |
| `set-stat` | `set-stat <target> <combat|strength|speed|magic|health> <value>`. Sets one of the five panel stats, clamps to `0..=65535`, and syncs AI/animations and the sidebar. Reports old/new and clamp state. |
| `damage` | `damage <target> <amount>`. Amount is a positive integer up to `i32::MAX`. Runs through `apply_session_normal_damage` and reports old/new HP, died/alive state, applied flag, and optional skip reason. Emits normal combat events. |
| `heal` | `heal <target> <amount>`. Amount must be positive. Rejects dead targets. Uses saturating `i64` math, clamps HP to max HP (and `i16` range), updates HP directly, syncs AI/animation state and the sidebar, and pushes a HUD message for `P` when HP increases. It intentionally does not emit `CombatEvent::DamageApplied` or add pending events. Reports old/new HP and healed amount. |
| `status list` | `status list [character]`. Shows counts and active statuses (name, strength, remaining_ms, duration_ms) and afflictions (kind, strength, remaining_ms, duration_ms). Prints `(no active statuses)` when both are empty. |
| `status apply` | `status apply <name> [seconds] [strength] [character]`. Defaults to 100 seconds, strength 1.0, and `P`. Refreshes an existing owner/name status or adds a slot up to the 32-slot status capacity. Accepted status emits `ItemEffectEvent::StatusApplied` into pending session events. Capacity failure returns `error: ` and records no event or pending event. Item-use and magic status paths also report capacity rejection without a false `StatusApplied` event. |
| `status remove` | `status remove <name> [character]`. Removes matching status for the character (name case-insensitive) and pushes `ItemEffectEvent::StatusExpired`. Errors when no matching status is active. |
| `status clear` | `status clear [character]`. Clears all statuses and afflictions for the character. Pushes status expired and affliction removed events. Prints cleared status and affliction counts. |
| `affliction add` | `affliction add <poison|sickness|mad|drunk> [seconds] [strength] [character]`. Defaults to 100 seconds, strength 1.0, and `P`. Adds an affliction up to the 64-entry capacity. Accepted afflictions emit `ItemEffectEvent::AfflictionApplied` into pending session events. Capacity or validation failure returns `error: ` and records no event. |
| `walk` | `walk <pos> [walk|run]`. Resolves a named `spos.dat` or `tele.dat` point (case-insensitive). Requires a loaded map, a living and unlocked/unfrozen `P`, and a valid mode. Modes are `walk` (default) and `run`. Calls `MoveC` so `P` uses the AI movement path to the point and does not teleport. Prints `P walking to <pos>` or `P running to <pos>`. The console starts paused, so use `resume`, `step`, or close the console to advance movement. |
| `attack start` | `attack start <who> <target>`. Validates that both characters and actors exist and are alive, and rejects self-target, locked/frozen/busy actors, and an existing Attack controller on `who`. Calls `AttackDemo2` to install an `Attack` controller on `who` with `target`. Prints `<who> attacking <target> (controller=Attack, target=<target>)`. The attack advances only on simulation ticks. |
| `attack stop` | `attack stop <who> [target]`. Requires `who` to exist. Without a target, stops `who` whether it is attacking or idle and prints `none` when no target is known. With a target, resolves it and requires it to match `who`'s current attack target case-insensitively. A missing target, mismatch, or target that `who` is not attacking returns an error without changing state. Calls `StopC`, then clears AI and entity targets, movement target, behavior, controllers, velocity, the combat attack slot, and pending hits. Prints `stopped <who> attack (target <target>)`. |
| `interact` | `interact [<target>] [with <item>]`. With no target, runs the normal nearest-world interaction. With a target, resolves a living character by name, an active-map door by script name, an active-map object by name/placement or item type, a world item by name or object ID, or a cart by `cart<id>` or numeric ID. Exact names take priority over item-type aliases. Missing, ambiguous, and out-of-range targets return clear errors. Runs the normal interaction path: talk, door open/close/unlock, container search, non-container object pickup, world-item pickup or container search, or cart board/leave. A non-container entity object is picked up; `interact` does not operate levers, switches, or generic world-object state. With `with <item>`, uses a door key from `P` inventory (backpack or equipment) on a locked door. It checks the door key list and key inventory, records the normal key-door hook event and item-use log when the item has that item-use action, calls `unlock_door_with_key` once, and prints `Unlocked <door> with <key>`. Other target types return an unsupported-target error. A failed item use changes no state and consumes no item. |

Accepted status and affliction events enter `pending_events` and move into the
session event log on a tick. Use `step` or `events` to observe them.

### Magic

| Command | Usage and behavior |
|---|---|
| `magic attune` | `magic attune <school> [character]`. Attunes the character to one of the 13 school labels and marks all named spells for that school learned. Reports the school and learned spell count. |
| `magic learn` | `magic learn <spell_id|actNNN|e_actNNN> [character]`. Resolves a numeric spell ID, `actNNN`, or `e_actNNN` label/name key. Calls `learn_spell`, which requires attunement and the spell requirement stat. Reports label, name key, and action ID. |
| `magic list` | `magic list <school> [character]`. Lists spell panel entries with action_id, name_key, mana cost, magic requirement, learned, enabled, target label, and element label. Truncates at 50 entries. |
| `magic cast` | `magic cast <spell_id|actNNN|e_actNNN> [target] [character]`. With no optional args, uses default target resolution for `P`. With one optional arg, treats it as the target for `P`. Use `-` for explicit no target. With two optional args, the first is the target (or `-`) and the second is the character. For example: `magic cast act044 - P`. Runs `cast_spell`, refreshes the sidebar, and prints cast name/name key/id, caster, mana before/after/cost, resolved target, and effect text. |
| `magic seculorum` | `magic seculorum [character]`. Shows character, five biases (Fire, Earth, Air, Water, Spirit), total, balanced state, sense availability, and resistance floats in Fire, Spirit, Air, Earth, Water order with three decimals. |

### Flags

| Command | Usage and behavior |
|---|---|
| `flag list` | `flag list [prefix]`. Lists flags sorted by name, optionally filtered by case-insensitive prefix. Prints `name=value`. Cap is 100 lines, then `... N more`. |
| `flag get` | `flag get <name>`. Prints `name = value` or `name = <not set>`. |
| `flag set` | `flag set <name> [value]`. Default value is 0. Values are signed 16-bit integers. Prints old value (or `<not set>`) and new value. A name starting with `f_ATTUNED_` (case-insensitive) also synchronizes `P` attunement and spellbook state from flags and refreshes the sidebar. |
| `flag remove` | `flag remove <name>`. Removes a set flag and reports its old value. If the flag is not set, it succeeds with `flag '<name>' was not set`. For `f_ATTUNED_*` flags that map to a school, it also revokes that school and its named spells from the stored `P` spellbook, then syncs attunement and refreshes the sidebar. |

Flag attunement sync details:

- Setting a school's `f_ATTUNED_*` flag (for example `f_ATTUNED_DREAMS`) adds
  the school to `P` and adds every named spell of that school as learned.
- Removing that flag removes the matching school and every named spell of
  that school from the stored `P` spellbook. This also clears spells in that
  school that were learned individually while attuned. It does not touch
  other schools.
- Other characters ignore `f_ATTUNED_*` synchronization because the flags are
  player-global script flags.

## Examples

Open the console in game with `Backquote`. Type a command and press `Enter`.

```text
status
item add apple 3
quest add ql001 "Title" "Body"
tp 120 90
tp --raw 30720 23040
map travel nforest
talk ALLIS
step
choose 0
vig run ErivFerryVig
script Gold+ P 5
set P hp 0
status apply haste 5 0.5 P
magic cast 290 TARGET P
walk pP_POINT
attack start P TARGET
attack stop P TARGET
interact erfish
interact dallis
interact ALLIS
interact dallis with allis_key
step 10
```

Notes for these examples:

- `tp 120 90` uses tile coordinates. It converts to raw `30720,23040`.
  `tp --raw 30720 23040` reaches the same tile coordinates with raw world
  values.
- `talk ALLIS` posts `iALLIS`. The dialogue does not start until the next tick
  or `step`. The console starts paused, so close it to let time run or use
  `step [ticks]`.
- `choose 0` selects the first visible choice row when a choice menu is
  active. Use `choose-declared <index>` to select by declared index.
- `script Gold+ P 5` runs the raw `Gold+` script action and adds 5 gold to `P`.
- `set P hp 0` uses coherent death/respawn handling for player `P`, including
  death events and the game-over request.
- `status apply haste 5 0.5 P` applies 5 seconds of `haste` at strength 0.5 to
  `P`.
- `magic cast 290 TARGET P` casts spell ID 290 as `P` on `TARGET`.
- `walk pP_POINT` starts `MoveC` for `P` to the named point. Movement advances
  only after `resume`, `step`, or closing the console.
- `attack start P TARGET` installs an `Attack` controller.
  `attack stop P TARGET` stops `P` and clears its target and controllers.
  Attacks advance only on ticks.
- `interact erfish` picks up a loose NWOBJ entity object. `interact` on a
  container searches it; it does not operate levers, switches, or generic
  world-object state. Scripted puzzle levers, switches, and message-driven
  VIGs require their script, VIG, area, or command path (for example
  `vig run`, `script`, `postmsg`, or walking into a trigger area).
- `interact dallis` toggles or unlocks a named door. `interact <character>`
  talks to a character, and `interact dallis with allis_key` uses a key from
  `P` inventory (backpack or equipment) on a locked door. Dialogue starts on
  the next tick or `step`.
- `step 10` advances 10 ticks while the console stays paused.

Useful inspection commands: `help`, `help item`, `status`, `pos`, `events 20`,
`errors 20`, `item find apple`, `item list`, `quest list`, `map list`,
`character list`, `character info P`, `status list P`, `vig list`, and
`flag list`.

## Implementation and state synchronization notes

- `GameSession::execute_debug_command` returns `DebugCommandOutput { lines,
  effect }`. Empty input returns no lines and `DebugConsoleEffect::None`.
  Effects are `None`, `SetPause(bool)`, `ClearOutput`, and `Step(u32)`.
- The console state machine echoes commands, applies effects, and intercepts
  local `history`. It stores transcript/history as UI state only. The console
  does not save state and is not part of the session snapshot.
- `step` only returns an effect. Only the window loop can apply it through the
  full normal tick path (`advance_game_tick`). Modal screens and the combo
  editor stop stepping.
- `item add` snapshots the item pool, the character inventory entry including
  its absent state, and pending event length. A failed `AwardOb` restores all
  three. An inventory-less character returns to having no inventory entry.
  `item remove` clears equipment references to deleted stacks. `item drop`
  builds a full plan first, so a rejected nested partial drop changes no
  stack.
- `quest add`/`addscroll` update an existing id in place and preserve entry
  order. `quest complete` keeps order, title, body, and `field_b`. Hook quest
  counts stay synchronized.
- Teleports refresh AI actors, animations, WSFX, sidebar-derived state, and
  world target. They clear cart/interaction/transition state. The teleport
  rectangle tracker suppresses an immediate bounce at the destination.
- `set <target> hp` uses coherent death/respawn handling. Living-to-zero
  transitions use the shared death pipeline, including player respawn-on-zero
  and skipped-damage errors. If player respawn-on-zero triggers, debug revive
  cleanup runs at the respawned HP. Reviving from dead clears combat slots and
  targets, AI controllers/targets/velocity, damaged bit/damaged flags,
  hurt/death animation requests, death animation, and player game-over/death
  flags while keeping the requested HP. `cleanup_debug_revive` owns this
  cleanup.
- `damage` and `character kill` for `P` use `apply_session_normal_damage` and
  normal combat events. `heal` clamps HP to max HP and updates HP directly,
  syncs AI/animation state and the sidebar, and pushes a HUD message for `P`
  when HP increases. It emits no `CombatEvent::DamageApplied` and no pending
  session event.
- Status and affliction helpers detect capacity rejection and record no event
  on failure. Accepted operations push `ItemEffectEvent` values into pending
  session events and refresh the sidebar. Refreshing an existing status slot
  works at capacity. Item-use and magic status callers also report capacity
  rejection without a false `StatusApplied` event.
- Flag attunement synchronization updates the stored player spellbook and
  refresh sidebar state. Removing an attunement flag revokes the school's
  named spells even when the character learned one individually.
- `vig list`, `vig run`, and `vig try` use the active registered table for the
  current map, not every parsed script. Duplicate active definitions show a
  warning. Registration order decides the winner.
- `script`/`exec` changes entity or inventory state without ticking. The
  command refreshes AI, sidebar, WSFX, and world target immediately.
- `walk` resolves the named point with `world_named_position`, then calls
  `execute_action("MoveC", &["P", canonical, mode])`. The lowercase canonical
  mode sets `force_run`: `walk` sets `Some(false)` and `run` sets `Some(true)`.
  The command validates the map, `P` state, and point before dispatch.
- `attack start` calls `sync_ai_from_entities` before actor and guard checks.
  It rejects live guards (locked, frozen, busy, existing Attack controller)
  before it calls `execute_action("AttackDemo2", ...)`. It verifies that an
  `Attack` controller was installed.
- `attack stop` validates that `who` exists before `execute_action("StopC",
  &[who])`. When a target token is given, it requires an active `Attack`
  controller on `who`, resolves the target, and requires it to match the
  current attack target case-insensitively before any mutation. It then
  clears character AI target, movement target, and behavior;
  AI actor controllers, target, and velocity; the combat actor slot; and
  pending action hits. It refreshes AI, sidebar, WSFX, and world target.
- Targeted `interact` resolves candidates from characters, active-map doors,
  active-map objects, active world items, and carts. It checks exact names
  before item-type aliases. It sets the resolved `WorldTarget` and calls
  `interact_with_world_target`, so normal range checks and interaction rules
  apply. `WorldTarget::Object` uses the normal object path: container search
  for containers and pickup for loose entity objects. Static level models and
  `rtr.dat` `c_i_*` clickable entries are not entity targets. The engine has
  no lever, switch, or generic object-use action, so `interact` does not
  operate them. Scripted puzzle levers, switches, and message-driven VIGs
  require their script, VIG, area, or command path.
- Item-on-target checks item lookup, `P` inventory via `player_has_key`
  (backpack or equipment), range, locked state, and door key list. When the
  item's item-use spec has a `key_door` marker, it calls
  `ItemEffectRuntime::apply_item_use`, pushes the resulting
  `ItemEffectEvent::KeyDoorHook` into pending session events, and appends one
  `ItemUseOutcome` to the item-use log. It then calls
  `unlock_door_with_key` once, which emits one `DoorTransition`. The key is
  not consumed, and no second transition or event is emitted. Keys whose
  item-use callback is empty still unlock if `door.keys` lists them, matching
  the E/Q door interaction path. Pending events move to the event log on a
  tick, so `events` shows them after `step`.
- Console map changes refresh world resources, the map model, and camera state
  immediately while the console keeps simulation paused. Any non-empty console
  submit sets a one-shot submitted-command flag. The window drains it after
  key handling to run the same non-tick map observation and world/camera
  refresh used for map changes. Whitespace-only submits do not set it.

## Tests

Focused synthetic tests:

- `tests/cases/core_session/debug_console.rs` has 15 tests.
  - `debug_core_parser_help_status_pos_step_events_and_errors`: parser,
    quotes/escapes, help, clear/pause/resume, step effects/errors, status, pos,
    events/errors, and clear-errors.
  - `debug_items_find_add_list_equip_remove_use_and_drop`: item find limits,
    add/list, equip/unequip, remove across equipment, use, and drop/split.
  - `debug_quests_add_update_complete_reactivate_delete_list_and_show`: quest
    add/update/reactivate/complete/delete/list/show.
  - `debug_maps_info_travel_load_goto_and_teleport`: map list/info, tile/raw
    teleport, z clamping, bounds, warnings, named-point goto, cleanup, travel,
    and load.
  - `debug_dialogue_vigs_and_script_commands`: spawn NPC, talk/postmsg,
    choices, skip/cancel, VIG list/run/try, and raw script/exec.
  - `debug_characters_set_stats_damage_heal_status_and_affliction`: spawn and
    list/info, set clamping, death and revive paths, set-stat, damage, heal
    with no combat event, statuses, afflictions, kill/remove.
  - `debug_magic_commands_and_flags_including_attunement_sync`: attune, learn,
    list, cast with target and `-`, Seculorum, flags, and attunement sync
    including independently learned spell clearing.
  - `debug_item_add_transaction_nested_drop_and_missing_inventory`: failed
    add rollback including inventory-less targets, partial nested drop
    rejection, full nested drop, and missing inventory error.
  - `debug_status_capacity_rejection_and_event_stream`: 32-status and
    64-affliction capacity rejection, refresh at capacity, item-use/magic
    capacity rejection without false events, clear events, and event stream
    visibility.
  - `debug_vig_active_map_registration_and_duplicate_resolution`: active map
    table only, readable conditions, duplicate warning/winner, and map-load
    table swap.
  - `debug_walk_command_controllers_movement_modes_and_errors`: MoveTo
    controller, destination, default walk and run mode, movement ticks and
    arrival within the AI arrival radius, case-insensitive input, missing
    point or mode errors, rejected locked/frozen/busy walks that preserve the
    active controller, dead `P` error, and missing map error.
  - `debug_attack_start_stop_controllers_errors_and_combat`: Attack controller
    and target, tick attack requests and damage, stop cleanup of controller,
    target, velocity, and combat slot, no more damage or requests after stop,
    matching optional target stop, mismatch and not-attacking target errors
    without mutation, case-insensitive start and stop,
    self/missing/dead/frozen/locked/busy/duplicate guard errors, usage errors,
    and unknown subcommand error.
  - `debug_interact_targets_doors_keys_objects_and_errors`: character talk,
    door toggle, locked door error, missing/wrong/backpack/equipped-key item
    use, key not consumed, one `KeyDoorHook` event and one `DoorTransition`
    plus item-use log entry, unsupported item target, named object pickup and
    out-of-range error, container search, world-item pickup, placement-name
    resolution, cart name and numeric-ID board/leave, ambiguous and missing
    target errors, bare nearest interaction, empty-map error, and usage error.
- `tests/cases/ui_text_cli/debug_console.rs` has 8 tests.
  - `closed_console_ignores_keys_and_backquote_opens_paused`
  - `typing_filters_controls_caps_input_and_submits_commands`
  - `history_navigation_and_local_history_command_are_deterministic`
  - `scroll_clamps_output_cap_and_clear_reset_console`
  - `pause_resume_commands_update_paused_state_and_output`
  - `step_command_records_pending_request_without_advancing_session`
  - `representative_backend_commands_run_through_console_input`
  - `console_overlay_renders_deterministically_and_reacts_to_state`
- Window routing and gating helpers in `src/app/window.rs` tests cover gameplay
  tick gating, console pointer blocking, dispatch scope, input-grace priority,
  software cursor hiding, state-change detection, Backquote/Escape suppression,
  submit-refresh helpers, hover visibility, and the shared fallback panel
  pixels.

Ignored real-data tests in `tests/cases/real_data/debug_console_real_data.rs`
(4 tests) cover core/item/quest/flag/map commands, dialogue/VIG/script
commands and real key input, character/status/magic commands, and
walk/attack/targeted-interact commands against the original data root when
`SOULBRINGER_GAME_DIR` is set. The fourth test,
`real_debug_walk_attack_and_targeted_interact`, covers a real named-point
`MoveC` run, a real `Attack` controller on a spawned cinfo target, stop
cleanup, a real NWOBJ object interaction, targeted `ALLIS` talk, an
unsupported item-on-target error, and real `dallis` door interaction with
locked-door missing/wrong-key errors, key unlock events, and toggle.

Focused counts at this implementation: `core_session` debug module 15 tests
and `ui_text_cli` debug module 8 tests. Run the default and ignored suites
through the normal project verification flow after documentation changes.

## Known limitations

- Windowed-only tool. There are no replay script events and no headless
  command path.
- Always compiled with no config key and no `--parity` gate. Closing the
  console leaves default frames and replay unchanged, but console commands
  mutate live state and an open console changes windowed frames.
- Commands mutate live session/save state without confirmation or undo. Keep
  backups and use a scratch save directory.
- `talk` and `interact <character>` post the interaction topic, but dialogue
  starts only on a tick or `step`. Closing the console or using `step`
  advances the wait.
- `walk` and `attack start` change controller state immediately, but movement
  and attacks advance only on ticks. The console starts paused on each open.
  Use `resume`, `step`, or close the console to advance movement, attacks, and
  dialogue.
- `interact <target> with <item>` supports locked doors only. Other target
  types return an error. The key must be in `P` inventory (backpack or
  equipment), and unlocking does not consume it. When the item has the normal
  key-door item-use action, the command records one `KeyDoorHook` event and
  one item-use log entry and emits one `DoorTransition`.
- `attack stop <who> <target>` requires the target to resolve and match the
  current attack target. Omit the target to stop whatever `who` is attacking.
- `WorldTarget::Object` covers top-level NWOBJ entity objects only. A
  non-container object is picked up and a container opens. `interact` does not
  operate levers, switches, or generic world-object state. Static level models
  and `rtr.dat` `c_i_*` clickable entries are not entity targets. Scripted
  puzzle levers, switches, and message-driven VIGs currently require their
  script, VIG, area, or command path (for example `vig run`, `script`,
  `postmsg`, or walking into a trigger area).
- `heal` is a direct HP update clamped to max HP with no
  `CombatEvent::DamageApplied` event. AI/animation state and the sidebar sync
  directly. `P` gets a HUD message when healed.
- Partial drops from nested container stacks are rejected before mutation.
  Drop the full nested stack or change the count.
- `character remove P` is rejected. Player removal is not supported.
- The console starts paused on each open. Reopening after `resume` starts
  paused again.
- Input line, output transcript, and command history have fixed caps. Long
  lines truncate visually. Input is append-only with no caret movement,
  clipboard, or tab completion.
- Mouse clicks and drags do not move the player or rotate the camera while
  the console is open, even while simulation is resumed. The overlay captures
  gameplay keyboard and pointer input.
- `map load` is a fresh map load with reset semantics. `map travel` preserves
  inventory and player state. Choose the command that matches the test intent.
- `tp` tile coordinates and `--raw` world coordinates use different input
  units and ranges. Raw Z clamps to `u16`.
- There is no console command batching, script file execution, or macro
  recording. `script`/`exec` runs raw script actions one line at a time, not
  console commands.
- Console text is plain ASCII/English with no localizer keys. Lists truncate
  at documented limits. `flag list` has a 100-line cap. `events` and `errors`
  cap at 1024.
- `flag remove` for `f_ATTUNED_*` clears all named spells of that school from
  the stored player spellbook, including spells learned individually.
- At the 32-slot status cap, new status applications fail without a false
  `StatusApplied` event from the console, item-use, or magic paths. Refreshing
  an existing status still works.
