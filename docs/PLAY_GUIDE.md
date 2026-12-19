# OpenSoulbringer Play Guide

This guide describes how to start and play the current OpenSoulbringer
preview. OpenSoulbringer loads the original Soulbringer game data, but it is
not the original game executable. Do not copy game data into the OpenSoulbringer
folder.

## 1. Extract and start

1. Extract the archive for your platform into a folder that you can write to.
   Use the Windows x64 zip on Windows, the Linux x64 tar.gz on Linux, and the
   macOS universal tar.gz on macOS.
2. Start `opensoulbringer-launcher.exe` on Windows or
   `./opensoulbringer-launcher` on Linux and macOS to select the game root and
   start play.
3. If you use the engine directly, open a terminal in the extracted folder
   and run `opensoulbringer.exe play --data-root "<game root>"` on Windows or
   `./opensoulbringer play --data-root "<game root>"` on Linux and macOS.
4. Point `<game root>` at the legal Soulbringer installation, or at its
   `data` folder. The root must contain `data/maps.dat` and the `levels`
   folder.
5. Use `--portable` to store `config.toml` beside the executables. Without
   `--portable`, the launcher and engine use the platform config directory:
   `%APPDATA%\OpenSoulbringer\config.toml` on Windows,
   `$XDG_CONFIG_HOME/OpenSoulbringer/config.toml` or
   `~/.config/OpenSoulbringer/config.toml` on Linux, and
   `~/Library/Application Support/OpenSoulbringer/config.toml` on macOS.

Set a separate save folder to keep the original installation unchanged:

```powershell
.\opensoulbringer.exe play `
  --data-root "C:\Program Files (x86)\Steam\steamapps\common\Soulbringer" `
  --save-dir "$env:TEMP\opensoulbringer-save"
```

```bash
./opensoulbringer play \
  --data-root "$HOME/.local/share/Soulbringer" \
  --save-dir "$HOME/opensoulbringer-save"
```

You can also set `[save] dir` in `config.toml`. The engine writes saved games
to the configured save folder.

The engine needs FFmpeg for the intro video and other Bink cutscenes. Set
`OPENSOULBRINGER_FFMPEG`, place `ffmpeg` (`ffmpeg.exe` on Windows) beside the
engine executable, or add `ffmpeg` to `PATH`. Windowed play needs Direct3D 12
or Vulkan on Windows, Vulkan on Linux, and Metal on macOS. The Linux x64
archive needs glibc 2.31 or newer and a Vulkan loader and driver. Linux and
macOS builds use a silent audio fallback in 0.2.0. Real audio output works on
Windows.

## 2. Start play and skip the intro

The engine plays `data\intro.bik` before the main menu when the file exists
and the flags allow it. A "Press any key or click to skip" hint appears over
the cutscene. Press any key or click the left mouse button to skip it. The
skip key press is consumed, so it cannot also open the Pause menu. You can
also pass `--skip-intro`.

The main menu contains New Game, Load Game, Options, Credits, and Quit. Use
the arrow keys, `W`, `A`, `S`, `D`, `Enter`, `Esc`, or the mouse to move and
select. The selected entry has a gold highlight and pointer hover shows a
dimmer highlight. Quit asks for Yes/No confirmation before exit.

New Game starts on the map `eriv` at the scripted boat position and runs the
ferry intro cutscene. Use `--load save-1` or the Load Game menu to load the
shipped save. Use `--map <ID>` to start directly on another map.

## 3. Controls while you play

| Action | Control |
|---|---|
| Walk (camera-relative) | `W`, `A`, `S`, `D`, or the arrow keys |
| Run while moving | Hold `Shift` |
| Toggle Always Run | `CapsLock` (or the Options Always Run toggle when wired) |
| Walk to a ground point | Left click the ground |
| Hold-move toward the cursor | Hold the left mouse button |
| Run click-to-move | Double-click the ground, or Shift-click the ground |
| Context left click (object, item, character) | Interact, pick up, talk, or fight the target under the pointer |
| Target nearest enemy | `Down arrow` (page-12 default policy) |
| Cancel target | `Up arrow` |
| Cycle target left or right | `Left arrow` or `Right arrow` |
| Select target under pointer | Left click a living character |
| Attack current target, or nearest target in range | `F` |
| Interact (talk, search container, pick up item, use door, board or leave cart) | `E` |
| Examine nearest target | `X` |
| Take all from the searched container | `G` |
| Use a matching key on the nearest locked door | `Q` |
| Drop the first backpack item | `B` |
| Advance or skip dialogue speech | `Space` or the left mouse button |
| Select a dialogue choice | Left mouse button, or number keys when numbered choices are enabled |
| Skip the whole active cutscene/scripted sequence | `.` |
| Pause menu (preview convenience) | `P` |
| Options screen | `Esc` |
| Inventory | `I` |
| Character screen | `C` |
| Journal | `J` |
| Save Game screen | `F5` |
| Load Game screen | `F6` |
| Quickload (when `[save] quicksave = true`) | `F9` |
| Dialogue history | `L`, when `qol.dialogue_log` is enabled |

The player follows the screen center. The terrain and objects scroll when
the player moves. In follow and script camera modes, movement is relative to
the active camera yaw: `W`/`Up` moves away from the camera, `S`/`Down` moves
toward the camera, and `A`/`D` strafes left and right. Diagonal input keeps
the fixed step speed. Static camera modes and replay keep the fixed world
axes. Pier ramps and platforms (special shape 9) are walkable, so
the player can walk between the boat, pier, and shore. Movement slides along
blocked walls when only one axis is open. Living characters, map objects,
closed doors, and carts also block movement. Living characters near the
player appear in the world.
In follow mode, every living character uses its resolved `.ty7` profile.
The player profile honors `SetPCModel` (for example `PCstage1`). Other
characters use their character profile and `cinfo.dat` model mappings. Dead
characters are not drawn. A warning and a colored fallback marker appear only
when a profile is missing or fails to load.

The left mouse button acts on dialogue first. During a choice menu, it selects
the row under the pointer. During a spoken line, it advances the line. Outside
dialogue, a left click on the ground walks the player toward the projected
world point under the cursor. Holding the left button keeps moving toward the
cursor ground point. A double-click or Shift-click walks/runs, and `Shift`,
`CapsLock`, or the Options Always Run setting makes movement run. Clicking a
hovered world object, item, door, cart, or character uses the context action:
interact/search, pick up, talk, or select and attack a hostile character.
Context hover is limited to targets in interaction range; clicking farther
ground walks toward that point. Keyboard movement cancels a pending click path
and still works alongside mouse movement. Living characters near the player
show a hover bracket, and a hostile or selected target uses the fight cursor
behavior.

A click destination stops at blocked terrain, closed doors, solid objects, and
blocking characters; it never enters an unwalkable cell. During a cutscene,
scripted sequence, dialogue speech/choice, or `PlayerControl off` state the
player cannot walk themselves with the keyboard or mouse, and world clicks do
nothing; scripted `MoveC`/AI movement still moves actors. The cursor is the
disabled cutscene cursor, and control returns when the scene/dialogue ends or
after `.` skip. Dialogue speech and choice menus still consume the left mouse
button first. Right-button drag still orbits the camera, and movement steps
use the active camera yaw. A hovered hostile target uses the attack action; a
non-hostile character posts its interaction topic. The selected target still
has a red corner bracket and the hud/status line shows its name, health, and
range state.

The manual prints two different target-arrow tables. Upstream binds the
page-12 table by default: `Down` selects the nearest enemy and `Up` cancels
the target. `Left` and `Right` cycle targets. Arrow keys still move the player
when no target is selected and no enemy is within the combat context range
(1200 world units). A selected target stays active until it dies, cancels, or
the map changes. Set `TargetArrowPolicy::CombatProse` in code to use the
page-18 mapping instead.

Attacks use decoded `actions.dat` windup/active/recovery timing and animation
clips when available; the default attack resolves an offensive ability or
equipped weapon action, falling back to a documented unarmed profile when the
character has no weapon data. Player and AI melee attacks share a 70-unit
swing reach plus a 40-unit body-contact margin (110 center units maximum),
a 120-degree swing cone, and a line-of-sight check. A target genuinely outside
reach, outside the cone, or behind a blocker takes no damage, and the miss
starts no attack cooldown. Attack-on-sight enemies engage directly, and
damaged hostile enemies retaliate instead of idling. A timed HUD message above
the bottom bar shows damage, cooldown, interaction, save, and gamma results.

Hits on the player, NPCs, and enemies trigger the hurt animation clip. A
lethal hit plays the death clip and leaves a dead character in its final death
pose; dead enemies stop targeting and are cleared from the combat target.
When the player reaches zero HP, movement and attack input stop, and the
game-over prompt opens with Retry, Load Game, and Quit choices. Retry restores
the player to maximum HP and clears death combat state. The session switches
`player_respawn_on_zero` and `generic_death_on_player_zero` model the original
global death switches: respawn-on-zero restores maximum HP immediately, and
generic-death-on-player-zero uses the generic death animation path. A script
`GameOver` command opens the same visible prompt instead of staying invisible
epilogue state, and Retry clears the request back to safe gameplay.

The interact control (`E`) selects the nearest interactable target within 1200
world units and acts on it. Targets include living characters, loose items,
containers, and doors. A nearby object or door does not block talking to a
character; the nearest target wins, with deterministic tie-breaks by kind and
ID. The selection marker is drawn on the current target in the world view
during normal gameplay and is hidden during cutscenes and dialogue.

- Near a character, `E` posts the interaction topic `i<CHARACTER_ID>`. For
  example, `E` near Allis posts `iALLIS`. The dialogue starts on the next
  simulation tick when the level script has a matching interaction.
- Near a loose item, `E` picks it up into the player backpack.
- Near a container, `E` searches it and shows its contents in the status line.
  Use `G` to take every remaining item. Session APIs also support taking one
  item by index or name.
- Near a door, `E` opens or closes it. A locked door unlocks and opens when the
  player backpack holds a matching key. Use `Q` to unlock the nearest locked
  door with a matching key directly, or use a key item from the backpack.
- Near a cart, `E` boards it. Use `E` again to leave. While you ride a cart,
  movement keys move the cart and the player together. Script `MoveCart`
  movement also carries the rider. Cart position and riding state are exposed
  to the world view and target marker.
- `X` examines the nearest target and marks items/objects examined or
  identified.
- `B` drops the first backpack item at the player's position. Dropped items
  become world targets and can be picked up again.

Walking into a `tele.dat` trigger rectangle changes the map or moves the player
to a same-map destination. The new map loads its terrain, objects, doors, and
carts. The status line reports the arrival map and entry point. The session
starts a transition fade-in hook (`100 -> 0` over 4 ticks) for the presentation
layer. The first tick after map entry records the current trigger rectangle, so
an entry point inside a gate does not bounce the player back immediately.

Object, container, player inventory, and door changes survive save and load.
Inventory and gold also survive map travel. Removed NWOBJ world objects are
recorded in the engine `s_live.json` sidecar so the original three save files
stay unchanged when no interaction occurred.

Script `Message` and `MessageId` text uses the same HUD message area. Each
message lasts for its script duration. A message with no duration stays until
another message replaces it or the map resets. The enemy bar shows the current
combat target or the nearest engaged enemy. The compass shows the player
heading. The top-right weapon box shows the held item or the equipped weapon.
The diagnostic status line remains for menu errors and warnings.

## 4. Menus and screens

The pause menu contains Resume, Save Game, Load Game, Options, Credits, and
Quit Game. Use the arrow keys and `Enter`, or the mouse. Open it with `P`
(preview convenience; the manual assigns `Esc` to Options). `Esc` or `Space`
closes a panel and returns to gameplay. Manual panel shortcuts are resolved
contextually:

- `F5` opens the Save Game screen and `F6` opens the Load Game screen.
- `Esc` opens the Options screen, and closes the current panel while one is
  open.
- `Space` closes a panel while one is open, and skips dialogue speech outside
  panels.
- `.` fast-forwards the active scripted cutscene/sequence to completion,
  applies its remaining movement, item, quest, flag, and callback effects,
  and resumes gameplay.
- `I`, `J`, `C`, and `M` open Inventory, Journal, Character, and Combo panels.
- Script `SpellPanel <school>` requests open the spell screen for that school.

### Action sidebar, action slots, and combos

The right-side HUD panel is a live action sidebar built from the player's
backpack:

- `Insert`, `Home`, `PageUp`, `Delete`, `End`, `PageDown` select
  Potions/Scrolls, Magic Books, Ranged Weapons, Melee Weapons, Food, and
  Miscellaneous.
- A real magic book is an item with an exact retail school book id
  (`<school>_book`). Its sidebar rows list that school's named spells with
  localized names. A disabled row (for example a spell not learned or without
  enough mana) reports that it is unavailable. Activating a spell row casts
  it through the spellbook casting path.
- `=` and `-` cycle objects in the selected category.
- The current object lists up to five actions; the highlighted row is the
  current action. `Q`, `W`, `E`, `R`, `T` activate rows 1 to 5. A disabled row
  reports that it is unavailable.
- `Q` uses the top action when one exists. `W` keeps movement priority unless
  a combat target is selected. `E` interacts with a nearby world target and
  otherwise uses slot 3. `R` and `T` have no conflicting gameplay keys.
- Weapon and spell actions feed the player attack action selection; item
  actions such as eating food or drinking a potion run immediately and clear
  the attack selection so `F` keeps using the default weapon/ability.
- Combo buttons `1`-`9` and `0` start combos during combat only. Combos require
  a living target and stop when the combo finishes, the target dies, moves, or
  is lost, the player moves, or another action starts.
- Mouse controls: click the bottom-bar inventory, character, or options buttons
  to open their panels. Click a category icon to select a sidebar category.
  Click the weapon arrows to cycle objects. Click the weapon box or an action
  row to activate that action. Click the COMBO row to open the combo editor,
  and click a combo button or lower slot to start that combo in combat. Clicks
  on HUD gauges, panel background, and the locked right orb are consumed and
  do not move or attack in the world.

### Combo panel (`M`)

Open the combo panel with `M`. The panel pauses gameplay and shows the current
combo, combo list, action markers, and loop start.

- `Left`/`Right` cycle the current combo; digits `1`-`9`, `0` select a combo
  button.
- `Up`/`Down` select an action row in the combo.
- `Enter` starts renaming the current combo; type the name, `Enter` confirms,
  and `Esc` cancels the rename.
- `A` appends the current sidebar action (with its markers) to the combo.
- `L` toggles the loop-start marker on the selected action row.
- `U` removes the selected action. `N` adds a new combo while fewer than ten
  exist.
- Mouse: click the name row to rename. Click an action row to select it. Click
  the loop marker beside an action to toggle the loop start. Click the left or
  right half of the combo-name list to cycle combos. Modal clicks outside the
  panel are consumed.
- `M`, `Esc`, or `Space` closes the panel and returns to gameplay.

- **Character (`C`)**: Shows the player's Combat, Strength, Speed, Magic, and
  Health statistics, level, experience/next-level threshold, health, mana,
  defense, gold, and advancement points. Use `Up`/`Down` to select a
  statistic and `Right`/`Enter`/`=` to spend one point or `Left`/`-` to
  refund a point spent in this panel visit. The mouse can select a row and
  click its `-`/`+` buttons or the Close button. Leaving the panel with
  `Esc`, `Space`, `C`, or Close locks the spent points and carries unspent
  points forward. Spent points update the live player statistics and are
  saved; Strength adds melee damage and Speed feeds the combat defense
  profile. Seculorum values appear only when the character can sense them.
- **Inventory (`I`)**: Shows the player backpack, equipped items, item
  details, gold, carried capacity, and defense. Use these controls:
  - `Enter`: use the selected item.
  - `E`: equip the selected item. Weapons go to the held/drawn hand. Armor,
    off-hand, gloves, boots, and rings go to their equipment slot.
  - `U`: unequip the selected item.
  - `G`: drop the selected item to the current map.
  - `X`: examine the selected item and show its description.
  - `F`: cycle the item category filter `all -> general -> weapon -> armor -> all`.
  - `Up`/`Down` (and `W`/`S` or arrow keys): move the selection.
  - `I` or `Esc`: close the screen.
  You can also click a row to select it and click the action buttons `Use`,
  `Equip`, `Unequip`, `Drop`, `Examine`, and `Filter` at the bottom of the
  panel. A `*` after the row number marks an equipped item. The detail panel
  shows the item icon key, value, durability, armor rating, and comparison
  against the matching equipped item. Equipped armor changes defense and
  reduces incoming armored damage. An equipped weapon and positive ring
  strength change attack damage.
- **Journal (`J`)**: Shows the quest log with active and completed quests.
  `Up`/`Down` select a quest. `Left`/`Right` scroll the detail text by one
  wrapped line, and `Tab` scrolls the detail text forward by up to four lines.
  Completed quest titles are struck through in the list and detail pane.
  Changing the selected quest resets the detail scroll. `J`, `Esc`, Space
  panel-back, the header Back label, or the Close button closes the journal.
  The window uses the original `qst` tile art when present and a dark-panel
  fallback otherwise. Selection and scroll position are not saved.
- **Save Game / Load Game**: Shows save slots with validation status. Use the
  arrow keys and `Enter`, or the mouse. `Esc` returns. An invalid load slot
  shows an error popup. Load a row and answer the Yes/No prompt: Yes loads and
  No returns to the list. Save from a slot, type a save name (Backspace
  deletes, Enter/Return confirms, Esc cancels), then answer the Yes/No prompt:
  Yes writes the named save and No cancels. Occupied slots show an overwrite
  confirmation before writing.
- **Options**: Edit the eight original controls with `Up`/`Down` to select,
  `Left`/`Right` or `Enter` to cycle choices/toggles and step volume sliders
  by 5%, or the mouse hover/click. `Esc` returns. Changes apply immediately
  and are saved to `config.toml` through the normal atomic config path.
  - Blood (`gore`, `normal`, `off`), Effects (`high`, `normal`, `low`), Tooltips
    (`on`, `off`), Text Display (`fast`, `medium`, `slow`, `click`), and Always
    Run (`on`, `off`) are stored in `[options]`.
  - Music, Sfx, and Speech adjust `[audio] music`, `sfx`, and `voice`.
- **Credits**: Shows version and path information. `Enter` or `Esc` returns.
- **Message popup**: Shows load and save errors. `Enter` or `Esc` closes it.
- **Game Over**: Opens automatically when the player dies or a script runs
  `GameOver`. Use `Up`/`Down` and `Enter`, number keys `1`-`3`, or the mouse
  to choose Retry, Load Game, or Quit. Back does not dismiss this prompt.

### Shop and trade panel

Open the shop from conversation trade choices or the script that those choices
run. `ShopPanel` scripts choose the keeper and mode: `BUYSELL` (buy and sell),
`REPAIR`, `IDENTIFY`, or `GIVETAKE` (take and give).

- `Up`/`Down`/`Left`/`Right` (or `W`/`A`/`S`/`D`) move the selection on the
  5 x 5 item grid.
- `Tab` switches between `Buy` and `Sell` in `BUYSELL` mode and between
  `Take` and `Give` in `GIVETAKE` mode. `REPAIR` and `IDENTIFY` have one page.
- `Enter` or `NumpadEnter` transacts the selected row. Left-click a grid cell
  to select and transact it in one click.
- Digits `1` to `4` activate the action bars under the portrait: page buttons,
  the Repair or Identify action, and `Exit`.
- Click an action bar to switch page, run the selected-row Repair or Identify
  action, or exit. `Esc`, `Space`, `Backspace`, or the `Exit` button returns to
  gameplay.

The gold amount and last result appear in the bottom bar. Unaffordable rows
are dimmed. `Buy` and `Sell` trade one unit per activation at the verified
shop price. `Repair` lists damaged backpack items; remove worn, held, or
equipped items first. `Identify` identifies one unidentified non-container
item instance per activation and does not list containers or identified items.
`Repair` and `Identify` act on the selected item row.

`Give` and `Take` approximate the original pages with zero-price buy and sell
behavior through the same shop factors and stock rules. The screen does not
yet implement quantity or confirmation dialogs, `WillBuy`, haggling, or
reputation checks.

### Spell screen and magic

A script or conversation `SpellPanel <school>` request opens the spell screen
for that school. The request is consumed once and does not reopen on its own.
If another panel is open when the request arrives, the request is discarded.

- `Up`/`Down` select a spell and scroll the five-row list window.
- `Enter` or `NumpadEnter` casts the selected spell. `Yes` also casts.
- Digits `1` to `5` select a visible row.
- Left-click a row to select and cast it. Left-click the header Back label,
  or press `Esc`/panel-back, to close the screen.
- The detail pane shows the spell element, target type, description, mana
  cost, Magic requirement, and the last cast result or error. The cast status
  uses the localized spell name when the localizer provides it.
- The screen uses the original `spel` palette tile background and the optional
  `SPELLEX.BIN` examine sprite when those assets exist. Otherwise it uses a
  dark/gold fallback panel.

A named spell cast requires a learned spell or an attuned school, the Magic
requirement, and enough mana. Mana is deducted at the spell's exact record
cost. Damage spells use the shared combat and death pipeline. Heal clamps to
maximum HP. Status and cure spells use the item-effect status runtime. Area
damage uses a deterministic radius conversion. Undead-only effects use a
conservative name/profile token rule. Teleport moves only to a living
target's walkable tile on the active map. Targetless passage spells do not
move the caster. Light, Detect, and Utility spells record markers and text
only. The spell numbers, durations, radii, status bonuses, and Seculorum
resistance shift are clean-room approximations, not retail formulas.

Each named spell cast with a known element shifts its Seculorum balance by one
point while keeping the total zero. Each bias point shifts the matching
elemental resistance float by `0.01`, clamped to `[-1, 1]`. Scroll and wand
casts do not shift Seculorum. The character panel shows Seculorum only when
the character can sense it (`f_SECULORUM`, attuned school, or learned spell).
Active statuses and afflictions appear in a compact HUD status line at the top
left. Haste attempts one extra step, slow skips odd-tick player movement, and
status attack/defense bonuses apply in combat as documented approximations.

## 5. Save, load, and quit

- Use `F5` for the Save Game screen and `F6` for the Load Game screen.
- `F9` quickloads the separate QoL slot when `[save] quicksave = true`.
  Direct Save and Quicksave actions remain available by explicit
  `[qol.bindings]` rebinding (`qol.key_rebinding = true`).
- Closing the window or quitting saves the current session before exit.
- Use `--save-dir <DIR>` or `[save] dir = "<DIR>"` to keep saves away from
  the game installation.

## 6. Camera modes and controls

Windowed play uses the follow camera by default. The camera keeps the default
camera angle, height offset, roll, and zoom. Its target moves with the player.

Use `--camera <mode>` to select a camera:

| Mode | Behavior |
|---|---|
| `follow` | Default in windowed play. The camera follows the player and script camera commands. |
| `save` | Static camera from the loaded save `CAM` section. Falls back to default with a warning. |
| `default` | Static default new-level camera centered on the map. |
| `capture` | Static calibrated capture camera used for parity checks. |

Replay and headless play keep the old default: save `CAM` when available,
else the default camera. Static modes (`save`, `default`, `capture`, and the
replay default) ignore script camera commands and player camera controls, so
their frames stay byte-identical.

In follow mode, script camera commands resolve against the level `cam.dat`
presets and named characters or points:

- `CamCut` selects a preset or target. `P` and named points use the follow
  camera geometry; an optional angle sets the camera yaw.
- `CamPan` moves from the current pose to the target preset over the camera
  move ticks. `SetCamMoveConstant` sets the pan duration (1 to 60 ticks); the
  default is one tick. `UUCameraComplete` waits for the move to finish.
- `CamCentre` recenters the camera on a named character or point.
- `FreeCam` stops following the player and holds the current pose.
- `NormalCam` returns to the follow camera.
- `CamNLock` follows the player with a locked yaw angle.

Camera controls work in follow and script camera modes:

| Control | Action |
|---|---|
| Numpad `4` / `6` | Spin the camera left or right |
| Right mouse button drag | Orbit the camera around the player |
| Numpad `8` | Place the camera in front of the character |
| Numpad `2` | Place the camera behind the character |
| `Z` | Zoom in on the player while held; movement returns to normal distance |
| `F2` / `F3` | Decrease or increase windowed display gamma |

Movement uses the active camera yaw in these modes. A camera spin, RMB drag,
or script camera yaw changes the `W`/`A`/`S`/`D` and arrow movement axes.

Right-drag camera control uses the `[qol]` mouse options. `mouse_sensitivity`
scales the motion (`0.1..=10.0`, default `1.0`). `invert_x` flips horizontal
motion, and `invert_y` flips vertical motion. Both invert options default to
`false`, which keeps the original direction. Edit them in `config.toml` or the
launcher.

Opt-in UI text readability uses `[qol] ui_text_scale` (default `1.0`, accepted
`1.0..=2.0`; recommended `1.25`, `1.5`, `2.0`) and `ui_text_contrast`
(default `false`). Enable them in the launcher under `QoL` (`--tab qol`) →
`Dialogue and UI` (`UI text scale` slider with `1.00×`/`1.25×`/`1.50×`/`2.00×`
presets and `UI text contrast` checkbox; launcher changes apply on the next
launch), through `--set`, for example
`opensoulbringer play --set qol.ui_text_scale=1.5 --set qol.ui_text_contrast=true`,
or in `config.toml`. Scaled text reflows menus, dialogue, journal, inventory,
slot list, shop, spell rows, HUD text, and console layouts; contrast adds a dark
outline/shadow, darker journal text tint on the parchment, and main-menu backing
boxes. Both options are off by default and block `--parity` when non-default;
the launcher shows a parity badge for each option (`Reset QoL to defaults`
restores `1.0` and `false`). Non-default readability enables the sharp-bilinear
present blit (taking precedence over `display.sharp_bilinear = false`) so scaled
text stays crisp; default config keeps the original linear stretch. Wrapped
diagnostic status banners grow upward within the canvas and console paging
follows the scaled visible-line capacity. See `docs/notes/text-readability.md`
for details, quantization, and layout limits.

`F2` and `F3` adjust the windowed present-pass gamma only. Headless replays
and captured frames do not apply gamma.

## 7. Fades and script presentation

Map travel, teleport rectangles, loads, and quits fade through black. The
windowed game pauses simulation ticks during the transition fade and resumes
after a load or New Game fades in. Script `Fade` and `PalFade` commands draw a
black overlay over the game frame while the fade opacity changes; `UUFade`
waits until the visible fade finishes.

Script commands change the game presentation:

- `PhotoOn` hides the gameplay HUD for a clean view. `PhotoOff` shows it again.
- `HideMouse` hides the software and window cursor. `ShowMouse` shows them.
- `ShowTeleportNames` lists the current map's teleport point names at the top
  left. `HideTeleportNames` hides the list.
- `DrawSword`, `UndrawSword`, `DrawSwordRemember`, and `UndrawSwordRemember`
  change the weapon-box sword silhouette.
- `Message` and `MessageId` show a timed HUD message above the HUD.

Press `.` to skip the active scripted cutscene/sequence. Skip fast-forwards
the suspended script to completion instead of dropping it: blocking waits
(`Wait`, `Say`, `UUComplete`, `UUFade`, `UUCameraComplete`, `UUDoorStill`)
complete immediately, `GetChoice` takes the original skip result `0` branch,
remaining commands run normally (flags, items, gold, EP, quests, placements,
teleports, triggers, and capture callbacks), and finite `MoveC`/`LookAt`
transforms snap to their final destination and facing. Captures and queued
`notify`/`Notifies` callbacks finish in due order. Skip then stops voice,
restores normal camera/HUD/player-control state, clears widescreen, light
radius, captures, pending controls, and scripted actor controllers, and resumes
gameplay/VIG polling without script errors. See
`docs/notes/cutscene-skip-fast-forward.md` for parity evidence and guards.

## 8. Known limitations

- This preview is playable, but it is not complete parity with the original
  game. The parity campaign continues.
- The follow camera updates the terrain and object meshes in steps of at
  least 128 world units. Character sprites can shift slightly between rebuild
  steps. Script camera cuts and pans rebuild on each changed camera pose.
- Script camera interpolation is a deterministic linear move over the session
  move ticks. Exact original camera easing curves and `FreeCam` collision
  behavior remain open research.
- Follow mode draws each living character from its resolved `.ty7` profile
  with facing, elevation, and animation clip/frame pose. A profile or part
  that is missing or fails to load uses a colored fallback marker and logs a
  warning outside cutscenes and dialogue; cutscene/dialogue frames suppress
  the marker. Exact original part transforms and animation frames remain
  approximations.
- The windowed inventory supports use, equip, unequip, drop, examine, filter,
  and mouse action buttons. It does not show item icon sprites (it shows the
  icon key), drag-and-drop, Hex/sack boxes, or nested container browsing.
- The shop screen supports script/conversation Buy/Sell, Repair, Identify, and
  Give/Take pages with the original trade background when present. It transacts
  one unit per activation, approximates Give/Take with zero-price Buy/Sell
  behavior, and does not model quantity/confirmation dialogs, `WillBuy`,
  haggling, or reputation checks.
- Armor region defense uses the manual regions (head, body, arms, legs; cloak
  covers all) as a region-weighted rating. The exact retail combat linkage of
  item armor fields and the T126..T128 weapon floats is not verified; this
  build uses deterministic approximations (T128 times 10 for weapon damage,
  positive ring strength added to damage).
- World pickup, drop, examine, container search/take-all, and door/key use work
  from the context left click and the nearest-target keys above; there is no
  mouse-hover container list screen yet. Hidden NWOBJ placements are spawned as session
  world objects so ferryman-house items and containers remain interactable;
  script `Reveal` calls remain accepted.
- The windowed save and load screens use the manual confirmation flow and typed
  save names. The original save/load screen art is approximated with the shared
  panel style.
- The Options screen edits all eight original controls and saves them. Audio
  gains, the inventory tooltip gate (combined with `[qol] item_tooltips`), and
  dialogue text timing apply live; Text Display uses deterministic timing
  approximations for Fast/Slow/Click. Blood and Effects fields persist in
  `[options]` but no combat gore or effect density renderer consumes them yet.
  Always Run persists in `[options]` and is exposed for the run-state movement
  hook; manual steps are calibrated to 48/72 units per 100 ms tick for the
  player, ambient AI controllers stay at 48/60, and scripted cutscene
  `MoveC`/`MoveCDir` use the source 2000/2500 units/s (200/250 per tick), while
  exact original movement speed curves remain approximate.
- The journal is a live screen over the typed quest log with wrapped detail
  scrolling, active/completed counts, and completed strike-through. The
  credits screen is a read-only summary. Journal selection, scroll position,
  search, and tracking flags are not stored.
- The spell screen and magic book sidebar use the deterministic spell catalog
  and casting path. Exact retail spell coefficients, teacher flow, the
  Hex-training Seculorum sense gate, spell projectiles, and exact spell icon
  or highlight art remain open approximations (`docs/notes/magic-implementation.md`).
- Timed poison/sickness damage and bomb detonations route through the shared
  combat pipeline with combat events, death handling, and game-over flow.
  Exact original poison, sickness, and bomb formulas remain open.
- The character panel stores the five manual statistics in the verified raw
  stat offsets and applies Strength to melee damage and Speed to the defense
  profile. Exact original formulas for derived maximum health, mana, and
  defense remain open research; spending points updates the raw live stats and
  advancement counter. Seculorum balance and resistance shifts use the
  documented deterministic rule.
- The game-over Retry choice restores the player at the current position with
  maximum HP. It does not return to a checkpoint or previous map. The exact
  original player death handler behavior remains open research.
- Combo panel/action-sidebar execution is wired. HUD mouse clicks route to
  panels, sidebar actions, combo buttons, and the combo editor before world
  click handling. The compass stuck state, locked right-orb screen, and combo
  editor add/remove/new buttons remain keyboard-only or consumed only.
- Targeting uses a fallback melee cone and circle collision proxies because
  the original collision shapes, door extents, and cart extents are not
  decoded. Target arrow keys use the page-12 table by default. Original
  executable behavior for the contradictory page-18 mapping is still open.
- Cart art is a target marker and state position for now. Script `MoveCart`,
  `rtr.dat` cart positions, and riding input update that state; full cart and
  door sprite presentation is P8.1.3 work. The screen fade overlay is P8.2.2
  work; the session publishes the transition fade state.
- The HUD enemy bar uses the explicit combat target, the recent player damage
  target, or the nearest engaged enemy. The exact original enemy-bar selection
  rule remains open research.
- The compass needle follows the player facing. The original stuck-compass
  flag and needle rule remain open research.
- The weapon box uses procedural silhouettes for the equipped or held item
  family. It does not draw the original bucket-4 UI 3D model yet.
- The HUD draws up to four active script messages with the newest at the
  bottom. `MessageId` text resolves through the English UI localization files.
- A diagnostic status line remains for menu errors, warnings, and rare
  windowed errors. Gameplay feedback uses the HUD message path.
- Static camera modes (`save`, `default`, `capture`, and replay default) keep
  the fixed placeholder character composition for replay and capture parity.
- Weather cues gate snow and rain. `CueSnow 0 0` turns snow off, and
  `CueSnow` with a nonzero value turns it on. Maps with no weather state keep
  the legacy snow default unless the level script clears weather on entry or
  the player is in an original indoor `areas.dat` zone. Snow particles scale to
  the full output at any resolution.
- Door, cart, fire, FX, dove, and ambient visuals are basic markers unless the
  level supplies a matching object model. `SetInsideLightRadius` and
  `SetOutsideLightRadius` update simulation-only light-radius state and draw
  no overlay; cutscene skip and game-over retry clear that state. Door opening
  interpolates `closed_ratio`, and closed doors block player movement within
  a small radius.
- Windowed play smooths player/NPC movement, follow/script camera, doors, and
  carts between fixed 100 ms simulation ticks at the display refresh rate.
  Teleports, `PlaceC`, map loads, respawns, direct door state jumps, and large
  camera/character jumps snap instead of sliding. The simulation tick, saves,
  replays, headless frames, and `--parity` output stay tick-exact. Paused,
  modal, intro, and transition frames show the live current state. Pointer
  hover/click and click sparkle use the same visual camera/positions as the
  rendered scene. Toggle targets capture and console commands apply live; see
  `docs/notes/presentation-interpolation.md`.
- `SwapObj` swaps matching model names. `SwapModel` changes character marker
  color. Exact original swap object references remain open research.
- Liquid rendering uses a lower-screen color band. Exact original liquid
  surface geometry and `SetWeather` field curves remain open research.
- Audio uses the configured Windows `winmm` device when available. Without a
  device, the engine continues with a silent backend. Linux and macOS builds
  use the silent Null backend in 0.2.0.
- If the window cannot open on a locked desktop, use `--headless` for smoke
  checks or try again on an interactive desktop. Linux windowed play needs an
  X11 or Wayland desktop session. macOS windowed play needs a Metal-capable
  graphics adapter.
- Intro video and other Bink cutscenes need an external FFmpeg executable. If
  FFmpeg is missing, the intro is skipped with a warning and the game
  continues to the main menu.

## 9. Developer debug console

Windowed play has an in-game developer debug console. It is always compiled
but available only in game. It is not available on the main menu and is not
part of headless play or replay. Open or close it with the backquote/tilde key
(`Backquote`) while in game. `Esc` without key repeat also closes it. The
console starts paused on each open. Closing the console returns to normal
input and play. There is no config key or `--parity` gate for the console.

- `Enter` or `NumpadEnter` runs the input line. `Backspace` edits it.
- `Up` and `Down` browse command history. `PageUp` and `PageDown` scroll the
  output by one page.
- `pause` and `resume` suspend or resume simulation while the console stays
  open. While resumed, the game ticks behind the overlay, but the console
  still captures gameplay keys and pointer input.
- `step [ticks]` runs the full normal game tick path for the requested count
  while paused. The default is 1 tick. The maximum is 100000 ticks. Steps stop
  if a modal screen or combo editor opens.
- Console map changes and other non-empty submits refresh world resources, the
  map model, and camera state while the console stays paused.
- `walk <pos> [walk|run]` starts AI movement for `P` to a named `spos.dat` or
  `tele.dat` point. It does not teleport. `attack start <who> <target>` starts
  a looping `AttackDemo2` controller. `attack stop <who> [target]` stops
  `who` and clears its targets and controllers. If a target is given, it must
  match `who`'s current attack target or the command returns an error without
  changing state.
- `interact [<target>] [with <item>]` runs the normal world interaction on
  the nearest target or a named target. `interact <character>` talks like
  `talk <character>`. `interact <container>` searches a container, and
  `interact <object>` picks up a loose NWOBJ object. `interact dallis with
  allis_key` uses a key from `P` inventory (backpack or equipment) on a locked
  door. Examples: `interact erfish`, `interact dallis`,
  `interact <character>`, and `interact dallis with allis_key`.
- Input is append-only. There is no cursor movement, clipboard, or tab
  completion. The input line holds 512 characters, the transcript holds 500
  lines, and command history holds 100 entries.

Use `help` to list commands. Common examples:

```text
status
item add apple 3
quest add ql001 "Title" "Body"
tp 120 90
map travel nforest
talk ALLIS
step
vig run ErivFerryVig
script Gold+ P 5
set P hp 0
status apply haste 5 0.5 P
magic cast 290 TARGET P
walk pP_POINT
attack start P TARGET
attack stop P TARGET
interact erfish
interact dallis
interact ALLIS
interact dallis with allis_key
step 10
```

`tp 120 90` uses tile coordinates. `tp --raw 30720 23040` uses raw world
units. `talk ALLIS` posts `iALLIS`. Dialogue starts on the next tick or
`step`. `walk`, `attack start`, and `interact <character>` change state
immediately, but movement, attacks, and dialogue advance only on ticks. The
console starts paused on each open. Use `resume`, `step`, or close the
console to advance the simulation. `interact <target> with <item>` supports
locked doors only. Other target types return an error, and the key is not
consumed. `interact` on an object picks up a loose NWOBJ object or searches a
container. It does not operate levers, switches, or generic world-object
state. Scripted puzzle levers, switches, and message-driven VIGs require their
script, VIG, area, or command path (for example `vig run`, `script`, `postmsg`,
or walking into a trigger area).

**Warning:** This is a developer tool. Accepted commands mutate live session
and save state immediately, with no confirmation or undo. Use a scratch save
directory for testing. Do not open the console or run commands during parity
captures. The overlay changes captures, and commands change captured state.

See `docs/notes/debug-console.md` for the full command reference, limits,
controls, and behavior.

