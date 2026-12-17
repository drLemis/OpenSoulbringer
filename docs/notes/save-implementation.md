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
same bytes.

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
- The `s_ai.sav` body is opaque. A generated AI body is not supported beyond
  the minimal synthetic image used by tests.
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

Remaining work for the main integration is the session adapter itself. It must
copy live item, character, door, shop, and actor arrays into these records,
resolve pointer indices into the runtime pools, and apply area, world-map, and
last-teleport values after load. The save module does not depend on
`src/session` or `src/entity`.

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
