# Save and load implementation (Phase 4.7)

Status: implemented in `src/save/`. The existing read-only parser in
`src/data/save.rs` is unchanged. Its `inspect_file` summary contract and all
existing `tests/inspect*.rs` tests still pass.

The implementation follows `ghidra/notes/save-serialization.md` as the
authoritative format description. No game files were modified and the original
game was not launched.

## Module layout

| File | Purpose |
|---|---|
| `src/save/mod.rs` | Re-exports, `SaveData`/`SaveState` bundle, high-level file helpers, shared file I/O |
| `src/save/error.rs` | `SaveError` variants |
| `src/save/bytes.rs` | Bounds-checked `Cursor`, fixed-string helpers, little-endian writers |
| `src/save/main_save.rs` | `s_main.sav` parser and writer |
| `src/save/script_save.rs` | `s_script.sav` parser and writer |
| `src/save/ai_save.rs` | `s_ai.sav` minimal validation and opaque byte wrapper |
| `src/save/save_dat.rs` | `save.dat` five-record slot metadata table |
| `src/save/paths.rs` | Slot and file path helpers with case-insensitive resolution |

## Public API

### Bundle and file helpers

- `SaveData` and the alias `SaveState` contain `slot: i32`, `main: MainSave`,
  `script: ScriptSave`, and `ai: AiSave`.
- `SaveData::empty(slot)` builds a minimal valid bundle.
- `SaveData::new(...)`, `SaveData::read_from(data_root, slot)`, and
  `SaveData::write_to(data_root)` move a complete slot bundle.
- `read_save_files(data_root, slot)` and `write_save_files(data_root, save)`
  read or write the three files in one slot directory.
- `write_save_with_slot_metadata(data_root, save, name, level, timestamp)`
  writes the slot files and updates the matching `save.dat` record when `slot`
  is in `0..=4`.
- `SaveData::find_character`, `SaveData::player_character`, `SaveData::flag`,
  and `SaveData::set_flag` are small session-facing accessors.

### `s_main.sav`

`MainSave::parse(bytes)`, `MainSave::read(path)`, `MainSave::to_bytes()`, and
`MainSave::write(path)` use `SaveError`. Free functions `parse_main_save`,
`read_main_save`, and `write_main_save` do the same work.

Modeled sections and key types:

| Section | Types and fields |
|---|---|
| `HEADER` | `SaveHeader { area, world_map, area_raw, world_map_raw }` |
| `LASTTELE` | `LastTeleport { prefix, declared_length, name }` |
| `*RELEASE*` | `ReleaseBlock { raw: [u8; 256] }` and `marker()` |
| `I` | `ItemRecord`: `x`, `height`, `y`, `model_index`, `charges`, `durability`, `layer`, `placement_index`, `next`, `name`, `tag`, `slot_index`, `flags`, `stack_count`, `children: [i32; 25]`, `child_count`, preserved `name_raw`, `tag_raw`, and `tail` |
| `IMID` | `ImidTable { width, height, cells: Vec<i32> }` with `index`, `cell`, and `new` |
| `P` | `CharacterRecord`: `name`, `name_raw`, `stats`, `hp`, `max_hp`, `secondary`, `ep`, `flags`, `field_3c`, `profile_floats`, `gold`, `field_a8`, `field_ac`, `field_b0`, preserved `stale_b4`, `inventory_refs: [i32; 25]`, `inventory_capacity`, `stale_165`, `held_refs: [i32; 3]`, `equipment_refs: [i32; 19]`, `sequence_id`, variable `actor_tail: Vec<u32>`, `actor_3c`, and `actor_40` |
| `D` | `DoorRecord`: four `DoorComponent` values with 24.8 fixed positions and `f32` angles, `component_slots`, `state: DoorState`, `door_flags`, `name`, `speed`, `closed_ratio`, `map`, and preserved buffers. `DoorComponent::interpolate_fixed` implements the engine pose formula and angle wrap. |
| `CAM` | `CameraSection { triples: [[f32; 3]; 4], tail: [u8; 32] }` |
| `MISC` | `MiscSection` with every variable block, count, scalar, and trailing dword |
| `EM` | `EmSection { records: Vec<EmRecord> }` with 13 words and `table_refs()` |
| `L` | `LSection { groups: Vec<LGroup> }` with per-group `LRecord { raw: [u8; 0x278] }` |
| `MAC` | `MacSection` with 16 type-A records, 10 type-B records, and two trailing words |
| `MINE` | `MineSection` with 7 records, `pairs: Vec<(u32, u32)>`, and `final_word` |
| `LINTER` | `LinterSection { count, buffer: Vec<u8> }` with a 4096-byte buffer |
| `SHOPS` | `ShopRecord`: `name`, scalar fields, `stock_refs: Vec<i32>` of length 1000, `item_count: u32`, and preserved bytes |
| `AD` | `AdSection { refs: [i32; 7], raw: [u32; 8] }` with `words()` and `from_words()` |

`ItemRecord`, `CharacterRecord`, `DoorRecord`, and `ShopRecord` keep the exact
raw text buffers. A parse of an unchanged record writes the original bytes,
including stale characters after the NUL. If a caller changes the public string
field, the writer rebuilds that fixed buffer from the new string.

### `s_script.sav`

`ScriptSave::parse`, `ScriptSave::read`, `ScriptSave::to_bytes`, and
`ScriptSave::write` use `SaveError`. `ScriptSave::empty()` creates a valid
minimal file.

- `ScriptHeader` exposes `version`, `unknown`, `timer_deltas: [i32; 7]`,
  `timer_atoms: [u32; 6]`, `player_script`, `script_flag`, and
  `current_script`. `set_current_script` updates the flag and string together.
- `flags: Vec<ScriptFlag>` stores the `FLAGS_START` `CFlags` entries in file
  order with duplicate names allowed. `get_flag` and `set_flag` use
  case-insensitive lookup. `clear_flags` produces the `ClearFlags` empty list.
- `script_files: Vec<String>` stores the `SCRIPT_START` file names.
- `opaque: ScriptOpaqueSections` stores the validated payload between the start
  and end markers for `CHAR_WOBJ_MAN`, `CHARSET`, `CHARINFO`, `DOORKEY`,
  `CHAR_PROFMAN`, `CHAR_MACRO_MAN`, `QUESTLOG`, `HEX_STONE`, `HEXCOMPLIST`,
  `MESSAGEPUMP`, and `CSWAPMODELLIST`.

The reader validates the internal layout of every opaque section before it
stores the payload. The writer validates each opaque payload again before it
emits the markers.

The engine `CFlags` table has capacity 2000 entries. `MAX_SCRIPT_FLAGS` is
2000, and the writer rejects a larger list. The shipped save contains 128
entries. `SHIPPED_SCRIPT_FLAG_COUNT` records that observed count.

### `s_ai.sav`

`AiSave::parse`, `AiSave::read`, `AiSave::to_bytes`, `AiSave::write`, and
`AiSave::minimal` wrap the complete file bytes. Validation checks these items:

- Format constant `12` at offset 0.
- Nonzero grid width and height at `0xCC0` and `0xCC4`.
- Grid size `3 * width * height * 4` bytes.
- Header end-offset dword equal to its own file offset.
- Footer offset dword equal to its own file offset and final dword equal to 0.

The body remains opaque. `to_bytes` re-validates the raw image and returns the
same bytes. Generated session saves write `AiSave::minimal()`; loaded original
saves preserve their opaque `s_ai.sav` bytes. Live AI actors, controller stacks,
combat slots, script waits, and presentation state are stored and restored by
the engine sidecar `s_live.json` schema 2 (see
`docs/notes/save-live-state.md`). Without a sidecar, the session rebuilds AI
actors deterministically from characters in `s_main.sav`.

### `data\save.dat`

`SaveDat` stores `[SlotRecord; 5]`. `SlotRecord` exposes `slot`, `name_raw`
(`[u16; 64]`), `level`, and `timestamp`. Helpers are `name`, `set_name`,
`replace_name`, `is_empty`, `empty`, and `new`. `set_name` copies the name and
writes the trailing NUL without clearing the remaining buffer, which matches the
menu behavior on stale bytes.

`SaveDat` provides `empty`, `parse`, `read`, `read_or_default`, `to_bytes`,
`write`, `record`, `record_mut`, `update_slot`, and `clear_slot`. File length
must be exactly 680 bytes. A record slot field must be `0..=4` or `0xFFFF`.

### Paths

`resolve_data_dir`, `save_dat_path`, `save_folder`, `slot_dir`, `slot_paths`,
`SavePaths::new`, and `SavePaths::ensure_dir` resolve paths below the data
folder. Both `<game>` and `<game>\data` inputs work. Existing directory and file
names match case-insensitively. The shipped lowercase layout
`data\save\save-1` resolves to its real path. New paths use the lowercase
`save\save<slot>` layout.

### Errors

`SaveError` has these variants:

- `MissingFile { path }`
- `Io { path, message }`
- `Truncated { file, offset, needed, available }`
- `BadMarker { file, offset, expected, found }`
- `Corrupt { file, offset, message }`
- `UnsupportedVersion { file, found, expected }`

Parsing uses checked lengths and arithmetic. Malformed input returns an error
and does not panic.

## Round-trip fidelity

The ignored original-data test reads the shipped files under
`data\save\save-1` and `data\save.dat`. It passed with
`SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`.

| File | Result |
|---|---|
| `s_main.sav` | Byte-identical round trip, 249,467 bytes |
| `s_script.sav` | Byte-identical round trip, 112,050 bytes |
| `s_ai.sav` | Byte-identical opaque round trip, 256,318 bytes |
| `save.dat` | Byte-identical round trip, 680 bytes |

No original bytes cannot be reproduced in these four files. Stale bytes in
fixed text buffers, the `P` record 3 trailing bytes, `I` tag trailing bytes,
and `P` actor tail arrays survive the round trip.

## Simplifications and open boundaries

- The `IMID` file format stores the cell count but does not store grid
  dimensions. The parser infers `128 x 128` for 16,384 cells, `256 x 256` for
  65,536 cells, square dimensions for perfect squares, and `(cell_count, 1)`
  for other counts. A caller that needs another shape can set `width` and
  `height` before writing.
- Pointer fields in `I`, `P`, `SHOPS`, `EM`, `L`, and `AD` are stored as the
  saved integer indices. The runtime pointer conversion belongs to the entity
  and inventory loaders.
- The `P` base record does not contain verified position or map fields in this
  format. Character position comes from the live actor layer and the AI save.
  Door components contain the verified 24.8 positions and angles.
- The `s_script.sav` sections other than the header, flags, and script file list
  remain opaque payloads. The module validates their structure and preserves
  every byte but does not expose per-entry types for them.
- The `s_ai.sav` body is opaque. A generated AI body is not supported; generated
  saves use the minimal image and the session sidecar restores live AI state.
- The writer creates the slot directory. The original game expects the
  directory to exist before it changes the working directory.
- `save.dat` timestamps are caller-supplied values. The module does not call a
  platform clock or CRT `mktime`.

## Mapping for `GameSession` integration

`GameSession` integration belongs in a later step. The mapping contract is:

- Items and world objects map to `MainSave::items` (`I` records). Each record
  stores `layer`, `placement_index`, `name`, `tag`, coordinates, model index,
  stack count, flags, and child indices. Use `-1` for a null reference.
- The current-level cell grid maps to `MainSave::imid.cells`. Cell values are
  item indices or `-1`.
- Characters map to `MainSave::characters` (`P` records). Set `name`, `stats`,
  `hp`, `max_hp`, `secondary`, `ep`, `flags`, `gold`, `inventory_refs`,
  `held_refs`, `equipment_refs`, and `actor_tail`. Use `-1` for a null
  reference.
- Doors map to `MainSave::doors` (`D` records). `DoorState` supports the settled
  and transitional engine states. Use `DoorComponent::interpolate_fixed` to
  rebuild runtime poses from `closed_ratio`.
- Script flags map to `ScriptSave::flags`. `clear_flags` matches the
  `ClearFlags` command.
- Slot metadata maps to `SaveDat` records. Use `write_save_with_slot_metadata`
  for menu slots `0..=4`. Use slot `-1` for the automatic save and slot `-2`
  for the temporary save/reload.

The engine sidecar `s_live.json` schema 2 persists the live session state that
the native files do not carry: character positions/facing/profiles/model/
visibility and AI hooks, AI actors and controller stacks, combat slots and RNG,
pending script job/wait/cursor, script control/metadata, skill points, character
ID allocator, and presentation/camera state. `current_script` is preserved in
the `s_script.sav` header instead of being overwritten on save. Untouched
original saves with no sidecar still resave byte-identically and write no extra
file. See `docs/notes/save-live-state.md`.

## Test results

- `cargo test save`: existing `data::save` tests (8), `entity_save` (1),
  `save_module` (10), and the ignored original-data test (1 ignored) passed.
- `cargo test --test save_module`: 10 passed.
- `cargo test --test save_original_data -- --ignored` with
  `SOULBRINGER_GAME_DIR` set: 1 passed.
- `tests/save_module.rs` covers bundle file round trips, P/I/flags duplicate and
  empty names, LASTTELE lengths, all section counts and references, 128-entry
  and empty script flag lists, save.dat names/timestamps/stale bytes, path
  resolution (including uppercase on-disk layout), malformed and truncated
  input, and AI/save.dat validation errors.
- `tests/save_original_data.rs` checks the shipped save counts, strings,
  references, flags, and byte-identical re-serialization.

## Hardening (Phase 6)

Status: implemented in `src/save/` and the session save adapter in
`src/session/persistence.rs`. The original read-only parser in
`src/data/save.rs` is unchanged.

### Write API and options

`WriteOptions` (`src/save/hardening.rs`) controls every save write:

- `atomic: bool` (default `true`): write a temporary file in the same
  directory, flush and `sync_all`, then rename it over the target.
- `backups: bool` (default `true`): copy the previous target into a rolling
  backup before replacement.
- `backup_retention: usize` (default `3`): number of backup generations kept.
- `WriteOptions::default()`/`hardened()` gives `(true, true, 3)`;
  `WriteOptions::plain()` disables both features. `.without_backups()`,
  `.without_atomic()`, and `.with_backup_retention(n)` build variants.

Existing entry points stay source-compatible and now use the hardened defaults:
`write_file`, `write_main_save`, `write_script_save`, `write_ai_save`,
`write_save_dat`, `MainSave::write`, `ScriptSave::write`, `AiSave::write`,
`SaveDat::write`, `SaveData::write_to`, `write_save_files`,
`write_save_with_slot_metadata`, and session `save_to_path`, `save_slot`,
`save_slot_with_metadata`. Explicit-option variants are:
`write_file_with_options`, `write_main_save_with_options`,
`write_script_save_with_options`, `write_ai_save_with_options`,
`write_save_dat_with_options`, `MainSave/ScriptSave/AiSave/SaveDat::write_with_options`,
`write_save_files_with_options`, `write_save_files_to_dir`,
`write_save_with_slot_metadata_with_options`, `SaveData::write_to_with_options`,
and session `save_to_path_with_options`, `save_slot_with_options`,
`save_slot_with_metadata_with_options`, `save_quick_with_options`.

All three components are serialized and validated before the first file is
replaced. A serialization or validation error leaves every existing target
file untouched. `write_save_with_slot_metadata*` also reads and serializes
`save.dat` before replacing slot files, so a corrupt `save.dat` aborts the
write with the old slot intact.

### Atomic replacement and temporary files

`write_atomic_with(target, options, writer)` is the shared seam and the test
hook for simulated failures. It creates `.<file>.tmp-<pid>-<counter>` next to
the target with `create_new`, lets the caller write bytes, flushes and syncs
the file, then renames it over the target. If writing, backup rotation, or
rename fails, the temporary file is removed and the previous target stays in
place. Non-atomic mode (`options.atomic == false`) writes directly and still
honors `options.backups`.

### Rolling backup scheme

For a target file `<dir>/<name>`, backups live under `<dir>/backup/`:

```text
<dir>/<name>            current file
<dir>/backup/<name>.1   previous version (newest)
<dir>/backup/<name>.2   next older version
<dir>/backup/<name>.3   oldest retained generation (default retention 3)
```

Before replacing an existing regular file, `.N` is removed, `.N-1..1` shift
up one generation, and the current target is copied to `.1`. Generations
above the retention count are pruned. Nothing outside the target's own
directory and its `backup/` subdirectory is touched. The `save.dat` backup
therefore lives at `<save-root>/backup/save.dat.N`; slot files back up under
`<slot>/backup/`; quicksave files and `quicksave.json` back up under
`save/save-quick/backup/`.

### Validate-before-load and validate-before-overwrite

`MainSave::validate()` runs from `parse_main_save` and `MainSave::to_bytes`.
It checks:

- `IMID` dimensions are nonzero, `width * height == cells.len()`, and every
  cell is `-1` or an index below the `I` record count.
- `I` record `next` and `children[]` references are `-1` or below the `I`
  record count.
- Every `P` `inventory_refs`, `held_refs`, and `equipment_refs` entry is `-1`
  or below the `I` record count.
- Every `D` door has `component_slots <= 4`.
- Each `SHOPS` record has 1000 stock slots and `item_count <= 1000`; the first
  `item_count` stock references are `-1` or below the `I` record count.
- `AD` references are `-1` or below the `I` record count.
- The `*RELEASE*` marker is present.

`MainSave::validate_loadable()` adds session-apply checks on top of
`validate()`: `P` character names must be nonempty and unique
(case-insensitive), and `D` door names and map names must be nonempty with
unique `(map, name)` pairs. Slot loaders (`read_save_files_from_paths`,
`read_save_slot`, quicksave reads) call it after parsing and before returning
`SaveData`, so the entity store can apply the bundle without duplicate-name
failures. `write_save_files_to_paths` and `SaveData::validate` also call it
before replacing files. Plain `MainSave::parse`/`to_bytes` keep the module's
existing duplicate-name round-trip contract.

Structural parsing already rejects bad markers, truncation, wrong record
sizes, trailing bytes, invalid door states, non-finite floats, invalid
`IMID` table alignment/length, and impossible `I`/`P`/`D`/shop counts
(`check_records` bounds every count against the remaining file bytes).
`ScriptSave` enforces format version 3, marker order, opaque section
structure, and the 2000-flag limit. `AiSave` enforces format constant 12,
nonzero grid dimensions, exact grid byte size, header/footer offset dwords,
and the zero footer terminator.

Slot-level `read_save_files_from_paths` requires all three components
(`s_main.sav`, `s_script.sav`, `s_ai.sav`) to exist and parse. There is no
missing-`s_ai.sav` fallback: a missing component is reported as
`SaveError::MissingComponent { slot, file, path }` rather than silently
regenerating state. `read_save_files` returns `SaveError::EmptySlot` for a
missing directory, a non-directory, or a folder with none of the three
components; `MissingComponent` names the specific absent file when another
component exists.

`validate_slot_number(slot)` accepts only the original slots `-2..=4`
(`-2`, `-1`, `0..=4`) and returns `SaveError::InvalidSlot` otherwise.
`validate_menu_slot_metadata(data_root, slot)` requires a populated
`save.dat` row with a matching validity field for menu slots `0..=4`
(`EmptySlot` for a missing file or empty row, `Corrupt` for a mismatched
validity field). `read_save_slot` combines both guards with
`read_save_files`.

Session `load_slot(slot)` validates the slot number, menu metadata, and all
three files before calling `apply_save_data`, so a failed load returns
`SessionError::Save(...)` with the file/offset/field or path and leaves the
live session unchanged. `load_from_path` uses the same parsed bundle path.
Saved `s_main.sav` error messages name the failing field (for example
`P record 0 (P) inventory_refs[0] references item 500, ...` or
`IMID cell[0] ...`).

### Quicksave slot foundation

Constants in `src/save/paths.rs`:

- `QUICKSAVE_SLOT = -3` (distinct from `-2`, `-1`, `0..=4`).
- `QUICKSAVE_DIR_NAME = "save-quick"`; the directory is
  `<data-root>/save/save-quick`, never `save-3`.
- `QUICKSAVE_METADATA_FILE_NAME = "quicksave.json"`.

The bundle contains the native `s_main.sav`, `s_script.sav`, and `s_ai.sav`
files plus `quicksave.json` with `timestamp` (Unix seconds), `area`, `map`,
`tick`, `seed`, and `app_version`. `quicksave_paths`, `quicksave_dir`,
`quicksave_metadata_path`, `write_quicksave`,
`write_quicksave_with_options`, `read_quicksave_files`,
`read_quicksave_metadata`, `read_quicksave_metadata_if_present`,
`read_quicksave_bundle`, and `configured_quicksave_paths` are exported from
`opensoulbringer::save`.

Quicksave never writes `save.dat` or any original slot directory. Session
`save_quick()`/`save_quick_with_options()` build the normal native bundle and
write it to the quicksave directory with the sidecar; `load_quick()` validates
the bundle and any present sidecar before applying it (a missing sidecar is
tolerated for copied native bundles; a corrupt sidecar returns
`SaveError::Corrupt { file: "quicksave.json", .. }`). `quicksave_paths()` and
`save_quick`/`load_quick` are additive; default save behavior is unchanged
unless called. `load_from_path` recognizes a `save-quick` directory as
`QUICKSAVE_SLOT`.

### Tests

Synthetic hardening coverage lives in `tests/save_hardening.rs`:

- Atomic success/failure leaves no temporary files, keeps the old target on
  simulated write failure, and supports non-atomic opt-out.
- Rolling backups create, rotate, prune excess generations, retain three by
  default, and can be disabled.
- Bundle and `save.dat` round trips are byte-identical and back up previous
  files.
- Validation before overwrite rejects bad references/IMID dimensions without
  replacing existing slot files; corrupt `save.dat` blocks metadata updates
  before slot writes.
- Corrupt/truncated main/script/AI components, bad references/IMID cells,
  invalid I/P/D counts, bad versions, and zero-cell IMID grids return typed
  errors.
- Empty slots, missing components, missing/empty/mismatched `save.dat` rows,
  and invalid slot numbers return clear errors.
- Quicksave writes the dedicated directory and metadata, loads back, rotates
  backups, rejects corrupt metadata/components, and leaves original slots and
  `save.dat` byte-identical.

Session coverage lives in `tests/session_hardening.rs`:

- `load_slot` empty/missing-component/invalid-slot guards and corrupt or
  truncated component loads leave `GameSnapshot::persistent_snapshot()`
  unchanged.
- Quicksave/quickload round trip matches the persistent snapshot, overwrites
  with backups, isolates original slots and `save.dat`, and rejects corrupt
  metadata without mutating the session.
- Session save helpers default to atomic+backup writes and honor opt-out
  options.

Ignored original-data coverage lives in
`tests/save_hardening_original_data.rs`: it loads shipped `save-1` through the
hardened loader, resaves it into a temporary copy with atomic writes and
backups (twice, confirming backup bytes), round-trips `save.dat` in the temp
copy, rejects a corrupt copy with a clear `s_main.sav` error, and confirms the
original install files and directory listing are unchanged.

### Test results

- `cargo test --test save_hardening --test save_module`: 17 passed
  (7 + 10), 0 failed.
- `cargo test --lib save`: 9 passed (8 `data::save` plus one renderer test
  matched by the filter), 0 failed.
- `cargo test --test session_hardening`: 3 passed, 0 failed.
- `cargo test --test session_hardening --test session_integration --test session`:
  14 passed (3 + 7 + 4), 0 failed.
- With `SOULBRINGER_GAME_DIR` set:
  - `cargo test --test save_hardening_original_data --test save_original_data -- --ignored`:
    2 passed (1 + 1), 0 failed.
  - `cargo test --test session_real_data --test session_ai_combat -- --ignored`:
    4 passed (2 + 2), 0 failed.
- All touched Rust files were formatted with
  `rustfmt --edition 2024 --config skip_children=true`.

`cargo test --lib --tests` passed on the shared tree (0 failed). Plain
`cargo test` does not reach the tests because the unrelated
`examples/gpu_probe.rs` example fails to compile with E0597 (`args` borrowed
for `'static`); that file is outside the save work and was not edited. The
hardening tests and all ignored save/session original-data tests pass.
