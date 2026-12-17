# Running the original Soulbringer install on modern Windows

Phase 0 research note, 2026-12-17. This note covers a read-only inspection of
`E:\SteamLibrary\steamapps\common\Soulbringer` and public sources. This research
changed no file in the install and made no commit.

## 1. Summary

- The install carries GOG's 2012 compatibility patch: `patch.dll` plus GOG-edited
  `SoulbringeVCnoeax.exe`, `D3d6Lib.dll` and `D3d7Lib.dll`. Section 3 gives the
  evidence.
- The install had no DDrawCompat at the start of this inspection. There was no
  `ddraw.dll` in the install tree.
- `lgpl-2.1.txt` is the plain GNU LGPL 2.1 text. It is not a DDrawCompat file,
  because DDrawCompat uses the BSD Zero Clause License (v0.3.0 and later).
  The component that the file covers is not identified.
- DDrawCompat lives at `github.com/narzoul/DDrawCompat`. The link in
  `START_HERE.md` (`github.com/juliand66575/DDrawCompat`) returns HTTP 404.
- Recommended first test: put DDrawCompat v0.7.2 `ddraw.dll` in the game folder,
  keep `patch.dll`, and start the game. GOG's `patch.dll` imports `DDRAW.dll`.
  It therefore forwards DirectDraw calls to the local DDrawCompat DLL.
  Section 6 gives the steps.
- Do not use `Launch Soulbringer.lnk` on this machine. The link points to
  `C:\Program Files (x86)\Blue Moon Red Owl\Soulbringer\Soulbringer.exe`.
  That path does not exist here.

## 2. Machine and install

| Item | Observed value | Source |
| --- | --- | --- |
| OS | Windows 10 Pro, 10.0.19045.6466, 64-bit | CIM and DDrawCompat log |
| CPU | Intel Core i7-4930K, 6 cores, 12 threads | CIM |
| GPU | NVIDIA GeForce GTX 1660 SUPER | CIM and DDrawCompat log |
| GPU driver | 32.0.16.1742 (`nvldumd.dll` in DriverStore) | DDrawCompat log |
| Displays | Primary `\\.\DISPLAY2` at 2560x1440. Second `\\.\DISPLAY1` at 800x600 | .NET `Screen` and DDrawCompat log |
| Desktop mode at game start | 2560x1440, 32 bpp, 59 Hz | DDrawCompat log |
| Steam app | AppID 283310, `appmanifest_283310.acf`, buildid 199032 | Steam library |
| Uninstall entry | Steam entry for AppID 283310, publisher "Infogames Europe SA" | Registry |
| GOG markers | `unins000.ini` holds `[GOGSOULBRINGER]`, plus 2012 `patch.dll` and `lgpl-2.1.txt` | Install files |

This is a Steam install of the GOG build. The app manifest and the uninstall
entry belong to Steam AppID 283310. The files themselves carry GOG's installer
closure: `unins000.exe`, `unins000.dat`, `unins000.ini` (`[GOGSOULBRINGER]`),
GOG's 2012 `patch.dll`, and `lgpl-2.1.txt`. The `soulbringer-modern` README
states that GOG and Steam ship the same build. Confidence: medium-high. The
conclusion comes from package contents, not from a GOG installer log.

Multi-monitor setup matters here. The launcher and `patch.dll` enumerate display
devices per monitor. `soulbringer-modern/docs/KNOWN_CRASHES.md` section 6 records
a start failure when the selected DX7 entry belongs to a non-primary monitor.
This machine has a second 800x600 display. Select the DX7 entry for the primary
2560x1440 display.

### 2.1 State changes seen during this research (snapshot at 10:08)

At the start of the inspection (about 09:53), the install root held 17 files and
three folders (`data`, `levels`, `mcap`), and no `ddraw.dll`. The following changes appeared while this research ran. Another
session made them. This research only read the results.

| Time | Change |
| --- | --- |
| 09:59:09 | A launcher run created `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`. |
| 09:59–10:00 | `ddraw.dll` (3,653,632 bytes, DDrawCompat v0.7.2) appeared in the install root. |
| 10:00:07 | `SoulbringeVCnoeax.exe` started. `DDrawCompat-SoulbringeVCnoeax.log` appeared. |
| 10:01:24 | `Soulbringer.exe` (launcher) started. `DDrawCompat-Soulbringer.log` appeared at 0 bytes. |
| 10:01:27 | `SoulbringeVCnoeax.exe` started again. The launcher wrote `LauncherConfig.ini` with all values at 0. |
| 10:02 | The Application log held no `Application Error` event for any Soulbringer module. |
| 10:04–10:05 | Another launcher run wrote `DDrawCompat-Soulbringer.log` (10,686 bytes) and `LauncherConfig.ini`. A session added `DDrawCompat-SoulbringeVCnoeax.ini` with `FullscreenMode = exclusive` and `LogLevel = debug`. |
| 10:05:48 | `SoulbringeVCnoeax.exe` started again. Its debug log was 4.2 MB at 10:07 and still active at 10:08. |

The installed `ddraw.dll` in the root is byte-identical to the `ddraw.dll` from
the official DDrawCompat v0.7.2 zip (SHA-256
`94895CF6EDE8FD0F74EE1447FDC08B7044A9C65A1A25A49A4DF893A0370975A3`).

## 3. File roles

### `Soulbringer.exe` - launcher (original 2000 dialog)

- Size 200,704 bytes. PE timestamp 2000-04-25 19:36:26. SHA-256
  `B21CD0B11F4EC54BB5DB61D8FA59BA42E0F21A2515E44772B877302B577B71FA`.
- MFC42 Windows dialog application. Its version resource names it
  `NewHWDialog Application`. It is the original hardware and video setup dialog.
- Imports only `MFC42.DLL`, `MSVCRT.dll`, `KERNEL32.dll`, `USER32.dll`,
  `ADVAPI32.dll`, `SHELL32.dll`, `COMCTL32.dll`. It does not import
  `PATCH.DLL` or `DDRAW.DLL`.
- Strings indicate what it does: it reads `lang.dat` and `devopt.ini`, checks CPU
  features (`wineax`, and similar), enumerates Stealth II renderers (`Sft8Lib`,
  `D3d6Lib`, `D3d7Lib`, `OglLib` and others), picks `SoulbringeVCNoEax.exe` or
  `SoulbringeVC.exe`, and reads `Software\Infogrames\Soulbringer\1.0`.
- With GOG's patch active, its settings land in
  `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` as
  `[Launcher] Device=`, `GraphicsMode=`, `TexelCenter=`, `EAX=`, `SpinCD=`.
  This research observed the file after a launcher run.
- Confidence: high for the format facts and strings. Medium for the write
  redirect mechanism, which comes from third-party notes and the observed file.

### `SoulbringeVCnoeax.exe` - normal game executable (GOG-patched)

- Size 3,293,184 bytes. PE timestamp 2000-04-20 16:20:30. SHA-256
  `4816EE96B7077B5F4AD2F1BB43CC60A95D073BBF02AEF7BE09F241AE0CC5C304`.
- This is the non-EAX game executable. Its import table names `PATCH.DLL`
  (`DirectDrawEnumerateA`, `DirectDrawCreate`) and `DINPUT.DLL`
  (`DirectInputCreateA`). It also imports `DSOUND.DLL`, `GDI32.dll`,
  `KERNEL32.dll`, `USER32.dll`, `WINMM.dll` and `OLE32.dll`. It does not
  import `DDRAW.DLL` or `EAX.DLL`. GOG edited the import table so that
  DirectDraw entry points come from `patch.dll` instead of `DDRAW.DLL`.
- The launcher starts this file when EAX is off. DDrawCompat logs also indicate that
  this file loads `DDRAW.dll` from the game folder and reaches `IDirect3D7`
  device enumeration.
- Confidence: high.

### `SoulbringeVC.exe` - EAX game executable

- Size 3,293,184 bytes. PE timestamp 2000-04-20 16:04:39. SHA-256
  `57C2D217D51AE21D4F267A96B6D0D872A21081024A5FE8332383D4DD264C75E9`.
- Imports `DDRAW.DLL` (`DirectDrawCreate`, `DirectDrawEnumerateA`),
  `DINPUT.DLL`, `DSOUND.DLL`, `GDI32.dll`, `KERNEL32.dll`, `USER32.dll`,
  `WINMM.dll` and `OLE32.dll`. It skips `patch.dll`.
- It also has a static import from `EAX.DLL`: `EAXDirectSoundCreate`. No
  `EAX.DLL` is present in the install. The Windows loader therefore cannot
  start this executable as installed. This is the EAX-enabled game executable.
  `soulbringer-modern` and GOG forum posts describe it as broken on this build.
- Recommendation: do not use it for Phase 0. Confidence: high. The static
  `EAX.DLL` import and the absent DLL cause the loader failure directly.

### `patch.dll` - GOG's 2012 compatibility patch

- Size 113,664 bytes. PE timestamp 2012-03-05 10:29:38. Linker 9.0 (Visual
  Studio 2008). SHA-256
  `61CF780E4DB26E54F64D7113743075482E742536AB8D9FDFB39CA19F3D81FF22`.
  The file has no Authenticode signature. The export directory carries the name
  `SoulBringer.dll`.
- Exports:

  | Ordinal | Name | Note |
  | --- | --- | --- |
  | 1 | `DirectDrawCreat6` | Spelling as in the binary (typo for Create) |
  | 2 | `DirectDrawCreate` | Used by `SoulbringeVCnoeax.exe` |
  | 3 | `DirectDrawCreateEx` | Used by `D3d6Lib.dll` and `D3d7Lib.dll` |
  | 4 | `DirectDrawEnumerateA` | |
  | 5 | `DirectDrawEnumerateExA` | |
  | 6 | `SetupDefaultOptions` | |

- Imports: `KERNEL32.dll` (`SetProcessAffinityMask`, `CreateProcessA`,
  `CreateFileW`, `GetPrivateProfileStringW` and others), `USER32.dll`
  (`CreateWindowExA`, `ShowWindow`, `EnumDisplayMonitors`), `DDRAW.dll`
  (`DirectDrawCreate`, `DirectDrawCreateEx`, `DirectDrawEnumerateExA`),
  `WINMM.dll` (`timeGetTime`), `SHELL32.dll` (`SHGetFolderPathW`), and
  `DINPUT.dll` (`DirectInputCreateA`).
- Strings include `[Launcher]`, `Device=%d`, `GraphicsMode=%d`,
  `TexelCenter=%d`, `EAX=%d`, `SpinCD=%d`, `Soulbringer: Build WIP 2000.`,
  `..\SoulbringeVCnoeax.exe`, `intro.bik`, `logo.bmp`, `binkw32.dll`, and
  `data\ai.dll`.
- Role, from these facts and the `soulbringer-modern` reverse-engineering note:
  GOG's compatibility layer. It wraps DirectDraw for the game and forwards to
  the `ddraw.dll` in the game folder. It pins the process to one CPU core. It
  can cap frames at 16 ms (62.5 FPS) with `[Video] FrameLength`. It reads
  `%APPDATA%\GOG\SoulBringer\Config.ini`. It installs pathfinding hooks in
  `data\ai.dll` (`[Misc] SkipAiFix`, default on) and has an optional AI crash
  catcher (`[Misc] SkipAiFix2`, default off). It writes the launcher settings.
- Confidence: high for imports, exports, strings and date. Medium for the
  runtime behavior, which comes from the third-party disassembly note
  `soulbringer-modern/docs/GOG_PATCH_DLL.md`.

### `BINKW32.DLL` - Bink Video runtime

- Size 199,680 bytes. PE timestamp 2000-01-05 06:38:15. Version resource 1.0c,
  product "Bink". SHA-256
  `44B22E37EA4DE14C1E3E1102A504785BF489704D9AA38A26A31BFAB58AABAFDD`.
- This is the Bink Video 1.0c runtime used for `data\intro.bik` (23,774,996
  bytes, the intro cinematic). Imports only `KERNEL32.dll`, `USER32.dll`,
  `WINMM.dll`, `GDI32.dll`.
- It is byte-identical to `data\BINKW32.DLL_org`. The install keeps that copy
  as a backup. `data\bink32.dll` is a different file (167,936 bytes).
- `soulbringer-modern/docs/GOG_PATCH_DLL.md` notes that GOG replaced the
  original Bink DLL and kept `BINKW32.DLL_org`. The role as the Bink runtime is
  high confidence. The exact patch logic in the root copy is not examined.
  Its hash equals `_org`, so the modification is not visible in a simple hash
  comparison and may instead be a header or load-path change. Treat that point
  as unconfirmed.

### Renderer DLLs

- `D3d7Lib.dll` (root, 151,552 bytes, PE timestamp 2000-04-13 16:41:25,
  SHA-256 `A76CDFB79A4A238D117AB599F8B6834E187B19617986192EE660DE2B4A87152B`)
  is the Stealth II Direct3D 7 renderer. It imports `PATCH.dll`
  (`DirectDrawEnumerateExA`, `DirectDrawCreateEx`), `KERNEL32.dll` and
  `USER32.dll`. `data\Stealth\Render\D3d7Lib.dll` has the same hash.
- `data\Stealth\Render\D3d6Lib.dll` (155,648 bytes, PE timestamp 2000-04-13
  16:39:41) is the Direct3D 6 renderer. It imports `PATCH.dll`
  (`DirectDrawCreat6`, `DirectDrawEnumerateA`), `KERNEL32.dll` and
  `USER32.dll`. This is further evidence of GOG's import-table edit.
- `data\Stealth\Render\sft8lib.dll` (110,592 bytes, PE timestamp 2000-03-14
  21:07:41) is the 8-bit software renderer. It imports `DDRAW.dll`
  (`DirectDrawEnumerateExA`, `DirectDrawCreateEx`) directly.
- `data\ai.dll` (581,632 bytes, SHA-256 prefix `39CA26B8275F37A9`)
  is the AI module loaded by `patch.dll`.
- Source for the Direct3D 6/7 and software roles: file names, imports, and
  `soulbringer-modern/docs/KNOWN_CRASHES.md` ("DX7 renderer ... beta 0.9",
  "DX6 renderer ... 1.0 Final", software renderer). Confidence: high.

### `lgpl-2.1.txt` and installer files

- `lgpl-2.1.txt` (26,530 bytes) is the unmodified GNU Lesser General Public
  License Version 2.1 text. It carries no project name.
- No bundled DLL or EXE in the install names an LGPL library in its imports or
  exports. The covered component is unknown. It is not DDrawCompat, which is
  BSD Zero Clause since v0.3.0 and Microsoft Research Shared Source earlier.
- Other installer files: `unins000.exe`, `unins000.dat`, `unins000.ini`
  (GOG/Inno Setup uninstaller data), `itdownload.dll`, `GameuxInstallHelper.dll`,
  `SBLang.exe` (language selector), `manual.pdf`, `gfw_high.ico`,
  `Launch Soulbringer.lnk` (stale target), `flags.dat` (game option flags such
  as `BPP=8`, `AI_ON=1`, `MUSIC=1`). None of these is a graphics wrapper.

## 4. Does the install include DDrawCompat or a GOG patch?

- GOG compatibility patch: yes. `patch.dll` plus the GOG import edit in
  `SoulbringeVCnoeax.exe`, `D3d6Lib.dll` and `D3d7Lib.dll`. Confidence: high.
- DDrawCompat: no at baseline. A full-tree search for wrapper names
  (`ddraw`, `dxvk`, `dgvoodoo`, `cnc`, `wrapper`) found none. Confidence: high.
  Other wrappers (`dgVoodoo`, `DXWrapper`) are also absent at baseline.
- The GOG patch is not a substitute for a DirectDraw wrapper. It still calls
  the system `DDRAW.dll` or a local `ddraw.dll`. On this machine, the game
  process loaded the local `ddraw.dll` (DDrawCompat) during the 10:00 and 10:01
  test runs.

## 5. Where to get the components

| Component | Source | Asset and size | Notes |
| --- | --- | --- | --- |
| DDrawCompat | `https://github.com/narzoul/DDrawCompat` | `https://github.com/narzoul/DDrawCompat/releases/tag/v0.7.2` -> `DDrawCompat-v0.7.2.zip` (1,080,531 bytes, SHA-256 `A932A4DCB2100552B6918FD4A3CC7DE138BB97448BBCA2A7051954993A397B39`) | Zip holds one file, `ddraw.dll`. GitHub marks v0.7.2 as a prerelease (published 2026-10-14). v0.7.1 (2026-01-25) is the earlier release. |
| UCyborg Better DirectX Compatibility Patch | PCGamingWiki community file 844: `https://community.pcgamingwiki.com/files/file/844-soulbringer-better-directx-compatibility-patch/` | Link `?do=download` on that page (about 2.21 MB). PCGW login and the usual `pcgw` archive password may apply. | Also linked from GOG forum thread (UCyborg post) and VOGONS thread 52121. VOGONS attachment: `https://www.vogons.org/download/file.php?id=30957` returns HTTP 200 with `SoulbringerDXCompatPatch.zip` (2,319,449 bytes). Contents were not inspected here. |
| GOG 2012 patch | Not sold or offered as a separate download | Already in this install | `patch.dll`, `SoulbringeVCnoeax.exe`, `D3d6Lib.dll`, `D3d7Lib.dll`, `binkw32.dll`. Runtime options go in `%APPDATA%\GOG\SoulBringer\Config.ini`. |
| Soulbringer Steam startup fix | PCGamingWiki community file 711: `https://community.pcgamingwiki.com/files/file/711-soulbringer-steam-startup-fix/` | About 1.62 kB | Adds single-processor affinity to the launcher. `patch.dll` already calls `SetProcessAffinityMask`, so this is probably redundant here. |
| Widescreen/fix mod (alternative) | `https://github.com/Exo-MDR-CD2000/soulbringer-modern` | `SoulbringerModern-0.2.7.zip` (5,721,243 bytes) | Bundles DXWrapper, DSOAL and a replacement `D3d7Lib.dll`. It changes how the game looks and runs. Do not use it for baseline reference captures. Useful as a fallback or comparison. |

Notes on DDrawCompat:

- `START_HERE.md` gives `https://github.com/juliand66575/DDrawCompat`. The GitHub
  API returns 404 for that repository. The owner is `narzoul`.
- Install: copy `ddraw.dll` next to the main executable. Here that is the game
  root, next to `SoulbringeVCnoeax.exe` (and `SoulbringeVC.exe`).
- License: BSD Zero Clause for source and for releases from v0.3.0 on.
- Requirements: Windows Vista or later, SSE2 CPU, Shader Model 3 GPU. This
  machine meets them.
- The wrapper writes `DDrawCompat-<exe>.log` next to the executable. For this
  game the names are `DDrawCompat-SoulbringeVCnoeax.log` and, for the launcher
  probe, `DDrawCompat-Soulbringer.log`.
- Optional settings live in `DDrawCompat.ini` files. Load order: global
  `%PROGRAMDATA%\DDrawCompat`, user `%LOCALAPPDATA%\DDrawCompat`, directory
  `<exe dir>`, process `DDrawCompat-<exe>.ini`, overlay
  `DDrawCompatOverlay-<exe>.ini`. Defaults: `FullscreenMode=borderless`,
  `LogLevel=info`, `CpuAffinity=1`, `SupportedResolutions` includes native,
  640x480, 800x600, 1024x768.

Notes on UCyborg's patch:

- UCyborg built it from a later retail build (2000-04-27 executables per
  `soulbringer-modern/docs/KNOWN_CRASHES.md`). Its executables and renderers do
  not mention `patch.dll`, so GOG's hooks do not run when you use it.
- The PCGW instructions overwrite executables and renderer DLLs, apply `.reg`
  files (`Disable_Soulbringer_Compat_Fixes.reg`, `Soulbringer_Palette_Fix_x86.reg`
  or `_x64.reg`), and may set compatibility flags (8-bit reduced color mode,
  registry fixes). Those are system-level changes.
- The author tested the archive against the retail version. It may work with
  GOG/Steam data. This research did not test that case. Treat it as a
  fallback on a separate copy. Do not apply it to the original install.

## 6. Recipe to reach the main menu

This recipe keeps the original install intact by using a working copy. A second
variant at the end describes the shorter path for the original install.

### 6.1 Make a working copy

```powershell
$src  = 'E:\SteamLibrary\steamapps\common\Soulbringer'
$work = 'C:\Users\Lemis\AppData\Local\Temp\opencode\soulbringer-orig'
robocopy $src $work /E /COPY:DAT /DCOPY:DAT /R:1 /W:1
if ($LASTEXITCODE -ge 8) { throw "robocopy failed: $LASTEXITCODE" }
```

The install is about 1.3 GB. `robocopy` exit codes 1, 2 and 3 mean success.
Alternatively, use any folder outside the repository. Do not put the working
copy under `C:\Program Files`.

### 6.2 Add DDrawCompat to the working copy

```powershell
$zip = "$env:TEMP\DDrawCompat-v0.7.2.zip"
Invoke-WebRequest -Uri 'https://github.com/narzoul/DDrawCompat/releases/download/v0.7.2/DDrawCompat-v0.7.2.zip' -OutFile $zip
(Get-FileHash $zip -Algorithm SHA256).Hash
# expect A932A4DCB2100552B6918FD4A3CC7DE138BB97448BBCA2A7051954993A397B39

Expand-Archive $zip -DestinationPath "$env:TEMP\ddrawcompat-0.7.2" -Force
(Get-FileHash "$env:TEMP\ddrawcompat-0.7.2\ddraw.dll" -Algorithm SHA256).Hash
# expect 94895CF6EDE8FD0F74EE1447FDC08B7044A9C65A1A25A49A4DF893A0370975A3

Copy-Item "$env:TEMP\ddrawcompat-0.7.2\ddraw.dll" "$work\ddraw.dll"
```

Keep `patch.dll` in place. Do not delete the renderer DLLs. Those steps belong
to UCyborg's patch, not to this route.

Shorter path for the original install: copy the checked `ddraw.dll` into
`E:\SteamLibrary\steamapps\common\Soulbringer`, keep `patch.dll`, and start the
launcher. That is the state another session reached at 10:00. Section 7.2 lists
the files to delete for rollback.

### 6.3 Configure the launcher

1. Start `"$work\Soulbringer.exe"`. Do not start the `.lnk` file.
2. Open the video settings ("Video").
3. Select the DirectX 7 entry for the primary 2560x1440 monitor. On this
   machine there is also an 800x600 second display. A DX7 entry for that
   display can make the game exit at start.
4. Select a 4:3 mode such as 1024x768, 800x600 or 640x480.
5. Open the advanced settings ("Advanced") and clear EAX. The EAX executable
   skips `patch.dll` and needs `EAX.DLL`, which the install does not ship.
6. Accept the settings and start the game (Play or OK). The launcher starts
   `SoulbringeVCnoeax.exe`.

The exact dialog labels are from the 2000 hardware dialog and the PCGamingWiki
screenshots. Wording may differ slightly. The settings written to
`%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` give the result.

### 6.4 Start and wait

The game plays `data\intro.bik` with Bink, then the main menu appears. Wait for
the videos to finish. Section 8 lists the checks that prove the main menu is
on screen.

### 6.5 Optional settings

`patch.dll` reads its options from `%APPDATA%\GOG\SoulBringer\Config.ini`. The
file is optional and never appears on its own. Example for a faster startup
and the fixed ferryman path:

```ini
[Misc]
SkipIntro=1
SkipAiFix=2
```

- `SkipIntro=1` skips the intro videos. Use it when you only need the menu.
- `SkipAiFix=2` disables GOG's pathfinding hooks in `ai.dll`. It fixes the
  ferryman Allis path at the start of the game. It also changes stock behavior.
  Leave the file absent when you capture baseline GOG behavior.
- `SkipAiFix2=1` turns on GOG's AI crash catcher. The catcher swallows access
  violations in the AI update and beeps once per catch. It is off by default.
- `[Video] FrameLength=16` is the default cap (62.5 FPS). It applies only when
  `patch.dll` wraps DirectDraw. The game runs too fast above 60 FPS. If pacing
  is wrong under DDrawCompat, add `FpsLimiter=flipstart(60)` to a DDrawCompat
  `.ini` file or use DXWrapper's FPS cap.
- Confidence for these keys: medium. They come from the third-party
  `GOG_PATCH_DLL.md` note. This research observed only the launcher file write
  directly.

DDrawCompat options go in `DDrawCompat.ini` in the working copy. Start with
defaults. Set `LogLevel=debug` only for diagnosis, because debug logs are large.
`FullscreenMode=borderless` is already the default and avoids exclusive
fullscreen alt-tab crashes.

### 6.6 If the game does not reach the menu

Check these in order. Change one thing at a time.

1. Check that the process is `SoulbringeVCnoeax.exe`. A window titled
   `Soulbringer` belongs to the launcher, not the game.
2. Read `DDrawCompat-SoulbringeVCnoeax.log`. A missing file or a missing
   "DDrawCompat loaded successfully" line means the DLL was not loaded.
3. Read the last lines of the log for the DirectDraw and Direct3D calls around
   the failure.
4. Change the selected video mode in the launcher. Select a DX7 entry for the
   primary monitor, or try a different 4:3 resolution.
5. Create a DDrawCompat `.ini` with `LogLevel=debug` and repeat the start.
6. As a fallback on a fresh copy, test UCyborg's patch or DXWrapper with a
   single-core affinity. Do not mix two wrappers in one folder.

DDrawCompat and other hooks or overlays are not supported together according to
its README. Do not combine DDrawCompat with dgVoodoo2, DXWrapper or screen
recorders that hook DirectDraw.

## 7. Rollback and restoration

### 7.1 Working copy

Stop the game and launcher processes. Delete the working copy folder. Delete
`%APPDATA%\GOG\SoulBringer` if you want to reset launcher settings. The original
install remains untouched.

### 7.2 Original install (snapshot at 10:08)

Another session has already added DDrawCompat to the original install. To
return the install to its depot state:

1. Close the game and the launcher.
2. Delete these runtime additions from the install root:
   - `ddraw.dll`
   - `DDrawCompat-SoulbringeVCnoeax.log`
   - `DDrawCompat-Soulbringer.log`
   - any `DDrawCompat*.ini` that you added
3. Delete `%APPDATA%\GOG\SoulBringer` (launcher settings and optional config).
   This folder did not exist before the test runs.
4. Check the save slots in `data\save\`. They hold no new files from these
   short starts as of 10:02. If the game wrote a new save, delete only the new
   files.
5. Check the hashes in section 7.3. No file in the install root changed except
   the additions above. No `HKCU\Software\Infogrames` key exists.
6. Optional: in Steam, open the game's properties and use the installed-files
   integrity check for AppID 283310. Steam restores depot files but does not
   delete files that you added. Delete added files yourself.

Do not run `unins000.exe` for rollback. That deletes the game. Do not apply
UCyborg's registry fixes to the original install. They change Windows
compatibility settings for the executables.

### 7.3 Baseline hashes to check

| File | SHA-256 |
| --- | --- |
| `Soulbringer.exe` | `B21CD0B11F4EC54BB5DB61D8FA59BA42E0F21A2515E44772B877302B577B71FA` |
| `SoulbringeVC.exe` | `57C2D217D51AE21D4F267A96B6D0D872A21081024A5FE8332383D4DD264C75E9` |
| `SoulbringeVCnoeax.exe` | `4816EE96B7077B5F4AD2F1BB43CC60A95D073BBF02AEF7BE09F241AE0CC5C304` |
| `patch.dll` | `61CF780E4DB26E54F64D7113743075482E742536AB8D9FDFB39CA19F3D81FF22` |
| `BINKW32.DLL` | `44B22E37EA4DE14C1E3E1102A504785BF489704D9AA38A26A31BFAB58AABAFDD` |
| `D3d7Lib.dll` (root and `data\Stealth\Render`) | `A76CDFB79A4A238D117AB599F8B6834E187B19617986192EE660DE2B4A87152B` |

## 8. How to check that the game reached the main menu on this machine

The main menu is a rendered game screen. It belongs to `SoulbringeVCnoeax.exe`.
The launcher is a separate window titled `Soulbringer`. Use all of the checks
below. No single one is proof by itself.

### 8.1 Process and window

```powershell
Get-Process -Name Soulbringer,SoulbringeVCnoeax -ErrorAction SilentlyContinue |
  Select-Object ProcessName, Id, StartTime, Responding, MainWindowTitle
```

Expected for a running game:

- `SoulbringeVCnoeax` is present and `Responding` is `True`.
- `MainWindowTitle` is `Soulbringer: Build WIP 2000.`.
- The process lives past the startup phase. The 10:00 and 10:01 runs were still
  alive more than one minute after start.

The program sets the window title at window creation. It does not prove that the
menu is visible. Continue with the log and image checks.

### 8.2 DDrawCompat log

```powershell
$log = 'E:\SteamLibrary\steamapps\common\Soulbringer\DDrawCompat-SoulbringeVCnoeax.log'
Select-String -Path $log -Pattern 'DDrawCompat loaded successfully|Direct3D7|D3DDDIFMT_P8, primary'
```

Lines seen in the 10:00 and 10:01 runs:

```
DDrawCompat loaded successfully
Using feature: enumerating hardware depth formats via IDirect3D7
Using resource format: D3DDDIFMT_P8, primary, anymem -> vidmem
```

- The first line proves that the wrapper loaded in the game process.
- The Direct3D 7 line proves that the renderer is enumerating D3D7 formats.
- The last line proves that the renderer created its P8 primary resource.
- In the 10:01 run these lines had timestamps 10:01:27.998, 10:01:31.036 and
  10:01:31.195.
- A log that stops at "Installing display mode hooks" or has no Direct3D lines
  points to an early failure.

The game rewrites this file on each start. The launcher probe creates a separate
`DDrawCompat-Soulbringer.log` (0 bytes in the 10:01 run, 10,686 bytes in the
10:04 run).

### 8.3 Launcher settings file

```powershell
Get-Content "$env:APPDATA\GOG\SoulBringer\LauncherConfig.ini"
```

The launcher wrote this file during the 09:59 and 10:01 runs:

```ini
[Launcher]
Device=0
GraphicsMode=0
TexelCenter=0
EAX=0
SpinCD=0
```

These values are integers that identify the selected driver entry and mode.
These launcher runs on this machine wrote zeros for all five values. A manual
video selection in the dialog should change `Device` or `GraphicsMode`. This
file does not prove that the menu is on screen. It records which device and
mode the game will use.

### 8.4 Screen capture

Bring the game window to the front first. In this research, a desktop capture
at 10:01 captured the primary desktop and did not contain the game. A capture
of the 800x600 second display contained only a File Explorer window.

```powershell
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$b   = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
$bmp = New-Object System.Drawing.Bitmap $b.Width, $b.Height
$g   = [System.Drawing.Graphics]::FromImage($bmp)
$g.CopyFromScreen($b.Location, [System.Drawing.Point]::Empty, $b.Size)
$g.Dispose()
$bmp.Save("$env:TEMP\soulbringer-menu.png", [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
```

Check the PNG for the game's title screen and menu entries. Also capture the
second display if the window lands there:

```powershell
[System.Windows.Forms.Screen]::AllScreens | ForEach-Object { $_.DeviceName + ' ' + $_.Bounds }
```

If the window stays hidden behind other windows, check the window rectangle
with `GetWindowRect` on `MainWindowHandle`. Use Alt+Tab or the taskbar to bring
it forward. Close other windows or pause the capture if they cover it.

### 8.5 Crash records

```powershell
Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='Application Error'} -MaxEvents 30 |
  Where-Object { $_.Message -match 'Soulbring' } |
  Select-Object TimeCreated, Message
```

Expect no event after the start time. At 10:02, the Application log held no
Soulbringer crash event from these runs. A new event usually names a module
(`ai.dll`, `patch.dll`, `ddraw.dll`, `nvldumd.dll`) and an exception code.

### 8.6 Status at 10:08

- The launcher runs and writes `LauncherConfig.ini`.
- `SoulbringeVCnoeax.exe` starts under DDrawCompat v0.7.2 and reaches Direct3D 7
  resource creation. Its window exists and the process responds. Runs started
  at 10:00, 10:01 and 10:05 and stayed active for several minutes.
- A later test added `DDrawCompat-SoulbringeVCnoeax.ini` with
  `FullscreenMode = exclusive` and `LogLevel = debug`. That run was still alive
  at 10:08 with the debug log growing. Debug logging is for diagnosis only.
- The main-menu image itself was not seen by this research. The game window
  was not in front during the desktop captures at 10:01. Visual confirmation of
  the menu is the one remaining check for Phase 0.

## 9. Confidence and open items

| Item | Confidence | Basis |
| --- | --- | --- |
| File identities, sizes, dates, imports and exports | High | Direct PE inspection with `llvm-objdump` and hashes |
| Install is a Steam package of the GOG build | Medium-high | Steam manifest, GOG uninstaller markers, GOG patch, public notes |
| GOG compatibility patch is present | High | `patch.dll` exports and imports, GOG-edited exe imports |
| DDrawCompat was absent at baseline | High | Full-tree file search and baseline listing |
| `lgpl-2.1.txt` is not from DDrawCompat | High | File is the plain LGPL 2.1 text. DDrawCompat uses BSD-0-Clause. |
| Which component `lgpl-2.1.txt` covers | Unknown | Bundled binaries do not name an LGPL library |
| DDrawCompat URL in `START_HERE.md` is dead | High | GitHub API returns 404 |
| DDrawCompat v0.7.2 zip and DLL hashes | High | Downloaded and hashed |
| `patch.dll` behavior and `Config.ini` keys | Medium | Third-party disassembly note plus observed files |
| The launcher writes `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini` | High | Observed file creation and contents |
| DX7 entry for the primary monitor on this machine | Medium | Third-party notes record the multi-monitor issue. This research did not test the exact entry index. |
| UCyborg patch works with this Steam/GOG data set | Low, untested | Retail-based patch. This research read only its public page. |
| DDrawCompat reaches the main menu on this machine | Medium | Log and window indicate a started game. Menu image not checked. |
| DDrawCompat is stable for a full playthrough | Low | `soulbringer-modern` reports `ai.dll` access violations at `+0x32B54` under DDrawCompat, including the stock game |

Open items:

1. View the game window and check the main menu. Save a reference image.
2. Note the `Device` and `GraphicsMode` values that select a DX7 4:3 mode on the
   primary monitor. Keep a copy of `LauncherConfig.ini` for repeat runs.
3. Decide whether reference captures need the stock opening (no `Config.ini`).
   GOG's hooks produce the wrong Allis path.
4. Treat DDrawCompat as a Phase 0 reference setup. For longer play sessions,
   test DXWrapper or `soulbringer-modern` separately.

## 10. Sources

All sources accessed 2026-12-17.

- Local repository plan: `E:\Code\OpenSoulbringer\START_HERE.md` (lines 30-31,
  43-48, 261-267).
- PCGamingWiki, Soulbringer: `https://www.pcgamingwiki.com/wiki/Soulbringer`
  (patches, config paths, Direct3D 6/7 support, Steam startup issue).
- PCGamingWiki Community file 844, Soulbringer Better DirectX Compatibility
  Patch: `https://community.pcgamingwiki.com/files/file/844-soulbringer-better-directx-compatibility-patch/`
  (UCyborg patch contents, installation and notes).
- PCGamingWiki Community file 711, Soulbringer Steam startup fix:
  `https://community.pcgamingwiki.com/files/file/711-soulbringer-steam-startup-fix/`
  (single-processor affinity fix).
- GOG forum, "New patch for better compatibility with modern systems":
  `https://www.gog.com/forum/soulbringer/new_patch_for_better_compatibility_with_modern_systems`,
  `https://www.gog.com/forum/soulbringer/new_patch_for_better_compatibility_with_modern_systems/page1`
  and `https://www.gog.com/forum/soulbringer/new_patch_for_better_compatibility_with_modern_systems/page2`
  (UCyborg's patch posts, GOG build issues, reports from Windows 10 users).
- VOGONS thread 52121, "Soulbringer Better DirectX Compatibility Patch":
  `https://www.vogons.org/viewtopic.php?t=52121` (summary and attachment
  `SoulbringerDXCompatPatch.zip`, link `https://www.vogons.org/download/file.php?id=30957`).
- DDrawCompat repository: `https://github.com/narzoul/DDrawCompat`.
- DDrawCompat v0.7.2 release:
  `https://github.com/narzoul/DDrawCompat/releases/tag/v0.7.2` and asset
  `https://github.com/narzoul/DDrawCompat/releases/download/v0.7.2/DDrawCompat-v0.7.2.zip`.
- DDrawCompat README:
  `https://raw.githubusercontent.com/narzoul/DDrawCompat/master/README.md`
  (install, log name, requirements, license).
- DDrawCompat wiki, Configuration:
  `https://github.com/narzoul/DDrawCompat/wiki/Configuration`
  (config file order, defaults).
- GitHub API release lists for `narzoul/DDrawCompat` and
  `Exo-MDR-CD2000/soulbringer-modern` (versions, assets, hashes).
- `soulbringer-modern` README:
  `https://raw.githubusercontent.com/Exo-MDR-CD2000/soulbringer-modern/HEAD/README.md`
  (same GOG/Steam build, DXWrapper, Smart App Control note, file hashes).
- `soulbringer-modern` GOG patch note:
  `https://raw.githubusercontent.com/Exo-MDR-CD2000/soulbringer-modern/main/docs/GOG_PATCH_DLL.md`
  (GOG patch loading, `Config.ini` keys, frame cap, CPU affinity).
- `soulbringer-modern` known crashes:
  `https://raw.githubusercontent.com/Exo-MDR-CD2000/soulbringer-modern/main/docs/KNOWN_CRASHES.md`
  (multi-monitor start failure, `ai.dll` crash under DDrawCompat, DX6/DX7
  renderer versions).
