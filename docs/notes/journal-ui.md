# Journal, Quests, and VIG Polling (#81)

Status: implemented, 2026-12-19. This note covers the typed quest log
semantics, the journal screen with the original `qst` tile layout, the
multi-map quest-chain test, and the all-map VIG polling audit fixes. Remaining
gaps are listed at the end.

## Files

| Path | Role |
|---|---|
| `src/session/presentation.rs` | `QUEST_ACTIVE` (`1`), `QUEST_COMPLETED` (`0`), `QuestEntry { id, title, body, field_a, field_b }`, `QuestLog` ordered store, `is_completed`, `mark_completed`, `add`, `complete`, `delete`, active/completed counts |
| `src/session/host.rs` | `QLAdd`/`QLAddScroll`, `QLRemove`, `QLDelete` handlers, `character_control_complete` LookAt completion rule, missing-character `StopC` recorded no-op |
| `src/session/script_state.rs` | `QUESTLOG` payload decoder/encoder over three counted strings plus two `u32` fields per entry |
| `src/session/persistence.rs` | Loads `QUESTLOG` into `quest_log`, writes canonical payload when state differs from the baseline |
| `src/session/mod.rs` | `quest_log()` accessor, `vig_trigger_counts()`/`clear_vig_trigger_counts()` transient map, map/load reset |
| `src/app/screens.rs` | `JournalState`, `sync_journal_state`, `journal_view_from_session`, `JournalLayout`, journal input and pointer hit-testing |
| `src/app/window.rs` | `open_journal_screen`, `sync_journal_screen`, draw and input dispatch, `J` toggle close |
| `src/text/render.rs` | Lazy cached `TileBackground::Journal` from six `qst*.b16` pages |
| `src/text/layout.rs` | `ScrolledTextLayout` and `layout_text_scrolled` wrapped/clamped body layout |
| `src/text/screens.rs` | `JOURNAL_*` constants, `JournalScreenView`, `JournalEntryRowView`, `JournalLayout::{Vanilla,Fallback}`, `draw_journal_screen`, localizer fallbacks, strike-through, scrollbar |
| `src/text/mod.rs` | Re-exports journal view, layout, geometry, and draw helpers |
| `examples/ui_screens_demo.rs` | Seeds one active and one completed long journal entry and renders `captures/ui/journal.png` |
| `tests/cases/ui_text_cli/journal_ui.rs` | 3 focused synthetic tests for state, views, layout hit-testing, strike-through, and scrolling |
| `tests/cases/ui_text_cli/ui_screens.rs` | Existing 5 default screen tests include journal navigation, entry hit testing, and deterministic rendering |
| `tests/cases/core_session/session_closure_p1.rs` | Updated quest semantics tests for add/update/scroll/remove/delete, reactivation, and save/load |
| `tests/cases/core_session/vig_polling_fixes.rs` | 5 synthetic VIG regression tests |
| `tests/cases/real_data/content_playthrough_real_data.rs` | New ignored real-data multi-map quest chain `nforest -> faith1 -> stemptop` |
| `tests/cases/real_data/journal_ui_real_data.rs` | Ignored real-data original `qst` layout, completed strike-through, and body scroll render test |
| `tests/cases/real_data/tile_backgrounds_real_data.rs` | Ignored real-data journal/spell tile composition, `SPELLEX.BIN`, caching, and release test |
| `tests/cases/research_audit/vig_polling_audit.rs` | Ignored real-data all-map VIG polling audit with exact triaged baseline |

## Quest log semantics

The `QUESTLOG` save section stores one state field and one origin field per
entry. `field_a` is the quest state and `field_b` is the origin:

| Constant or command | `field_a` | `field_b` | Entry behavior |
|---|---:|---:|---|
| `QUEST_ACTIVE` | `1` | - | Entry is active |
| `QUEST_COMPLETED` | `0` | - | `QuestEntry::is_completed()` is true |
| `QLAdd <id> [title] [body]` | `1` | `0` | Adds an active entry, or updates the existing case-insensitive id in place |
| `QLAddScroll <id> [title] [body]` | `1` | `1` | Same as `QLAdd` with origin flag `1` |
| `QLRemove <id>` | `0` | preserved | Marks the entry completed in place |
| `QLDelete <id>` | - | - | Unlinks and removes the entry from the log |

- A duplicate `QLAdd` or `QLAddScroll` keeps the original list position and
  overwrites title, body, `field_a`, and `field_b`. This reactivates a
  completed entry at the same position.
- `QLRemove` keeps order, title, body, and `field_b`. A completed
  `QLAddScroll` entry retains `field_b = 1`.
- `QLDelete` removes the matching case-insensitive id. Missing ids are
  no-ops in both commands.
- `active_count()` and `completed_count()` are derived from `field_a`.
- `decode_quest_log` reads `id`, `title`, `body`, `field_a`, and `field_b`.
  `encode_quest_log` writes the same layout. The byte payload is unchanged
  when the quest log matches the baseline, so untouched original saves keep
  byte-identical `s_script.sav` files.

**Legacy save risk.** Generated saves and some older saves from before #81
wrote `field_a = 0` for active quest entries. Such entries now load and
render as completed because `field_a == 0` is also the completed value. No
safe automatic migration exists: the loaded data cannot distinguish an old
active entry from a completed entry. The codec is unchanged and preserves
the stored `field_a` value.

## Journal screen

### Original tile background

`TileBackground::Journal` composes the 640 x 480 background from six 256 x
256 `qst` `.b16` pages when all pages exist:

| Material | File |
|---:|---|
| `0x66` | `qsttlu.b16` |
| `0x67` | `qsttmu.b16` |
| `0x68` | `qsttru.b16` |
| `0x69` | `qstblu.b16` |
| `0x6A` | `qstbmu.b16` |
| `0x6B` | `qstbru.b16` |

The composed texture is lazy and cached for hits and misses. A decode or
renderer error propagates instead of filling the cache. `TextUiAssets::release`
releases the cached texture. Missing pages select `JournalLayout::Fallback`.

### Geometry

The original `qst` background has a measured clean parchment field roughly
`x = 105..534`, `y = 57..377` between the header and footer bands. Widget
rectangles inside that field are documented approximations.

| Zone | Constant or function | Geometry |
|---|---|---|
| Vanilla content field | `JOURNAL_VANILLA_CONTENT_RECT` | `Rect::new(105.0, 57.0, 429.0, 320.0)` |
| Vanilla title | `JOURNAL_VANILLA_TITLE_RECT` | `Rect::new(112.0, 8.0, 344.0, 26.0)` |
| Vanilla subtitle | `JOURNAL_VANILLA_SUBTITLE_RECT` | `Rect::new(112.0, 30.0, 420.0, 16.0)` |
| Vanilla Back label | `JOURNAL_VANILLA_BACK_RECT` | `Rect::new(536.0, 12.0, 64.0, 24.0)`; click closes |
| Vanilla list column | `JOURNAL_VANILLA_LIST_RECT` | `Rect::new(114.0, 82.0, 150.0, 268.0)` |
| Vanilla visible rows | `journal_vanilla_entry_rect(index)` | `x = 114`, `y = 82 + index * 19`, `150 x 18`, 14 rows |
| Vanilla detail pane | `JOURNAL_VANILLA_DETAIL_RECT` | `Rect::new(276.0, 82.0, 246.0, 268.0)` |
| Vanilla detail title | `JOURNAL_VANILLA_DETAIL_TITLE_RECT` | `Rect::new(284.0, 88.0, 230.0, 24.0)` |
| Vanilla scrollable body | `JOURNAL_VANILLA_BODY_RECT` | `Rect::new(284.0, 116.0, 222.0, 226.0)` |
| Vanilla footer | `JOURNAL_VANILLA_FOOTER_RECT` | `Rect::new(112.0, 388.0, 416.0, 16.0)` |
| Fallback panel | `JOURNAL_PANEL_RECT` | `Rect::new(24.0, 24.0, 592.0, 432.0)` |
| Fallback visible rows | `journal_entry_rect(index)` | `x = 36`, `y = 76 + index * 23`, `180 x 22`, 14 rows |
| Fallback detail panel | `JOURNAL_BODY_RECT` | `Rect::new(226.0, 76.0, 378.0, 344.0)` |
| Fallback footer | `JOURNAL_FOOTER_RECT` | `Rect::new(36.0, 430.0, 568.0, 22.0)` |

The fallback body text area is the detail panel inset by 8 px horizontally,
offset 34 px down, and inset by 8 px at the bottom. The fallback close button
uses `OVERLAY_CLOSE_RECT`.

Selected and hovered rows use `JOURNAL_SELECTED_FILL` and
`JOURNAL_HOVER_FILL` (fallback uses the shared row fills). Completed row
titles use `SCREEN_TEXT_MUTED`. Completed row titles and the completed detail
title get a 1 px strike-through line. The scrollbar uses `JOURNAL_SCROLL_TRACK` and
`JOURNAL_SCROLL_THUMB`, with a proportional thumb and a 6 px minimum height.
The scrollbar is drawn at the right edge of the body area. These fills,
colors, and placements are approximations, not pixel parity.

### Fonts and localization

- Entry titles and bodies use `FontRole::Journal` (`phil.fnt`) when that font
  is loaded, otherwise `FontRole::Interface` (`5pxy.fnt` below width 1000,
  `16xy.fnt` at 1000 or more).
- Titles and detail titles use `FontRole::MainMenu` (`magc.fnt`).
- The localizer optionally loads `e_panel.uni`, `e_stage1.uni`/`stage1.uni`,
  `e_obj.uni`, `e_objact.uni`, and `e_qltext.uni` from `data/lang/english`.
- The header title resolves `e_pan182` with the view title or `"Journal"` as
  fallback. The header Back label resolves `e_pan167` with `"Back"` as
  fallback.
- Entry titles, body text, and detail titles resolve through the localizer.
  Keys such as `e_qltNNN` and `e_qlbNNN` from `e_qltext.uni` are localized.
  Literal strings pass through.
- An empty body renders `"(no text)"`. An empty log renders
  `"(no journal entries)"`.
- The subtitle (area, entry count, active and completed counts), footer, and
  empty-state strings are literal English and are not localized yet.

## Live state, controls, and persistence

`JournalState` holds `selected`, `hovered`, `scroll_top`, `entry_count`,
`body_scroll`, `body_max_scroll`, and `layout`. `sync_journal_state` reads the
live `session.quest_log().len()` and clamps selection, visible window, hover,
and body scroll. `sync_journal_screen` in the window also measures the
wrapped body with `journal_body_scroll_limit` using the loaded assets and
layout, then clamps `body_scroll` to `body_max_scroll`.

`journal_view_from_session` builds the visible rows, title, body, completed
flags, area name, counts, and footer from the live quest log. A title that is
empty or whitespace falls back to the entry id. Displayed rows are the 14-row
window starting at `scroll_top`.

Controls:

- `Up`/`Down`: select the previous or next entry, wrapping at the ends.
- `Left`/`Right`: scroll the detail body by one wrapped line, clamped to
  `0..=body_max_scroll`.
- `Tab` (`ScreenInput::Toggle`): scroll the detail body forward by
  `min(4, body_max_scroll)` lines.
- Changing selection (keyboard, pointer, or shrinking the log) resets
  `body_scroll` to `0`.
- `Esc`, `Backspace`, or Space panel-back closes the journal. Pressing `J`
  while the journal is the top screen also closes it.
- The vanilla header Back label and the fallback Close button close the
  journal on a left click.
- Mouse hover and click use the active layout row rectangles. A row click
  selects the row and resets `body_scroll`. Blank clicks do nothing.
- There is no scrollbar drag, `PageUp`/`PageDown`, search, or entry action.

Persistence:

- Quest entries persist in `s_script.sav` through `QUESTLOG`, including both
  `field_a` and `field_b`.
- Journal UI cursor, selection, visible window, and body scroll are
  transient. No original save field stores them. They rebuild or clamp when
  the journal opens or syncs, and they are not part of `GameSnapshot` save
  data.

The fallback dark-panel layout is preserved when `qst` tiles are absent, for
example in synthetic fixtures.

## Multi-map quest chain

The ignored real-data test
`tests/cases/real_data/content_playthrough_real_data.rs::original_quest_chain_ql012_ql013_nforest_faith1_stemptop_is_deterministic`
uses seed `23`:

1. A fresh session runs `InitialSetup`, sets the Andrus intro flags, loads
   `nforest`, awards 200 gold, and places `P` on `ANDRUS`.
2. `TalkToAndrus` choices `6` then `0` give the hex compass and add `ql012`
   active with `(field_a, field_b) = (1, 0)`. Title, body, and counts are
   asserted.
3. `faith1` `TalkToElric` choices `5` then `0` run `QLDelete ql012` and add
   `ql013` active with `(1, 0)`. The test asserts that `ql012` is absent and
   that `ql013` has the expected title, body, and counts.
4. `stemptop` SETUP runs `QLRemove ql013`. The entry stays in the log with
   `field_a = 0`, preserves `field_b = 0`, title, body, and order, and counts
   become active `0`, completed `1`.
5. The test saves to a temporary directory, loads into a fresh session, and
   asserts the quest log and discrete reload state are preserved.

Two fresh runs produce byte-identical canonical state and save hashes:

```text
canonical SHA-256 = 703e6905f12fb6a74849789c45cbf3f5912f339c59152dff4efddae0d2b4761b
s_main.sav SHA-256 = ddcfb355e6f8ce43a20105cffd72aba6bf21005858ff120255a9ce78a6c80562
```

Existing real-data closure tests updated their `eriv` quest expectations for
the completed-state semantics. The chain test covers quest-log state and
save/load. Rendered journal strike-through and body scrolling are covered by
the separate journal UI tests below.

## VIG polling fixes and all-map audit

### Fixes

- `character_control_complete` (in `src/session/host.rs`) treats a stack that
  contains only `LookAt` facing controllers as complete for `UUComplete`. This
  fixes stuck `UUComplete P` in `faith` and `monex`, where persistent
  `LookAtTurnFollow P` controllers remain on the player before and after
  `AddControl P LookAtTurn` and `UUComplete P`.
  - Finite `LookAt` and `LookAtTurn` controllers still complete on the next
    AI update.
  - Active captures still block completion.
  - Non-`LookAt` controllers such as move, attack, engage, or follow still
    block completion.
- Missing-character `StopC` is now a recorded no-op, like missing `KillC` and
  `RemoveC`. This fixes `tpalace.s` `GuardsPeaceful`, which calls `StopC`
  unconditionally on absent guards `11` and `12`. Present-actor `StopC`
  behavior is unchanged and still clears controllers.
- `GameSession::vig_trigger_counts()` records transient execution counts keyed
  by lowercase VIG name. `clear_vig_trigger_counts()` clears the map. The map
  clears on map load and dialogue transient reset. It is not serialized in
  snapshots or saves.

### Audit

`tests/cases/research_audit/vig_polling_audit.rs` is ignored and requires
`SOULBRINGER_GAME_DIR`. Each of the 58 maps gets a fresh `GameSession` with
seed `17`, default `poll_vigs = true`, and the global `InitialSetup` bootstrap
run once (no pending job or wait). The audit then runs a fixed 700-tick
budget. The budget covers `ONEMIN` (600 ticks) plus margin and the longest
explicit `Wait 12500` (about 188 ticks).

During the budget the audit skips speech and picks declared choice `0` with
row-0 fallback. It never force-completes cutscenes or character controls. It
records load, bootstrap, global setup, and level setup errors separately from
tick errors. It also records timeouts with pending block and wait details,
panics through `catch_unwind`, choice errors, and coverage errors. It asserts
registered VIGs, definitions, loaded script count, expected map script, tick
count, triggered occurrences, and maps with triggers.

The audit sorts registered VIGs into primary no-trigger reason categories:
`FALSE` literal, `MSG-*` message trigger, timer atom, then other condition.
It prints one line per map with counts and prints a bounded skipped sample.
Failures are matched exactly by map, category, signature, and count against
`TRIAGED_BASELINE`. Any new or unmatched failure fails the test.

Final recorded summary:

```text
maps=58 ok_maps=56 triaged_maps=2 untriaged_maps=0 failed_maps=2
panics=0 load_errors=0 bootstrap_errors=0 setup_errors=0 tick_errors=7
coverage_errors=0 timeouts=2 choice_errors=0 triaged_failure_records=3
triaged_occurrences=9 untriaged_failure_records=0 tick_budget=700
registered_vigs_total=11295 vig_definitions_total=11295
vig_category_totals(FALSE=8395,msg=1214,timer=583,other=1103)
```

Trigger coverage:

```text
registered_distinct_names=918 triggered_distinct_names=87
skipped_distinct_names=842 skipped_also_triggered_names=11
never_triggered_distinct_names=831 total_triggered_occurrences=3380
maps_with_triggered=48
skipped_category_totals(FALSE=271,msg=231,timer=231,other=109)
never_triggered_category_totals(FALSE=266,msg=231,timer=226,other=108)
```

The three triaged failures are allowlisted:

1. `diamond` timeout at `watchtheopening` (Clock deadline `70075`). The script
   waits for cart `6` to reach `idol_door`. The cart moves only when the
   player enters `cart6e` or `cart6w`, and the audit never moves the player.
2. `stemple` seven tick script errors at `stemple.s:286 [tele4]` `postmsg`
   (`message queue is full (capacity 16)`). `Tele4` re-fires while the player
   stays in the area and posts `t_ST_BOTTOM_OUT`. Message-driven teleports
   are not implemented, so `t_` messages stay queued.
3. `stemple` timeout at `tele4` (Clock deadline `72100`). `Tele4` loops on
   `Wait` while the player stays inside `Tele4`.

## Tests

- `tests/cases/ui_text_cli/journal_ui.rs` (3 tests):
  - `journal_state_selection_body_scroll_sync_and_layout_hit_testing`:
    clamping, selection reset, shrinking log, fallback and vanilla hit
    testing, keyboard scroll and toggle paging, Back close.
  - `journal_view_reflects_live_quest_updates_counts_and_shrinking_log`:
    live view counts, duplicate `QLAdd` update, `QLRemove` completion,
    `QLDelete` shrink, selection reset.
  - `journal_rendering_completed_strike_and_body_scrolling_are_deterministic`:
    fallback rendering, strike-through frame difference, scroll clamping, and
    deterministic frames.
- `tests/cases/ui_text_cli/ui_screens.rs` (5 default tests, including journal
  navigation, pointer hit testing, view-only checks, and deterministic draw).
- `tests/cases/core_session/session_closure_p1.rs`: live quest semantics and
  save/load of completed normal and scroll entries.
- `tests/cases/core_session/vig_polling_fixes.rs` (5 tests):
  - `uucomplete_completes_with_only_look_at_controllers`
  - `uucomplete_completes_with_finite_look_at_and_look_at_turn_controllers`
  - `active_capture_with_look_at_blocks_uucomplete_until_expiry`
  - `vig_trigger_counts_are_transient_and_clear_on_map_load`
  - `stopc_missing_character_is_recorded_noop_and_present_actor_clears_controllers`
- Ignored real-data tests:
  - `tests/cases/real_data/content_playthrough_real_data.rs::original_quest_chain_ql012_ql013_nforest_faith1_stemptop_is_deterministic`
  - `tests/cases/real_data/journal_ui_real_data.rs::real_journal_uses_qst_tiles_strike_and_body_scroll_deterministically`
  - `tests/cases/real_data/tile_backgrounds_real_data.rs::real_tile_backgrounds_journal_spell_and_spell_examine_sheet_render`
  - `tests/cases/research_audit/vig_polling_audit.rs::original_all_maps_vig_polling_audit`

## Known gaps and approximations

- Journal geometry, fills, scrollbar colors, and strike-through placement are
  approximations inside the measured parchment field, not pixel parity.
- The `journal-open` parity checkpoint still lacks an original capture, so
  frame parity stays pending.
- No automatic migration exists for pre-#81 saves that stored `field_a = 0`
  on active entries. Those entries render as completed.
- Journal UI selection and scroll are transient. There is no stored bookmark
  or cursor field.
- Search, tracking flags, timestamps, and scrollbar drag are not implemented.
  Subtitle and footer chrome strings remain literal English.
- VIG audit triage still has two maps with triaged failures (`diamond` cart
  movement dependency and `stemple` message-driven teleport dependency).
  Message-driven teleports remain unimplemented.
- The journal UI is not compared against original screen state or captures in
  the deterministic playthrough segment. The segment compares quest-log state
  and save bytes only.
