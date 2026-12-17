# Windowed, soundless runs of the original Soulbringer install

Phase 1 research note, 2026-12-17. This note records static research only. No game process ran, no setting was tested in the game, and no install file changed. Treat all settings below as candidates until a controlled launch verifies them.

## 1. Summary and confidence

| Requirement | Candidate | Confidence | Main caveat |
|---|---|---|---|
| True window | GOG `patch.dll` `[Video] Windowed=1` in `%APPDATA%\GOG\SoulBringer\Config.ini`, plus a launcher `Device` that selects a type-2 entry in `patch.dll`'s device table | Medium for the code path. Low until a launch verifies it. | The exact type-2 `Device` number for this two-display PC is unknown. With `Device=0`, DDrawCompat likely puts its own borderless window over the monitor. |
| No sound | `flags.dat` lines 11 and 12: `SFX=0` and `MUSIC=0` | High for the game sound engine. Medium-high for total silence. | `data\intro.bik` uses Bink's own DirectSound callback outside the `MUSIC` and `SFX` flags. Keep `[Misc] SkipIntro=1` and use an OS-level mute if strict silence is required. |

DirectDraw wrapper alone cannot satisfy the window requirement. DDrawCompat `FullscreenMode` accepts only `borderless` and `exclusive` (DDrawCompat source `Config/Settings/FullscreenMode.h`, lines 15-16). In `borderless` mode, DDrawCompat creates its own `DDrawCompatPresentationWindow` (`Gdi/PresentationWindow.cpp`, lines 43-53) and places it over the whole monitor (`DDraw/RealPrimarySurface.cpp`, lines 405-419). A normal game window can exist behind that presentation window.

## 2. Current baseline files and hashes

Paths:

- Game root: `E:\SteamLibrary\steamapps\common\Soulbringer`
- User config: `%APPDATA%\GOG\SoulBringer` (`C:\Users\Lemis\AppData\Roaming\GOG\SoulBringer`)

Current contents:

- `%APPDATA%\GOG\SoulBringer\Config.ini` (20 bytes, SHA-256 `31FF0B3EDF850D58491970F86A0CF0E8E29C48DD5392B3B1EAD2C57D0F6DF87C`):
  - Line 1: `[Misc]`
  - Line 2: `SkipIntro=1`
- `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` (70 bytes, SHA-256 `913E792DE573764DD738FE4F9F5BD97A49F2883DE258D554B02E7E005717A63B`):
  - Line 1: `[Launcher]`
  - Line 2: `Device=0`
  - Line 3: `GraphicsMode=0`
  - Line 4: `TexelCenter=0`
  - Line 5: `EAX=0`
  - Line 6: `SpinCD=0`
- `E:\SteamLibrary\steamapps\common\Soulbringer\DDrawCompat-SoulbringeVCnoeax.ini` (45 bytes, SHA-256 `981C01980D160D19B74D0E76C1526562DD616919C6EF66D78508BB5530DDF4F6`):
  - Line 1: `FullscreenMode = borderless`
  - Line 2: `LogLevel = info`
- `E:\SteamLibrary\steamapps\common\Soulbringer\flags.dat` (155 bytes, SHA-256 `4F8943EF581447C9E856137F38D1983B4B01ABEBC9812137B7CB8ACA06E98278`):
  - Lines 11 and 12: `SFX=1`, `MUSIC=1`
  - The file uses CRLF line endings and ends with a blank line and byte `0x1A`.
- `E:\SteamLibrary\steamapps\common\Soulbringer\data\soul.opt` (32 bytes, SHA-256 `0590571D422949AF611E80B8FD30ADBED5565262E750CADB32E2F9638DCA5D1C`):
  - Binary volume file written by the options menu. Floats at offsets `0x14`, `0x18`, `0x1C` are `75`, `100`, `75`.
- `E:\SteamLibrary\steamapps\common\Soulbringer\ddraw.dll` (3,653,632 bytes, SHA-256 `94895CF6EDE8FD0F74EE1447FDC08B7044A9C65A1A25A49A4DF893A0370975A3`): DDrawCompat v0.7.2.
- `E:\SteamLibrary\steamapps\common\Soulbringer\patch.dll` (113,664 bytes, SHA-256 `61CF780E4DB26E54F64D7113743075482E742536AB8D9FDFB39CA19F3D81FF22`): GOG 2012 compatibility patch.

The baseline launch notes in `docs/setup/launch.md` use DDrawCompat borderless fullscreen and do not change sound.

## 3. Windowed mode research

### 3.1 GOG `patch.dll` settings and window creation

`patch.dll` reads these keys from `%APPDATA%\GOG\SoulBringer\Config.ini` with `GetPrivateProfileIntW` at `0x10005C30`-`0x10005D16`:

| Section | Key | Default | Global | Evidence |
|---|---|---|---|---|
| `[Video]` | `ScaleMode` | `0` | `0x1001BFD8` | `0x10005C90`, read at `0x100027B3` |
| `[Video]` | `WindowWidth` | `640` (`0x280`) | `0x1001BFE4` | `0x10005CC4`, used at `0x10002A03` |
| `[Video]` | `WindowHeight` | `480` (`0x1E0`) | `0x1001BFE8` | `0x10005CDE`, used at `0x10002A09` |
| `[Video]` | `FrameLength` | `16` | `0x1001BFDC` | `0x10005CDD` |
| `[Video]` | `Windowed` | `0` | `0x1001C006` | `0x10005D16`, tested at `0x10001F45`, `0x100026B2`, `0x100029FC` |
| `[Misc]` | `SkipIntro` | `0` | `0x1001BFEC` | `0x10005E2D`, tested at `0x10005890` |

The game loads `CreateWindowExA` through IAT slot `0x6B6254`. `patch.dll` replaces that slot with `0x10002AD0` (`0x10002B50`-`0x10002C07`). The replacement returns a window created by `patch.dll` at `0x100029F0`.

- With `[Video] Windowed=1`, `0x100029F0` calls `AdjustWindowRectEx` with style `0x00CF0000` (`WS_OVERLAPPEDWINDOW`: caption, system menu, resize frame, minimize, maximize). It calls `CreateWindowExA` with the client dimensions from `WindowWidth` and `WindowHeight`, class and title `Soulbringer: Build WIP 2000.`, and stores the handle at `0x1001BF1C`. It then calls `ShowWindow(hwnd, 1)` (`SW_SHOWNORMAL`).
- With `[Video] Windowed=0`, the same function creates a `WS_POPUP` (`0x80000000`) window with `WS_EX_TOPMOST` (`0x8`) on the monitor rectangle.
- `0x10002980` and `0x100026B0` place and size the window with `EnumDisplayMonitors`, `GetMonitorInfoA`, `GetClientRect`, and `ClientToScreen` around the primary monitor.
- `ScaleMode` chooses the destination rectangle at `0x1001BEE8` for the patch presentation path (`0x100027B1`-`0x10002942`). Values `1`, `2`, and `3` have separate branches. Other values use the default branch. No visual result is proven without a launch.

Confidence that `[Video] Windowed=1` makes `patch.dll` create a true overlapped window: high, from direct disassembly.

### 3.2 The renderer must use the `patch.dll` DirectDraw wrapper

The visible result depends on which DirectDraw object the game and renderer receive.

- `patch.dll` export `DirectDrawCreateEx` (`0x10004730`) passes through to `ddraw.dll` when `[Misc] PassThrough=1`.
- In the game process, `DirectDrawCreateEx` wraps the object only when `patch.dll` global `0x1001BFD7` is nonzero (`0x1000475F`-`0x1000476F`). This flag is set at `0x10005F00` when the launcher `Device` index selects a type-2 entry in `patch.dll` table `0x1001BFAC` (`0x10005ED2`-`0x10005F07`).
- `DirectDrawCreate` (`0x10004E50`) wraps for type-1 or type-2 entries (`0x1001C004` or `0x1001BFD7`). With `Device=0`, the selected entry is type 0 and both flags stay zero.
- `soulbringer-modern/docs/GOG_PATCH_DLL.md` sections 2 and 6 report the same behavior. On another three-monitor PC, `Device=13` made the renderer `DirectDrawCreateEx` pass straight through. `Device=11` and `Device=12` made `patch.dll` wrap DirectDraw and create its window (`KNOWN_CRASHES.md` section 6).
- With `Device=0`, the renderer uses DDrawCompat directly. DDrawCompat sees the fullscreen cooperative level and creates its own borderless presentation window over the monitor. In that case `[Video] Windowed=1` likely changes only the underlying game window, not the visible presentation surface.

Confidence that `[Video] Windowed=1` alone produces a visible normal window under `Device=0` and DDrawCompat: low. The code path indicates that DDrawCompat covers the monitor with its own presentation window.

Confidence that `[Video] Windowed=1` plus a type-2 launcher `Device` gives a true window under DDrawCompat: medium. The wrapper path and window creation exist in `patch.dll`, but no launch tested this combination on this PC with DDrawCompat v0.7.2.

### 3.3 Candidate settings for a true window

In `%APPDATA%\GOG\SoulBringer\Config.ini`:

```ini
[Video]
Windowed=1
WindowWidth=640
WindowHeight=480
ScaleMode=0

[Misc]
SkipIntro=1
```

Notes:

- `WindowWidth` and `WindowHeight` are client-area sizes, not outer window sizes.
- Defaults are `640` and `480`. Keep these defaults for the first test. Change them only after a launch shows how the renderer picture fits the window.
- Keep `ScaleMode=0` for the first test. Values `1`, `2`, and `3` exist but are not documented or tested.
- Do not add `FullscreenMode=windowed` to `DDrawCompat-SoulbringeVCnoeax.ini`. DDrawCompat treats that value as invalid and keeps the previous value.
- Keep `ddraw.dll` in the game root. Without it, the baseline game crashed in `nvd3dum.dll`.

For `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`:

- `Device=0` selects table entry 0 (type 0) and does not activate the `DirectDrawCreateEx` wrapper in the game process.
- A type-2 `Device` entry activates the wrapper, but this research could not determine the numeric type-2 index for this two-display PC without a launch.
- Do not publish a fixed `Device` number until a launch confirms it. The possible indices depend on the machine display adapters and devices.

### 3.4 Alternative: wrap or mod route (not the baseline)

`soulbringer-modern` has `[Display] Mode=windowed`. Its developers play-tested that mode (`docs/DISPLAY_MODE_PLAN.md`, `KNOWN_CRASHES.md` section 3). That route installs a mod, a display module, DSOAL, and DXWrapper, and it changes the original renderer and image. Treat it as a fallback on a separate copy. Do not use it for baseline reference runs of the unmodified install.

`DDrawCompat` alone has no true-window setting. Windows compatibility layers do not prove a true window for this DirectDraw app.

## 4. Sound-disable research

### 4.1 Game sound gate in `flags.dat`

The game parses `E:\SteamLibrary\steamapps\common\Soulbringer\flags.dat` in function `0x58C4F7`. It opens the file with mode `rb` (`0x58C501`-`0x58C50B`) and reads fixed lines in file order with format strings such as `SFX=%d` and `MUSIC=%d`.

Exact current lines to change:

- Line 11: `SFX=1` -> `SFX=0`. Parsed at `0x58C757` and stored at `0x202F858`.
- Line 12: `MUSIC=1` -> `MUSIC=0`. Parsed at `0x58C781` and stored at `0x202F85C`.

Evidence for disabling sound:

- Sound setup function `0x67BB80` checks `SFX` at `0x67BDEC`. If `SFX=0`, it checks `MUSIC` at `0x67BFD0`. If `MUSIC` is also `0`, it returns before the sound system start calls at `0x67BDF9`, `0x67BE36`, and `0x67BE61`. The DirectSound setup at `0x6959B0` does not run.
- Sound update function `0x686DBB` checks both flags at `0x686DCF`-`0x686DDF`. It skips the per-frame sound updates at `0x6965C0` and `0x697E30` when both flags are `0`.
- No writer to `flags.dat` was found. The string `flags.dat` has one code reference at `0x58C502`, in the read path. The options menu writes `data\soul.opt`, not `flags.dat`.
- Keep the existing file order, CRLF line endings, blank line, and final `0x1A` byte. Change only the two digit characters.

Confidence that `SFX=0` and `MUSIC=0` stop the game sound engine: high.

### 4.2 Options, launcher, and other sound paths

- `LauncherConfig.ini` `EAX=0` only selects `SoulbringeVCnoeax.exe`. It does not mute sound.
- The GOG launcher has no sound-disable setting in its strings. `SpinCD` is not a sound mute.
- `Config.ini` keys read by `patch.dll` include no audio key.
- No command-line switch for windowed mode or sound disable was found. `GetCommandLineA` has one code reference in the game (`0x6AB069`, CRT startup) and one in `patch.dll` (`0x10006D8F`). No `/window` or `nosound` string exists in the game, launcher, renderer, patch, or Bink DLLs.
- `data\soul.opt` holds the options-menu volume percentages for music, effects, and speech as floats at offsets `0x14`, `0x18`, and `0x1C`. The current values are `75`, `100`, and `75`. Zeroing these sliders may lower volume, but it does not stop the sound engine from starting. Use `flags.dat` as the primary sound gate.
- Intro video path: game function `0x58B1A0` runs when `flags.dat` line 5 `FRONTEND=1` (checked at `0x58A145`). It loads `binkw32.dll` from the game root, resolves `_BinkOpenDirectSound@4` and `_BinkSetSoundSystem@8`, calls `_BinkSetSoundSystem(_BinkOpenDirectSound, 0)` at `0x58B2D9`, and opens `data\intro.bik` at `0x58B337`. `data\intro.bik` starts with the `BIKh` Bink signature. This path does not check `MUSIC` or `SFX`.
- Baseline `Config.ini` has `[Misc] SkipIntro=1`. `docs/setup/launch.md` and `soulbringer-modern/docs/GOG_PATCH_DLL.md` record that `SkipIntro=1` skips the intro videos. Keep `SkipIntro=1`.
- Static analysis could not prove that Bink never opens an audio device when `SkipIntro=1` skips the video. `FRONTEND=0` bypasses the call to `0x58B1A0` at `0x58A145`, but it also takes a different front-end startup branch at `0x58A61C`. Do not change `FRONTEND` without a launch test.

Confidence that `SFX=0`, `MUSIC=0`, and `SkipIntro=1` eliminate all game audio: medium-high. Use an OS-level mute on `SoulbringeVCnoeax.exe` or no audio endpoint if total silence must be guaranteed.

## 5. Recommended agent-safe recipe

Do not run `unins000.exe`. Do not apply UCyborg's registry fixes. Do not edit original binaries.

1. Stop `SoulbringeVCnoeax.exe` and `Soulbringer.exe`. Confirm that both processes are absent.
2. Back up these files to a folder under `C:\Users\Lemis\AppData\Local\Temp\opencode\`:
   - `E:\SteamLibrary\steamapps\common\Soulbringer\flags.dat`
   - `%APPDATA%\GOG\SoulBringer\Config.ini`
   - `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`
   - `E:\SteamLibrary\steamapps\common\Soulbringer\DDrawCompat-SoulbringeVCnoeax.ini`
   - `E:\SteamLibrary\steamapps\common\Soulbringer\data\soul.opt` (only if you change it)
3. Check the baseline hashes in section 2 before editing. Record the backup hashes.
4. Edit `flags.dat` lines 11 and 12 to `SFX=0` and `MUSIC=0`. Preserve the rest of the bytes.
5. Write `Config.ini` with the `[Video]` block from section 3.3 and keep `[Misc] SkipIntro=1`.
6. Keep `DDrawCompat-SoulbringeVCnoeax.ini` at `FullscreenMode = borderless` and `LogLevel = info`. Keep `ddraw.dll` in place.
7. Keep `LauncherConfig.ini` backed up. Leave `Device=0` for the first diagnostic start. A visible normal window is unlikely on this path with DDrawCompat, but the result must be measured, not assumed.
8. Start `Soulbringer.exe` from the game root. Do not start `Launch Soulbringer.lnk`. Click `Play`.
9. Measure the result before claiming success:
   - Read the game process window title, window style, window rectangle, and client rectangle with Win32 calls.
   - A true window must show `WS_CAPTION` and a 640x480 client area, not a full-monitor borderless window.
   - Capture the window and check the main menu.
   - If the presentation covers the whole monitor, stop and record that `Device=0` does not satisfy the window requirement.
10. To test the wrapper path, select a DirectX 7 entry for the primary monitor in the launcher's video settings. Read the resulting `Device` value from `LauncherConfig.ini`. A nonzero `Device` may select a type-1 or type-2 entry. The wrapper path needs a type-2 entry. If the launcher offers only one DX7 entry per monitor and it does not produce a normal window, this route cannot satisfy the window requirement without another wrapper.
11. Verify sound separately with an audio session check or an OS-level mute. Do not claim silence from `flags.dat` alone if intro videos run.
12. If the game crashes or the window appears wrong, stop and apply the rollback steps.

## 6. Open questions that need a launch test

1. The type-1 and type-2 `Device` index values on this two-display machine.
2. Whether `[Video] Windowed=1` with `Device=0` changes the visible presentation or only the hidden game window under DDrawCompat v0.7.2.
3. Whether a type-2 `Device`, `patch.dll`'s DirectDraw7 wrapper, and DDrawCompat v0.7.2 work together for a true window on this PC. Check stability, input, video playback, and main-menu rendering.
4. The visual behavior of `ScaleMode=0`, `1`, `2`, and `3` and the best `WindowWidth` and `WindowHeight`.
5. Whether Bink opens a DirectSound device when `SkipIntro=1` skips the intro video.
6. Whether `SFX=0` and `MUSIC=0` cause any side effect in dialogue, menus, or save loading. Static code shows a guarded return, but no launch verified it.
7. Whether the launcher rewrites a manually edited `LauncherConfig.ini` `Device` value when Play is clicked. Keep the backup and check the file after the launch.

## 7. Rollback

1. Stop `SoulbringeVCnoeax.exe` and `Soulbringer.exe`.
2. Restore the backup of `flags.dat`. To do a manual rollback, set line 11 to `SFX=1` and line 12 to `MUSIC=1`. Preserve CRLF and the final `0x1A` byte. Confirm SHA-256 `4F8943EF581447C9E856137F38D1983B4B01ABEBC9812137B7CB8ACA06E98278`.
3. Restore the backup of `%APPDATA%\GOG\SoulBringer\Config.ini`. The baseline file is `[Misc]` / `SkipIntro=1` with SHA-256 `31FF0B3EDF850D58491970F86A0CF0E8E29C48DD5392B3B1EAD2C57D0F6DF87C`. Deleting the file also removes the `[Video]` settings and restores patch defaults.
4. Restore the backup of `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`, or delete it and let the launcher recreate it. The baseline hash is `913E792DE573764DD738FE4F9F5BD97A49F2883DE258D554B02E7E005717A63B`.
5. Restore `data\soul.opt` only if it changed. The baseline hash is `0590571D422949AF611E80B8FD30ADBED5565262E750CADB32E2F9638DCA5D1C`.
6. Delete any new `DDrawCompat-*.log` files if desired. They are runtime diagnostics, not required.
7. For a full depot rollback, also follow `docs/setup/launch.md`: delete added `ddraw.dll` and DDrawCompat files and run the Steam integrity check for AppID `283310`. Never run `unins000.exe`.

## 8. Verification (2026-12-17)

Status: verified on this PC. The game ran in a true overlapped window with sound disabled and reached the world in area `eriv`.

### 8.1 Verified recipe

Use these settings. They replace the candidates in section 5.

- `%APPDATA%\GOG\SoulBringer\Config.ini` (92 bytes, SHA-256 `C372CC8EC203B1229069A7F06A84F8270B8E58637EAAFBC23B88CAF4CC2D8964`):

```ini
[Video]
Windowed=1
WindowWidth=640
WindowHeight=480
ScaleMode=0

[Misc]
SkipIntro=1
```

- `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`: `Device=4`. All other lines stay unchanged.
- `flags.dat` lines 11 and 12: `SFX=0` and `MUSIC=0`. Only bytes `0x73` and `0x7C` changed from `0x31` to `0x30`. Result SHA-256 `2349623EE2F5C181234893FC73BD8FBAFCD360CE57F9F0CB8BB38003F92AAD72`.
- `DDrawCompat-SoulbringeVCnoeax.ini`: unchanged (`FullscreenMode = borderless`, `LogLevel = info`).
- Launch command: `Start-Process -FilePath 'E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe' -WorkingDirectory 'E:\SteamLibrary\steamapps\common\Soulbringer'`.

Device selection notes:

- `patch.dll` built a 10-entry device table in the game process. Entry 0 is type 0, entries 1-3 are type 1, and entries 4-9 are type 2.
- `Device=4` selects a type-2 entry. `patch.dll` sets the type-2 flag, installs its `CreateWindowExA` hook at `0x6B6254`, and uses its DirectDraw wrapper.
- `Device=0` with `Windowed=1` failed the window requirement. The game IAT slot `0x6B6254` stayed unhooked, the game window kept `WS_POPUP` (`0xB4000000`, minimized at `-32000,-32000`), and the DDrawCompat presentation window had a `2560x1440` client area.
- Device values 5-9 were not tested.

### 8.2 Window evidence

- Process: `SoulbringeVCnoeax.exe`, title `Soulbringer: Build WIP 2000.`.
- Game window class: `Soulbringer: Build WIP 2000.`.
- Game window style: `0x14CF0000` (`WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPSIBLINGS`). Extended style: `0x00000100` (`WS_EX_WINDOWEDGE`). The window has a caption, system menu, and resize frame.
- Outer window rectangle: `(0,0) 656x519`. Client rectangle: `640x480` at client origin `(8,31)`.
- `DDrawCompatPresentationWindow` (`[DDrawCompat] Soulbringer: Build WIP 2000.`): visible, rect `(0,0) 656x519`, client `656x519`. It matches the game window and does not cover the 2560x1440 desktop.
- A foreground screen grab of the `656x519` window region showed the title bar and the full game client. A `PrintWindow` call on the game window returned a blank white image. `PrintWindow` on the presentation window worked.

### 8.3 Sound checks

- `flags.dat` read `SFX=0` and `MUSIC=0` at launch. `SkipIntro=1` skipped the Bink intro.
- Windows Core Audio session enumeration during gameplay showed 3 sessions: Steam (inactive), system sounds (inactive), and Wallpaper Engine (active). No session existed for the game process. Default render endpoint peak was `0.0000`.
- No OS mute or volume change was applied. The config flags alone disabled game sound, and the game created no audio session.

### 8.4 Captures

- `captures/original/main-menu-windowed.png` - `656x519` window capture with title bar and `640x480` client. Shows `New Game`, `Load Game`, `Options`, `Credits`, `Quit`, and the copyright line.
- `captures/original/map-eriv.png` - `640x480` client crop without title bar for world-rendering comparison. Shows normal gameplay in `eriv` after the arrival dialogue: snowy house and cobblestone path, player character, the right-side action panel (`CUT`, `CUT LOW`, `COMBO`), and the bottom HUD (compass, portrait, red health bar, blue bar). No dialogue portrait or letterbox.

### 8.5 Menu-to-map steps

1. Focus the game window with `AttachThreadInput`, `SetForegroundWindow`, and `SwitchToThisWindow`. Shell commands can take foreground from the game.
2. Move the in-game star cursor with relative `SendInput` mouse events. `SetCursorPos` and absolute `mouse_event` calls did not move the in-game cursor. On this run the cursor started at window `(8,31)`.
3. Move `(+320,+171)` and left-click to open `Load Game`.
4. The install had no `data\save\save.dat` initially. The first visit to `Load Game` created an empty `data\save\save.dat` with five blank rows. Clicking a blank row called `doerrorexit()` and exited with code 0.
5. Copy the untouched template `data\save.dat` (680 bytes, SHA-256 `0DE242D40923A102387184AF121A39EAA245DC6A14E1002D196ED24771C02E35`) to `data\save\save.dat`. The load panel then showed the five recorded slots (`1`, `12`, `13`, `14`, `oldest`).
6. Only `data\save\save-1` had files. The first slot load exited through `doerrorexit()` while the other eight slot folders were empty. After temporary copies of the `save-1` files (`s_main.sav`, `s_ai.sav`, `s_script.sav`) into the empty slot folders, the first slot loaded. The exact folder-to-row mapping was not determined.
7. Click the first slot row. The loading screen `The Eastern River` appeared. The game loaded at `ER_JETTY` in area `eriv` with the ferryman dialogue active (portrait top-right, subtitles, black letterbox bars).
8. Left-click repeatedly to advance the ferryman dialogue. After about 20 left-clicks the dialogue ended and the normal gameplay view with HUD appeared. `map-eriv.png` was captured at that point.
9. Close the game with `CloseMainWindow()`. The DDrawCompat log ended with `DDrawCompat detached successfully`.

### 8.6 Restore status

- Backup folder: `C:\Users\Lemis\AppData\Local\Temp\opencode\soulbringer-backup-20261217`.
- Restored and hash-matched:
  - `Config.ini` -> SHA-256 `31FF0B3EDF850D58491970F86A0CF0E8E29C48DD5392B3B1EAD2C57D0F6DF87C`
  - `LauncherConfig.ini` -> SHA-256 `913E792DE573764DD738FE4F9F5BD97A49F2883DE258D554B02E7E005717A63B`
  - `flags.dat` -> SHA-256 `4F8943EF581447C9E856137F38D1983B4B01ABEBC9812137B7CB8ACA06E98278`
  - `DDrawCompat-SoulbringeVCnoeax.ini` -> SHA-256 `981C01980D160D19B74D0E76C1526562DD616919C6EF66D78508BB5530DDF4F6`
  - `data\soul.opt` -> SHA-256 `0590571D422949AF611E80B8FD30ADBED5565262E750CADB32E2F9638DCA5D1C`. Content is unchanged. The game touched the timestamp.
- Save files `save-1\s_main.sav` (`61B70AE23D213456250B15136E5DD5CE48E44C823675F0B85B8CE3B4DD777CF6`), `s_ai.sav` (`6CC4EF36483A6DF736B4D5203065C5C2BE13D0239F56CDF972BCEE499934576B`), and `s_script.sav` (`8AD146F5319A6A2320317D914C46B5BE993C2CD9F50AFB88C73A3142ADC7BC98`) are unchanged.
- Removed the temporary copies from `save-2` and `save0` through `save6`.
- Removed `data\save\save.dat`, which the test created. The install did not have this file before the test. The template `data\save.dat` stayed unchanged (`0DE242D40923A102387184AF121A39EAA245DC6A14E1002D196ED24771C02E35`).
- DDrawCompat rewrote its runtime logs in the game root. They are diagnostics only.
- No code or other docs were changed.
