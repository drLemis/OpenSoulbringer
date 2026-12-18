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
In follow mode, every living character uses its resolved `.ty7` profile.
The player profile honors `SetPCModel` (for example `PCstage1`). Other
characters use their character profile and `cinfo.dat` model mappings. Dead
characters are not drawn. A warning and a colored fallback marker appear only
when a profile is missing or fails to load.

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

## 6. Camera modes

Windowed play uses the follow camera by default. The camera keeps the default
camera angle, height offset, roll, and zoom. Its target moves with the player.

Use `--camera <mode>` to select a camera:

| Mode | Behavior |
|---|---|
| `follow` | Default in windowed play. The camera follows the player. |
| `save` | Static camera from the loaded save `CAM` section. Falls back to default with a warning. |
| `default` | Static default new-level camera centered on the map. |
| `capture` | Static calibrated capture camera used for parity checks. |

Replay and headless play keep the old default: save `CAM` when available,
else the default camera.

## 7. Known limitations

- This preview is playable, but it is not complete parity with the original
  game. The parity campaign continues.
- The follow camera updates the terrain and object meshes in steps of at
  least 128 world units. Character sprites can shift slightly between rebuild
  steps.
- Follow mode draws each living character from its resolved `.ty7` profile
  with facing, elevation, and animation clip/frame pose. A profile or part
  that is missing or fails to load uses a colored fallback marker and logs a
  warning. Exact original part transforms and animation frames remain
  approximations.
- Static camera modes (`save`, `default`, `capture`) keep the fixed placeholder
  character composition for replay and capture parity.
- Inventory, journal, options, and credits screens are read-only summaries.
  Item use and equip are available through session APIs but not from the
  windowed inventory screen yet.
- Attack uses the nearest living target in range. It does not use mouse hover
  or a target cursor yet. Talk uses the nearest living character.
- Audio uses the configured device when available. Without a device, the
  engine continues with a silent backend.
- If the window cannot open on a locked desktop, use `--headless` for smoke
  checks or try again on an interactive desktop.

