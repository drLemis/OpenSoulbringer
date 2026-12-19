# Manual-Derived Parity Reference

Status: extracted 2026-12-18. This note and `docs/reference/manual-parity-data.json` hold clean-room facts extracted from the printed Soulbringer manual PDF in the local game installation.

## Clean-room rule

The repository stores only paraphrased facts, identifiers, numeric limits, and printed-page references. It stores no manual sentences, paragraphs, layout extracts, screenshots, icons, or artwork. The local `manual.pdf` is never copied into the repository or the distribution. The manual's embedded images were inspected locally to read table alignment and screen contents; those images are not reused.

## Source

| Item | Value |
|---|---|
| Source | Soulbringer printed manual, Interplay Entertainment / Infogrames, 2000 |
| Local file | `manual.pdf` in the game installation (outside version control) |
| PDF pages | 33 |
| Printed pages | 32; printed page `N` is PDF page `N+1`; PDF page 1 is the cover |
| Text layer | Present; 33 pages, about 44,000 characters |
| Embedded images | Screenshots, cursor icons, and artwork; inspected locally only |
| Structured data | `docs/reference/manual-parity-data.json` |

Use `docs/reference/manual-parity-data.json` as the machine-readable source. This note explains how the facts map to the parity campaign and where the current tree differs.

## Page map

| Printed pages | Section |
|---|---|
| 1 | Opening story |
| 2 | Table of contents |
| 3 | Mouse and NPC conventions |
| 4-5 | Quick-start route |
| 5 | Main menu entries |
| 5-7 | Options values |
| 7 | Loading and saving flow |
| 8-10 | Game interface, camera, movement, cursors |
| 10-11 | Object selection, actions, combos |
| 11-12 | Keyboard shortcuts |
| 13-15 | Inventory and equipment |
| 15-17 | Character, statistics, journal |
| 18-20 | Combat, targeting, combos |
| 20-22 | Magic, Seculorum, mana |
| 23-24 | Trade, identify, repair, other business |
| 24-26 | Weapons, armor, damage types |
| 26-27 | Partial spell-book roster |
| 27-29 | World of Rathenna names and places |
| 30-32 | Credits |

## Reference values for parity checks

| Fact | Value | Printed page |
|---|---|---:|
| Main-menu entries | 5 (New Game, Load Game, Options, Credits, Quit) in that order | 5 |
| Options controls | 8 (Blood, Effects, Tooltips, Text Display, Always Run, Music, Sfx, Speech) | 5-7 |
| Blood values | Gore, Normal, Off | 6 |
| Effects values | High, Normal, Low | 6 |
| Tooltips values | On, Off | 6 |
| Text Display values | Fast, Medium, Slow, Click; ignored when speech volume is above zero | 6 |
| Always Run values | On, Off | 6 |
| Action sidebar categories | 6 (Potions/Scrolls, Magic Books, Ranged Weapons, Melee Weapons, Food, Miscellaneous) | 10 |
| Actions per object | Maximum 5; one current action highlighted blue | 10 |
| Combo slots | Maximum 15 actions; optional loop start at any action | 20 |
| Inventory grid | 5 by 5 = 25 slots visible in the printed screenshot; prose gives no count | 13 |
| Bottom inventory boxes | 3 (drop, send to Hex after first Hex visit, move to backpack/sack) | 13 |
| Bag nesting depth | 4 levels | 14 |
| Bag history slots | 4 | 14 |
| Ring slots | 2 | 14 |
| Armor regions | Head, body, arms, legs; cloak covers all areas | 24 |
| Character statistics | 5 (Combat, Strength, Speed, Magic, Health) | 15-16 |
| Maximum level | 41 | 16 |
| Cursor states | 7 (normal, cutscene, interact, pickup, talk, fight, target with animated/still states) | 9-10 |
| Physical damage types | 3 (slashing, crushing, piercing) | 24 |
| Magic elements | 5 (Fire, Earth, Air, Water, Spirit) | 21-22 |
| Named spell books in manual | 4; manual states the spell list is partial | 26-27 |
| Named spells in manual | 11 across the 4 books | 26-27 |
| Weapon families | 7 (knives, swords, axes, clubs/maces/warhammers, spears/staves, bows, crossbows) | 25-26 |
| Major realms | 3 (Horath, Talendrah, Thardolin) | 28-29 |
| Panel shortcuts | 8 keys listed for 9 functions because Space serves skip and panel-back in different contexts | 12 |
| Keyboard shortcut groups | 5 groups; table pairs keys with actions as rendered on printed pages 11-12 | 11-12 |

## Keyboard shortcut table decoded from the rendered pages

The PDF text layer drops table column order, so the shortcut table was read from the rendered page images. The decoded data is in `keyboard_shortcuts` in the JSON file.

- General keys: Shift run, CapsLock always-run, Z zoom, Space skip one spoken piece in a cutscene, `.` skip the whole cutscene.
- Action keys: Insert potions/scrolls, Home spells, PageUp ranged, Delete melee, End food, PageDown miscellaneous, `=` cycle forward, `-` cycle backward, Q/W/E/R/T action slots, 1-0 combo buttons.
- Camera keys: Number Pad 4/6 spin, 8 front, 2 behind, F2/F3 gamma.
- Target keys: Up/Down/Left/Right as shown in the printed table; the combat chapter prose swaps Up and Down (see manual defects below).
- Panel keys: I inventory, C character, M combo, J journal, F5 save screen, F6 load screen, Esc options screen, Space back to game while in a panel.

## Quick-start route for manual parity checks

Printed pages 4-5 define a concrete first playable route. It is also the best manual-only acceptance script for the existing playable preview.

1. Start New Game, watch the intro, and stand at the end of the road.
2. Open the character panel and distribute advancement points across the five statistics.
3. Search the ferryman house barrels and boxes; ignore the stone and take the fish.
4. Open the combo panel; rename `Combo1` to `Brigand Basher`.
5. Put two knife `cut` actions in the combo and loop it to the first slot.
6. Select food (apple default, fish via arrows) and return to play.
7. Target the first brigand with a click or the target key, then start the combo.
8. Eat food when hurt, then restart the combo.
9. After the brigand dies, take `Allis Ham's Key` from Miscellaneous actions and unlock the Ferryman door.
10. Talk to the Ferryman for the reward and continue toward Madrigal.

This route exercises the main menu, intro, character panel, inventory search and pickup, combo panel, food use, targeting, combat, key/door use, and dialogue. It does not exercise every screen.

## Manual defects and ambiguities

| ID | Printed pages | Issue | Parity handling |
|---|---|---:|---|
| `target_arrow_conflict` | 12 vs 18 | Table: Up cancels target, Down selects nearest. Prose: Up selects nearest, Down cancels. | Both mappings are exposed through `TargetArrowPolicy`. `TargetArrowPolicy::DEFAULT` selects the page-12 table, and the windowed game applies it. `BindingMap::original` still leaves target arrows unbound until the original executable behavior is captured. |
| `run_click_wording` | 6 vs 9 | Options text says shift-click; movement text says right shift-click. Capture whether Shift-click, right-click, or both trigger run. | Shift-click, double-click, Shift held, CapsLock, and Options Always Run all make click/keyboard movement run; right-click stays camera drag. |
| `foreign_keyboard_localization` | 11 | Editorial note says non-English keyboards invalidate the shortcut table. | Do not treat shortcuts as portable across layouts. |
| `spell_list_partial` | 26 | Manual states its spell list is partial. | 4 books and 11 spells are a lower bound only. |
| `inventory_count_visual_only` | 13 | Prose gives no slot count; screenshot shows a 5x5 grid. | Use 25 as screenshot evidence, not prose. |

## Current-tree audit against manual facts

Status values: `match` means the tree aligns with the manual fact; `partial` means some pieces exist; `gap` means the manual behavior is absent or differs; `unverified` needs original-game evidence.

| Area | Manual fact | Current evidence | Status |
|---|---|---|---|
| Main menu | Five entries in fixed order | `src/text/render.rs` and `src/text/mod.rs` menu state and draw path; asset-backed draw path highlights the selected entry and pointer hover while the no-assets fallback keeps deterministic boxes | match |
| Options controls | Eight controls with listed values | `OptionsState` in `src/app/screens.rs` edits Blood, Effects, Tooltips, Text Display, Always Run, Music, Sfx, and Speech with keyboard and pointer input; typed `[options]` fields and `[audio]` gains persist through the atomic config commit/save path; registry entries exist for all eight (`options.*`, `audio.music/sfx/voice`); runtime applies audio gains, tooltip gate, text timing, and Always Run movement; Blood/Effects consumers remain open | implemented |
| Panel keys | I, C, M, J, F5 save screen, F6 load screen, Esc options, Space back | Default bindings match the manual: F5 `OpenSaveScreen`, F6 `OpenLoadScreen`, Esc `OpenOptions` with `Back` only as the panel-context action, Space `PanelBack`/`SkipSpeech`, and P as a preview-only pause key. `screen_shortcut_for_actions` routes F5/F6/Esc/Space and panel/back conflicts in the window loop. Inventory, Character (`C`), Combo (`M`), Journal, Save, Load, and Options open live screens/panels | implemented |
| Action keys | Insert/Home/PageUp/Delete/End/PageDown, `=`/`-`, Q/W/E/R/T | `src/app/input.rs` binds all six category selectors, both cycle keys, and five action slots; `InputAction::support_status` marks them handled. The window feeds categories, object cycling, action slots, and combo buttons into `GameSession` sidebar/combo APIs. Q/W/E/R/T conflict with movement/interact is resolved by `action_slot_takes_priority`: Q uses a ready top action, W keeps movement unless a combat target is selected, E interacts when a world target exists and otherwise uses slot 3, and R/T are free slots | implemented |
| General keys | Shift run, CapsLock always-run, Z zoom, `.` skip cutscene | Shift/CapsLock/Options `RunState` drive windowed keyboard and click movement (normal step 48, run step 72 units per 100 ms tick; ambient AI controllers 48/60 units per tick; scripted `MoveC`/`MoveCDir` use the source 2000/2500 units/s = 200/250 units per tick). `.` calls `GameSession::skip_cutscene`, cancelling active captures/waits/controllers and restoring normal camera/HUD/player-control state deterministically | implemented |
| Camera keys | Numpad 4/6/8/2 orbit/front/back, F2/F3 gamma | `src/app/input.rs` binds Numpad 4/6/8/2 and F2/F3 alongside existing RMB drag in `src/app/window.rs` | partial |
| Combat target keys | Arrows target or cancel; manual contradicts itself | `TargetArrowPolicy` exposes the page-12 table and page-18 prose mappings, and `TargetArrowPolicy::DEFAULT` selects the page-12 table. The window applies the default mapping and routes arrows to targeting when a target exists or an enemy is near the player; otherwise arrows move. `BindingMap::original` leaves target arrows unbound | implemented with policy default |
| Load flow | Row click opens Yes/No confirmation | `SlotListState` and `ScreenStack` open a Yes/No prompt for valid rows; Yes emits a load, No/Back returns to the list, and invalid rows keep the error popup; replay events drive the prompt | implemented |
| Save flow | Slot click, type name, Return, then Yes/No confirmation | `SlotListState` opens editable name entry (typing, Backspace, Enter, Esc cancel) then a Yes/No confirmation with overwrite wording for occupied slots; Yes emits `SaveSlot` with the trimmed name persisted in `save.dat` metadata; replay events support `screen_type`/`screen_backspace` | implemented |
| Cursors | Seven states with animated/still target cursor | Renderer still draws one cursor sprite from `data/tpage82.bin` (`src/render3d/hud.rs`); `CursorState`, `CursorContext`, and `CursorController` model the seven kinds, click semantics, target animation/still state, and sidebar cancel. The window resolves hovered world targets and cutscene state through `CursorContext`/`primary_click_intent`: dialogue choices/speech consume LMB first, normal ground clicks walk/run via camera projection, context clicks interact/pick up/talk/fight, and cutscene cursor disables world clicks. Exact original cursor art and target action execution remain partial | partial (input wired) |
| HUD elements | Compass, health bars, mana bar, sidebar, three buttons | `src/render3d/hud.rs` draws the base HUD plus live action sidebar, action slots, combo button bar, and combo editor overlay from `HudState`; `hud_hit_test` and `src/app/hud_click.rs` route HUD clicks to panels, sidebar categories/objects/actions, combo buttons, and combo editor actions, and consume non-interactive HUD clicks before world click handling; pixel parity remains open (`docs/BUGS.md`) | partial (functional UI wired) |
| Action sidebar categories | Six item categories | `src/session/action_combo.rs` populates six categories (Potions/Scrolls, Magic Books, Ranged, Melee, Food, Miscellaneous) from the player inventory, `actions.dat` records, and the item-use table. Real magic books are matched by exact `SpellSchool::book_object_id` (`<school>_book`), list that school's named spells with `e_actNNN` names localized through `e_objact.uni`, and cast through `cast_spell`. A legacy record-bound fallback remains for synthetic fixtures | implemented with approximations |
| Actions per object | Max 5; blue current action | Sidebar objects list at most five actions, mark the current action, and grey disabled actions (for example insufficient mana); weapon actions use decoded object/frame ordering; the current highlight is drawn in the HUD sidebar | implemented (exact original blue unverified) |
| Combos | Up to 15 actions, custom name, loop at any action | `ComboEditorState` enforces 15 actions, rename, loop anchor, and markers; `src/session/action_combo.rs` persists marked combo rows in `MacroStore`, maps ten combo buttons, rejects non-combat use, and ticks execution with stop rules (finish, target death/loss/move, player move, new action) using #71 action profiles | implemented |
| Inventory grid | 25 slots | `DEFAULT_INVENTORY_CAPACITY = 25` in `src/entity/character.rs`; matches screenshot | match |
| Inventory actions | Drag/drop, three boxes, bags, equip, examine, tooltip | `src/app/screens.rs` and `tests/inventory_loop.rs`: keyboard and click use/equip/unequip/drop/examine/filter, tooltip and equipped lines are wired; drag/drop, three boxes, bags/container browsing remain open; buy/sell/repair/identify use the separate Shop screen (`docs/notes/shop-ui.md`) | partial |
| Character stats | Five named stats | `CharacterPanelState` opens from the live player entity via the character screen (`C` or close/Back), showing Combat, Strength, Speed, Magic, Health mapped to raw `stats` offsets, level/XP, HP, mana, defense, gold, points, and optional Seculorum; keyboard and pointer spend/refund controls update live stats. Seculorum sensing uses a deterministic attunement/learned-spell/`f_SECULORUM` gate, not the exact Hex-training rule. Resistance floats also persist in native save fields | implemented with gaps |
| Max level 41 | Highest attainable level is 41 | `EP_LEVEL_THRESHOLDS` has 41 entries for levels 0..=40; `MAX_CHARACTER_LEVEL = 41` caps `Character::award_ep` and `CharacterPanelState::level_up`; the extrapolated threshold helper remains for raw table callers | match |
| Advancement points | Start and level-up awards; spent points lock on leaving panel | `EP_LEVEL_UP_POINTS = 6` and EP progression exist in `src/entity/character.rs`; the Character screen supports +/- spending, commits on exit via `leave_panel`, locks spent points, carries unspent points in `skill_points`, applies live stats, and persists stats in `s_main.sav` plus points in `s_live.json` | implemented |
| Combat feedback and death | Hurt/death animation, dead player input lock, respawn/load/retry game-over prompt | Player/NPC/enemy hits trigger hurt and death clips; dead players cannot move or attack; `PlayerDied`/`DeathAnimation`/`PlayerRespawned` events, zero-HP switches, Retry respawn cleanup, and script `GameOver` prompt consumption are implemented | implemented (exact original death handler open) |
| Journal | Quest list, completed strike-through, detail updates, bookmark back | `JournalState`/`JournalScreenView` use live typed `quest_log()` entries, a 14-row list, wrapped/scrolled detail body, completed strike-through on rows and detail title, and the original `qst` tile layout with a dark-panel fallback. Back closes by header label, `J`, `Esc`, or fallback Close. `QLRemove` marks completed in place and `QLDelete` unlinks. Quest chain `nforest -> faith1 -> stemptop` and all-map VIG polling audit are covered. Gaps: original `journal-open` capture parity, search/tracking/timestamps, and no migration for pre-#81 `field_a = 0` active entries | implemented with gaps |
| Combat damage types | Slashing, crushing, piercing | `src/combat/types.rs` has four defense modes plus elemental resistances; `docs/notes/combat-implementation.md` ports action mapping; manual labels are not a code enum | unverified |
| Armor protection | Region coverage, material ratings, wear on protected hits | `src/inventory/equipment.rs` tracks armor slots, region coverage, and summed ratings; `SessionCombatWorld` applies region-weighted defense/coefficients; exact hit-location and wear rules remain unverified | partial |
| Targeting model | Click or target keys; combos require target | Session target state (`CombatTargetState`) and target commands live in `src/session/ai_combat.rs`. The window handles target keys and pointer hover/click selection. Player and AI attacks use shared range, arc, and line-of-sight rules. Target acquisition/cycle ordering, fallback collision shapes, and original key context remain approximations | partial |
| Magic elements | Five elements with zero-sum Seculorum | `src/inventory/spell.rs` defines `SpellElement::{Fire,Earth,Air,Water,Spirit}` with panel keys `e_pan095`..`e_pan099`. `src/session/magic.rs` implements five-element zero-sum `Seculorum::adjust` (each named cast shifts its element by +1 and balances the others), `normalized` input bounds, and a deterministic resistance shift on `profile_floats[20..25]` (Fire, Spirit, Air, Earth, Water) at `0.01` per bias point clamped to `[-1, 1]`. Exact retail formulas remain open. Status consumers use documented attack/defense/movement approximations | implemented with approximations |
| Spell books and spells | 4 named books, 11 named spells, partial list | `src/inventory/spell.rs` catalogs 13 retail schools and 63 named `actions.dat` spells (exact keys/costs/requirements; 9 `Poos` excluded). The 11 manual spells use exact element assignments where listed. Other elements and all numeric effects are clean-room approximations. `src/session/magic.rs` and `src/text/spell_screen.rs` add learned/attuned state, one-shot `SpellPanel` requests, the original `spel` tile screen with optional `SPELLEX.BIN`, magic book sidebar rows, casting validation, status/cure/teleport/banish/marker effects, and Seculorum shifts. Exact teacher flow, retail coefficients, projectile visuals, and pixel parity remain open | implemented with gaps |
| Trade/identify/repair | Conversation entries, panel layout, restrictions | `ShopPanel` in `src/session/host.rs` records keeper/mode and updates shop factors. `src/app/screens.rs` and `src/app/window.rs` implement the Buy/Sell/Repair/Identify/Give/Take pages, controls, and script/conversation entry. `src/text/render.rs` and `src/text/screens.rs` draw the original `trd` six-tile background, keeper portrait, local fonts/localizer, 5 x 5 grid, action bars, and gold/status bar when assets exist. `src/inventory/shop.rs` and `src/inventory/trade.rs` implement transactions at one unit per activation. Repair excludes worn/held/equipped items and requires damage. Repair and Identify target the exact selected row item; unaffordable rows are dimmed. Sell clears equipment/held references. Identify marks one unidentified non-container instance. Give/Take reuses zero-price Buy/Sell as an approximation. Known shop action/status keys have English fallback labels when `e_panel.uni` lacks them. Remaining gaps: `WillBuy`/haggle/reputation, exact quantity and confirm dialogs, and exact art/highlight parity (`docs/notes/shop-ui.md`) | implemented with gaps |
| Weapon families | Seven families from knives to crossbows | `src/inventory/obj.rs` has item classes and ammo kinds (Bow, Crossbow, Arrow, Bolt and others); family roster lives in original data | unverified |
| World names | Rathenna, three realms, places and figures | Names appear in original scripts and flags (for example `docs/SCRIPT_LANG.md`, `tests/session_closure_real_data.rs`); manual gives no map geometry | unverified |

## Limits of the manual for frame parity

The manual has no pixel measurements, font data, panel art, color values, camera angles, or timing data. It cannot replace original screen captures for the 2% frame gate. Use it to:

1. check screen inventory, labels, ordering, option rosters, and keyboard/mouse behavior;
2. add deterministic replay assertions for menu entries, option values, panel flows, combos, and shortcuts;
3. define manual playthrough checks that complement the pixel checkpoints in `parity/checkpoints.toml`;
4. verify that clean-room UI screens expose the same functions in the same order before pixel work starts.

## Recommended checkpoint usage

| Checkpoint | Manual facts that apply |
|---|---|
| `main-menu` | Five entries and order; nested Load/Options/Credits entry points |
| `options-menu` | Eight controls and their value names |
| `inventory-open` | 5x5 grid, three bottom boxes, bags, equipment regions, ring/held slots, gold and defense fields, tooltip and examine behavior |
| `journal-open` | Quest list, completed strike-through, detail body, bookmark return |
| `hud-static` | Compass, health/mana bars, sidebar categories, action slots, cursor states |
| `dialogue-ferryman` | Ferryman scene and arrival route from the opening story and quick start |
| `combat-basic` | Targeting rules, three damage types, armor regions, combo limits, weapon families |
| `save-roundtrip` | Load and save confirmation prompts and naming flow |
| `tpalace-preview` | Talendrah as a southern ruined realm; no visual geometry given |

## Next evidence needed

1. Windowed original captures for Options, Inventory, Character, Combo, Journal, and Save/Load screens.
2. Original input tests for the target-arrow conflict and run-click wording.
3. Confirm whether right-click run, Numpad camera, gamma keys, and Q/W/E/R/T action keys exist in the shipped executable.
4. Confirm the level cap behavior at 41 in the original `AwardEP` path.
5. Confirm whether the Hex, bag nesting, and container UI behavior is reachable in the shipped saves.
