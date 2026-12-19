# Content Audit and Deterministic Playthrough Segments (P7.3)

Status: P7.3 audit work in progress, 2026-12-17; source/test layout, quest-chain
and all-map VIG audit updated for #81 on 2026-12-19. This note covers the
ignored real-data audits and playthrough segments. The all-map and asset audits
now live in `tests/cases/research_audit/content_audit.rs`, the VIG polling
audit lives in `tests/cases/research_audit/vig_polling_audit.rs`, and the
playthrough segments live in `tests/cases/real_data/content_playthrough_real_data.rs`
(4 tests, all `#[ignore]` because they need original data). It does not change
source files, original game files, or tracked captures. The original game was
not launched.

Current test commands (modules are compiled into `real_data` and
`research_audit` with `--features real-data`):

```powershell
$env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --locked --features real-data --test real_data content_playthrough_real_data -- --ignored --nocapture --test-threads=1
cargo test --locked --features real-data --test research_audit content_audit -- --ignored --nocapture
cargo test --locked --features real-data --test research_audit vig_polling_audit -- --ignored --nocapture
```

Original audit run (7 playthrough tests at that time, 31.55 s): 7 passed, 0
failed. `cargo fmt --check` passed.

## 1. All-map and all-script content audit

Test: `original_all_maps_content_audit`.

The test opens one real `GameSession` with `ScriptToggles { poll_vigs: false, .. }` and seed 17. It loads every row in `data/maps.dat` in file order. For each map it clears script errors, runs the level setup, `EnteringMap`, and `TempSetup`, drives pending jobs with deterministic speech/menu input, and records per-map counts.

Measured counts:

| Item | Count |
|---|---:|
| `maps.dat` rows | 58 |
| maps loaded without error | 58 |
| global setup script errors | 0 |
| per-map script errors or unsupported commands | 0 |
| maps with pending script job after drive | 0 |
| map entry hook runs (`EnteringMap`, `TempSetup`) | 116 (2 per map) |
| NWOBJ top-level records | 611 |
| NWOBJ contained rows | 103 |
| distinct NWOBJ map names | 50 (all resolve in `maps.dat`) |
| scripts parsed by `GameSession` | 69 |
| script parse issues | 0 |
| total live characters across maps | 632 |
| total live objects across maps | 563 |
| total live doors across maps | 182 |
| total `.dat` object placements across maps | 10,205 |
| total merged NWOBJ placements across maps | 611 |
| total `.dat` model-list entries across maps | 1,429 |

All 58 maps completed setup and both map-entry hooks synchronously. The audit recorded 0 pending-job ticks for every map because `GameSession::load_map` runs the setup and hook bodies without a yield in this data set. The test prints one `MAP <level>: ...` line per map with dimensions, cells, loaded script count, level block counts, hook list, entity counts, placement counts, model counts, area counts, `.spt`/`.spg` counts, ticks, completion, and error count.

Test: `original_all_scripts_parse_and_route`.

The test reads all 69 `.s` files from `data/script`, parses each file with `parse_script_named`, walks every statement including nested `IF`, `WHILE`, and `SWITCH` bodies, and checks every command name with `scripts::commands::is_known_command`.

Measured counts:

| Item | Count |
|---|---:|
| script files | 69 |
| top-level blocks | 1,093 |
| `SETUP` blocks | 58 |
| `VIG` blocks | 1,035 |
| command statements | 20,734 |
| distinct command names | 267 |
| unknown or unrouted commands | 0 |
| action registry entries | 340 |
| corpus action commands | 267 (all routed) |
| built-in commands | 14 |
| control keywords | 9 |

`mirespit.s` is empty and parses with 0 blocks. The test prints per-file block and command counts.

## 2. Asset reference audit

Test: `original_asset_reference_audit`.

The test loads every map through `GameSession::without_scripts()` and checks references through the project asset loaders. It reports exact counts and fails on any missing asset that the documented loader treats as an error.

| Asset class | Loader path | Checked | Missing / errors |
|---|---|---:|---:|
| Terrain cell pages | `render3d::pages::TextureCache::for_level` + `decode_page` (`levels/<level>/bins.bin` override then `data/tpageNN.bin`) | 938 distinct map/cell page refs | 0 |
| Level `.b16` containers | `world::WorldTilePages::load_for_world` (`levels/**/b16s.b16`) | 65 containers, 968 pages | 0 |
| `.ob` placement models | `render3d::ObModel::load` on `world.objects()` model names | 1,001 map/model refs | 0 missing, 0 parse errors |
| `.ty7` character profiles | `render3d::CharacterProfile::load` over `levels/**` profile folders | 328 profiles, 3,796 parts, 3,796 `.ty7` files | 0 errors |
| Global `.ty7` files | `render3d::Ty7Part::load` in `data/` | 3 files | 0 errors |
| Fonts | `text::FontSet::load_dir` | 16 `.fnt` files | 0 errors |
| Glyph pages | `text::GlyphPages::load` (`RPG.PAL` + `tpage78..81.bin`) | 4 pages | 0 errors |
| Stage1 dictionary | `dialogue::load_stage1_dictionary` | 1,227 entries | 0 errors |
| `wavs.dat` files | `AudioAssets::missing_report` | 783 rows | 3 missing rows (known constants) |
| `wsfx.dat` files | `AudioAssets::missing_report` | 378 records | 0 missing |
| Script music | `AudioAssets::resolve_music_file` over parsed script arguments | 22 distinct `.wav` names | 4 missing (known constants) |
| Script SFX | `AudioAssets::resolve_sfx_file` over parsed script arguments | 56 distinct `.wav` names | 0 missing |
| Intro cutscene | `AudioAssets::intro_bik_path` + `data::bink::read_metadata` | 1 file | 0 errors (`320x240`, 2,461 frames) |

Additional asset observations:

- `wsfx.dat` uses 57 distinct level names. All 57 resolve in `maps.dat`.
- The script corpus contains 122 distinct `Capture` / `TDCapture` animation names. The project has no separate standalone animation file loader. Animation IDs live in the macro/save stores, and the script capture state is tracked by the session.
- 405 `.dat` `MODEL=` entries are not referenced by any object placement. One such entry is absent from its level folder: `dhex1: Bpoly.ob`. `render3d::objects::load_models` loads only placement model names, so this entry does not fail the loader.
- 33 of 328 character profiles have no `proportions.dat` values. `CharacterProfile::load` treats missing parameter tables as empty and does not return an error. All profiles have `scaling.dat`.

### Missing original assets and documented error behavior

Test: `original_missing_asset_gap_diagnostic`.

The test pins the known missing original assets so the main asset audit can stay strict on required loader paths:

| Gap | Exact items | Loader behavior |
|---|---|---|
| `wavs.dat` missing files | rows 2 (`ig_106.wav`), 718 (`m-f-ex1.wav`), 766 (`scaree.wav`) | `WavTable` parses. `AudioAssets::missing_report` reports rows. `KNOWN_MISSING_WAV_FILES` matches. |
| Script music missing files | `rpg13.wav`, `rpg25.wav`, `rpg29.wav`, `rpg32.wav` | `AudioAssets::resolve_music_file` returns `None`. `KNOWN_MISSING_MUSIC_FILES` matches. Scripts use these names in `PlayMusic` commands. |
| `cinfo.dat` portrait files absent in `data/ports/` | `dwarevl.bin`, `gargosdmn.bin`, `gargoshmn.bin`, `vampire.bin` | `ProfileRegistry::load_cinfo` keeps the names. The session loader does not open portrait files at map load. |
| Script portrait command target absent in `data/ports/` | `lghtstrl.bin` from `blood.s` line 103 (`CachePortrait LGHTSTRL.BIN`) | `data/ports/` contains `LGHTSTLR.bin`, which matches the `LGHTSTLR.BIN` spelling used by other script lines. The loaders do not open the file during session setup. |
| Unreferenced model list entry absent | `dhex1: Bpoly.ob` | `world.models()` contains the name. No `.dat` object placement uses it. `load_models` does not request it. |

`PlayMusic 0` and `PlayMusic STOP!` appear as sentinels in scripts and are not file references. The parser classifies other `PlayMusic` / `PlayLoopedMusic` arguments that end in `.wav`.

## 3. Deterministic playthrough segments

### Segment 1: eriv arrival to ferry completion plus 100 ticks

Test: `original_eriv_arrival_segment_is_deterministic`.

Each fresh session uses seed 7 and default script toggles. The segment loads `eriv`, ticks once, skips speech and choice input deterministically, completes the ferryman VIG (243 ticks), asserts zero script errors, asserts `gd_ALLIS_LOCKED_DOOR`, asserts quests `ql001` and `ql002`, and advances 100 more ticks for a total of 344 ticks.

Canonical state includes map id and map file, tick, RNG state, last random value, sorted flags, quest entries, character names/positions/facing/HP/gold/profile, item pool slots, character inventories and equipment, door names/maps/state/speed/closed ratio/components, dialogue state, script pending state, and the SHA-256 of the persistent snapshot debug form.

Result: two fresh runs produced byte-identical canonical state of 36,449 bytes.

```text
sha256 = d26697c59552119fe6a38162b62bf2921cd5ba126c17862c7dcadae9e35f9bcc
```

### Segment 2: eriv arrival, talk gift flow, item use, equip, save, and reload

Test: `original_eriv_talk_item_save_segment_is_deterministic`.

Each fresh session uses seed 11. The segment runs the same eriv arrival and ferry flow, kills `ER_BRIG_2`, posts `iALLIS`, drives the `TalkToAllis` gift flow (2 ticks), verifies quest `ql002` and flag `gt_ALLIS_GIVEN_RUNE_OF_KNIVES`, sets player HP to 40, awards `apple` with count 2, uses the apple (HP becomes 60 and stack count decreases by one), awards `ar_plt_hd_merc`, equips it, saves to a temporary directory outside the repository, reloads into a fresh session with seed 111, and compares persisted discrete state.

The save directory is removed after the run. Two fresh runs produced byte-identical combined canonical state (before save plus after reload) and identical save files.

```text
canonical_bytes = 70682
sha256 = ead730857e067abe153f3fa3f531da7f470fd10e2ec82018eb6113ede30953e3
s_main.sav = b1fb465fd1aae5a9af55e69a6f0b60894a04671a95d70c6c1472ee214cbc4a3f
s_script.sav = d2d9b4ca27a4cdcd2525db02e8def28102ddc0f2287ae054cc29dcb9a1426236
s_ai.sav = 574a1a10c86e1fcbe0b1807a3ce3145bc694ba3494d0699796ef1fe8b6cd8b5d
```

The reload comparison covers persisted discrete fields: map, flags, quest log, character script IDs/HP/stats/gold/flags/alive/visible/serial, item pool records, character inventories and equipment, and door names/maps/state/speed/closed ratio/components. The original segment excluded character numeric IDs, profile names, positions, facing, AI actor state, current script, and player model. The later `s_live.json` sidecar work (section 4) restores those fields for generated saves.

### Segment 3: multi-map quest chain `ql012` and `ql013`

Test: `original_quest_chain_ql012_ql013_nforest_faith1_stemptop_is_deterministic`.

Each fresh session uses seed 23, runs `InitialSetup` once, loads `nforest`,
then loads `faith1`, then `stemptop`. The segment posts `iANDRUS` and runs
`TalkToAndrus` choices `6` then `0`, which adds active `ql012` with
`(field_a, field_b) = (1, 0)`. It posts `iELRIC` and runs `TalkToElric` choices
`5` then `0`, which deletes `ql012` with `QLDelete` and adds active `ql013`
with `(1, 0)`. `stemptop` SETUP runs `QLRemove ql013`, which marks `ql013`
completed in place with `field_a = 0`, `field_b = 0`, and preserved title,
body, and order. The test saves to a temporary directory, reloads into a fresh
session, and asserts quest-log and discrete reload equality.

Two fresh runs produced byte-identical combined canonical state and save
hashes:

```text
canonical sha256 = 703e6905f12fb6a74849789c45cbf3f5912f339c59152dff4efddae0d2b4761b
s_main.sav = ddcfb355e6f8ce43a20105cffd72aba6bf21005858ff120255a9ce78a6c80562
```

Existing `eriv` quest expectations in `session_closure_real_data.rs` and
`session_closure_p1_real_data.rs` use the completed-state semantics. This
segment covers quest-log state, save/load, and determinism. The rendered
journal screen is covered separately by `tests/cases/ui_text_cli/journal_ui.rs`,
`tests/cases/real_data/journal_ui_real_data.rs`, and
`tests/cases/real_data/tile_backgrounds_real_data.rs` (see
`docs/notes/journal-ui.md`).

## 4. Findings for triage

These findings come from the generated-save reload diagnostic test and the persistent-snapshot comparison. This subagent did not edit `docs/BUGS.md` or shared source.

Test: `original_generated_save_reload_gap_diagnostic`.

Update 2026-12-18 (P8.6.2): these generated-save reload gaps are fixed. The
`s_live.json` schema 2 sidecar restores character positions/facing/profiles,
door keys, AI actors/controllers, combat state, character IDs, `current_script`,
`player_model`, pending script waits, and presentation/camera state. The
diagnostic now reports `KNOWN GENERATED-SAVE RELOAD GAPS: []`. The table below
is the original audit record.

After the eriv talk gift flow and save/reload cycle, these differences remain:

| Field | Before save | After reload |
|---|---|---|
| `P` facing | `-1.5887156` | `0.785315` (map start angle) |
| `ALLIS` position | `(1155, 3196, 576)` | `(20097, 4185, 240)` (named start point) |
| `ALLIS` profile | `Mcitizen_AllisHam` | `ALLIS` |
| Door `dallis` keys | `["allis_key"]` | `[]` |
| `current_script` | `hcompass.s` | `eriv.s` |
| `player_model` | `PCstage1` | `None` |
| `ER_SPIDER_2` character ID | `CharacterId(4)` | `CharacterId(3)` |
| AI actors | live target, controller, animation state | reloaded idle actors |
| `next_actor_id` | `5` | `4` |

Cause evidence:

- `s_ai.sav` is still an opaque passthrough. `GameSession::build_save_data` reuses `AiSave::minimal` for fresh saves and the baseline body for loaded saves. Character positions, facing, profiles, and AI actor state do not come back from the opaque body.
- `MainSave` character records do not contain character positions or profile names. Reload recomputes positions from map starts and named points.
- `DoorRecord` has no key list field in the current adapter, so `Door.keys` is lost.
- `build_script_save` overwrites `current_script` with the active level script. Presentation state, including `player_model`, is reset on load.
- Character IDs are reassigned from spawn order after dead characters are omitted or collapsed.

Impact: the main playthrough segments pass for persisted discrete fields, but full save/reload equivalence needs P7.4 `s_ai.sav` typing and a decision on door keys, character profiles, and presentation state. The diagnostic test prints the gap list and asserts persisted discrete equality only.

Other audit notes:

- The original setup audit uses `poll_vigs: false`, so it proves setup and entry-hook execution, not broad VIG polling on every map.
- Update 2026-12-19 (#81): `tests/cases/research_audit/vig_polling_audit.rs`
  now runs the all-map VIG polling audit with default `poll_vigs: true`,
  seed 17, and a 700-tick budget on all 58 maps after the `InitialSetup`
  bootstrap. Final summary: `maps=58 ok_maps=56 triaged_maps=2
  untriaged_maps=0 failed_maps=2 panics=0 load_errors=0 bootstrap_errors=0
  setup_errors=0 tick_errors=7 coverage_errors=0 timeouts=2 choice_errors=0
  triaged_failure_records=3 triaged_occurrences=9 untriaged_failure_records=0
  tick_budget=700 registered_vigs_total=11295 vig_definitions_total=11295
  vig_category_totals(FALSE=8395,msg=1214,timer=583,other=1103)`.
  Trigger coverage: `registered_distinct_names=918 triggered_distinct_names=87
  skipped_distinct_names=842 skipped_also_triggered_names=11
  never_triggered_distinct_names=831 total_triggered_occurrences=3380
  maps_with_triggered=48 skipped_category_totals(FALSE=271,msg=231,timer=231,other=109)
  never_triggered_category_totals(FALSE=266,msg=231,timer=226,other=108)`.
  The three triaged failures are allowlisted: `diamond` timeout at
  `watchtheopening` (cart 6 waits for player entry into `cart6e`/`cart6w`),
  and `stemple` seven `tele4` `postmsg` queue full errors plus one `tele4`
  timeout (message-driven teleports are not implemented). Any new failure
  fails the test. See `docs/notes/journal-ui.md` for the full audit summary
  and VIG fix list.
- The `online/offline` script path for `CachePortrait LGHTSTRL.BIN` has no file. The likely original spelling is `LGHTSTLR.BIN`. No project loader fails on this typo.

## 5. Remaining P7.3 gaps and proposals

| Gap | Current evidence | Proposal |
|---|---|---|
| Map transitions and `LASTTELE` | The audit loads each map directly. Update #131: `tests/cases/real_data/playable_traversal.rs::exiting_faith1_alph_cross_map_lands_clear_of_closed_door_and_restores_input` now walks through a real `faith1` teleport rectangle to `faith` and asserts the map id, entry, landing position, `last_teleport`, lock restoration, and movement; `travel_to_map_eriv_to_faith_via_teleport` and `walking_onto_the_jetty_teleports_to_constep` cover scripted/explicit cross-map travel. Hooks order after travel, entity-set comparison against a fresh map load, and save reload after a rectangle travel remain open. | Add a deterministic transition segment that also asserts `EnteringMap`/`TempSetup` order, entity set, and save/reload state (`last_teleport` persists; reload does not bounce). |
| Doors and interpolation | Audit counts 182 live doors and segment 2 checks door state/components across reload. Door keys fail reload. Door tick interpolation and `UUDoorStill` waits lack real-map segments. | Add a door segment on `eriv` and `tpalace` that opens, locks, and interpolates doors over fixed ticks, checks `DoorTransition` events, and round-trips keys after the save fix. |
| Carts | Existing P1 test covers `diamond` `rtr.dat`, `CARTINAREA-`, and `MoveCart`. No save/reload or transition segment covers cart state. | Add a `diamond` segment that advances `MoveCart`, checks cart state and script predicates, saves, and reloads. |
| Quests and journal | Update #81: `original_quest_chain_ql012_ql013_nforest_faith1_stemptop_is_deterministic` now covers a multi-map `nforest -> faith1 -> stemptop` chain with `QLAdd`/`QLDelete`/`QLRemove`, save/load, preserved completion state, and byte-identical repeat hashes. Journal UI rendering is covered by `journal_ui.rs` and ignored real-data journal/tile tests. The segment does not compare a journal screen snapshot or original capture. | Remaining: add journal screen state/view snapshot or original capture comparison (`journal-open` still pending), and keep the legacy `field_a = 0` active-entry issue documented. |
| Shops and inventory actions | Segment 2 covers `AwardOb`, apple use, and equip. `tests/cases/real_data/shop_ui_real_data.rs::real_shop_ui_trade_flow_and_trade_background_render` now runs real `eriv` `HAMM_SHOP` `ShopPanel` Buy/Sell/Repair/Identify actions and deterministic original trade-background rendering. It does not compare post-shop save/reload state or cover `GIVETAKE` on real data. | Add a save/reload comparison around the `eriv` shop flow on a temporary save copy (gold, stock, backpack, durability, identified flags), and add a real-data `GIVETAKE` path if a reachable shop supplies it. |
| Original save-slot matrix | The local install has files only in `data/save/save-1`. `save-2` and `save0..save6` directories are empty. `data/save.dat` has 5 metadata records (`0..4`) with names `11`, `12`, `13`, `14`, `oldtest`. Existing ignored tests cover `save-1` only. | Add a matrix over every available original slot bundle (currently only `save-1`). Add tests for empty `save-2` and `save0..save6` guards, metadata mismatch rejection, and temp-copy mutated saves for slots `-2`, `-1`, `0..4`, and quicksave `-3`. Confirm original install hashes stay unchanged. |
| Original-vs-reimplementation playthrough state | The playthrough segments prove deterministic self-consistency. They do not compare against original game state captures. | After P7.2 capture support lands, write state files for these segments and compare discrete fields against original observations. |
| Save reload gaps | NPC positions, P facing, profiles, door keys, AI state, current script, and player model do not reload from a generated save. | Triage each gap into P7.3/P7.4. Prioritize typed `s_ai.sav` restore, door key persistence, and profile/presentation state or document approved parity exceptions. |
