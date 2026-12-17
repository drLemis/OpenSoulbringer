# Live state persistence for generated saves

Status: implemented, 2026-12-18. Issue #56 follow-up.

`src/session/persistence.rs` rebuilds character positions from map start points after a load. The original `s_main.sav` `P` records do not contain verified world positions, facing, or per-character profile assignments. `s_ai.sav` is opaque. This change preserves live character state across generated saves without changing original save compatibility.

## Chosen approach

- **Character positions, facing, profiles, and player model:** store them in a small engine sidecar, `s_live.json`, beside `s_main.sav` in the slot directory.
- **Door keys:** use the real `DOORKEY` opaque section in `s_script.sav`. The section format is understood: `u16 count`, then `(door id, key id)` counted strings. Entry 10 in the shipped save is `dallis`/`allis_key`, matching `AddDoorKey dallis allis_key` in `doors.s`.
- **Other script sections:** `CHAR_PROFMAN` is a profile-definition table (`profile id -> model .bin` plus flags), not a per-character profile assignment. `CHAR_WOBJ_MAN`, `CHARSET`, and `CHARINFO` are not used for live character positions or profiles. They remain opaque and byte-preserved. The sidecar therefore carries `Character.profile`.

Plain bundle writers (`write_save_files`, `write_save_files_with_options`, `write_save_files_to_dir`, and quicksave metadata helpers) still write only their documented files. The game session save/load paths manage `s_live.json`.

## Sidecar schema (`s_live.json`)

Schema version `1`. Deterministic pretty JSON with a trailing newline. Character entries use entity character order.

```json
{
  "schema_version": 1,
  "player_model": "PC1.BIN",
  "characters": [
    {
      "name": "P",
      "profile": "P",
      "x": 182,
      "y": 154,
      "z": 0,
      "facing": 1.25
    }
  ]
}
```

- `schema_version`: must equal `1`. A different value returns `SaveError::UnsupportedVersion` with file `s_live.json`.
- `player_model`: optional string for `SetPCModel`. Omitting it is valid and yields `None`.
- `characters`: one entry per live character. `x` and `y` are `u16` 24.8 fixed-point units. `z` is `i32`. `facing` is a finite `f32` in radians.
- Validation rejects unknown JSON fields, empty character names, embedded NULs, non-finite facing values, duplicate character names (case-insensitive), and names that are absent from `s_main.sav`. Validation occurs before any live session state changes.
- The sidecar stores only engine state strings and numbers. It never stores raw assets, save-section payloads, or opaque byte buffers.

## When the sidecar is written

`GameSession` writes `s_live.json` when one of these conditions holds:

1. The session has no saved/loaded baseline (`baseline_save` is `None`), so the save came from a generated or changed session.
2. The loaded/saved baseline already had a sidecar (`baseline_live_state` is `Some`).
3. Current live state differs from the legacy reconstruction of `baseline_save`: start-point positions, reconstructed facing, legacy `record.name` profile fallback, and `player_model = None`.

If the live state equals that reconstruction, the save writes no sidecar and removes a stale sidecar when one exists. An untouched original `save-1` load therefore produces no extra file.

Writes use the same `WriteOptions` hardened path as the three main save files: atomic temporary file plus rename, optional rolling backup under `backup/`, and validation before replacement. `s_live.json` follows quicksave backup rules in the dedicated `save/save-quick` directory when quicksave is enabled.

## Load behavior

- `load_from_path`, `load_slot`, and `load_quick` read and validate `s_live.json` when present before applying the bundle.
- A corrupt or invalid sidecar is a hard `SessionError::Save` with file `s_live.json`. The live session remains unchanged.
- A missing sidecar keeps the previous behavior: start-point position reconstruction, reconstructed facing, legacy `record.name` profile fallback, and `player_model = None`. Door keys still load from `DOORKEY`.
- Present sidecar entries set character position, facing, profile, and dialogue character-to-profile mapping. Dead characters keep their saved HP and alive state and also receive their position, facing, and profile.
- Quicksave slot `-3`, `save.dat`, and empty-slot guards are unchanged. Quicksave writes and loads its own `s_live.json` inside `save/save-quick`.

## Door key persistence (`DOORKEY`)

Added typed helpers in `src/save/script_save.rs`:

- `DoorKeyEntry { door, key }`
- `decode_door_keys_payload`
- `encode_door_keys_payload`

Load applies each `(door, key)` entry to every door with a matching case-insensitive name. Save canonicalizes live pairs by door order and key order, with deduplication by case-insensitive `(door, key)`. If the baseline payload decodes to the same pair set, the writer preserves the baseline `DOORKEY` bytes exactly. This keeps the shipped `s_script.sav` byte-identical on an untouched resave. Changed key lists encode deterministic pairs into `s_script.sav`.

## Compatibility guarantees and test results

Commands run from `E:\Code\OpenSoulbringer`.

- `cargo test --test save_live_state`: 6 passed, 2 ignored.
- With `SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'`:
  - `cargo test --test save_live_state -- --ignored --test-threads=1`: 2 passed.
  - `cargo test --test save_original_data --test save_hardening_original_data --test session_closure_real_data --test content_playthrough_real_data -- --ignored --test-threads=1`: all passed (1, 1, 6, and 7 tests).
  - Additional original-data suites passed: `session_real_data` (2), `session_closure_p1_real_data` (4), `session_fidelity` (2), and `replay_real_data` (4).
- `cargo test --test replay_cli --test replay_events --test save_module --test save_hardening --test session_hardening --test qol_parity`: all passed.
- `cargo fmt --check`: clean.

Coverage in `tests/save_live_state.rs`:

- Moved player (`move_player`), mutated facing, living/dead NPC positions, profiles, player model, and door keys round-trip through `save_to_path` and `load_from_path`.
- Sidecar bytes are deterministic across repeated saves, backed up on overwrite, and leave no temporary files.
- Slot `load_slot` and quicksave round trips preserve live state and door keys. Quicksave does not touch other slots.
- Untouched original `save-1` resave is byte-identical for `s_main.sav`, `s_script.sav`, and `s_ai.sav`, and the output directory has no `s_live.json`.
- Moved original `save-1` characters and added door keys round-trip with a sidecar.
- Missing sidecar falls back to start-point reconstruction and legacy profile fallback, keeps `DOORKEY` keys, and a resave of that reconstructed state writes no sidecar.
- Corrupt JSON, unsupported schema version, and unknown sidecar character entries fail clearly and leave the live snapshot unchanged.
- Replay checkpoints, frames, and `meta.json` remain deterministic when save-on-exit includes `s_live.json`.
- Plain bundle writes still produce only the three native save files.

## Remaining gaps

- `s_ai.sav` stays opaque. Typed AI actor state, AI grids, and AI-side fields are not restored.
- Character `model_index`, `visible`, `mcap`, raw `P` template fields outside modeled values, entity AI state, and entity definitions still do not round-trip beyond existing baseline preservation.
- Dialogue transient state, pending script job/wait, timers, and RNG remain transient by design.
- Original saves with no sidecar keep the legacy profile fallback (`record.name`) instead of reconstructing profiles from script definitions.
- `DOORKEY` stores door names without map names. Doors that share a name across maps share a key list in the original format. Canonical encoding deduplicates equal `(door, key)` pairs.
- `CHAR_PROFMAN`, `CHARINFO`, `CHAR_WOBJ_MAN`, and `CHARSET` stay opaque. `CHAR_PROFMAN` is not a per-character assignment store.
