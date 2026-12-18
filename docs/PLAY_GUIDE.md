# OpenSoulbringer Play Guide

This guide describes how to start and play the current OpenSoulbringer
preview. OpenSoulbringer loads the original Soulbringer game data, but it is
not the original game executable. Do not copy game data into the OpenSoulbringer
folder.

## 1. Extract and start

1. Extract the Windows x64 zip into a folder that you can write to. For
   example, use `C:\Games\OpenSoulbringer`.
2. Start `opensoulbringer-launcher.exe` to select the game root and start play.
3. If you use the engine directly, open a terminal in the extracted folder
   and run `opensoulbringer.exe play --data-root "<game root>"`.
4. Point `<game root>` at the legal Soulbringer installation, or at its
   `data` folder. The root must contain `data\maps.dat` and the `levels`
   folder.
5. Use `--portable` to store `config.toml` beside the executables. Without
   `--portable`, the launcher and engine use
   `%APPDATA%\OpenSoulbringer\config.toml`.

Set a separate save folder to keep the original installation unchanged:

```powershell
.\opensoulbringer.exe play `
  --data-root "C:\Program Files (x86)\Steam\steamapps\common\Soulbringer" `
  --save-dir "$env:TEMP\opensoulbringer-save"
```

You can also set `[save] dir` in `config.toml`. The engine writes saved games
to the configured save folder.

## 2. Start play and skip the intro

The engine plays `data\intro.bik` before the main menu when the file exists
and the flags allow it. A "Press any key or click to skip" hint appears over
the cutscene. Press any key or click the left mouse button to skip it. The
skip key press is consumed, so it cannot also open the Pause menu. You can
also pass `--skip-intro`.

The main menu contains New Game, Load Game, Options, Credits, and Quit. Use
the arrow keys, `W`, `A`, `S`, `D`, `Enter`, `Esc`, or the mouse to move and
select.

New Game starts on the map `eriv`. In the windowed game, `eriv` play starts
on the pier at `pP_TALK` (cell 74,17), not on the ferry boat. Use `--load
save-1` or the Load Game menu to load the shipped save. Use `--map <ID>` to
start directly on another map.

## 3. Controls while you play

| Action | Control |
|---|---|
| Walk | `W`, `A`, `S`, `D`, or the arrow keys |
| Attack nearest target | `F` or the left mouse button |
| Talk to nearest character | `E` |
| Advance or skip dialogue speech | `Space` or the left mouse button |
| Select a dialogue choice | Left mouse button, or number keys when numbered choices are enabled |
| Pause menu | `Esc` |
| Inventory | `I` |
| Journal | `J` |
| Save to the current slot | `F6` |
| Quicksave | `F5` |
| Quickload | `F9` |
| Dialogue history | `L`, when `qol.dialogue_log` is enabled |

The player follows the screen center. The terrain and objects scroll when
the player moves. Pier ramps and platforms (special shape 9) are walkable, so
the player can walk between the boat, pier, and shore. Movement slides along
blocked walls when only one axis is open. Living characters near the player
appear in the world.
The player uses the existing character sprite path when the level supplies
the profile. Other characters use colored markers when no profile is wired.

The left mouse button acts on dialogue first. During a choice menu, it selects
the row under the pointer. During a spoken line, it advances the line. In the
world, it attacks the nearest living target.

The attack uses a 1200 ms attack window and a 2500 ms cooldown. A target must
be within 1200 world units. The status line shows damage, cooldown, and other
results. The talk control posts the interaction topic `i<CHARACTER_ID>` for
the nearest living character within 1200 world units. For example, `E` near
Allis posts `iALLIS`. The dialogue starts on the next simulation tick when
the level script has a matching interaction.

## 4. Menus and screens

The pause menu contains Resume, Save Game, Load Game, Options, Credits, and
Quit Game. Use the arrow keys and `Enter`, or the mouse. `Esc` resumes play.
Quit Game asks for confirmation and saves before exit.

- **Inventory (`I`)**: Shows the player backpack, equipped items, and item
  details. This preview screen is read-only. `F` cycles the category filter
  when inventory filtering is enabled. `I` or `Esc` closes the screen.
- **Journal (`J`)**: Shows the current quest log. `J` or `Esc` closes it.
- **Save Game / Load Game**: Shows save slots with validation status. Use the
  arrow keys and `Enter`, or the mouse. `Esc` returns. An overwrite prompt
  protects a populated slot.
- **Options**: Shows the resolved settings summary. Edit `config.toml` or use
  the launcher to change settings.
- **Credits**: Shows version and path information. `Enter` or `Esc` returns.
- **Message popup**: Shows load and save errors. `Enter` or `Esc` closes it.

## 5. Save, load, and quit

- Use the pause menu to save to a slot or load a slot.
- Use `F6` to save to the current slot. A new game uses the auto slot `-1`.
- Quicksave and quickload use a separate QoL slot. Set
  `[save] quicksave = true` in `config.toml` to enable `F5` and `F9`.
- Closing the window or selecting Quit Game saves the current session before
  exit.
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

## 8. Known limitations

- This preview is playable, but it is not complete parity with the original
  game. The parity campaign continues.
- The follow camera updates the terrain and object meshes in steps of at
  least 128 world units. The player marker can shift slightly between rebuild
  steps. Script camera cuts and pans rebuild on each changed camera pose.
- Script camera interpolation is a deterministic linear move over the session
  move ticks. Exact original camera easing curves and `FreeCam` collision
  behavior remain open research.
- Character art for other characters uses colored markers. The player uses
  the existing `Brigand1` placeholder sprite when the level provides it.
- Inventory, journal, options, and credits screens are read-only summaries.
  Item use and equip are available through session APIs but not from the
  windowed inventory screen yet.
- Attack uses the nearest living target in range. It does not use mouse hover
  or a target cursor yet. Talk uses the nearest living character.
- Static camera modes (`save`, `default`, `capture`, and replay default) keep
  the original fixed placeholder composition for replay parity.
- Audio uses the configured device when available. Without a device, the
  engine continues with a silent backend.
- If the window cannot open on a locked desktop, use `--headless` for smoke
  checks or try again on an interactive desktop.

