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
