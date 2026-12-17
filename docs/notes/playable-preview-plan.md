# Playable Preview Plan

Status: active priority, 2026-12-17. Issue #56. The owner asked for a tangible,
testable game to play first (walk around, watch cutscenes, touch menus), with
parity closure continuing afterwards under Phase 7 (#47, #48-#55).

## Definition of a playable preview

A Windows x64 zip that a player can extract, point at a legal Soulbringer
install through the launcher or `--data-root`, and use to:

1. Start through the launcher or `opensoulbringer.exe play`.
2. Watch or skip the intro cutscene (`data\intro.bik`), then reach the main menu.
3. Load the shipped `save-1` or start New Game on `eriv`.
4. Walk with WASD/arrows and visibly see the world scroll and the character
   move; see NPCs/enemies in the world.
5. Read and advance dialogue and select choices with mouse/keyboard.
6. Open Inventory (`I`), Journal (`J`), Pause (`Esc`), Load/Save, Options, and
   Credits, and return to play.
7. Save to a scratch or configured save directory, reload, and exit cleanly
   with the original install unchanged.
8. Use a basic attack or interaction in the world.

## Current gaps (before this push)

- The windowed render3d camera is fixed to the save/arrival pose
  (`TerrainView::prepare`), so walking changes session state without scrolling
  the view.
- The player placeholder sprite is anchored at fixed screen position
  `(267, 293)`, not projected from the player's world position.
- Other characters (ferryman, brigands, Allis) are not drawn in the world.
- Windowed input has movement, dialogue, and menu bindings, but no player
  attack/interaction binding.
- The only distribution zip was built while a render subagent was mid-edit;
  no preview-ready zip or player-facing controls guide exists yet.

## Immediate tasks

| Task | Scope | Done when |
|---|---|---|
| Follow camera + world scroll | `src/app/terrain.rs`, `src/app/window.rs` | Windowed play recenters the render3d camera on the player (explicit `--camera follow`); replay/headless `--camera save|default|capture` output stays byte-identical. |
| Project player and characters | `src/app/terrain.rs`, `src/render3d` public APIs (read-only use) | Player placeholder is drawn at the player's projected world position; NPCs/enemies are visible at their world positions (placeholder art acceptable). |
| Camera rebuild cost | `src/app/terrain.rs` | Terrain/object/character meshes update on movement at a bounded threshold without re-uploading cached texture pages; measured cost recorded. |
| Basic attack/interaction | `src/session/**`, `src/app/**` | Deterministic public `GameSession` player attack/interact action exists and a window key/mouse binding invokes it; tests cover it. |
| Controls guide | `docs/PLAY_GUIDE.md` | Launch, controls, screens, saves, cutscene, and known limitations are documented for a player. |
| Preview build + smoke | `dist/`, `scripts/build_dist.ps1`, `docs/notes/playable-preview.md` | Clean-commit static-CRT zip built and smoke-tested with real data on a temp save dir; screenshots/evidence recorded; original install hashes unchanged. |

## Investigated blockers (2026-12-18)

Reproduced with the windowed build and replay diagnostics:

- **Intro skip / PAUSED**: a single Escape/Space key skips `intro.bik`; an
  extra Escape press after the skip opens the PAUSED screen and stops world
  ticks (screenshot confirmed). Fix: input grace/debounce after `finish_intro`
  so the skipping press cannot trigger Pause.
- **Start on the boat, not the pier**: `spos.dat` `pP_START` is `(20102,4464)`
  on the boat. `eriv.s` ends the ferry sequence at `pP_TALK` `(19025,4471)` on
  the pier; the preview plays only `intro.bik` and skips that sequence.
  Windowed play should start at `pP_TALK`; replay/headless stays at
  `pP_START` for byte parity.
- **Movement stuck on the boat**: `WorldMap::walkable` only accepts
  `hcoll == 0`. On `eriv` the pier cells `(72..=78, 16..=17)` are special
  cells (`has_spt=255`) with `spt.shape_type == 9` and `hcoll == 1`. Blocked
  special cells on `eriv` are only shape 0 (3 cells, heights 361..576) and
  shape 9 (12 cells, heights 0..256 = the pier ramp). `world-load.md` section
  3.1 confirms special cells with `hcoll != 0` get AI surface category 9
  (floor). Treating shape-9 special cells as walkable opens the continuous
  path boat -> pier -> shore.
- **Loaded original save position**: `character_position_and_facing` falls back
  to `pP_START` for `P` when no live-state sidecar exists, so original
  `save-1` also starts on the boat. Full typed save position decoding remains
  P7.4 work (`P7-BUG-001/003/004`); the preview uses the pier start.

## Implement-first breadth (2026-12-18 direction)

The owner clarified: implement missing playable functionality first, polish/parity
later. Render parity wave-4 tuning was interrupted and its WIP render changes
parked (not committed). Current breadth-first focus:

- Inventory screen use/equip actions from the window (not read-only).
- Data-driven map traversal/teleports/doors/carts with a window refresh hook.
- Shop/trade transactions (list, buy, sell) with deterministic inventory and
  gold rules, followed by a minimal shop UI.
- Keep the preview zip rebuildable from clean commits and smoke-tested.

## Preserve

- All existing default, original-data, and Python tool tests stay green.
- Replay/headless parity capture output is unchanged for existing commands and
  checkpoints; parity metrics are not claimed or tuned in this push.
- No original game data in tracked files or the zip; original install stays
  read-only; windowed runs are not fullscreen-exclusive.
- `--parity` guards and default-off QoL behavior remain unchanged.
