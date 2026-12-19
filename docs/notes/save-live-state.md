# Live state persistence for generated saves

Status: implemented, 2026-12-19. Issue #85 (P8.6.2); magic sidecar, quest-log
save state, and legacy save notes updated for #76 and #81.

The original `s_main.sav` `P` records do not carry verified world positions,
facing, or per-character profile assignments. The original `s_ai.sav` body is
still opaque. Generated saves therefore store live runtime state in a small
deterministic engine sidecar, `s_live.json`, beside `s_main.sav` in each slot
directory.

## Chosen approach

- **Sidecar only for live runtime state:** store character positions/facing/
  profile/model/visibility, character AI hooks, AI actors and controllers,
  combat slots, script waits and cursors, script controls, and presentation/
  camera state in `s_live.json`.
- **No typed `s_ai.sav` body:** generated saves write `AiSave::minimal()` for
  `s_ai.sav`. Loaded original saves preserve their opaque `s_ai.sav` bytes
  unchanged. Live AI state is restored from `s_live.json`. Without a sidecar,
  the session deterministically rebuilds AI actors and defaults from the native
  save data.
- **Native state stays native:** `s_main.sav` still carries HP/dead state,
  stats, flags, gold, mana (`secondary[0]`), Magic stat, elemental resistance
  floats, inventory/equipment references, items, doors, shops, and door
  components. `s_script.sav` still carries script flags, script files,
  `DOORKEY`, quest log (`QUESTLOG`), macros, hex stones, compass, and charset
  data.
- **Untouched original compatibility:** an untouched original save with no
  sidecar resaves to the same native bytes and writes no sidecar. A sidecar is
  written only when generated or live state differs from the deterministic
  reconstruction.
- **Windowed start position:** windowed New Game starts `eriv` at the
  scripted `pP_START` boat position and runs the Eriv ferry cutscene. Slot/
  directory load and quickload keep the saved/live position.

## Sidecar schema (`s_live.json`)

Schema version `2` is written. Schema version `1` is still read and upgraded on
the next save. Deterministic pretty JSON with a trailing newline is written.
Fields marked optional use defaults for schema 1 documents.

```json
{
  "schema_version": 2,
  "player_model": "PCstage1",
  "characters": [
    {
      "name": "P",
      "profile": "P",
      "x": 1234,
      "y": 2345,
      "z": 99,
      "facing": 0.625,
      "id": 1,
      "model_index": null,
      "visible": true,
      "mcap": false,
      "ai": {
        "behavior": "idle",
        "frozen": false,
        "can_be_hit": true,
        "locked": false,
        "walk_mode": "default",
        "target": null,
        "movement_target": null,
        "animation": null,
        "alignment": null
      }
    }
  ],
  "skill_points": 0,
  "next_character_id": 2,
  "ai": null,
  "combat": null,
  "pending_job": null,
  "pending_wait": null,
  "script_state": {
    "global_setup_done": true,
    "script_paused": false,
    "script_logon": true,
    "script_abort": false,
    "messages_enabled": true
  },
  "script_meta": {
    "mcap_overrides": {},
    "profile_flags": {}
  },
  "presentation": null
}
```

### Persisted fields

- `characters`: one entry per live character in entity order. `x`/`y` are
  `u16` 24.8 fixed-point units, `z` is `i32`, and `facing` is a finite `f32` in
  radians. `id` is the stable entity `CharacterId`. `model_index`, `visible`,
  `mcap`, and `ai` restore character presentation/AI hooks. `ai.target` stores
  a character script name.
- `ai`: `next_actor_id`, wander RNG state, and one actor entry per character.
  Each actor stores its ID, character ID/name, kind, position, facing,
  velocity, alive/frozen/can-be-hit/locked/busy-guard/provoked/damaged flags,
  walk mode, flags, tags, target actor ID, animation state, and full controller
  stack. Controllers store engage, wander, follow, attack, move-to, and look-at
  fields, including saved path cells/waypoints, goals, phases, timers, and
  target actor IDs.
- `combat`: combat RNG state and active attack slots (`actor`, command,
  window/cooldown timings, phase, elapsed and remaining timers).
- `pending_job` / `pending_wait`: suspended script job (`script_file`, `block`,
  resumable `ScriptCursor`) and the current wait. A `Clock` wait is stored as
  remaining milliseconds relative to the save tick and restored against the
  new session clock.
- `script_state`: `global_setup_done`, `script_paused`, `script_logon`,
  `script_abort`, and `messages_enabled`. `current_script` is saved in the
  native `s_script.sav` header and is no longer overwritten on save.
- `script_meta`: `mcap_overrides` and `profile_flags`, which are not present in
  the native script sections.
- `presentation`: optional complete `PresentationState` JSON, including camera state
  (mode, presets, lock angle, pan/move flags), fade, UI toggles, sword,
  captures, weather, liquids, fires, carts, teleports, filters, controls,
  sequences, panels, messages, epilogue, light radii, ambient records, doves,
  factions, and level sets.
- `skill_points` and `next_character_id`: session progression and entity ID
  allocator state.
- `magic` (optional, omitted when empty): `BTreeMap<String, SpellbookState>`
  keyed by character name. Each value stores `attuned_schools` (set of school
  labels), `learned_spells` (set of action IDs), and `seculorum` (five signed
  element biases). `serde` defaults make older sidecars without `magic` load
  with empty state and keep existing JSON layouts unchanged.

### Quest log legacy field semantics

The native `QUESTLOG` section stores three counted strings and two `u32`
fields per entry. `field_a` is the quest state: `1` active
(`QUEST_ACTIVE`), `0` completed (`QUEST_COMPLETED`). `field_b` is the origin:
`0` for `QLAdd`, `1` for `QLAddScroll`. `QLRemove` writes `field_a = 0` in
place. `QLDelete` removes the entry.

Generated saves and some older saves from before #81 stored `field_a = 0` for
active entries. Those entries load and render as completed because the
completed value is also `0`. No safe automatic migration exists. The codec is
unchanged and preserves the stored values.

### Validation and failure safety

`LiveState::validate` checks the schema version, text length/NUL bounds, finite
floats, unique character names and IDs, `next_character_id`, AI actor IDs/names,
AI target/controller actor references, controller paths and timers, combat slot
timings/uniqueness, pending job cursor bounds, and script metadata keys.
Spellbook validation checks each entry:

- `attuned_schools` has at most 13 labels.
- `learned_spells` has at most 10,000 non-negative action IDs.
- Each Seculorum element is within `±MAX_SECULORUM_BIAS` (`±10000`).
- Seculorum is zero-sum balanced.

Persisted invalid Seculorum is rejected instead of normalized. `set_spellbook`
normalizes live input, but sidecar validation does not. `GameSession` then
validates the sidecar against the loaded save before any mutation:

- Live character names must exist in `s_main.sav`; magic map names must also
  exist in `s_main.sav`; AI targets must resolve.
- Saved character IDs must be complete and unique when present.
- AI actors must cover every saved character with matching IDs and names.
- Combat slot actors must be active characters and slots must pass
  `CombatState::restore_slot_states` validation.
- Presentation `player_model` must match the top-level `player_model`.

Any parse or validation error returns a `SessionError::Save(SaveError::Corrupt
{ file: "s_live.json", .. })` (or `UnsupportedVersion`) and leaves the live
session unchanged. The sidecar validator rejects unknown JSON fields.

## When the sidecar is written

`GameSession` writes `s_live.json` when one of these conditions holds:

1. The session has no saved/loaded baseline (`baseline_save` is `None`), so the
   save came from a generated or changed session.
2. The loaded/saved baseline already had a sidecar (`baseline_live_state` is
   `Some`).
3. Current live state differs from the deterministic reconstruction of
   `baseline_save` (start-point positions, reconstructed facing, legacy
   `record.name` profiles, default AI/combat/script/presentation state, zero
   skill points, and `player_model = None`).

If live state equals that reconstruction, the save writes no sidecar and
removes a stale sidecar when one exists. An untouched original `save-1` bundle
with no sidecar therefore produces three byte-identical native files and no
extra file.

Before building the sidecar, session save paths call `sync_ai_from_entities` so
characters added directly to the entity store receive actors and current
entity fields are reflected.

Writes use the same `WriteOptions` hardened path as the three main save files:
atomic temporary file plus rename, optional rolling backup under `backup/`, and
validation before replacement. `s_live.json` follows quicksave backup rules in
`save/save-quick` when quicksave is enabled.

## Load behavior

- `load_from_path`, `load_slot`, and `load_quick` read and validate `s_live.json`
  when present before applying the bundle.
- If `ai` is present, actors are restored with their exact IDs and controller
  stacks, and the character-to-actor link map is rebuilt.
- If `combat` is present, attack slots and combat RNG are restored.
- Character IDs are restored with `EntityStore::restore_character`; character
  model, visibility, `mcap`, and AI hooks are restored from the sidecar.
- `magic` entries restore per-character attuned schools, learned spells, and
  Seculorum. Missing `magic` in a legacy sidecar yields default empty state.
  After restore, `sync_attuned_schools_from_flags("P")` adds schools and spells
  for the player's `f_ATTUNED_*` flags without teaching NPCs or allies.
- Pending script job cursor/wait, script control flags, script metadata, and
  presentation state are restored. Script jobs resume from the saved cursor.
- A missing sidecar keeps legacy behavior: start-point position reconstruction,
  reconstructed facing, legacy `record.name` profile fallback, deterministic AI
  actor creation from entities, empty combat state, and default presentation.
  Door keys still load from `DOORKEY`.
- Quicksave slot `-3`, `save.dat`, and empty-slot guards are unchanged.

## Windowed entry and quickload

`src/app/window.rs` uses the original scripted New Game start: `load_map`
runs `eriv.s` SETUP (`PlaceC P pP_START` and `PlaceC ALLIS pALLIS_START`)
and polls `ErivFerryVig` on the first tick. There is no windowed preview
start override. `--load`, load-screen slot loads, and directory loads keep
the saved/live position, and `perform_quickload` never moves the player.

## Door key persistence (`DOORKEY`)

Door keys use the real `DOORKEY` opaque section in `s_script.sav`. Typed helpers
in `src/save/script_save.rs` decode and encode `(door id, key id)` pairs. Load
applies pairs to every door with a matching case-insensitive name. Save
canonicalizes live pairs by door and key order with case-insensitive
deduplication. If the baseline payload decodes to the same pair set, the writer
preserves baseline `DOORKEY` bytes exactly.

## Tests

Commands run with `$env:CARGO_TARGET_DIR` set to the shared temporary target
directory and `$env:SOULBRINGER_GAME_DIR` set for ignored tests:

- `cargo test --test save_live_state`: 11 passed, 3 ignored.
- `cargo test --test save_live_state -- --ignored --test-threads=1`: 3 passed
  (untouched original native resave, local original-slot matrix, moved original
  character/door-key round trip).
- `cargo test --test app_window windowed_save_quit_relaunch_load_restores_live_state_with_real_data -- --ignored --test-threads=1`:
  1 passed (windowed load -> save on quit -> relaunch -> save -> session reload).
- `cargo test --test content_playthrough_real_data original_generated_save_reload_gap_diagnostic -- --ignored --test-threads=1`:
  1 passed, with `KNOWN GENERATED-SAVE RELOAD GAPS: []`.
- `cargo test --test save_module --test save_hardening --test session_hardening --test session --test session_integration --test session_closure --test session_closure_p1 --test session_ai_combat`:
  all passed.

Coverage in `tests/save_live_state.rs`:

- Moved player/NPCs, profiles, player model, door keys, character IDs,
  model/visible/mcap, character AI hooks, AI actor fields, stacked
  MoveTo/LookAt controllers, attack slots, combat RNG, camera/weather/fade/UI
  presentation, profile flags, pending wait, inventory/equipment, flags, and
  quest log round-trip through `save_to_path` and `load_from_path`.
- Pending script job cursor and clock wait suspend, save, load, and resume.
- Sidecar bytes are deterministic across repeated saves and leave no temp files.
- Legacy schema 1 sidecar loads and upgrades to schema 2.
- Quicksave restores live positions, door keys, controller stack, camera, and
  weather without touching other slots or `save.dat`.
- Invalid extended sidecar state (bad AI target, duplicate character ID,
  invalid combat slot, unknown fields, bad schema) fails without mutating the
  live session.
- `magic_spellbook_seculorum_and_mana_round_trip_with_legacy_sidecar_compat`:
  sidecar round trip of attuned schools, learned spells, Seculorum, mana,
  legacy sidecar without `magic`, and rejection of unbalanced Seculorum before
  mutation.
- `attuned_flags_only_teach_player_on_save_load_and_npcs_stay_unchanged`:
  legacy `f_ATTUNED_*` flags populate only the player on load/sync; NPC state
  stays unchanged.
- Replay checkpoints, frames, and `meta.json` remain deterministic with the
  sidecar present.
- Plain bundle writers still produce only the three native save files.
- Windowed entry origin test in `src/app/window.rs` proves only fresh New Game
  uses the preview start.

## Remaining gaps

- `s_ai.sav` stays opaque for original saves and is minimal for generated
  saves. The original body format is not generated.
- Dialogue transient state, session tick/RNG, timer atoms, item-use log, timed
  item effects, audio state, AI clock, and queued AI attack requests remain
  transient.
- Character raw `P` template fields and unknown actor tail bytes outside modeled
  values rely on baseline native preservation.
- `DOORKEY` stores door names without map names. Doors that share a name across
  maps share a key list in the original format.
- `CHAR_PROFMAN`, `CHARINFO`, `CHAR_WOBJ_MAN`, and `CHARSET` stay in their
  native/opaque forms. `CHAR_PROFMAN` is not a per-character assignment store.
- Original saves with no sidecar keep the legacy profile fallback (`record.name`)
  instead of reconstructing profiles from script definitions.
- Magic sidecar validation is strict for persisted data. Live `set_spellbook`
  normalizes unbalanced Seculorum input, while sidecar load rejects it.
  Exact retail teacher flow and Seculorum formulas remain approximations (see
  `docs/notes/magic-implementation.md`).
