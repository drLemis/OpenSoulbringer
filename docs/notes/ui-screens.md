# Game UI Screens Implementation (Phase 6 P6.1)

Status: implemented, 2026-12-17; inventory actions updated for P8.4.1. The
windowed app has a deterministic screen state machine for load/save, options
summary, interactive inventory, journal, pause, credits/about, and
message/error popups. Headless replay and `play --headless` never call the
screen module, so replay checkpoints, frames, and save bytes are unchanged.
No original installation file was modified and the original game was not
launched.

## Files

| Path | Role |
|---|---|
| `src/app/screens.rs` | Screen state machine, save-slot listing/validation, hardened slot load/save helpers, options/inventory/journal/credits view builders, screen input mapping |
| `src/app/window.rs` | Window loop wiring: screen stack, key/mouse routing, simulation pause while screens are open, screen rendering dispatch, load/save/quit integration |
| `src/app/input.rs` | New default action `ToggleJournal` (`J`, action name `toggle_journal`) |
| `src/app/inventory_view.rs` | Additive helpers `item_display_name` and `equipped_item_lines` over snapshots |
| `src/text/screens.rs` | 640 x 480 screen draw helpers, layout rectangles, and view structs |
| `src/text/render.rs` | Optional localizer loads `e_obj.uni` and `e_qltext.uni` when present |
| `src/text/mod.rs` | Re-exports screen views, layout rects, and draw helpers |
| `tests/ui_screens.rs` | 5 default synthetic tests for state transitions, hit testing, slot validation, load/save failure safety, view-only rendering, and deterministic frames |
| `examples/ui_screens_demo.rs` | Headless real-data PNG preview generator under `captures/ui/` (gitignored) |

## Screen map

| Screen | Open | Close / back | Contents |
|---|---|---|---|
| Main menu (existing) | Startup | Quit | Existing `MainMenuState`; Load Game, Options, and Credits now push their screens instead of showing placeholder status lines |
| Load Game | Main menu `Load Game`; Pause `Load Game` | `Esc`/`Backspace`, Back button, valid slot activation | Slots `0..=4` from `<save.dat>` plus the quicksave row only when `[save] quicksave = true` and quicksave metadata/files exist. Shows slot label, name, timestamp (`YYYY-MM-DD HH:MM UTC`), area/map, and status `valid`/`empty`/`missing`/`corrupt` |
| Save Game | Pause `Save Game` | `Esc`/`Backspace`, Back button, confirm/back overwrite prompt | Slots `0..=4`. Saves into an empty slot directly; occupied/populated slots open a Replace save game? Yes/No prompt. Refreshes metadata after a successful write and shows a saved status |
| Options | Main menu `Options`; Pause `Options` | `Esc`/`Backspace`, Back button | Read-only resolved settings summary for general/profile, display/render, audio, QoL, save, and language values. Selection and scroll only; no config schema or file writes |
| Inventory | In-game `I` (`ToggleInventory`) | `I`, `Esc`/`Backspace`, Close button | Interactive backpack view (25-slot capacity): item names/counts, equipped `*` marker, selected-item tooltip fields/icon key/description, gold/defense/capacity, sort/filter labels, equipped-item lines, and clickable Use/Equip/Unequip/Drop/Examine/Filter buttons |
| Journal | In-game `J` (`ToggleJournal`) | `J`, `Esc`/`Backspace`, Close button | Read-only typed `session.quest_log()` entries: title list, selected body, count/area. Uses `phil` journal font when present |
| Pause | In-game `Esc` | Resume/No/Back, item activation | Menu items Resume, Save Game, Load Game, Options, Credits, Quit Game. Quit Game opens the existing Yes/No save-and-quit confirmation |
| Credits / About | Main menu `Credits`; Pause `Credits` | `Enter`, `Esc`/`Backspace`, Back button | Project/version, profile/schema, renderer/display/language summary, data/save roots, controls hint |
| Message / error popup | Failed dirty-slot load, failed load, failed save, corrupt/empty slot activation | `Enter`, `Esc`/`Backspace`, Yes, Ok click | Centered title/body/Ok popup over the current screen; session and screen stack remain usable after dismiss |

## Controls

- Navigation: Up/Down (and W/S or arrow/movement bindings) move selection;
  Left/Right/Tab toggle the overwrite or pause quit prompt.
- Confirm: Enter or NumpadEnter.
- Back: Escape or Backspace; Pause screen also resumes with Escape/No.
- Numbers: digits `1..=6` select and activate pause menu items; digits
  `1..=6` select and activate load/save slot rows (the quicksave row is row 6
  when shown). Choice rows stay dialogue-only when no modal screen is open.
- Mouse: pointer hover tracks rows/buttons; left click selects and activates
  rows, prompt Yes/No buttons, the pause menu, the message Ok button, and the
  top-right Back/Close buttons. Hit test rectangles come from
  `src/text/screens.rs`, the same constants used to draw the widgets.
- Inventory keys (inventory screen on top): `Enter` uses, `E` equips
  (weapon to held/drawn hand; armor/ring to slot), `U` unequips, `G` drops to
  the current map, `X` examines, `F` cycles the category filter
  `all -> general -> weapon -> armor -> all`, and `Up`/`Down` selects. The
  footer and status line show the action result. Filter cycling works even
  when `qol.inventory_filter = false`; the option still controls the initial
  display state. New QoL actions are `inventory_equip`, `inventory_unequip`,
  `inventory_drop`, and `inventory_examine` (default keys `E`, `U`, `G`, `X`).
- Existing keys remain: `L` toggles the dialogue log only when
  `qol.dialogue_log = true`, `F5`/`F9` quicksave/quickload, and `F6` saves
  directly to the loaded menu slot or auto slot `-1`.
- `[qol.bindings]` can bind `toggle_journal` (or `journal`/`quest_log`) when
  `qol.key_rebinding = true`.

## Simulation and modal behavior

- Any screen in the stack stops fixed-tick simulation and held-key movement
  while it is open; the accumulator resets to zero. Simulation resumes when
  the stack becomes empty. The pause menu itself is a stack screen, so the
  same rule covers pause.
- The dialogue log overlay stays a non-modal presentation overlay, separate
  from the screen stack.
- Opening a screen clears held movement keys and ends right-drag camera
  capture; `qol.pointer_capture` remains inactive while any screen is open.
- Main-menu screens do not affect `in_game`. Successful loading from Load Game
  clears the stack and enters the game. Failed loads push a Message popup on
  top of Load Game; they do not clear or mutate the live session.

## Save integration

- Slot metadata comes from the configured `<save.dat>` path: `<save-dir>\save.dat`
  when `[save] dir`/`--save-dir` is non-empty, otherwise `<game>\data\save.dat`.
  Missing `save.dat` reads as five empty rows. Invalid/corrupt `save.dat`
  marks every menu row `corrupt`.
- Each populated menu row is validated with hardened
  `read_save_files_from_paths` against the configured slot directory. Errors
  map to `missing` for empty/missing bundle components and `corrupt` for parse
  or validation failures. Valid rows show the `HEADER` area/map.
- Load Game activation:
  - Without `[save] dir`, menu slots call `GameSession::load_slot(slot)`, which
    already validates slot number, `save.dat` metadata, and all three save
    components before applying.
  - With `[save] dir`, the helper validates the override `save.dat` row and
    the three save components with `read_save_files_from_paths` before calling
    `GameSession::load_from_path`.
  - The quicksave row uses `AppContext::load_quick_session`, which honors the
    quicksave toggle and `[save] dir`, validates metadata, and does not mutate
    the session on failure.
  - Invalid/empty/corrupt rows show a Message popup with the hardened error
    text instead of exiting like the original.
- Save Game activation validates the menu slot (`0..=4`) and calls the
  existing `AppContext::save_session_slot` with metadata `(name, level=0,
  unix timestamp)`. Atomic writes, rolling backups, and save-dir override
  routing reuse `write_options_from_save` and existing save helpers. The
  default name is `<area> slot <N>`; the metadata level field stays `0`
  because no verified player level mapping exists.
- Save failures push an `Error saving game!` popup and refresh the screen; no
  crash or silent failure occurs.

## Rendering sources and approximations

- New helpers live in `src/text/screens.rs` and draw through the existing
  `Renderer` 640 x 480 UI quad/rect API and `draw_role_text`.
- Full-screen screens (Load/Save, Options, Credits) use a clean styled
  background: opaque dark `rgb(10, 10, 16)` fill and a gold-bordered dark
  panel, not original panel art. Inventory, Journal, Pause, and Message draw
  a translucent dark overlay over the current frame and reuse the same
  gold-bordered panel style. Selected rows use the existing gold highlight;
  hover uses a dimmer highlight; valid/error status text uses green/red
  approximations.
- Fonts: `magc` (MainMenu) for titles, names, and buttons; `5pxy`
  (Interface) for details/labels; `hbut` (Tooltip) for verified item stats;
  `phil` (Journal) for journal titles/body; `cred` for the credits project
  title with `5pxy` for the readable settings summary. Missing fonts draw
  nothing for that text role; the panel/rects still draw.
- Journal titles/body and inventory item names/descriptions are resolved
  through the loaded `.uni` localizer when a matching key exists; literals
  pass through. `TextUiAssets` now optionally loads `e_obj.uni` and
  `e_qltext.uni` after the existing panel/stage files. Other item fields stay
  deterministic ASCII labels. Localization for all screen chrome strings is
  not wired yet.
- Default in-game frames with no screen open keep the previous draw order
  and calls (world/terrain, HUD/dialogue overlays, dialogue log, status line)
  and are byte-identical to before. QoL-off default frames and headless replay
  output are unchanged.
- The old inline inventory overlay (hover-only for QoL tooltips) is replaced
  by the screen stack; with QoL defaults the inventory view still preserves
  original slot order with no filter until the user cycles it.

## Inventory actions and view

- Inventory selection, scroll, sort, filter category, hovered action button,
  and tooltip display are view state (`InventoryState`). `build_inventory_view`
  remains the read-only projection over `InventorySnapshot` + `ItemDatabase`.
  `qol.inventory_sort` is consumed through `InventoryViewOptions`;
  `qol.item_tooltips` makes the detail panel follow the hovered row, otherwise
  the selected row. The detail panel lists verified tooltip fields (icon key,
  equipped marker, category, weight, value, durability, armor, stack, charges,
  examined marker, equipped deltas) and the identified description key.
- Action buttons `Use`, `Equip`, `Unequip`, `Drop`, `Examine`, and `Filter`
  are drawn at the bottom and hit-tested with `inventory_action_button_rect`.
  Keyboard/click actions call session APIs: `use_item`, `equip_item`,
  `unequip_item`, `drop_item`, and `examine_item`. Results are shown in the
  status line. Dropping uses `LooseOb` semantics (removes from backpack or
  equipment, clears equipment pointers, tags the item with the active map).
  Examining sets the item's examined bit and reports its description key.
- `GameSession::equip_item` keeps the T32 slot mapping for armor/accessories
  and places weapon-category items in held `+0x174` plus drawn mirror `+0x178`
  with `EQUIP_SLOT_HELD` as the outcome slot. The inventory row prefix gets a
  `*` when the item is referenced by equipment or hand pointers. Equipped lines
  list all equipped pool references (the drawn panel shows the first three).
- The inventory subtitle shows `gold`, `defense`, `shown/capacity`, `sort`, and
  `filter`. `defense` is the equipment region-weighted armor rating.
  `inventory_view_from_session` reads the session's live equipment bonuses for
  this display; no save state is mutated.
- Combat integration: `SessionCombatWorld::defense_profile` adds the
  region-weighted defense rating and coefficients of equipped armor to the
  target's defense groups. Player/AI `+0x198` attacks add equipped weapon T128
  bonus (`round(T128 * 10)`) plus positive ring strength to base damage via
  `CombatState::apply_hit_198_with_bonus`; with no equipment the path is
  identical to `apply_hit_198`. These mappings are deterministic clean-room
  approximations because the retail armor/weapon field consumers remain open.
- Journal reads `session.quest_log().entries()` directly; duplicate-id
  updates and ordering are whatever the session store holds. Selection and
  scroll are view-only. Body text is clipped by the 344 px panel; there is no
  paragraph scrolling yet.

## Options and credits

- Options is honest about scope: it shows resolved values from
  `EffectiveSettings` and directs the user to `config.toml` or
  `opensoulbringer-launcher`. No config file is written, and no schema field
  is changed.
- No runtime-only toggles are applied from the Options screen in this batch.

## Tests and screenshots

Default synthetic coverage (`cargo test --test ui_screens`): 5 passed.

- `screen_input_mapping_and_pause_message_transitions_are_deterministic`:
  action-to-screen input mapping, pause menu navigation, sub-screen open
  outcomes, quit confirmation Yes/No, message popup dismiss and Ok hit test,
  mouse pause row hover/click.
- `slot_list_navigation_hit_testing_and_overwrite_confirmation`: slot
  navigation/wrap, timestamp formatting, empty/corrupt load error popups,
  valid load outcome, digit activation, save overwrite Yes/No/Back flow,
  empty-slot direct save, mouse overwrite and Back buttons.
- `options_inventory_journal_and_credits_navigation_hit_testing`: options
  headings/skip/scroll/click, credits summary content, inventory filter cycle
  and row hit test, journal navigation and entry hit test.
- `load_and_save_slots_use_save_dat_validation_and_keep_session_on_error`:
  temp save-dir override plus `save.dat`, valid slot 0 metadata/bundle,
  quicksave row, empty/corrupt/missing rows, save/list refresh data, valid
  slot/quicksave load round trip, failed load leaves
  `persistent_snapshot()` unchanged, save failure (blocked directory) leaves
  session unchanged.
- `inventory_and_journal_views_are_read_only_and_render_deterministically`:
  session with awarded/held items and quest entries, default vs QoL
  sort/filter/tooltip views, snapshot preservation, journal body selection,
  deterministic rendering of every screen and message popup with synthetic
  fonts/pages, main-menu frame remains distinct/deterministic.

Full/default test results at implementation time: `cargo test --lib --tests --
--test-threads=1` passed all enabled tests (63 test targets, 0 failed; 174
library tests including the 2 ignored renderer tests, original-data tests
ignored). `SOULBRINGER_GAME_DIR=... cargo test --test text_real_data --
--ignored --test-threads=1` passed 2 tests, confirming the added optional
`.uni` files do not change main-menu, HUD, or dialogue frames. `rustfmt
--edition 2024` was run on all touched Rust files.

Real-data inspection frames were generated with:

```powershell
cargo run --quiet --example ui_screens_demo -- `
  --data E:\SteamLibrary\steamapps\common\Soulbringer --out captures\ui
```

Output under `captures/ui/` (gitignored, 640 x 480 PNGs, real fonts and
original data; inventory content comes from reading original save-1
read-only, and journal entries fall back to two sample quest entries when
that save's quest log is empty):

- `captures/ui/load_game.png` (sample/real slot rows with valid/empty/corrupt)
- `captures/ui/save_game_overwrite.png` (Replace save game? prompt)
- `captures/ui/options.png`
- `captures/ui/inventory.png` (localized item names and description)
- `captures/ui/journal.png`
- `captures/ui/pause.png`
- `captures/ui/pause_quit_confirm.png`
- `captures/ui/credits.png`
- `captures/ui/message_error.png`

The example loaded 16 fonts, 4 font pages, 12 UI textures, and 2200 localized
keys from the original data directory and released every texture (0
remaining). The Load Game preview uses sample rows when the shipped `save.dat`
has no valid menu slot rows; the rows match the real screen layout and status
labels and are not original panel art.

## Remaining gaps

- Exact original panel art, layout rectangles, cursor sprite, hover colors,
  and screen-specific localization keys are not modeled; all new screens use
  styled panels and literal English labels except item/journal text keys.
- Inventory shows the item definition icon key but does not draw original
  item icon sprites. It has no drag/drop, Hex/sack boxes, nested container
  browsing, shop integration, or multi-character switching. Equipped-item
  lines beyond the first three are not paged in the drawn panel.
- Armor region coverage is a deterministic approximation: head/body/arms/legs
  are averaged; cloak covers all four regions, gloves cover arms, and boots
  cover legs. Per-hit-location selection and material wear rules remain open.
  Weapon bonus uses T128 (`round(T128 * 10)`) and ring speed/health/mind are
  displayed through bonuses but not yet wired to movement, max HP, or magic.
- Journal body scrolling, per-entry timestamps/tracking flags, search, and
  dialogue/shop journal detail views are not implemented.
- Save screen has no screenshot previews, rename/delete actions, autosave
  slot browsing beyond metadata rows, or manual hard-save slot copy.
- Options screen is read-only; runtime toggles, launcher/config writes, key
  rebinding editor, and audio sliders are not wired.
- No controller navigation or key-repeat scrolling; long slot/list contents
  beyond the designed visible rows need paging if future screens add more.
- Windowed GPU/manual smoke tests were not run in this batch because another
  agent was editing `src/render3d/**`; headless rendering and state tests
  cover the screen logic and draw helpers.

## P8.4.1 inventory loop tests

`tests/inventory_loop.rs` adds 3 default synthetic tests:

- `inventory_input_mapping_reaches_every_action_from_keys_and_mouse`: E/F/U/G/X
  key mapping, action-to-input mapping, six clickable buttons, hover, and
  button hit testing.
- `inventory_actions_use_equip_unequip_examine_drop_filter_and_reload`: apple
  use, armor/weapon/ring equip, defense/gold/capacity display, examine flag,
  unequip, filter, drop with map tag and cleared hand pointers, save/reload of
  equipment/backpack/examined/dropped item state.
- `equipped_armor_weapon_and_ring_change_live_combat_numbers`: sword `+10`
  damage, `ring_str` `+5` damage, and equipped armor reducing incoming
  AI-attack damage on the player.
