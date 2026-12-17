# Game Installation Audit (Phase 0: P0.2 and P0.3)

Discovery only. Read-only inspection of the original installation. No game files were modified.

## Game root

- **Path:** `E:\SteamLibrary\steamapps\common\Soulbringer`
- **Total:** 14,765 files, 1,397,355,445 bytes
- **Top-level directories:** `data`, `levels`, `mcap`
- **Root files (17):** 15,611,969 bytes

Root entries:

| Item | Size | Notes |
|---|---:|---|
| `data\` | 919,543,829 B (recursive) | 4,402 files |
| `levels\` | 442,496,063 B (recursive) | 8,280 files, 65 level directories |
| `mcap\` | 19,703,584 B (recursive) | 2,066 files |
| `SoulbringeVC.exe` | 3,293,184 | Main game, EAX build |
| `SoulbringeVCnoeax.exe` | 3,293,184 | Main game, no-EAX build |
| `Soulbringer.exe` | 200,704 | Launcher / hardware dialog |
| `patch.dll` | 113,664 | GOG compatibility patch |
| `D3d7Lib.dll` | 151,552 | Duplicate of renderer DLL |
| `SBLang.exe` | 2,905,600 | Language utility |
| `BINKW32.DLL` | 199,680 | Bink Video 1.0c |
| `GameuxInstallHelper.dll` | 96,264 | Game Explorer helper |
| `itdownload.dll` | 205,312 | Legacy helper DLL |
| `unins000.exe` / `unins000.dat` / `unins000.ini` | 1,307,201 / 3,263,225 / 84 | GOG uninstaller set |
| `Launch Soulbringer.lnk` | 1,222 | Stale shortcut, see below |
| `manual.pdf` | 436,016 | Manual |
| `gfw_high.ico`, `lgpl-2.1.txt`, `flags.dat` | 118,392 / 26,530 / 155 | Icon, license, startup flags |

Provenance is mixed:

- Steam manifest `E:\SteamLibrary\steamapps\appmanifest_283310.acf` records appid `283310`, buildid `199032`, depot `283311`, language `english`, and `SizeOnDisk 1397355445`. The size matches the folder exactly.
- `unins000.ini` contains `[GOGSOULBRINGER]` and `[Setup] Game_0=GOGSOULBRINGER`. No `goggame-*.info`, Galaxy, or other GOG metadata files exist in the folder.
- File modification times fall in `2026-12-17 09:16` to `09:18`.

`Launch Soulbringer.lnk` has a stale target:

- Target: `C:\Program Files (x86)\Blue Moon Red Owl\Soulbringer\Soulbringer.exe`
- Working directory: `C:\Program Files (x86)\Blue Moon Red Owl\Soulbringer\`
- Icon: `%ProgramFiles(x86)%\Blue Moon Red Owl\Soulbringer\gfw_high.ico,0`
- That target directory does not exist. This shortcut came from an older GOG install.

## Key binaries

| Path (relative to root) | Size | Version / description | SHA256 prefix |
|---|---:|---|---|
| `SoulbringeVC.exe` | 3,293,184 | No version resource | `57C2D217D51AE21D` |
| `SoulbringeVCnoeax.exe` | 3,293,184 | No version resource | `4816EE96B7077B5F` |
| `Soulbringer.exe` | 200,704 | `1.0.0.1`, NewHWDialog MFC Application | `B21CD0B11F4EC54B` |
| `patch.dll` | 113,664 | No version resource | `61CF780E4DB26E54` |
| `D3d7Lib.dll` (root) | 151,552 | No version resource | `A76CDFB79A4A238D` |
| `data\Stealth\Render\D3d7Lib.dll` | 151,552 | Same SHA256 as root copy | `A76CDFB79A4A238D` |
| `data\Stealth\Render\D3d6Lib.dll` | 155,648 | No version resource | `094D20A03C9C5AD2` |
| `data\Stealth\Render\sft8lib.dll` | 110,592 | No version resource | `4861A88FB09BEB2B` |
| `data\Stealth\Render\Sft8Filt.FTB` | 327,680 | Filter data | n/a |
| `BINKW32.DLL` (root) | 199,680 | `1.0c`, Bink Video | `44B22E37EA4DE14C` |
| `data\BINKW32.DLL_org` | 199,680 | Original BINKW32, same hash as root copy | `44B22E37EA4DE14C` |
| `data\bink32.dll` | 167,936 | `1.8w`, Bink and Smacker | `92B5DEB43649577B` |
| `data\ai.dll` | 581,632 | No version resource | `39CA26B8275F37A9` |
| `data\base.dll` | 56,832 | No version resource | `86B2E55DDD12237E` |
| `data\3DNow.dll` / `pentium.dll` / `katmai.dll` | 58,368 / 59,392 / 65,024 | CPU support DLLs | n/a |
| `data\Dummy.dll` | 27,648 | Stub DLL | n/a |
| `data\AviPlay.dll` / `AviPlayer.dll` | 45,568 each | Same hash | `8473C8C6EC4C121B` |
| `data\HWDialog.exe` | 1,327,158 | No version resource | `BB8C9C4CB8102808` |
| `data\intro.exe` | 23,916,032 | `1.99d`, RAD Video Tools (Bink/Smacker) | `4A6CACB4BA169330` |
| `SBLang.exe` | 2,905,600 | No version resource | `E45023AAB8389239` |
| `unins000.exe` | 1,307,201 | `51.1052.0.0` | `7DDE246DB98F938E` |

String evidence:

- `Soulbringer.exe` references `hwdialog.uni`, `lang.dat`, `\SoulbringeVC.exe`, `\SoulbringeVCNoEax.exe`, registry key `Software\Infogrames\Soulbringer\1.0`, and renderer DLL names under `Stealth\Render\`.
- `SoulbringeVC.exe` imports `EAX.DLL` and `DDRAW.dll`. It references `Stealth\Render\D3d7Lib.dll`, `data\intro.bik`, `data\binkw32.dll`, `flags.dat`, `nwobj.dat`, and `ai.dll`.
- `SoulbringeVCnoeax.exe` imports `patch.dll` and does not reference `EAX.DLL` or `DDRAW.dll` directly.
- `patch.dll` imports `DDRAW.dll` and reads GOG config paths `\GOG\SoulBringer\Config.ini` and `\GOG\SoulBringer\LauncherConfig.ini`. Settings names include `Windowed`, `WindowWidth`, `WindowHeight`, `ScaleMode`, `SkipIntro`, `SkipAiFix`, `ReverseMouse`, and `BackgroundMouse`.
- `D3d7Lib.dll` identifies itself as "Stealth II: Type: Direct3D 7 Render Dll, Version 0.9 (Beta), Build 0".

## Data locations

`data` root:

- 935 direct files, 110,163,624 bytes.
- Recursive: 4,402 files, 919,543,829 bytes.

Key files:

| Item | Actual path | Size |
|---|---|---:|
| Object placement data | `data\nwobj.dat` | 34,113 |
| Main save | `data\save\save-1\s_main.sav` | 249,467 |
| AI save | `data\save\save-1\s_ai.sav` | 256,318 |
| Script save | `data\save\save-1\s_script.sav` | 112,050 |
| Language selector | `data\lang.dat` | 11 |
| Intro video | `data\intro.bik` | 23,774,996 |
| Startup flags | `flags.dat` (root, not `data`) | 155 |

Notes:

- `data\save` has 9 slots: `save-1`, `save-2`, `save0` through `save6`. Only `save-1` contains files. The other 8 slots are empty.
- `data\lang.dat` contains the text `english e` followed by CRLF.
- `data\lostdoors.dat` is 0 bytes. `data\script\mirespit.s` is 0 bytes.
- `levels` has 65 level directories. It contains 65 `.b16` files (one per level directory) and 58 `.map` files.
- `mcap` contains 2,066 motion capture files: 982 `.cc0`, 982 `.rft`, 56 `.txt`, 20 `.MPB`, 20 `.TRK`, 6 `.TY8`.

Scripts:

- All 69 `.s` files live only in `data\script`.
- `data\script` contains 106 files total: 69 `.s`, 36 `.ser`, and 1 `.scc`.
- Script names match level names plus shared scripts such as `chars.s`, `common.s`, `demo.s`, `doors.s`, `hexstns.s`, `macros.s`, `setup.s`, `shops.s`, `xp.s`, and `hcompass.s`.

Textures:

- Total `.b16`: 580 files, 194,388,161 bytes.
- Distribution: `data` root 135, `data\PCStage1` 5, `data\PCStage2` through `PCStage5` and `PCStage3B` 4 each (25 across the six stage folders), `data\ports` 131, `data\raw` 224, `levels` 65.

Audio and video:

- Total `.wav`: 2,380 files, 723,020,806 bytes, all under `data\wavs`.
- `data\wavs` direct: 593 files (70,146,002 bytes).
- `data\wavs\vo\english`: 1,265 files (445,712,266 bytes). The other five `vo` language folders exist but are empty.
- `data\wavs\screams`: 503 files across 37 creature directories, each split into `death`, `long`, and `short` subfolders.
- `data\wavs\music`: 19 files (180,205,746 bytes).
- `.bik`: 1 file only, `data\intro.bik` (23,774,996 bytes).
- `.bk`: 0 files.

Language data:

- `data\lang` contains 6 language folders and 131 files (8,592,378 bytes).
- `dutch`: 22 files, 1,676,714 B. `english`: 21 files, 976,429 B. `french`: 22 files, 1,599,303 B. `german`: 22 files, 1,726,112 B. `italian`: 22 files, 1,371,120 B. `spanish`: 22 files, 1,242,700 B.
- English files include `e_cinfo.*`, `e_credit.*`, `e_hwdialog.*`, `e_obj.*`, `e_objact.*`, `e_panel.*`, `e_qltext.*`, `e_Stage1.*`, `e_tnames.*`, and `english_wavs_stage1.uni`.
- Voice-over audio exists only for English. Other languages have text assets in `data\lang` but no `data\wavs\vo\<lang>` files.

## File counts

Counts by extension across the full install (top 20):

| Extension | Count | Bytes |
|---|---:|---:|
| `.ty7` | 3,871 | 36,202,006 |
| `.wav` | 2,380 | 723,020,806 |
| `.ob` | 1,742 | 2,630,908 |
| `.dat` | 1,306 | 14,023,803 |
| `.bin` | 1,085 | 244,955,999 |
| `.rft` | 982 | 4,837,016 |
| `.cc0` | 982 | 14,086,252 |
| `.col` | 891 | 204,963 |
| `.b16` | 580 | 194,388,161 |
| `.txt` | 87 | 53,336 |
| `.s` | 69 | 1,030,794 |
| `.scc` | 66 | 83,872 |
| `.uni` | 60 | 8,162,066 |
| `.hed` | 59 | 3,603 |
| `.spg` / `.rom` / `.spt` | 58 each | 1,502,244 / 3,801,088 / 1,511,520 |
| `.map` | 58 | 65,300,480 |
| `.tyy` | 58 | 10,335,930 |
| `.tyz` | 58 | 2,581,664 |
| `.ppu` | 54 | 417,528 |
| `.dll` | 17 | 2,292,232 |
| `.exe` | 7 | 36,243,063 |
| `.sav` | 3 | 617,835 |
| `.bik` | 1 | 23,774,996 |
| `.bk` | 0 | 0 |

Counts per key folder:

| Folder | Recursive files | Recursive bytes |
|---|---:|---:|
| `.` (root direct only) | 17 | 15,611,969 |
| `data` | 4,402 | 919,543,829 |
| `data\script` | 106 | 1,033,197 |
| `data\ports` | 262 | 25,755,648 |
| `data\raw` | 448 | 44,040,192 |
| `data\save` | 3 | 617,835 |
| `data\Stealth\Render` | 4 | 745,472 |
| `data\wavs` | 2,380 | 723,020,806 |
| `data\wavs\music` | 19 | 180,205,746 |
| `data\wavs\vo` | 1,265 | 445,712,266 |
| `data\wavs\screams` | 503 | 26,956,792 |
| `data\lang` | 131 | 8,592,378 |
| `data\PCStage1` | 23 | 1,102,646 |
| `data\PCStage2` | 22 | 898,593 |
| `data\PCStage3` | 22 | 892,827 |
| `data\PCStage3B` | 22 | 893,395 |
| `data\PCStage4` | 22 | 892,983 |
| `data\PCStage5` | 22 | 894,233 |
| `levels` | 8,280 | 442,496,063 |
| `mcap` | 2,066 | 19,703,584 |

Cross-check by area: `data` holds all 69 `.s`, 515 `.b16`, 2,380 `.wav`, 1 `.bik`, 75 `.ty7`, 962 `.bin`, and 128 `.ob`. `levels` holds 65 `.b16`, 3,796 `.ty7`, 123 `.bin`, 1,614 `.ob`, and 58 `.map`.

## Existing compatibility files

- No DDrawCompat files exist. None of `ddraw.dll`, `ddraw.ini`, `d3d9.dll`, `d3d8.dll`, `dxvk`, `d3d11.dll`, `dxgi.dll`, `dgVoodoo`, `wined3d`, `dinput` wrapper, or `dsound` wrapper files are present anywhere in the game directory.
- No Windows AppCompat layer entries reference `Soulbringer` or `Soulbringe`.
- The GOG `patch.dll` is present. It is not a generic compatibility wrapper. It is a GOG-specific patch that imports `DDRAW.dll` and reads GOG config settings.
- No GOG config files exist at `%APPDATA%\GOG\SoulBringer`, `%LOCALAPPDATA%\GOG\SoulBringer`, `%USERPROFILE%\GOG\SoulBringer`, or `C:\ProgramData\GOG\SoulBringer`.
- `data\BINKW32.DLL_org` is a byte-identical copy of the root `BINKW32.DLL`. `data\bink32.dll` is a different, newer Bink DLL.
- The root `D3d7Lib.dll` is byte-identical to `data\Stealth\Render\D3d7Lib.dll`.

## Launch hypothesis

1. The normal entry point is `Soulbringer.exe` (internally `NewHWDialog`, version 1.0.0.1). It is a small MFC hardware and video configuration dialog, not the game engine.
2. `Soulbringer.exe` reads `data\lang.dat`, shows the hardware dialog, and starts one of two game executables in its own directory:
   - `SoulbringeVC.exe` when EAX is enabled. This binary imports `EAX.DLL` and `DDRAW.dll` directly.
   - `SoulbringeVCnoeax.exe` when EAX is disabled. This binary imports `patch.dll`, which in turn wraps `DDRAW.dll`.
3. The main game process is `SoulbringeVC.exe` (or `SoulbringeVCnoeax.exe`). It loads `flags.dat` from the root, `data\nwobj.dat`, `data\script\*.s`, `data\Stealth\Render\D3d7Lib.dll`, `data\binkw32.dll`, and `data\ai.dll`.
4. `SBLang.exe` is likely a separate language selection utility. `data\HWDialog.exe` and `data\intro.exe` are helper tools and are not direct entry points.
5. The game likely requires the working directory to be the game root, because many paths are relative to it.

## Gaps and risks

- **Stale shortcut:** `Launch Soulbringer.lnk` points to a non-existent GOG path. Do not use it to test launch behavior.
- **Mixed provenance:** Steam appmanifest reports a Steam install, while `unins000.ini` and `patch.dll` carry GOG metadata. Treat the folder as a repackaged GOG build.
- **No DirectDraw compatibility layer:** The game depends on DirectDraw and Direct3D 7 through `DDRAW.dll` and `D3d7Lib.dll`. Modern Windows likely needs DDrawCompat, dgVoodoo2, or an equivalent fix before P0.3 can pass.
- **GOG patch state is unset:** `patch.dll` references `Config.ini` and `LauncherConfig.ini` under `\GOG\SoulBringer\`, but those files do not exist. Default behavior is unknown.
- **No version resources on core binaries:** `SoulbringeVC.exe`, `SoulbringeVCnoeax.exe`, `patch.dll`, `D3d7Lib.dll`, and `D3d6Lib.dll` have no version resource. Use hashes for identification.
- **Duplicate DLLs:** `D3d7Lib.dll` exists in both the root and `data\Stealth\Render`. The hashes match today, but future compatibility fixes must update the correct copy.
- **Bink DLL mismatch:** The root `BINKW32.DLL` is version 1.0c, while `data\bink32.dll` is version 1.8w. The code references both names. Keep both unchanged.
- **Missing video assets:** There is only one `.bik` file (`data\intro.bik`) and no `.bk` files.
- **Partial voice-over data:** `data\lang` has six languages, but only `data\wavs\vo\english` has files.
- **Empty save slots:** Only `save-1` has files. Expect the game to create or reuse saves there.
- **Zero-byte files:** `data\lostdoors.dat` and `data\script\mirespit.s` are 0 bytes. Check whether the original game expects this before treating them as corruption.
