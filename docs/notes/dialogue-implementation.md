# Dialogue Implementation (Phase 4.6)

Status: implemented in `src/dialogue/`. The authoritative behavior research is
`ghidra/notes/dialogue.md`. The public API is re-exported from
`src/dialogue/mod.rs`.

The module is headless. It does not open audio files, render text, or mutate
the world. It owns the transient dialogue state and produces read-only
snapshots for tests and the renderer.

## Module Layout

| File | Contents |
|---|---|
| `src/dialogue/mod.rs` | Public re-exports, `DIALOGUE_COMMANDS`, `handles_command` |
| `src/dialogue/dialogue.rs` | `Dialogue`, timing, choices, flags, message queue, view, `handle_command` |
| `src/dialogue/error.rs` | `DialogueError` |
| `src/dialogue/text.rs` | `TextDictionary`, key validation, Stage 1 `.uni` loading |
| `src/dialogue/profile.rs` | `Profile`, `ProfileRegistry`, `cinfo.dat` parsing |
| `src/dialogue/voice.rs` | `VoicePartMap`, part letters, expected voice paths |

## Public API Summary

### Core State

- `Dialogue::new()` creates empty state with literal text fallback.
- `Dialogue::with_dictionary(TextDictionary)` injects localized text.
- `with_profiles`, `with_timing`, `with_voice_parts`, `with_language`, and
  `with_choice_layout` are builder helpers.
- `tick()` advances the simulation by one deterministic tick.
- `advance_ticks(n)` advances `n` ticks.
- `view()` and `snapshot()` return `DialogueView`.
- `skip_speech()`, `cancel_choice()`, and `skip()` implement input skip and
  abort behavior.

### Lines and Voice

- `say(line_id, portrait)` starts a line and returns `WaitSpeech`.
- `quick_say(line_id, portrait)` starts a line and returns `Completed`.
- `unimportant_say(line_id, portrait)` returns `Dropped` when a line is active.
  Otherwise it starts a line and returns `Completed`.
- `uu_say()` returns `WaitSpeech` when speaking. Otherwise it returns
  `Completed`.
- `is_speaking()` exposes the `SPEAKING` flag.
- `VoicePartMap::insert(line_id, count)` sets a part count in `1..=26`.
- `VoicePartMap::from_voice_dir(dir)` scans `<line-id><letter>.wav` names.
- `voice_file_name(line_id, part)` returns `<line-id><letter>.wav`.
- `voice_file_path(language, line_id, part)` returns
  `data/wavs/vo/<language>/<line-id><letter>.wav`.
- `LineView` exposes `id`, `text_key`, `text`, `speaker`, `portrait`,
  `portrait_slot`, `voice_part`, `voice_file`, `voice_path`, `part_index`,
  `part_count`, `part_elapsed_ticks`, `part_duration_ticks`, `hx_layout`, and
  `important`.

### Choices

- `reset_choice()` sets `Choice = -1`.
- `set_choice_to_exit()` sets `Choice = 0`.
- `menu_exit()` returns true when `Choice == 0`.
- `last_choice()` returns the `Choice` value for `SWITCH Choice`.
- `clear_choices()` removes all rows and clears hover state. Resolving a
  choice menu (selection, cancellation, skip/abort, or terminal `GetChoice`
  interruption/unknown-character path) also clears the rows while preserving
  `Choice` and selection snapshot fields.
- `add_choice(index, text_key)` appends a row in display order. `index` is the
  declared index byte. The list holds at most 16 rows.
- `get_choice(char_id, portrait)` validates the character ID, updates the
  portrait, and activates the menu. It returns `WaitChoice` on success.
- `select_choice_row(row)` writes the row's declared index into `Choice`, then
  clears the menu rows and closes the menu.
- `select_choice_declared(index)` selects the first row with that declared
  index.
- `choice_row_bounds(row)`, `hit_test_choice(y)`, `hover_choice_at(y)`, and
  `click_choice_at(y)` provide the selection and hit-test helpers.
- `cancel_choice()` implements the skip/abort result of `0` and clears the
  menu rows.
- `ChoiceView` exposes `row`, `declared_index`, `text_key`, `text`, `y_top`,
  `y_bottom`, and `hovered`.

### Flags, Portraits, and Messages

- `set_widescreen(bool)`, `widescreen()`
- `set_player_control(bool)`, `player_control()`. Default is `true`.
- `freeze_character(id)`, `unfreeze_character(id)`, `is_frozen(id)`
- `cache_portrait(file)` returns slot `0x6d`, `0x6e`, or `0x6f`.
- `change_profile_portrait(char_id, file)` updates profile or character
  portrait data.
- `post_message(topic)` appends to the 16-slot message queue.
- `clear_message_queue()` removes all queued messages.
- `matches_message_condition(atom)` evaluates the original `MSG-<id>` rule.
- `begin_control_action(id)`, `complete_control_action(id)`, and
  `uu_complete(id, timeout)` implement `UUComplete` wait state.

### Text Lookup

- `TextDictionary::new()` creates an empty dictionary.
- `TextDictionary::from_entries(pairs)` builds a synthetic dictionary.
- `TextDictionary::from_uni(uni, prefix)` builds a dictionary from
  `data::lang::UniFile`. The selected prefix wins over English fallback entries.
- `load_uni_dictionary(path, prefix)` and `load_stage1_dictionary(root)` read
  files through `src/data/lang.rs`.
- `TextDictionary::lookup(key)` matches 6-character keys case-insensitively.
- `is_valid_key(key)` checks for exactly 6 ASCII letters or digits.
- Missing keys, or a missing dictionary, show the requested key as literal
  text.
- `.uni` speaker labels are not stored. `data::lang` keeps only the quoted
  value. A line speaker comes from `ProfileRegistry` instead.

### Profiles

- `Profile::new(id, short_code, portrait, speaker)` creates a profile entry.
- `ProfileRegistry::register_profile` and `register_character` fill the table.
- `ProfileRegistry::load_cinfo(path)` and `parse_cinfo(text)` read the shipped
  `data/cinfo.dat` `START` records.
- Line IDs without an explicit portrait use their first two characters as a
  profile short code. A match selects the profile portrait and speaker.
- An explicit portrait argument can be a character ID, a profile short code,
  or a filename. Unresolved arguments use default slot `0x4E`.

### View Snapshot

`DialogueView` is a stable `Clone + PartialEq + Eq` value with these fields:

- `speaking`, `current_line`, `current_text`
- `speaker`, `portrait`, `portrait_slot`, `hx_layout`
- `choices`, `menu_active`, `selected_row`, `selected_choice`
- `last_choice`, `menu_exit`
- `message_queue`
- `widescreen`, `player_control`, `frozen`
- `cached_portraits`, `tick`

## State Model

| State | Initial value | Source in original |
|---|---|---|
| `speaking` | false | `0x0213f46c` |
| current line | none | line ID `0x0213f44c`, text object, voice letter |
| `choice_result` | 0 | `0x0213f3d4` (`Choice`) |
| choice rows | empty, max 16 | `0x0213f3f0` objects, count `0x0213f448` |
| declared indices | byte per row | `0x0213f430` |
| menu active | false | byte `0x0213f444` |
| selected row/choice | none | `0x02140478` |
| message queue | empty, max 16 | `0x0213f474` and count `0x02140474` |
| widescreen | false | `0x0357dba4` |
| player control | true | `0x006b84e8` |
| frozen characters | empty | `FreezeC` / `UnFreezeC` helper state |
| portrait slot | `0x4E` | `0x021404e0` |
| portrait cache | empty, 3 slots | `0x02140480`, slots `0x6d..0x6f` |
| tick | 0 | deterministic simulation clock |

Dialogue state is transient. Persistent script flags live in the script VM and
the save system. A save boundary does not serialize this state, which matches
the shipped save layout in `ghidra/notes/dialogue.md`.

## Script Command Mapping

`Dialogue::handle_command(name, &[&str])` accepts case-insensitive command
names. `DIALOGUE_COMMANDS` lists the 18 canonical lowercase names. All 18 are
present in `script::commands::ACTION_COMMANDS`.

| Script command | Arguments | Outcome |
|---|---|---|
| `Say` | `<line-id> [portrait]` | Starts an important line. Returns `WaitSpeech`. |
| `QuickSay` | `<line-id> [portrait]` | Starts an important line. Returns `Completed`. |
| `UnimportantSay` | `<line-id> [portrait]` | Returns `Dropped` if speaking. Otherwise starts a non-important line and returns `Completed`. |
| `UUSay` | none | Returns `WaitSpeech` if speaking. Otherwise `Completed`. |
| `ResetChoice` | none | Sets `Choice = -1`. Returns `Completed`. |
| `SetChoiceToExit` | none | Sets `Choice = 0`. Returns `Completed`. |
| `ClearChoices` | none | Removes all choice rows. Returns `Completed`. |
| `AddChoice` | `<index> <text-id>` | Parses index in `0..=255`, adds a localized row. Returns `Completed`. |
| `GetChoice` | `<char-id> [portrait]` | Returns `WaitChoice` while the menu is active. Unknown character writes `Choice = 0`, clears rows, and returns `Completed` with a warning. |
| `Widescreen` | `TRUE\|FALSE` | Sets the widescreen flag. Returns `Completed`. |
| `PlayerControl` | `On\|Off` | Sets the player-control flag. Returns `Completed`. |
| `FreezeC` | `<char-id>` | Adds a frozen character. Returns `Completed`. |
| `UnFreezeC` | `<char-id>` | Removes a frozen character. Returns `Completed`. |
| `CachePortrait` | `<file.bin>` | Caches a portrait in a `0x6d..=0x6f` slot. Returns `Completed`. |
| `ChangeProfilePortrait` | `<char-id> <file.bin>` | Replaces a profile or character portrait. Returns `Completed`. |
| `PostMsg` | `<topic-id>` | Appends to the 16-slot message queue. Returns `Completed`. |
| `ClearMessageQueue` | none | Clears the message queue. Returns `Completed`. |
| `UUComplete` | `<char-id> [timeout]` | Returns `WaitCharacter` while a control action is pending. Otherwise `Completed`. |

All other names return `DialogueError::UnknownCommand`. A `GameSession` or
`ScriptHost` can check `handles_command(name)` before it calls
`handle_command`.

### Integration Contract

The script VM executes commands synchronously. `handle_command` therefore
returns a `CommandOutcome` instead of blocking inside the call:

- `Completed`: no wait is needed.
- `Dropped`: `UnimportantSay` had no effect.
- `WaitSpeech`: pump `Dialogue::tick()` until `is_speaking()` is false.
- `WaitChoice`: show the choice menu. Call `select_choice_row`,
  `select_choice_declared`, or `click_choice_at`, or call `cancel_choice` for
  skip or abort.
- `WaitCharacter { char_id, timeout_ticks }`: call `complete_control_action`
  from the character system, or tick until the timeout expires.

The script host must route these predicates to dialogue state:

- `SPEAKING` -> `Dialogue::is_speaking`
- `MENUEXIT` -> `Dialogue::menu_exit`
- `Choice` in `SWITCH Choice` -> `Dialogue::last_choice`
- `MSG-<id>` -> `Dialogue::matches_message_condition`

The main session still needs to create the dictionary with
`load_stage1_dictionary(game_root)`, load profiles with
`ProfileRegistry::load_cinfo(game_root/data/cinfo.dat)`, map script
`AddCharacter` IDs to profile IDs, load voice part counts if needed, and
connect `CommandOutcome::WaitSpeech` / `WaitChoice` / `WaitCharacter` to the
script scheduler.

## Deterministic Timing

The original engine advances a line from voice audio completion and input
state. This module has no audio, so it uses `TimingModel`:

```text
duration(characters) = max(min_ticks_per_part,
                           fixed_ticks_per_part + characters * ticks_per_character,
                           1)
```

The default is `ticks_per_character = 1`, `fixed_ticks_per_part = 0`, and
`min_ticks_per_part = 1`. A line with `N` characters lasts `N` ticks.

Characters are divided across voice parts with `chars_for_part`. Earlier parts
get one extra character when the count does not divide evenly. Each part uses
the duration formula for its character count. When a part ends, the part letter
advances from `a` to `b` to `c` and the next expected voice file is exposed. The
line completes after the last part.

This timing is a deterministic stand-in. It is not measured audio length.

## Verified Behavior and Simplifications

### Mirrors Verified Engine Behavior

- `Say` and `QuickSay` overwrite the active line as an important line.
  `UnimportantSay` is dropped while `speaking` is true.
- `UUSay` waits for `speaking` to clear.
- `Choice` starts at `-1` after `ResetChoice` and at `0` after
  `SetChoiceToExit`. `MENUEXIT` is true only when `Choice == 0`.
- Choice rows keep display order. Selection writes the declared index byte,
  not the row number.
- `GetChoice` validates the character ID. Unknown IDs write `0`, clear rows,
  and record the original warning text.
- Original scripts build a fresh menu in each `WHILE !MenuExit` iteration:
  `ClearChoices`, conditional `AddChoice` rows, `AddChoice 0 <exit-text>`,
  `GetChoice`, then `SWITCH Choice`. The original engine does not clear the
  row count on selection, `GetChoice` return, or dialogue end; scripts call
  `ClearChoices` explicitly and the renderer draws rows only while the
  menu-active byte (`0x0213f444`) is set. This implementation clears resolved
  menu rows in `Dialogue` and also gates the text-overlay cache view by
  `menu_active`, so stale rows never appear during later lines or
  conversations while `Choice` and selected-row snapshot fields remain
  intact.
- Choice capacity is 16 rows. The message queue capacity is 16 entries of at
  most 255 bytes plus NUL.
- `PostMsg` queues a topic. `MSG-<x>` matches queued `<x>` or `<x>` without its
  first character, case-insensitively.
- Line text comes from 6-character keys. The `.uni` speaker label is discarded.
- The default portrait slot is `0x4E`. Cached portraits use `0x6d`, `0x6e`,
  and `0x6f`, with `.bin`/`.b16` extension-insensitive comparison.
- Line IDs starting with `Hx`, `hx`, or `HX` set the special layout flag.
- Voice filenames follow `<line-id><letter>.wav` under
  `data/wavs/vo/<language>/`.
- `FreezeC`, `UnFreezeC`, `Widescreen`, `PlayerControl`,
  `CachePortrait`, `ChangeProfilePortrait`, and `ClearMessageQueue` update
  state directly.

### Explicit Simplifications and Open Choices

- Audio is not opened or played. Voice part counts are injected or scanned from
  filenames. The original engine may infer parts from voice data at runtime.
- The portrait cache replaces the least recently used slot when all three
  slots are occupied. The exact original reuse policy was not proven in
  `ghidra/notes/dialogue.md`.
- The profile short-code and character mapping comes from an injectable
  `ProfileRegistry`. `load_cinfo` reads the shipped `cinfo.dat` records.
  Character IDs are mapped by the caller because `AddCharacter` belongs to the
  script and entity layers.
- `GetChoice` with an empty choice list returns `EmptyChoiceList`. The
  original handler would idle in its input pump.
- `ChangeProfilePortrait` on an unknown target stores a direct character
  portrait override instead of failing.
- `UUComplete` uses `begin_control_action` and `complete_control_action` as the
  character-system seam. A timeout is measured in dialogue ticks.
- Message queue overflow returns `MessageQueueFull` instead of writing past the
  original fixed buffer.
- A declared choice index outside `0..=255` is rejected with
  `InvalidChoiceIndex`. The original code stores only the low byte.
- The choice hit-test layout uses configurable `ChoiceLayout` defaults. The
  renderer can supply the real text-box geometry with `set_choice_layout`.
- `UnimportantSay` with invalid arguments still returns an argument or key
  error. A valid line ID that arrives while speaking returns `Dropped`.

## Errors

`DialogueError` covers these cases:

- `UnknownCommand` for names outside `DIALOGUE_COMMANDS`.
- `InvalidArgument` for bad argument counts, bad booleans, bad numbers, empty
  filenames, and empty or oversized topics.
- `InvalidKey` for line IDs or choice text IDs that are not 6 ASCII letters or
  digits.
- `ChoiceListFull`, `InvalidChoiceIndex`, `InvalidChoiceRow`,
  `ChoiceNotFound`, `EmptyChoiceList`, and `ChoiceMenuNotActive` for choice
  errors.
- `MessageQueueFull` for the 17th queued message.
- `InvalidCharacterId` for empty or malformed character IDs.
- `InvalidVoicePartCount` for part counts outside `1..=26`.
- `InvalidState` and `Data` as reserved typed errors for future session hooks
  and localization file failures.

All command paths return `Result`. Invalid input does not panic.

## Tests and Results

Test files:

- `tests/dialogue.rs`: 17 tests for lines, blocking rules, timing, multi-part
  voices, choice flow, 16-row limits, hit testing, localization, dictionary
  loading, portraits and profiles, flags, message queue, view snapshots,
  `UUComplete`, errors, and the command registry.
- `tests/dialogue_script.rs`: 4 tests that drive real script text through
  `ScriptVM` with a `ScriptHost` adapter over `Dialogue`. The tests execute the
  canonical `ResetChoice` / `WHILE !MenuExit` / `AddChoice` / `GetChoice` /
  `SWITCH Choice` / `SetChoiceToExit` pattern and check `SPEAKING`, `UUSay`,
  and `Wait` behavior.
- `tests/dialogue_real_data.rs`: 1 ignored original-data test, gated on
  `SOULBRINGER_GAME_DIR`. It loads the English Stage 1 dictionary, resolves
  keys from `ash.s` and `eriv.s`, checks the profile table from `cinfo.dat`, and
  checks the real voice directory scan.

Commands and results:

- `cargo test dialogue`: 21 passed, 0 failed, 1 ignored.
  - `tests/dialogue.rs`: 17 passed.
  - `tests/dialogue_script.rs`: 4 passed.
  - `tests/dialogue_real_data.rs`: 1 ignored.
- `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer cargo test --test dialogue_real_data -- --ignored`: 1 passed.
- `cargo test`: 229 passed, 0 failed, 11 ignored across all targets.
- `rustfmt --edition 2024` ran on all files under `src/dialogue/` and
  `tests/dialogue*.rs`. `cargo fmt --check` reported diffs only in unrelated
  concurrent files under `src/save/`.

## P8.8.3 Update — Multi-Part Subtitle and Voice Segments (Issue #113)

Status: implemented in `src/dialogue/`, `src/audio/engine.rs`, `src/app/common.rs`,
`src/session/mod.rs`, and the dialogue/audio/app test suites. Headless play and
replay remain deterministic and silent; windowed play now requests every voice
part of a long split-subtitle line in order.

### Source and original-data evidence

- The original text object constructor (`0x4559d0`) initializes the chunk field
  `+0x7c` to `0xc8` (200 characters).
- `0x5e1104` localizes the full line into `text+4`, sets `text+0x74 = 0`, and
  calls `0x621af4` to extract the first displayed subtitle chunk into `text+0`.
  `0x621af4` takes up to a 200-character window; if the window passes the end
  of the text it takes the remainder, and if fewer than 10 characters would
  remain it snaps to the end. It splits after the last `.` in the window, else
  the last `,`, `?`, or `!`, else the last space, else the window edge.
- `0x454e34` advances a line: it calls `0x621af4` for the next chunk, increments
  the part letter (`a`, `b`, `c`, ...), and calls `0x54b1b8` with
  `<line-id><letter>` to play the next voice file. When no text remains it
  stops the voice and clears the speaking flag.
- `0x4513c4` (with helper `0x451464`) arms the part timer from the resolved WAV
  file duration rather than from text character counts.
- Shipped `/data/wavs/vo/english/` contains 1,265 files: 1,264
  `<6-char-line-id><letter>.wav` files and one `test.wav`. The 1,264 voice
  files form 1,055 line groups: 875 single-part and 180 multi-part lines
  (152 two-part, 27 three-part, and 1 four-part; 389 part files total).
- All 1,055 voice line IDs resolve in `Stage1`; for every group the splitter
  produces the same number of chunks as shipped voice files, and the chunks
  concatenate back to the full dictionary text. All 1,000 distinct script
  `Say`/`QuickSay`/`UnimportantSay` line IDs have a part `a` voice file; 171
  script line IDs are multi-part.
- `english_wavs_stage1.uni` transcript parts concatenate exactly to the full
  Stage1 text for 173 of the 180 multi-part lines; the other 7 have small game
  text edits with the same part count and split boundaries.
- Affected Eriv examples: `ah004b` splits into three parts (83 + 191 + 70
  characters) matching `ah004ba.wav`/`ah004bb.wav`/`ah004bc.wav`; `ah004d`
  splits into two parts (198 + 47) matching `ah004da.wav`/`ah004db.wav`;
  single-file `Hx0001` remains one 86-character part.

### Implementation

- `src/dialogue/voice.rs`: added `VOICE_SUBTITLE_CHUNK_CHARS = 200`,
  `split_subtitle_parts(&str) -> Vec<String>` implementing the original
  chunker, and `VoicePartMap::explicit(&str) -> Option<u8>`.
- `src/dialogue/dialogue.rs`: `start_line` uses `split_subtitle_parts` by
  default; explicit `VoicePartMap` entries keep the injectable even-split
  behavior. `CurrentLine` stores all part chunks, `LineView` exposes
  `part_text` and monotonic `sequence`, and `DialogueView.current_text` is the
  current chunk shown by the subtitle overlay. `tick` advances chunks and voice
  letters together using each chunk's character count. Added
  `set_active_part_duration_ms` for windowed WAV-backed timing and
  `DIALOGUE_TICK_MS = 100`.
- `src/audio/engine.rs`: added `AudioEngine::voice_part_duration_ms` to probe
  and cache resolved voice WAV durations. `with_backend` now forwards an
  explicit `config.voice_language` to the backend at construction.
- `src/app/common.rs`: `AudioRuntime::route_dialogue` probes the part WAV
  duration, mirrors it into the session dialogue part timer, and passes it to
  the session audio voice. Its part identity key now includes the line
  `sequence`, so repeating the same line restarts voice audio. Missing WAVs
  fall back to the deterministic text timing and later parts still start.
- `src/session/mod.rs`: `skip_cutscene` stops the active session voice with
  `StopCommand` and drains the stop event.
- Tests: `tests/cases/core_data/dialogue.rs` covers splitter rules, part
  progression, subtitle chunks, duration overrides, and sequence resets.
  `tests/cases/media_runtime/app_audio_cutscene.rs` covers three-part playback
  with WAV durations, subtitle chunk synchronization, skip during part `b`
  (no later part starts), a missing middle part still playing part `c`, and
  `skip_cutscene` stopping dialogue voice immediately.
  Ignored real-data tests cover all 1,055 shipped voice groups, affected
  `ah004b`/`ah004d`/`Hx0001` lines, headless GameSession part progression, and
  a Null-backend `AudioRuntime` run playing all three `ah004b` parts with real
  WAV durations and stopping on skip.

## Choice Lifecycle Fix

The previous renderer-only path left resolved choice rows in `DialogueView`
and in the text overlay view. During later `Say` lines or a new conversation,
the overlay mapped every stored row, so old choices appeared under unrelated
dialogue text even though the menu was not active.

Parity evidence:

- `ghidra/notes/dialogue.md` and the original script corpus show the choice
  count is cleared only by `ClearChoices` (`0x5ec460`) and `0x54aa80` (the
  conversation-menu test helper at `0x4cd...`). `GetChoice`, selection hit
  handling (`0x58def0`), and the end of a talk VIG do not clear the list.
- Every shipped `GetChoice` site (65 in 65 menu loops) has a matching
  `ClearChoices` at the start of the loop, followed by conditional
  `AddChoice` rows and the exit row.
- The draw routine (`0x549e40`) draws choice rows only when `0x0213f444`
  is set; while speaking without an active menu it draws only the line
  (`0x54a590`).

Implementation:

- `Dialogue::select_choice_row`, `Dialogue::cancel_choice`, and the terminal
  `GetChoice` paths (skip/abort entry and unknown character) clear rows after
  capturing the result/selection snapshot.
- `clear_choices` and `ClearChoices` remain available and leave `Choice`
  untouched. `ResetChoice`/`SetChoiceToExit` still only update `Choice`.
- `dialogue_view_from_session` and `draw_fallback_dialogue` expose choice rows
  only while `menu_active` is true.
- Tests cover selection, `Leave` (`Choice=0`), cancellation, skip/abort entry,
  unknown characters, repeated ask-again loop rebuilds, and sequential
  conversations in `tests/cases/core_data/dialogue.rs`,
  `dialogue_script.rs`, and `tests/cases/core_session/session_integration.rs`.

Verification (2026-12-19):

- `cargo test --test core_data -- --test-threads=1`: 248 passed.
- `cargo test --test core_session -- --test-threads=1`: 136 passed.
- `cargo test --test ui_text_cli -- --test-threads=1`: 129 passed.
- `cargo test --test render_gpu fade_transitions -- --test-threads=1`: 5
  passed.
- `cargo test --lib -- --test-threads=1`: 214 passed, 1 ignored.
- With `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:
  `dialogue_real_data` ignored suite 4 passed; `real_debug_dialogue_vigs_scripts_and_console_state`
  1 passed.
- `rustfmt --edition 2024 --check` passed on the changed Rust files.

## Remaining Work for Session Integration

1. Create `Dialogue` in `GameSession` with the Stage 1 dictionary and the
   shipped profile table.
2. Bridge `AddCharacter` or entity profile data into `Dialogue::register_character`.
3. Call `handles_command` / `handle_command` from the `ScriptHost` action path
   and map `CommandOutcome` to script waiting or yielding.
4. Route `SPEAKING`, `MENUEXIT`, `Choice`, and `MSG-<id>` predicates to dialogue
   state.
5. Pump `Dialogue::tick()` from the session tick loop, or pump it in a blocking
   wait loop, and feed pointer Y into `hover_choice_at` / `click_choice_at`.
6. Connect character control actions and actor freeze flags to entity state.
7. Feed `DialogueView` fields to the renderer: line text, speaker, portrait
   slot, choice rows and bounds, and widescreen geometry.
