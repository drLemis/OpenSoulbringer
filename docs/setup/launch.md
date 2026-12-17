# Original Game Launch Notes

Verified: 2026-12-17.

The original game now runs and reaches the main menu with DDrawCompat. This page records the applied changes, the launch recipe, and the rollback steps.

## Future runs: windowed and soundless

All future runs of the original game must use a window and disable sound. Do not reuse the borderless recipe below for agent-driven runs.

The candidate settings are in `docs/setup/windowed-soundless.md`:

- Set `[Video] Windowed=1` in `%APPDATA%\GOG\SoulBringer\Config.ini`.
- Set `SFX=0` and `MUSIC=0` in `flags.dat`.
- Keep `[Misc] SkipIntro=1` so the Bink intro does not open its own audio path.
- Use an OS-level mute if strict silence is required.
- Measure the game window style and client size before claiming that a run is windowed.

That windowed recipe comes from static research. The exact `Device` selection that bypasses the full-monitor DDrawCompat presentation window is not yet verified on this machine. The launch below was captured before this rule existed and used borderless fullscreen with sound enabled.

## Working state

- Game root: `E:\SteamLibrary\steamapps\common\Soulbringer`
- Launcher: `Soulbringer.exe` (GOG hardware dialog)
- Normal game process: `SoulbringeVCnoeax.exe`, started by the launcher
- Do not use `SoulbringeVC.exe`. It requires `EAX.DLL`, which is absent from this install.
- Do not use `Launch Soulbringer.lnk`. It targets a missing `C:\Program Files (x86)\Blue Moon Red Owl\Soulbringer` path.

## Changes made outside the repository

| Location | Change | Reason |
|---|---|---|
| Game root `ddraw.dll` | Copied DDrawCompat v0.7.2 `ddraw.dll` (SHA-256 `94895CF6EDE8FD0F74EE1447FDC08B7044A9C65A1A25A49A4DF893A0370975A3`) | Without it, `SoulbringeVCnoeax.exe` crashed in `nvd3dum.dll` with `0xC0000005`. |
| Game root `DDrawCompat-SoulbringeVCnoeax.ini` | Added `FullscreenMode = borderless` and `LogLevel = info` | Use borderless presentation and normal logging. |
| `%APPDATA%\GOG\SoulBringer\Config.ini` | Added `[Misc]` with `SkipIntro=1` | Skip the intro video for the quick main-menu check. Remove this file or set the value to `0` to play the intro. |
| `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` | Created by the launcher with `Device=0`, `GraphicsMode=0`, `TexelCenter=0`, `EAX=0`, `SpinCD=0` | Normal launcher settings on this machine. |
| Game root `DDrawCompat-*.log` | Created at runtime | Diagnostics. These files are not needed after the launch check. |

The install already had GOG's 2012 compatibility patch (`patch.dll` and the GOG-edited `SoulbringeVCnoeax.exe`, `D3d6Lib.dll`, and `D3d7Lib.dll`). No original game data file was changed.

## Launch recipe

1. Set `SOULBRINGER_GAME_DIR` to the game root. The user environment variable is already set.
2. Start `Soulbringer.exe` from the game root.
3. Click `Play` in the GOG launcher. The launcher starts `SoulbringeVCnoeax.exe` with EAX off.
4. Keep the game window in the foreground. If DDrawCompat minimizes the game after focus loss, restore it and bring it forward.
5. With `Config.ini` set to `SkipIntro=1`, the main menu appears after loading. Without that file, wait for the intro video to finish.

For automated or agent-driven captures, launch the launcher, click `Play`, hide the launcher window after the game process starts, and bring the `SoulbringeVCnoeax.exe` main window to the foreground. Capture the visible DDrawCompat presentation window. Prefer `PrintWindow` on the presentation window instead of full-desktop screenshots.

## Verification evidence

- `SoulbringeVCnoeax.exe` stayed alive and responsive with the title `Soulbringer: Build WIP 2000.`.
- `DDrawCompat-SoulbringeVCnoeax.log` reports:
  - `Loading DDrawCompat statically from E:\SteamLibrary\steamapps\common\Soulbringer\DDRAW.dll`
  - `DDrawCompat version: v0.7.2`
  - `Using resource format: D3DDDIFMT_P8, primary, anymem -> vidmem`
- No `Application Error` event appeared for the game after DDrawCompat was added.
- The rendered main menu shows `New Game`, `Load Game`, `Options`, `Credits`, and `Quit`, with the 2000 Infogrames copyright line.
- Local proof capture: `captures/original/main-menu.png` (kept out of version control because it contains game artwork).

## Before DDrawCompat

- Running `SoulbringeVCnoeax.exe` without `ddraw.dll` produced event log `Application Error` entries with `Faulting module name: nvd3dum.dll` and `Exception code: 0xc0000005`.
- Running `SoulbringeVC.exe` failed at process start with exit code `-1073741515` (`0xC0000135`, DLL not found), consistent with its static import of `EAX.DLL`.
- Running the GOG launcher `Play` action without DDrawCompat started the same failing `nvd3dum.dll` crash in `SoulbringeVCnoeax.exe`.

## Focus behavior

DDrawCompat minimizes this game when it loses foreground activation. A normal interactive launch is fine, but scripted launches must restore and foreground the game window. In testing, `ShowWindowAsync` alone restored the window briefly, and `SwitchToThisWindow` followed by `SetForegroundWindow` kept it active long enough to render and capture the menu. Keep the game foreground while capturing.

## Rollback

To return the original installation to its depot state:

1. Stop `SoulbringeVCnoeax.exe` and `Soulbringer.exe`.
2. Delete `ddraw.dll`, `DDrawCompat-SoulbringeVCnoeax.ini`, and `DDrawCompat-*.log` from the game root.
3. Delete `%APPDATA%\GOG\SoulBringer` to remove `LauncherConfig.ini` and `Config.ini`.
4. Check that the hashes of the original binaries still match `docs/setup/compatibility-research.md`.

Never run `unins000.exe` for rollback. That removes the game.
