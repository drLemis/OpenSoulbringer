# Playable Preview Implementation Notes

Date: 2026-12-17. Issue: #56. Scope: windowed playability and follow camera.
No commit was made. Original game data was read only.

## What changed

### Follow camera for windowed play

- Added `CameraPreference::Follow` and `CameraSource::Follow`.
- `PlayArgs::default()` now selects `Follow`. Replay keeps `Auto` and its
  existing save/default camera selection.
- `--camera follow` is accepted by `play` and `replay`. Explicit
  `--camera save|default|capture` remains static.
- Help text and validation messages list all four camera modes.
- New pure helpers in `src/app/terrain.rs`:
  - `follow_camera(base, [x, y, z])` preserves the base eye-target offset,
    orientation, height, roll, and zoom. Formula:
    `offset = base.eye - base.target`, `target = player`,
    `eye = target + offset`.
  - `follow_camera_for_position(base, world, player)` clamps X/Y to the map
    world rectangle `[0, width*256] x [0, height*256]` and samples terrain
    height at the clamped point. Non-finite components fall back to the base
    target.
  - `follow_position_for_session(world, session)` uses player `P`'s raw
    position (24.8 fixed world units, directly renderer world units) and
    terrain height.
  - `TerrainView::prepare_following` builds the view centered on the session
    player.
  - `project_world_position` and `projected_anchor_visible` provide
    deterministic projection and screen-margin checks.
- Player world position used for the camera is the session entity
  `P` position plus `WorldMap::height_at` height. For real `eriv`, the start
  position is `[20102, 4464, 240]`.

### Follow rebuild threshold and cost

- `FOLLOW_REBUILD_THRESHOLD = 128.0` world units (half a 256-unit cell).
- `TerrainView::update_follow_camera(renderer, world, session)`:
  - returns `false` for static views or movement below the threshold;
  - rebuilds terrain and object batches at the new pose;
  - reuses cached texture pages through `TextureCache` and uploads only pages
    that the new mesh needs;
  - keeps the previous camera and meshes if an upload fails, logs a warning,
    and does not panic;
  - increments `follow_rebuilds()` and records `last_rebuild_micros()`.
- Object models load once into `TerrainView` and rebuild through the existing
  public `build_objects_with_models` API. No `src/render3d/**` file changed.
- Windowed play calls `update_follow_camera` after each simulation tick.
  Replay calls it before capturing frames when `--camera follow` is explicit.
- Real-data measurement on `eriv` in the development test binary:
  - 4 living characters at load.
  - 5 rebuilds: `[7763, 15096, 7758, 6766, 7674]` microseconds.
  - Average: about 9.0 ms per rebuild.
  - Terrain triangles after rebuild: 2073.
  - Uploaded terrain page count stayed constant across synthetic rebuilds.

### Visible player and characters

- Static non-follow rendering still uses the cached fixed `(267, 293)`
  placeholder quads. Replay/headless paths do not enter the follow branch, so
  their pixels stay unchanged.
- Follow mode projects every living character from world position and terrain
  height:
  - The player `P` uses the existing `.ty7` profile sprite path
    (`compose_character_sprites` + cached `SpriteCache`) when the level
    supplies `Brigand1` and pages. It uses a high-contrast marker otherwise.
  - Other living non-player characters draw deterministic colored markers
    derived from stable name hashes. Each marker has distinct body and head
    colors. Off-screen characters are skipped.
  - Dead characters are not drawn.
- Terrain, objects, characters, snow, and render3d HUD/cursor remain in the
  existing draw order. Dialogue and screen overlays still draw over the scene.

### Player attack and interaction APIs

Added additive public APIs to `GameSession` (`src/session/ai_combat.rs`,
re-exported from `src/session/mod.rs`):

- `PLAYER_ATTACK_RANGE = 1200.0` world units.
- `PLAYER_ATTACK_COMMAND = AttackCommand::MeleeAttack`.
- `PlayerAttackOutcome`:
  `Hit`, `Skipped`, `NoTargetInRange`, `UnknownTarget`, `TargetDead`,
  `TargetOutOfRange`, `Busy`, `NoPlayer`, `PlayerDead`, `Failed`.
- `player_attack_nearest()` attacks the nearest living non-player target in
  range with deterministic tie-break by `CharacterId`.
- `player_attack(name)` and `player_attack_target(name)` attack a named target.
- The attack uses existing verified combat behavior:
  - `CombatState::issue_attack_request` with `AttackTiming::wrapper()`
    (`1200 ms` active window, `2500 ms` cooldown).
  - Existing busy guard, `apply_hit_198`, and combat RNG stream.
  - Existing combat event drain into the session log and pending events.
  - AI sync/mirror plus `notify_provoked` when damage applies and the target
    stays alive.
  - Player faces the target before the attack.
- `PLAYER_INTERACT_RANGE = 1200.0`.
- `PlayerInteractOutcome`:
  `Interacted`, `NoTargetInRange`, `UnknownTarget`, `TargetDead`,
  `TargetOutOfRange`, `NoPlayer`, `PlayerDead`, `Failed`.
- `interact_nearest()` and `interact_with(name)` post the topic
  `i<CHARACTER_ID>` through `GameSession::post_message`. Shipped level
  scripts such as `TalkToAllis` already listen for `MSG-iALLIS`.
- No existing combat formula, attack bridge, or replay input was changed.
  No replay event was added, so `docs/notes/replay-events.md` stayed untouched.

### Window controls and status

- `InputAction::Attack` bound to `F`. Left mouse click in world view also
  attacks. A left click during dialogue still selects a choice row or skips a
  spoken line. Attack and interact do nothing while a dialogue menu or speech
  line is active.
- `InputAction::Interact` bound to `E`.
- Status line reports attack hits, damage, HP change, death, cooldown, range
  failures, and interaction topics.
- Existing movement, pause, inventory, journal, save, quicksave, quickload,
  dialogue choice, and skip bindings are unchanged.

### Files changed

- `src/app/terrain.rs`
- `src/app/cli.rs`
- `src/app/input.rs`
- `src/app/window.rs`
- `src/app/replay.rs`
- `src/session/ai_combat.rs`
- `src/session/mod.rs`
- `tests/app_terrain.rs`
- `tests/playable_follow.rs` (new)
- `docs/PLAY_GUIDE.md` (new)
- `docs/notes/playable-preview.md` (new)

## Evidence and verification

### Targeted tests

All passed:

- `cargo test --test playable_follow`: 10 passed, 1 ignored real-data test.
- `cargo test --test app_terrain`: 7 passed.
- `cargo test --test app_cli`: 2 passed.
- `cargo test --test app_settings`: 8 passed.
- `cargo test --test replay_cli`: 5 passed.
- `cargo test --test replay_events`: 5 passed.
- `cargo test --test ui_screens`: 5 passed.
- `cargo test --test session_ai_combat`: 8 passed, 2 ignored.
- `cargo test --test combat_attack_timing`: 3 passed.
- `cargo test --test qol_parity`: 2 passed.
- Real-data ignored tests
  `cargo test --test replay_real_data original_save_1_ -- --ignored --test-threads=1`
  with `SOULBRINGER_GAME_DIR`:
  - `original_save_1_replay_uses_terrain_camera_and_is_deterministic`: passed.
  - `original_save_1_capture_camera_replay_is_deterministic`: passed.
- Ignored real-data rebuild/cost test
  `cargo test --test playable_follow real_data_follow_rebuild_cost_and_visible_characters -- --ignored --nocapture`:
  passed. It loaded `eriv`, rendered follow frames, triggered 5 rebuilds, and
  printed the timing above.

### Byte-identical replay and parity evidence

- Replay default remains `CameraPreference::Auto`; follow is selected only by
  windowed play default or explicit `--camera follow`.
- Static rendering branch is untouched: non-follow `draw_scene` still draws
  the same cached `character_quads` from `prepare`.
- `tests/app_terrain.rs` still checks:
  - terrain view output matches `render_full_frame` pixels for the default
    camera;
  - replay terrain frames are byte-identical across repeated runs;
  - default, capture, and save-fallback camera frames keep existing behavior.
- `tests/qol_parity.rs` proves default and all-QoL replay frames/checkpoints
  remain byte-identical.
- The two real-data save-1 camera tests prove default save camera and capture
  camera replay frames remain deterministic on original data.
- `playable_follow` proves `--camera follow` replay frames are deterministic
  and differ from the default map-center view.

### Windowed smoke test

Command used a temporary config and save path outside the repository, real
`eriv` data, true windowed mode, skipped intro, null audio, and 5 ticks:

```powershell
$env:OPENSOULBRINGER_AUDIO='null'
.\target\debug\opensoulbringer.exe play `
  --config <temp>\config.toml `
  --data-root <Soulbringer root> `
  --save-dir <temp>\saves `
  --map eriv --auto-quit-after-ticks 5 --skip-intro `
  --windowed --width 640 --height 480
```

Result: exit code 0. The engine saved `s_main.sav`, `s_script.sav`, and
`s_ai.sav` under the temporary save folder and exited cleanly. The temporary
directory was removed afterwards.

### Formatting and unrelated failures

- `cargo fmt --check`: passed at final check.
- `cargo test --lib`: 176 passed, 2 ignored, 1 failed in
  `render3d::pages::tests::page_decode_applies_palette_and_optional_flip`
  (`199` versus `198` red byte). That file is `src/render3d/pages.rs`, which is
  outside this task scope and was modified by another active subagent. This
  task did not touch `src/render3d/**`.

## P8.1.2 follow-up: per-character `.ty7` profiles

Issue #60 replaces the follow-mode placeholder and NPC markers with
per-character `.ty7` profile rendering.

- `src/app/terrain.rs` now scans the map level code folders and global
  `data/PCStage*` folders into a case-insensitive `CharacterProfileIndex`.
  `resolve_character_profile` / `resolve_profile_for_character` resolve each
  character:
  - `P` prefers `session.presentation().player_model` (`SetPCModel`), then
    character profile, actor-model profile, and script ID.
  - Other characters use their character profile, actor-model profile, script
    ID, and `cinfo.dat` profile speaker/model mappings, then suffix/category/prefix
    folder matches.
  - On real `eriv`, `P` resolves to `PCStage1`, `ALLIS` to `AllisHam`,
    `ER_BRIG_2` (`mbrigand_wuss`) to `Brigand1`, and `ER_SPIDER_2` to `Spider`.
- `CharacterPages::load_for_profile` loads either the sibling level
  `b16s.b16` container or the raw `data/PCStageN/tpageNN.b16` pages.
- Follow mode caches loaded profiles and page sets per profile/pages directory.
  Every living character is drawn through `compose_character_sprites_animated`
  using the P8.1.1 animation snapshot facing, elevation, clip kind, frame, and
  capture pose. Sprites sort back-to-front by projected feet Y. Dead
  characters are skipped.
- Missing or invalid profiles/pages log a warning once and draw the documented
  colored fallback marker. Valid profiles never use the marker path.
- Static non-follow camera modes keep the fixed `Brigand1` placeholder
  composition byte-identical for replay and capture parity.
- Tests added:
  - `tests/playable_follow.rs`: `set_pcmodel_changes_player_profile_resolution`,
    `missing_or_invalid_profile_uses_marker_with_warning`, and ignored real-data
    `real_data_eriv_character_profiles_resolve_and_render`.
  - `tests/render3d.rs`: animated pose/facing/frame assertions in
    `ty7_parser_frame_selection_and_character_layout`.

## Remaining playability gaps

- Combat is a single deterministic nearest-target melee action. There is no
  target cursor, ranged attack, spell UI, or mouse-hover target selection.
- Exact original `.ty7` part transforms, proportions/scaling application, and
  per-animation frame tables are still approximations; follow mode uses the
  documented part-stack layout plus deterministic clip/frame offsets.
- Inventory and journal screens are read-only. Item use/equip APIs exist on
  `GameSession` but have no window inventory controls.
- Options screen is a read-only settings summary.
- Follow camera rebuilds in 128-unit steps and the player can shift slightly
  between rebuild steps.
- Script-driven camera cuts/pans and map transitions do not yet rebind the
  window terrain view automatically.
- A preview zip was not built in this task because build scripts and `dist/`
  are outside this scope and another render subagent was active.
