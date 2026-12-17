# Development Environment

Recorded: 2026-12-17.

## Platform

- Windows, PowerShell.
- Rust: `rustc 1.100.0`, `cargo 1.100.0`.
- Python: `C:\Python314\python.exe`.
- Java runtime for Ghidra: Microsoft OpenJDK 25.0.1 LTS.

## Installed tools

| Tool | Version | Location | Verification |
|---|---|---|---|
| Ghidra | 12.2 PUBLIC, build 2026-10-16 | `C:\Users\Lemis\AppData\Local\Programs\ghidra_12.2_PUBLIC` | `analyzeHeadless.bat` imported `SoulbringeVC.exe` with `-noanalysis` into a smoke project and reported import success. |
| Noesis | 4473 | `C:\Users\Lemis\AppData\Local\Programs\Noesis` | `Noesis64.exe` started, opened a window titled `Noesis`, and responded. |
| Noesis B16 script | reference revision `724a3945` | Installed as `plugins\python\fmt_soulbringer_b16.py` in the Noesis folder | File installed from `NEW Tools/Soulbringer/Soulbringer_b16_bin_Noesis_script.py` in `bartlomiejduda/Tools`. |
| DDrawCompat | 0.7.2 | `C:\Users\Lemis\AppData\Local\Programs\DDrawCompat\v0.7.2\ddraw.dll` | Archive extracted, `ddraw.dll` present. Applied to the original game root for the launch check. |
| GOG compatibility patch | 2012 build | Already in the original game root (`patch.dll` and GOG-edited binaries) | Present before setup; no download needed. |
| FFmpeg / ffprobe | 8.1.2-full_build (Gyan) | `C:\Users\Lemis\AppData\Local\Microsoft\WinGet\Packages\Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe\ffmpeg-8.1.2-full_build\bin` | Already installed. Used to cross-check `intro.bik` metadata. Chosen open-source Bink decoder for Phase 5.3. |

## Sources

- Ghidra release: `https://github.com/NationalSecurityAgency/ghidra/releases/download/Ghidra_12.2_build/ghidra_12.2_PUBLIC_20261016.zip`
- Noesis package: `https://www.richwhitehouse.com/filemirror/noesisv4473.zip` (winget ID `RichWhitehouse.Noesis`)
- DDrawCompat release: `https://github.com/narzoul/DDrawCompat/releases/download/v0.7.2/DDrawCompat-v0.7.2.zip`
- Noesis B16 script source: `https://github.com/bartlomiejduda/Tools`

The GitHub link in `START_HERE.md` for DDrawCompat (`juliand66575/DDrawCompat`) does not exist. The active project is `narzoul/DDrawCompat`.

## Game data

- Game root: `E:\SteamLibrary\steamapps\common\Soulbringer`
- Configured user environment variable: `SOULBRINGER_GAME_DIR` points at the game root.
- Original game files stay outside the repository.

## Original game status

The original game reaches its main menu with DDrawCompat v0.7.2 in the game root. `SoulbringeVCnoeax.exe` is the normal game process, and `SoulbringeVC.exe` is not usable on this install because `EAX.DLL` is absent. The launch recipe, applied files, verification evidence, and rollback steps are in `docs/setup/launch.md`.

## Compatibility research

See `docs/setup/compatibility-research.md` for source analysis, alternatives, and baseline hashes.
