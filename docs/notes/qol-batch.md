# First QoL Batch Summary (Phase 6 P6.7a + P6.7b)

Status: first opt-in QoL batch implemented. Default configuration remains the
original behavior; every QoL option is off or at its original value by default
and cannot change parity frames or simulation state. The original game was not
launched and no original installation file was modified.

Detailed option -> behavior -> test tables live in
`docs/notes/qol-implementation.md`. Research and policy live in
`docs/notes/qol-research.md`.

## Delivered in P6.7a (display, audio, language, window)

- **Present pass (window-only):** `display.keep_aspect` (4:3 letterbox),
  `display.integer_scale` (largest whole multiple), and
  `display.sharp_bilinear` (sampler shader variant). Default keeps the exact
  full-surface linear stretch. Present options are applied only by the
  windowed `WindowPresenter`; headless `Renderer::end_frame`, replay frames,
  and checkpoints never read them.
- **Window and pacing:** `display.mode` (`windowed` default, `borderless`,
  `fullscreen` uses borderless fullscreen, never exclusive), `display.width`
  / `display.height`, `display.vsync` (`Fifo` default), and
  `display.frame_limit` (`0` = original uncapped/poll pacing; positive values
  use nanosecond `WaitUntil` intervals without changing the fixed 100 ms
  simulation tick).
- **Window persistence:** `display.window_persist` restores/saves a validated
  placement sidecar beside the active user config only in windowed mode and
  refuses paths inside the game root.
- **Audio wiring:** `audio.master`, `audio.music`, `audio.sfx`, `audio.voice`,
  and `audio.mute_on_focus_loss` configure `AudioEngine<NullSoundBackend>` and
  the session-owned audio engine, record `VolumesSet`/engine events, and mute
  on focus loss when opted in. No sound device is opened yet.
- **Language and save directory:** `language.current` (`auto` follows
  `data/lang.dat` without writing it; explicit languages select
  `<data>/lang/<language>` `.uni` files, voice directory, and dialogue
  dictionary) and `[save] dir` / `--save-dir` for override save roots.
- **Parity guard and metadata:** `--parity` rejects active parity-affecting
  options by key before data load/GPU init, and replay `meta.json` carries the
  full effective settings snapshot and active parity list.

## Delivered in P6.7b (input, dialogue, inventory view, saves)

- **Action-based input layer (`src/app/input.rs`):**
  - `InputAction`, `BindingMap`, and `parse_key_name` map physical keys to
    menu navigation/confirm/back, pause prompt, speech skip, movement
    (arrows/WASD), dialogue choice rows `1..=9`, inventory toggle/filter,
    save, quicksave/quickload, and dialogue-log toggle.
  - Default bindings reproduce the original hard-coded controls. New default
    actions are `I` (inventory overlay), `F` (inventory filter cycle), `L`
    (dialogue log), `F6` (save), `F5` (quicksave), and `F9` (quickload).
  - `qol.key_rebinding = true` loads optional custom bindings from the
    preserved `[qol.bindings]` table (`action = "Key"` or an array of key
    names). Unknown actions/keys warn at startup. With the default `false`,
    defaults are always used. The typed config schema and launcher do not
    expose a binding editor yet.
- **Mouse sensitivity, invert-Y, pointer capture:**
  - `MouseSettings` maps `qol.mouse_sensitivity` (sanitized `0.1..=10.0`) and
    `qol.invert_y`; relative mouse motion scales/flips in the windowed
    right-drag camera pan path. Default `1.0` / `false` is identity.
  - `PointerCaptureState` activates capture only when
    `qol.pointer_capture` is on, the window is focused, the game is unpaused,
    and right-drag is active. The window then requests cursor confinement and
    hides the cursor, releasing on button release, focus loss, pause, or menu.
    Default off makes no cursor-grab calls.
- **Dialogue history log:**
  - `Dialogue` records recent started lines (`Say` / `QuickSay` /
    `UnimportantSay`) into a bounded in-memory `DialogueHistoryEntry` list
    (`DIALOGUE_HISTORY_CAPACITY = 64`) with line id, resolved speaker, and
    text. `Dialogue::history*` and `GameSession::dialogue_history` expose it.
  - The windowed overlay toggles with `L` only when `qol.dialogue_log = true`
    and draws recent lines. History is presentation-only and excluded from
    `DialogueView`, `GameSnapshot`, `persistent_snapshot`, checkpoints, and
    save bytes. Replay/headless never draws the overlay.
- **Numbered/keyboard choices and subtitle contrast:**
  - `qol.number_choices = true` prefixes choice rows with `N. ` and makes
    digit/numpad `1..=9` select rows `0..=8`. Default off keeps the original
    click-only choice presentation and keyboard behavior.
  - `qol.subtitle_contrast` supports `original` (default, exact original draw
    path), `outline` (dark glyph offset outline), and `backing` (expanded dark
    rectangle behind dialogue text). Applied only in the windowed dialogue
    overlay; default replay/dialogue frames are unchanged.
- **Inventory view-only QoL (`src/app/inventory_view.rs`):**
  - `build_inventory_view` projects `InventorySnapshot` + `ItemDatabase`
    definitions into a sorted/filtered view without mutating authoritative
    slots or saves. `qol.inventory_sort` supports `original`, `name`, and
    `category`; helper sort keys also cover stack count and value. Default
    view preserves original slot order.
  - `qol.inventory_filter` enables a view-only category/query filter; the
    windowed overlay (toggle `I`) cycles category filters with `F`.
  - `qol.item_tooltips` enables verified-field tooltip data
    (`build_item_tooltip`, `equipped_comparison_target`,
    `item_tooltip_for_character`) with deltas against a matching equipped item
    for durability, armor rating, weight, and value. No derived price or
    effect formulas are shown. The window overlay shows the tooltip for the
    hovered row when enabled.
- **Save hardening and quicksave:**
  - `write_options_from_save` maps `[save] atomic` and `[save] backups` into
    `WriteOptions` and is consumed by app slot saves, slot metadata writes,
    quicksave writes, and replay save-on-exit. Defaults are atomic + rolling
    backups with identical native save bytes.
  - `save.quicksave = true` enables `AppContext::save_quick_session` /
    `load_quick_session` and window `F5`/`F9`. Quicksave uses the dedicated
    `save/save-quick` slot plus `quicksave.json` metadata sidecar (also under
    `[save] dir`), never writes original slots or `save.dat`, and maps empty
    slots, missing components, and corrupt metadata to clear status/errors
    without crashing or mutating a live session on failed loads.
  - When `save.quicksave` is false (default), quicksave actions report that
    they are disabled and the app methods refuse clearly.

## Parity safety

- `--parity` rejects every non-default parity-affecting QoL option by key name
  (input, dialogue log, numbered choices, subtitle contrast, inventory
  sort/filter/tooltips, and the earlier display/language options).
- `tests/qol_parity.rs` runs replay with the default config and with all QoL
  keys toggled on (input, mouse, pointer capture, dialogue log, numbered
  choices, subtitle backing, inventory sorting/filtering, tooltips, quicksave)
  and asserts checkpoint JSON, PNG frames, and save-on-exit bytes are
  byte-identical. It also checks `--parity` rejection for parity-affecting
  options and acceptance for non-parity-affecting ones (`qol.pointer_capture`,
  `save.quicksave`, `save.atomic`, `save.backups`).
- `tests/qol.rs` verifies sorted/filtered inventory views never change the
  source snapshot or `GameSnapshot::persistent_snapshot`, dialogue history
  never enters `DialogueView`, and the default helpers are identity/original.
- Existing deterministic replay, app settings, text, dialogue, save hardening,
  and session tests remain green.

## Tests run

- `cargo test --lib app::input`: 5 passed.
- `cargo test --test qol --test qol_parity --test app_settings --test app_cli --test replay_cli --test dialogue --test text -- --test-threads=1`: all passed.
- `cargo test --lib --tests -- --test-threads=1`: all default tests passed
  (152 lib tests including 5 new input tests; all integration targets passed;
  0 failed).
- Ignored real-data checks with `SOULBRINGER_GAME_DIR`:
  `replay_real_data` 2 passed, `text_real_data` 2 passed.
- `rustfmt --edition 2024` on touched Rust files: clean.

## Remaining QoL gaps and deferred work

- **Real audio backend and audio QoL:** `NullSoundBackend` only; audition of
  sliders/mute requires the P6.5 real device backend. Ambient `wsfx.dat`
  scheduling, cutscene presentation/audio sync/skip, and manual audible checks
  remain open. Device selection/restart and non-dialogue captions are later.
- **Full inventory/equipment/journal UI screens:** P6.7b provides the
  view-only data model, sorting/filtering/tooltip helpers, and a simple
  windowed inventory overlay. Real inventory/equipment/container screens with
  icons, drag/drop, item actions, localization of item names/descriptions,
  journal search/readability, and shop UI remain P6.1/follow-up work. Shop
  pricing formulas are still open and are not shown.
- **Dialogue/UI polish:** The dialogue log overlay uses placeholder system
  labels and simple rows; scrolling, per-speaker colors, exporting, and
  clearing on every conversation boundary are not complete. Numbered choices
  cover rows `1..=9`; rows `10..=16` are numbered visually but have no
  keyboard shortcut. Subtitle contrast applies to dialogue text only, not HUD
  or tooltips. Text size/font scaling and HD font pages remain later High
  parity items.
- **Input/QoL polish:** No launcher/options-screen rebinding editor, conflict
  resolution UI, mouse-button/wheel rebinding, reset-to-default button,
  gamepad support, hold/toggle behavior, or raw-input selection yet. Custom
  bindings currently live in the preserved `[qol.bindings]` extra table rather
  than a typed registry/config field. Mouse sensitivity/invert-Y only affect
  the windowed right-drag camera pan because the real orbit camera/camera
  options are not implemented yet; smooth camera and camera distance/zoom are
  later items. Pointer capture ignores platform grab errors.
- **Saves QoL:** Quicksave has no in-game slot browser/preview/import/export
  UI, screenshot previews, or screenshot sidecar. Rotating autosaves, extended
  save slots, crash recovery of interrupted saves, and portable-save migration
  remain later. Save bytes and original slots stay untouched by default.
- **Display/render QoL:** FSR1/NIS upscaling, gamma/brightness/colorblind
  controls, CRT filters, widescreen/FOV projection, and UI scaling remain
  later or stretch items. World rendering parity itself is P6.3 work.
- **Parity campaign:** Checkpoint manifest, original captures, bug log, and
  full parity runner remain P6.8; the QoL-off path is ready for it.
