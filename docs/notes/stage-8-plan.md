# Phase 8 Plan - Playable Game Completion (Close-Enough Frontier)

Status: active roadmap layer, 2026-12-18. Research snapshot: HEAD `bdb7ba6`. Tracking issue: #57. Parent roadmap: #1.

**Wave 1 complete:** #59, #60, #61, #62, #64, #65, #69, #74, #79, #80, #85, #88, and #89 are implemented and merged into `main`. Default tests and targeted real-data suites pass. Wave 2 work remains open under #57.

This note answers two questions:

1. What does the project lack to be a proper videogame on par with the original?
2. What is the next roadmap layer, with subissues and sub-subissues?

Primary evidence comes from current source, `docs/notes/*`, `docs/reference/manual-parity.md` and `manual-parity-data.json`, and `ghidra/notes/*`. The research ran against the windowed app, session, renderer, audio, save, and UI code. It did not modify original game files or launch the original game.

## 1. Diagnosis: why the roadmap changes

Phase 7 (#47) treats the 2% pixel-parity gate as the main frontier. Current measurements are `main-menu` 33.9951% and `eriv-arrival` 67.7702%. Only 2 of 10 parity checkpoints have staged original captures (`docs/BUGS.md` P6-BUG-001, P6-BUG-004, P6-BUG-005. `docs/notes/parity-report.md`).

At the same time, the windowed game lacks broad player-facing systems:

- The protagonist has no walking animation. The player uses a static `Brigand1` placeholder stack. NPCs draw as colored markers (`src/app/terrain.rs:346-376, 860-960`).
- Script camera, fade, capture, weather, and FX commands update session state only. No window code consumes them (`src/session/presentation.rs`, `src/session/host.rs:1289-1432`).
- Combat has one nearest-target melee action. The player attack uses a 1200-unit radius immediately. AI uses a 70-unit range and invented 0.4 s windup (`src/session/ai_combat.rs:506-719`, `src/ai/engine.rs:84-145`).
- Inventory equip is unreachable from the live screen. Shops have verified trade math but no UI. Character panel and combo editor exist only as models in `src/app/parity.rs`.
- World pickup, container search, drop, examine, and door/key interaction have no window path. The manual quick-start route stops at step 3 (`docs/reference/manual-parity.md` quick-start).
- The Options screen is read-only. Many bound manual keys are unhandled no-ops (`src/app/input.rs:432-491`, `src/app/window.rs:1173-1237`).
- Generated-save reload keeps positions through `s_live.json`, but `s_ai.sav` remains opaque and AI controllers/combat/live flags do not persist (`src/save/ai_save.rs`, `src/session/persistence.rs:61-68, 781-787`).
- The intro cutscene is silent. Ambient and attached `wsfx.dat` SFX are parsed but never scheduled (`src/app/common.rs:1390-1410`, `ghidra/notes/audio-bink.md:543-554`).

A 2% main-menu pixel gate is not the next game milestone. A visible, operable, complete game loop comes first. Exact pixel and fidelity closure returns after Phase 8 exits.

## 2. What "close enough proper videogame" means

Phase 8 exits when a player can run the game from a window and complete a meaningful playable slice without missing core interactions.

### Exit criteria

1. The manual quick-start route works end to end: character panel point spending, ferryman barrel and box search, combo creation and execution, food use, brigand fight, key use and door unlock, Ferryman dialogue and reward.
2. The player can pick up, drop, examine, and use world objects and containers. Doors, keys, and carts work. Every action has visible feedback.
3. The protagonist, NPCs, and enemies render with appropriate `.ty7` sprites and animate at least idle, walk, attack, hurt, death, and scripted capture poses. Normal profiles do not fall back to colored markers.
4. Scripted cutscenes play visibly: camera cuts, pans, and presets, fades, `Capture`/`AddControl` sequences, timed callbacks, whole-cutscene skip, and synchronized intro/cutscene audio.
5. Combat supports target selection, cycling, and cancel, an action sidebar, combos, per-action timing and animation, enemy health feedback, and a player death/game-over/respawn/retry flow.
6. Inventory equip, unequip, drop, use, and examine work. Equipment affects combat. The character screen spends advancement points. Magic, spellbooks, mana, Seculorum, and statuses have gameplay effect. A shop screen buys, sells, repairs, and identifies through a conversation or script entry point.
7. Generated saves survive save, quit, relaunch, and load without losing position, actors, controllers, flags, quests, or equipment. Original `save-1` stays valid.
8. Music, SFX, voice, ambient/emitter/attached `wsfx`, and cutscene audio work. The Options screen edits the eight original controls. Manual keys either work or are removed from the advertised bindings.
9. A deterministic vertical-slice acceptance run and a real-data windowed smoke pass. The preview zip rebuilds from a clean commit. Original install hashes stay unchanged. Default tests stay green.

### Manual quick-start status

The printed manual quick-start route is the cleanest early-game acceptance test (`docs/reference/manual-parity.md` quick-start, printed pages 4-5).

| Step | Action | Current result |
|---:|---|---|
| 1 | Start New Game, watch intro, stand at end of road | Works as preview. Intro video is silent. New Game starts on the `eriv` pier. |
| 2 | Open character panel and spend advancement points | Blocked. Panel is model-only in `src/app/parity.rs`. `C` is unhandled. |
| 3 | Search ferryman barrels and boxes, take fish | Blocked. No world container or pickup path. |
| 4 | Open combo panel, rename `Combo1` | Blocked. Combo editor is model-only. |
| 5 | Add two knife `cut` actions and loop to first | Blocked. No action sidebar or combo execution. |
| 6 | Select food and return to play | Partial. Food can be used from inventory with Enter. No sidebar selection. |
| 7 | Target first brigand and start combo | Partial. `F`/LMB hits nearest target within 1200 units. No target cursor or combo. |
| 8 | Eat food when hurt and restart combo | Partial. Food heals work. Combo is missing. |
| 9 | Take `Allis Ham's Key` and unlock Ferryman door | Blocked. Key use emits `KeyDoorHook` only. No door interaction. |
| 10 | Talk to Ferryman and continue to Madrigal | Partial. Dialogue works. Earlier progression blocks the route. |

## 3. Gap matrix

Status labels: **USABLE** means reachable in windowed play. **CORE ONLY** means library/session/tests exist without a window path. **MODEL ONLY** means UI or state model exists without live wiring. **MISSING** means absent or placeholder only.

### 3.1 Player-facing systems

| System | Status | What exists | Main gap | Evidence |
|---|---|---|---|---|
| Main menu, New/Load/Quit, pause | USABLE | Five entries, load/save slot validation, pause, overwrite prompt, save-on-exit | Main-menu selection feedback missing. Credits is project info, not original credits. | `src/app/screens.rs`, `src/app/window.rs:779-921`, `src/text/render.rs:510-589` |
| Intro cutscene | PARTIAL | FFmpeg video decode, 2x fit, skip, debounce, fallback | Audio is decoded but never mixed. Decode runs on UI thread. | `src/app/common.rs:1244-1250`, `src/audio/cutscene.rs:945-1119`, `docs/notes/cutscene-playability.md` |
| Movement, camera | PARTIAL | WASD/arrows, wall slide, shape-9 pier, follow camera, RMB yaw/pitch | No click-to-move, run, zoom, camera front/behind, smooth follow. Script camera ignored. | `src/app/window.rs:1295-1348`, `src/app/terrain.rs:125-234, 603-617`, `src/app/input.rs:432-491` |
| World interaction | CORE ONLY / MISSING | Entity placement, containers, doors, key hooks, `Reveal`, `AwardOb` | No window pickup, container search, drop, examine, door, or key use. | `src/session/traversal.rs:306-531`, `src/inventory/item_effects.rs:601-633` |
| NPCs and AI | PARTIAL / PLACEHOLDER | AI controllers tick in session. Shipped VIGs move and attack. | NPCs draw as markers. Capture/sequence states are not executed. AI controllers and pathfinding are approximate. | `src/session/ai_combat.rs:1408-1427`, `src/app/terrain.rs:860-960`, `docs/notes/ai-fidelity-wave2.md:141-162` |
| Basic combat | PARTIAL | Nearest-target attack, damage core `+0x198`, cooldown guard, AI attacks | Single melee action, instant hit, no target UI, no windup on player, geometry-free hit check, AI range 70 vs player 1200. | `src/session/ai_combat.rs:506-719`, `src/combat/state.rs:571-622`, `src/ai/engine.rs:84-145` |
| Magic and statuses | CORE ONLY / PLACEHOLDER | Scroll/wand callbacks, statuses, timed heals/mana/bombs | No spellbook, mana cost, teacher, Seculorum, or spell world effect. Statuses have no gameplay effect. Timed damage bypasses combat death pipeline. | `src/inventory/item_effects.rs:576-599`, `src/session/ai_combat.rs:866-936`, `docs/notes/gameplay-fidelity-wave1.md:40-98` |
| Action sidebar and combos | MODEL ONLY | `ActionSidebarState`, `ComboEditorState`, views, tests | Not wired to window, HUD, or execution. Bound keys are no-ops. | `src/app/parity.rs:1020-1580, 1777-2110`, `src/render3d/hud.rs:332-410` |
| Inventory and equipment | PARTIAL | Backpack list, gold/capacity, filter, use item | Equip key is unreachable. No icons, drag/drop, bags, containers, examine, drop, or armor-region UI. Equipment stats do not affect session damage. | `src/app/screens.rs:1431-1537, 1803-1841`, `src/inventory/**` |
| Character panel and advancement | MODEL ONLY | Five stats, level cap 41, point spending model, `AwardEP` +6 points | No screen. Spent points do not change live stats. | `src/app/parity.rs:723-1010`, `src/session/ai_combat.rs`, `ghidra/notes/gameplay-gaps.md` 2.7 |
| Journal and quests | PARTIAL | Typed `QuestLog`, journal list/body, real `eriv` `ql001`/`ql002` | No completed strike-through, body scrolling, or tracking. Only opening quests tested. All-map audit used `poll_vigs: false`. | `src/app/screens.rs:1547-1675`, `docs/notes/content-audit.md:22-66, 182-193` |
| Shops and trade | CORE ONLY | Verified pricing, stock, buy/sell/repair/identify math, `ShopPanel` state | No shop screen, conversation entry, or real-data transaction segment. | `src/inventory/shop.rs`, `src/inventory/trade.rs:215-555`, `src/session/host.rs:2447-2468` |
| Save and load | PARTIAL | Hardened writes, backups, `s_live.json` positions/facing/model, `DOORKEY`, original `save-1` byte identity | Windowed `eriv` load resets to `pP_TALK`. `s_ai.sav` opaque. AI controllers, combat, and live flags lost. Only `save-1` available locally. | `src/app/window.rs:692-755`, `src/save/ai_save.rs`, `docs/notes/save-live-state.md` |
| Death, game over, ending | PLACEHOLDER | `PlayerDied`, `DeathAnimation`, `GameOver`/epilogue records | Dead player can still move. No visible death animation, game-over/retry flow, epilogue, or rolling credits. | `src/combat/state.rs:306-415`, `src/session/host.rs:2280-2303`, `src/session/presentation.rs` |
| Options and controls | PARTIAL / DIVERGENT | Config schema, launcher, Options summary | Options read-only. Eight original controls not live. Many bound keys no-op. F5/F6/Esc diverge from manual. | `src/app/screens.rs:497-600`, `src/app/input.rs:432-491`, `src/app/window.rs:1173-1237` |
| HUD and dialogue UI | PARTIAL | Terrain/object/HUD composition, HP/mana, dialogue text/choices, tooltips | No script HUD messages, enemy bar, compass needle, or equipped weapon. Dialogue portraits always placeholder. Speaker side fixed. | `src/render3d/hud.rs:327-437`, `src/app/common.rs:622-654`, `src/render3d/snow` path in `src/app/terrain.rs:777-811` |
| Audio | PARTIAL | Real winmm backend, mixer, script SFX/music, voice, focus mute | Ambient/emitter/attached `wsfx` never scheduled. Cutscene audio absent. No 3D pan/attenuation. | `src/app/common.rs:1325-1432`, `src/audio/engine.rs:851-940`, `docs/notes/audio-backend.md` |

### 3.2 Immediate loop defects to fix first

These are small, concrete blockers found during the audit:

- **Windowed `eriv` load overwrites saved position.** `enter_game` always calls `place_windowed_preview_start` on `eriv` (`src/app/window.rs:692-755`). Loading `save-1` or a generated save lands at `pP_TALK` and discards `s_live.json`. Quickload avoids this path.
- **Inventory equip is unreachable.** The footer advertises `E: equip`. `ScreenInput::Equip` exists, but `screen_input_for_actions` never produces it (`src/app/screens.rs:1803-1841`, `src/app/window.rs:1163-1170`).
- **Script HUD messages are invisible.** `presentation.hud_messages` and `SessionEvent::Message` have no renderer consumer (`src/session/host.rs:926-975`, `src/app/common.rs:622-626`).
- **Dead player can still move.** `move_player` does not check HP. There is no game-over path (`src/session/mod.rs` `move_player`, `src/app/terrain.rs:831`).
- **Timed damage bypasses combat.** Poison, bombs, and timed effects set HP directly instead of using `CombatState::subtract_hp` and death/AI handling (`src/session/ai_combat.rs:866-936`).
- **Preview start skips the original ferry flow.** `eriv` windowed New Game goes straight to `pP_TALK`. This is a documented preview shortcut (`docs/notes/playable-preview-plan.md:48-72`).
- **Many bound actions are no-ops.** Run, zoom, camera front/behind, target keys, sidebar/action/combo slots, character/combo panels, panel back, and script skip keys are defined and unhandled (`src/app/input.rs:432-491`, `src/app/window.rs:1173-1237`).

### 3.3 Fidelity later (not Phase 8 blockers)

These items stay in Phase 7 or post-Phase 8 polish:

- 2% pixel parity gate, capture campaign, main-menu/HUD pixel residuals, RGB565/filter paths, exact panel art, font and color fidelity.
- Exact `.ty7` skeleton transforms from the open `0x004f98xx` path, `.spt` types 1..8, `.ob` lighting/order ties, exact snow RNG, exact `.ty7` shading.
- Exact AI wrapper/filter branches, original pathfinding graph search, exact attack timing edge cases beyond decoded data, debug `+0xc8`, exact death RNG constants.
- 3D audio pan/attenuation/EAX, exact music fade curves, exact voice-duration timing.
- Full original-save matrix beyond available slots, exact `s_script` opaque body typing, optional Hex/dove/mine content, advanced QoL/modding.

## 4. New roadmap layer: Phase 8

### 4.1 Meta issue

- **#57 [P8] Phase 8: Playable game completion (close-enough frontier)** is a sub-issue of #1.
- #57 owns the exit criteria above and lists six workstreams.
- Phase 7 (#47, #48-#55) is marked deferred. #56 is superseded by Phase 8 and its remaining build/smoke work moves to #87.

### 4.2 Workstreams and tasks

#### P8.1 Animation, sprites, and world presentation (#58)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #59 | P8.1.1 Build the actor animation runtime and pose state | none | Deterministic animation clock, clip/pose state, snapshots for renderer. |
| #60 | P8.1.2 Render every character with its `.ty7` profile instead of markers or placeholders | #59 | Living characters use profile sprites. markers only as explicit missing-profile fallback. |
| #61 | P8.1.3 Consume world presentation state: doors, carts, weather, liquids, fire, FX, and swaps | none | Script world state becomes visible. Snow obeys cues. Doors/carts render and animate. |
| #62 | P8.1.4 Present HUD feedback: script messages, enemy health, compass, and equipped weapon | none | HUD messages appear. Enemy bar, compass, weapon box use live state. |

#### P8.2 Scripted cinematics, camera, fades, and transition presentation (#63)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #64 | P8.2.1 Wire script camera state to the window camera and complete player camera controls | none | `CamCut`/`CamPan`/`CamCentre`/modes and `cam.dat` presets affect the window. Camera keys work. Capture modes stay static. |
| #65 | P8.2.2 Render fades and scene transition presentation | none | `Fade`/`PalFade` overlay, transition fades, photo/mouse/teleport/sword toggles. |
| #66 | P8.2.3 Run scripted cutscene sequences with `Capture`, `AddControl`, and skip | #59, #64, #65 | Script sequences animate actors and camera, block and resume waits, and skip cleanly with `.`. |
| #67 | P8.2.4 Mix and synchronize cutscene audio with video | none | Intro and scripted cutscenes play synced audio. Skip/focus stops audio. |

#### P8.3 Combat, targeting, attack patterns, combos, and failure loop (#68)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #69 | P8.3.1 Add combat targeting and unify hit geometry, range, and collision rules | none | Target cursor/keys, mouse targeting, shared spatial hit rules, collision blocking. |
| #70 | P8.3.2 Implement the action sidebar and combo execution | none | Six categories, five actions, slots, combo editor/executor, combat-only stop rules. |
| #71 | P8.3.3 Map per-action attack patterns, timing, and animation frames | #59, #70 | `actions.dat`/cinfo mapping drives windup/active/recovery, frames, ranged and melee actions. |
| #72 | P8.3.4 Add combat feedback, death animation, respawn, and game-over flow | #59 | Hurt/death visuals, dead-player input lock, game-over/retry/load flow. |

#### P8.4 RPG systems and player-facing UI (#73)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #74 | P8.4.1 Complete the inventory and equipment loop | none | Equip reachable. Use/drop/examine/icons/bags. Equipment stats affect combat. |
| #75 | P8.4.2 Add the character panel and live advancement point spending | none | `C` panel, five stats, points spend/lock/apply, save persistence. |
| #76 | P8.4.3 Implement magic, spellbooks, statuses, and world item effects | #70 | Spellbook/panel, mana, Seculorum, world spell effects, statuses in rules, combat-pipeline damage. |
| #77 | P8.4.4 Build shop, trade, repair, and identify UI with conversation entry | none | Shop screen over verified trade core with script/conversation entry. |

#### P8.5 World interaction, progression, and ending slice (#78)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #79 | P8.5.1 Close world interaction: pickup, containers, drops, examine, doors, and keys | none | Manual quick-start steps 3 and 9 work in windowed play. |
| #80 | P8.5.2 Wire traversal, map transitions, and door/cart presentation into windowed play | #79 | Load position fix, door/cart/travel wiring, fades/arrival, multi-map route. |
| #81 | P8.5.3 Complete journal, quest-chain verification, and all-map VIG polling | none | Journal completion/scroll, multi-map quest segment, 58-map VIG audit. |
| #82 | P8.5.4 Present epilogue, `wsoul` credits, game-over, and ending screens | #72, #80 | Visible epilogue/credits/ending and return-to-menu flow. |

#### P8.6 Runtime UX, persistence, audio, and playable build readiness (#83)

| Issue | Task | Depends | Outcome |
|---|---|---|---|
| #84 | P8.6.1 Schedule ambient, emitter, attached, and random `wsfx` audio | none | World ambience and attached SFX play. Voice stops on skip. |
| #85 | P8.6.2 Make generated save/load restore the live game reliably | none | Typed `s_ai` or deterministic rebuild, live-state persistence, window roundtrip, stale bug cleanup. |
| #86 | P8.6.3 Finish manual controls, editable options, and core menu UX | none | Eight options editable, no bound no-op keys, visible menu selection. |
| #87 | P8.6.4 Run the playable vertical-slice acceptance, rebuild preview, and sync docs | #82, #85, #86 | Acceptance evidence, clean zip, smoke, updated docs. |

### 4.3 Dependency summary

Native `blocked_by` links:

- #60 blocked by #59.
- #66 blocked by #59, #64, #65.
- #71 blocked by #59, #70.
- #72 blocked by #59.
- #76 blocked by #70.
- #80 blocked by #79.
- #82 blocked by #72, #80.
- #87 blocked by #82, #85, #86.

Soft ordering: #61/#62 feed #72 and #80. #67 pairs with #66. #74/#77 pair with #79. #84 pairs with #65 and #66.

## 5. Suggested execution waves

### Wave 1: Make the game move and react

Goal: remove the visible "not a game" gaps.

- #59 animation runtime -> #60 character sprites.
- #61 world state rendering, #62 HUD feedback.
- #64 camera state, #65 fades.
- #79 world interaction closure, #80 load-position fix and traversal wiring.
- #74 inventory equip fix.
- #85 save/load live-state fix.
- #69 targeting and hit rules.
- #64 and #69 can start in parallel because they touch different seams.

### Wave 2: Make the loops complete

Goal: complete the manual quick-start route and core RPG/combat loops.

- #66 scripted cutscene runner, #67 cutscene audio.
- #70 action sidebar and combos -> #71 attack patterns/timing, #76 magic/statuses.
- #72 death/game-over/retry.
- #75 character panel.
- #77 shop UI.
- #81 journal, quest chain, all-map VIG audit.
- #82 epilogue and ending screens.
- #84 `wsfx` ambient/attached audio.
- #86 options and manual controls.

### Wave 3: Prove the slice and rebuild

Goal: close Phase 8 with evidence.

- #87 acceptance run, clean static-CRT zip rebuild, smoke evidence, docs sync.
- Re-run default tests, real-data ignored suites, and tool tests.
- Verify original install hashes unchanged.
- Resume Phase 7 only after Phase 8 exit criteria pass.

## 6. Parked Phase 7 work

Items #47 and #48-#55 are marked `deferred` and removed from `ready-for-agent`. They remain valid for later parity closure:

1. #48 render parity below 2% and #49 capture campaign after broad screens/world rendering settle.
2. #50 content and playthrough verification after #81/#82 supply routes and state.
3. #51 fidelity closure after animation, combat timing, AI, and save state have a stable target.
4. #52 performance and soak after functional churn settles.
5. #53 release engineering reused by #87 for the playable zip, then completed for final release.
6. #54 optional advanced QoL after the core game works.
7. #55 final parity/release gate stays last.

This plan does not discard Phase 7 work. It puts the visible game first and uses Phase 7 to close fidelity after the game is playable.

## 7. Documentation drift to correct

These notes lag current source and should be fixed during affected tasks:

- `docs/PLAY_GUIDE.md` and `docs/notes/ui-screens.md` say inventory is read-only or lacks use/equip. Source has use and an equip helper, but equip is unreachable from input.
- `docs/notes/audio-backend.md` says app wiring is pending. `src/app/common.rs` now uses `SelectedSoundBackend`. ambient/attached/cutscene audio is still absent.
- `docs/BUGS.md` P7-BUG-001..004 partially predate the `s_live.json` sidecar and `DOORKEY` fix.
- `docs/notes/script-closure.md` status tables predate closure work and current host behavior.
- `docs/STATUS.md` and `docs/notes/save-live-state.md` should reflect current preview and save behavior after #85/#87.

## 8. Primary source index

- Manual facts: `docs/reference/manual-parity.md`, `docs/reference/manual-parity-data.json`.
- Status and bugs: `docs/STATUS.md`, `docs/BUGS.md`, `docs/PLAY_GUIDE.md`, `docs/notes/content-audit.md`, `docs/notes/final-verification.md`, `docs/notes/parity-report.md`.
- Rendering/animation/UI: `src/app/terrain.rs`, `src/render3d/**`, `src/text/render.rs`, `src/app/screens.rs`, `src/app/window.rs`, `docs/notes/render3d-wave2.md`, `docs/notes/render3d-wave3.md`, `docs/notes/ui-screens.md`, `ghidra/notes/text-ui.md`.
- Gameplay/session: `src/session/**`, `src/combat/**`, `src/ai/**`, `src/inventory/**`, `src/entity/**`, `src/dialogue/**`, `src/audio/**`, `docs/notes/playable-preview.md`, `docs/notes/playable-preview-plan.md`, `docs/notes/gameplay-fidelity-wave1.md`, `docs/notes/ai-fidelity-wave2.md`, `ghidra/notes/gameplay-gaps.md`.
- Save/audio formats: `src/save/**`, `src/session/persistence.rs`, `src/audio/**`, `docs/notes/save-live-state.md`, `docs/notes/save-implementation.md`, `docs/notes/audio-backend.md`, `ghidra/notes/save-serialization.md`, `ghidra/notes/audio-bink.md`.
- Distribution: `scripts/build_dist.ps1`, `docs/notes/distribution.md`, `docs/notes/cutscene-playability.md`.
