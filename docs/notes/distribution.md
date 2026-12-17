# Distribution Note

Status: implementation note, 2026-12-17. This note records the first ready
preview distribution of OpenSoulbringer 0.1.0 for Windows x64, the repeatable
build script, and the release verification results.

## Build source

- Package version: `0.1.0` (`Cargo.toml`, unchanged).
- Base commit: `ec727fb` on branch `main`.
- The release build used the working tree at build time. A concurrent session
  modified `src/render3d/pages.rs` during this work. The final script build
  compiled after that change. Rebuild from a clean commit before publishing.
- No Rust source, `Cargo.toml`, or original game file was edited by this work.
- `.gitignore` now ignores `/dist/`. The distribution output is not tracked.

## Distribution contents

Folder: `dist/opensoulbringer-0.1.0-windows-x64/`

| File | Size (bytes) | SHA-256 |
|---|---:|---|
| `config.example.toml` | 2,390 | `07c265c757769f0ec49bd28d16e11c50e521cf9b01242c6ff73d4688aa72abfc` |
| `opensoulbringer-launcher.exe` | 8,531,456 | `da154c013fbe3b3197b282cc61f7c8b9d30b24ae1419d4aa4c1bdfe9f3cf6968` |
| `opensoulbringer.exe` | 11,916,800 | `ae10eb0ec2fc9595bd6c30b445b4f014916a366d6b34f81c036c3a29dd5c262e` |
| `QUICKSTART.txt` | 2,246 | `076716207499d487dfd3125bafe1760b5f5fbd325535e03c5eacf21ca320ddf6` |
| `README.md` | 5,862 | `93ba159899aba673c4f1409adb852df5b7d3c861765d7cd6022018d063f55782` |
| `SHA256SUMS.txt` | 466 | Lists the five files above; it does not hash itself |

Archive: `dist/opensoulbringer-0.1.0-windows-x64.zip`

- Size: 8,383,014 bytes.
- SHA-256: `a697cf3a1fdb2d055bc8036da4af48a6b46b85956930a1a30271c4d95ed26f39`.
- The ZIP contains the folder `opensoulbringer-0.1.0-windows-x64/` with the six
  files above.

`SHA256SUMS.txt` uses three whitespace-separated columns:
`<sha256>  <size_bytes>  <filename>`. This format records the file size with
the hash. It is not directly compatible with `sha256sum -c`.

The distribution contains no original Soulbringer game data.

## Build script usage

Script: `scripts/build_dist.ps1` (PowerShell 7).

```powershell
# Default: static CRT build, dist folder, SHA256SUMS.txt, and ZIP.
pwsh -NoProfile -File scripts\build_dist.ps1

# Dynamic CRT build (requires the MSVC runtime DLLs on the target machine).
pwsh -NoProfile -File scripts\build_dist.ps1 -Crt dynamic

# Skip the ZIP archive.
pwsh -NoProfile -File scripts\build_dist.ps1 -SkipZip
```

The script does the following:

1. Resolves the repository root from `$PSScriptRoot` and reads the package
   version from `Cargo.toml`.
2. Sets `RUSTFLAGS=-C target-feature=+crt-static` for `-Crt static`, or clears
   `RUSTFLAGS` for `-Crt dynamic`.
3. Runs `cargo build --release --bin opensoulbringer --bin opensoulbringer-launcher --features launcher`.
4. Removes and recreates `dist/opensoulbringer-<version>-windows-x64/`.
5. Copies `target\release\opensoulbringer.exe` and
   `target\release\opensoulbringer-launcher.exe`.
6. Generates `config.example.toml`, `README.md`, `QUICKSTART.txt`, and
   `SHA256SUMS.txt`. These files are embedded in the script so the output
   folder has a single tracked source.
7. Writes `dist/opensoulbringer-<version>-windows-x64.zip` unless `-SkipZip`
   is set.
8. Prints every output path, size, and checksum line.

The script stops on a missing toolchain, a Cargo build failure, or a missing
release binary. It never copies files from the original game installation.

## CRT choice

The default release build used the dynamic CRT. It compiled with exit code 0
in 3 minutes 42 seconds and produced no warnings in project code.

`llvm-readobj --coff-imports` showed these runtime imports for the dynamic
build:

- `opensoulbringer.exe`: `VCRUNTIME140.dll`, `api-ms-win-crt-*.dll`
- `opensoulbringer-launcher.exe`: `VCRUNTIME140.dll`, `api-ms-win-crt-*.dll`

The static CRT test used
`RUSTFLAGS='-C target-feature=+crt-static'` and `CARGO_TARGET_DIR=target\static-crt-release`.
It compiled with exit code 0 in 3 minutes 45 seconds. Its imports contain no
`VCRUNTIME140.dll`, `MSVCP*.dll`, or `api-ms-win-crt-*.dll`. Only Windows
system DLLs remain, such as `kernel32.dll`, `user32.dll`, `ole32.dll`,
`shell32.dll`, `dwmapi.dll`, `uxtheme.dll`, `gdi32.dll`, `imm32.dll`,
`WINMM.dll`, `oleaut32.dll`, `setupapi.dll`, `combase.dll`, and
`OPENGL32.dll`.

The static CRT binaries passed the launcher and headless engine smoke tests.
Decision: the distribution and the build script default use the static CRT.
Users do not need the Visual C++ redistributable. The dynamic CRT option
remains available for comparison with `-Crt dynamic`.

The final script build compiled the static CRT binaries again into
`target\release` because the first static check used a separate target
directory. It finished in 3 minutes 45 seconds with exit code 0.

## Launcher-engine lookup behavior

`src/launcher/mod.rs::resolve_engine_program` selects the engine executable in
this order:

1. `--engine <PATH>`
2. `OPENSOULBRINGER_ENGINE` environment variable
3. `<exe_dir>\opensoulbringer.exe`

`exe_dir` is the parent directory of `std::env::current_exe()`, captured by
`ConfigEnv::from_process()` in `src/config/paths.rs`. When both executables
are in the same folder, the launcher uses the sibling engine by default.

The launcher starts the engine with `Command::new(program).args(...).current_dir(cwd)`
and does not use a shell. The working directory is the normalized game root.
The generated command always includes `--config`, `--data-root`, and
`--profile`. Typed override flags add to those arguments.

Verification: `--print-command` from the distribution folder printed:

```json
{
  "program": "E:\\Code\\OpenSoulbringer\\dist\\opensoulbringer-0.1.0-windows-x64\\opensoulbringer.exe",
  "args": [
    "--config",
    "E:\\Code\\OpenSoulbringer\\dist\\opensoulbringer-0.1.0-windows-x64\\config.example.toml",
    "--data-root",
    "E:\\SteamLibrary\\steamapps\\common\\Soulbringer",
    "--profile",
    "default"
  ],
  "cwd": "E:\\SteamLibrary\\steamapps\\common\\Soulbringer"
}
```

The sibling engine lookup works. No launcher code change was necessary.

## Configuration

The config file uses schema version 1 and is shared by the launcher and engine.
Selection order: `--config <PATH>` > `OPENSOULBRINGER_CONFIG` >
`--portable` (`<exe_dir>\config.toml`) > `%APPDATA%\OpenSoulbringer\config.toml`.

`config.example.toml` follows the schema and defaults in
`docs/notes/launcher-implementation.md` and `src/config/mod.rs`. Its only
non-default value is `[data] root`, a placeholder set to
`'C:\path\to\Soulbringer'`. `--print-command --config <dist>\config.example.toml --data-root <game>`
accepted the file with exit code 0, and the file hash stayed unchanged. The
placeholder root fails validation until the user edits it or passes
`--data-root`.

## Verification results

All commands ran from the distribution folder against
`E:\SteamLibrary\steamapps\common\Soulbringer` and wrote artifacts only under
temporary directories.

| Check | Command | Result |
|---|---|---|
| Engine version | `opensoulbringer.exe --version` | Exit 0, `opensoulbringer 0.1.0` |
| Engine help | `opensoulbringer.exe --help` | Exit 0, lists `inspect`, `[play]`, and `replay` |
| Launcher version | `opensoulbringer-launcher.exe --version` | Exit 0, `opensoulbringer-launcher 0.1.0` |
| Root validation | `opensoulbringer-launcher.exe --validate-root 'E:\SteamLibrary\steamapps\common\Soulbringer'` | Exit 0, report shows valid root and GOG/Steam path markers |
| Print command | `opensoulbringer-launcher.exe --print-command --config .\config.example.toml --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer'` | Exit 0, program is the sibling `opensoulbringer.exe` in the dist folder |
| Headless play | `opensoulbringer.exe play --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer' --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir <temp>\save` | Exit 0, 359 ms |
| Parity replay | `opensoulbringer.exe replay --data-root 'E:\SteamLibrary\steamapps\common\Soulbringer' --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir <temp>\check --frames-dir <temp>\check --parity --inputs parity\inputs\tpalace-preview.txt --quiet` | Exit 0, 1,460 ms |
| Inspect help | `opensoulbringer.exe inspect --help` | Exit 0 |

Headless play wrote these files under the temporary save directory:

- `save\save\save-1\s_ai.sav` (3,296 bytes)
- `save\save\save-1\s_main.sav` (197,155 bytes)
- `save\save\save-1\s_script.sav` (17,459 bytes)

Replay wrote these files under the temporary checkpoint directory:

- `check\checkpoint_2.json` (5,957 bytes)
- `check\frame_2.png` (269,467 bytes)
- `check\meta.json` (2,170 bytes), `parity_affecting: []`

The distribution folder still contained exactly the six expected files after
all checks. The test run wrote no files into the game installation. Startup
time for `--version` was about 15 ms after the first run (32.6 ms, 15.4 ms,
14.5 ms). `--help` took about 26 ms.

## Runtime requirements

- Windows 10 or 11, x64.
- Direct3D 12 or Vulkan graphics adapter for engine rendering (`wgpu` DX12 and
  Vulkan backends).
- OpenGL for the launcher GUI (`eframe` glow backend imports `OPENGL32.dll`).
- No Visual C++ redistributable with the static CRT build. The dynamic CRT
  build requires the Microsoft Visual C++ Redistributable 2015-2022 x64.
- No original game data is included. The user must supply a legal Soulbringer
  installation with `data\nwobj.dat`, `data\maps.dat`, `data\script\*.s`, and
  `levels\`.

## Data and write policy

- The launcher does not write to the game installation.
- `--print-command` can create a missing default or portable config. An
  explicit config path that does not exist is an error.
- The engine may write saves under `<game>\data\save` when `[save] dir` is
  empty and `--save-dir` is not set. Use `--save-dir` or `[save] dir` to keep
  saves away from the installation. Save backups are enabled by default.
- Tests and smoke runs in this work used temporary directories only.

## Known limitations and parity caveat

This is a preview release, not a parity-complete 1.0 release.

- The frame parity gate is not met. The gate requires fewer than 2% differing
  pixels at 640x480 with tolerance 2. Current measurements are about 67.8% for
  the `eriv` capture-camera frame, 71.8% for the `eriv` save-camera frame, and
  35% for the main menu.
- AI pathfinding, combat timing, collision narrow phase, timed-effect formulas,
  bomb/spell callbacks, and loot/shop edges are partial.
- `s_ai.sav` is an opaque wrapper. Generated live AI bodies and typed restore
  are not supported.
- Cutscene audio/video sync, ambient and attached SFX scheduling, and 3D pan
  remain open. Text and UI screens are functional but do not have exact pixel
  parity.
- The launcher GUI is included. Automated tests cover the headless modes, but
  the GUI launch-to-window path is not fully covered by automated tests.

## Next release steps

1. Rebuild from a clean committed tree and record the commit hash in the
   release notes.
2. Add a CI job that runs `scripts/build_dist.ps1`, verifies `SHA256SUMS.txt`,
   and runs the smoke checks on a clean Windows VM without the VC++
   redistributable.
3. Test the launcher GUI launch path and windowed engine play on reference
   DX12 and Vulkan adapters.
4. Add code signing, release notes, and a license/data-policy file to the
   distribution.
5. Choose an installer format (for example Inno Setup or MSIX) and keep the
   portable ZIP.
6. Add an updater manifest with version, URL, size, and SHA-256.
7. Keep the parity caveat in release notes until the full checkpoint gate
   passes. Add checkpoint evidence to each release.
8. Keep `config.example.toml` in sync with the schema registry, or generate it
   from the config module in a test.
