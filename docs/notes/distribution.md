# Distribution Note

Status: implementation note, 2026-12-19. This note records the OpenSoulbringer
0.1.0 distribution layout, build scripts, and verification history. Earlier
sections are kept as history from the Windows preview build.

## OpenSoulbringer 0.1.0 multi-platform packaging (2026-12-19)

OpenSoulbringer 0.1.0 ships three Tier 1 desktop archives. Each archive stages
a platform folder under `dist/` with the two executables, `LICENSE`,
`config.example.toml`, `README.md`, `QUICKSTART.txt`, `PLAY_GUIDE.md`,
`FEATURE_MATRIX.md`, `PARITY_MATRIX.md`, `DATA_POLICY.md`,
`THIRD_PARTY_NOTICES.md`, `RELEASE_CHECKLIST.md`, `version.json`, and
`SHA256SUMS.txt`. The tracked docs and templates live in the repository, so the
distribution scripts do not duplicate their prose.

| Platform | Target | Build and stage command | Archive |
|---|---|---|---|
| Windows x64 | `x86_64-pc-windows-msvc` static CRT | `pwsh -NoProfile -File scripts\build_dist.ps1` | `.zip` |
| Linux x64 | `x86_64-unknown-linux-gnu` with glibc 2.31 target | `scripts/build_dist.sh --target x86_64-unknown-linux-gnu --platform linux-x64 --zigbuild-glibc 2.31` | `.tar.gz` |
| macOS universal | `x86_64-apple-darwin` + `aarch64-apple-darwin` | Build both targets, combine with `lipo`, then `scripts/build_dist.sh --skip-build --binary-dir stage --platform macos-universal` | `.tar.gz` |

Release metadata:

- `version.json` records `manifest_version = 1`, package version, config schema
  version, target label, runtime kind, git commit, git dirty state and count,
  and engine/launcher file names, sizes, and SHA-256 hashes.
- Windows manifests keep `crt` and `crt_label` fields in addition to the
  shared runtime fields.
- `SHA256SUMS.txt` uses `(sha256, size_bytes, file_name)` columns for every
  file except itself. The GitHub release workflow also publishes a combined
  checksum file for the three archives.
- The scripts validate expected files, reject unexpected files, verify version
  output when the target can run on the host, and verify every checksum line.
- The scripts never copy original game data, saves, captures, or local
  machine paths.
- Linux builds use `cargo-zigbuild` with Zig 0.14.1 to target glibc 2.31.
  A static musl build was tested and rejected for the release because wgpu
  loads the system Vulkan loader and drivers through dynamic loading. The
  static musl process could not load glibc-linked Vulkan drivers. The glibc
  2.31-targeted build loads system Vulkan, shows no required GLIBC symbol
  newer than 2.30, and runs replay rendering on the Linux test host.

Platform defaults added for 0.1.0:

- The renderer adds the Metal backend for macOS and keeps Direct3D 12 with
  Vulkan fallback on Windows and Vulkan on Linux.
- Cargo enables X11 and Wayland windowing features, macOS Metal support, the
  `eframe` X11/Wayland features, and the `rfd` XDG portal backend.
- Config and log directories fall back to `XDG_CONFIG_HOME` or
  `~/.config` and `XDG_STATE_HOME` or `~/.local/state` on Linux, and to
  `~/Library/Application Support` and `~/Library/Logs` on macOS.
- Linux and macOS builds use the existing silent Null audio fallback in 0.1.0.
- GitHub Actions `.github/workflows/release.yml` builds all three archives on
  `v*` tags and publishes them with release notes from
  `docs/releases/v<version>.md`.

Verification records for a release candidate are listed in the release notes
and checklist run. The Windows and Linux scripts were run from a clean tree,
and extracted archives were smoke-tested with temporary profile, log, and save
directories. The Linux archive passed version, launcher, headless play, and
Vulkan replay frame checks. The Apple target passed a compile check on the
Apple target, and the release workflow performs the dual-architecture universal
build on a macOS runner.

The older preview-build records below describe the first Windows preview and
are kept as history.

Follow-up from issue #53 (release metadata, diagnostics, setup tests, and
release checklist): see the section at the end of this file. The distribution
folder was staged with the updated script in `-StageOnly -SkipZip` mode against
the commit `54d87b6` release binaries. A full release rebuild is still needed
after the render and workspace changes are committed.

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

## P7.6 follow-up: release metadata, diagnostics, and setup (2026-12-17)

### New tracked files

| File | Role |
|---|---|
| `docs/DATA_POLICY.md` | Data, write, config, log, capture, and license-status policy. Copied into dist as `DATA_POLICY.md`. |
| `docs/THIRD_PARTY_NOTICES.md` | Direct dependency versions and license expressions from `cargo metadata --format-version 1 --locked --features launcher`. Copied into dist as `THIRD_PARTY_NOTICES.md`. |
| `docs/RELEASE_CHECKLIST.md` | Pre-build, build, artifact verification, clean-profile smoke, optional GitHub release/signing, and P7.8 gate checklist. Copied into dist as `RELEASE_CHECKLIST.md`. |
| `src/diagnostics.rs` | Local size-limited crash/error log writer, rotation, panic hook, recovery message, and path context. |
| `tests/release_diagnostics.rs` | Diagnostics tests: creation, version/path fields, size cap/rotation, no asset/save/capture bytes, disabled/read-only fallback, recovery text, top-level launcher error log, and panic-hook child process. |
| `tests/launcher_setup.rs` | Setup tests for valid, missing, partial, and wrong roots, APPDATA config write with normalized root, portable config write, and unchanged install snapshots. |

### Script changes (`scripts/build_dist.ps1`)

- Added `-StageOnly` to skip `cargo build` and reuse release binaries from the
  existing dist folder (or `target\release` if the dist folder has no
  binaries). It regenerates docs, `version.json`, and `SHA256SUMS.txt`.
  Default behavior is unchanged: an unqualified run removes and recreates the
  dist folder, builds release binaries, and creates the zip.
- Reads `CURRENT_SCHEMA_VERSION` from `src/config/mod.rs` and the package
  version from `Cargo.toml`.
- Records git metadata with `git rev-parse HEAD` and `git status --porcelain`.
- Writes `version.json` with:
  - `manifest_version`: `1`
  - `package`: `opensoulbringer`
  - `package_version`: `0.1.0`
  - `config_schema_version`: `1`
  - `target`: `windows-x64`
  - `crt` and `crt_label`: selected CRT mode
  - `git_commit`, `git_dirty`, `git_dirty_file_count`
  - `engine` and `launcher` objects with `file`, `size_bytes`, and `sha256`
- Verifies engine and launcher `--version` output against the package version.
- Verifies `version.json` reload fields, binary sizes, and binary hashes.
- Verifies every expected dist file exists, rejects unexpected files, and
  verifies every `SHA256SUMS.txt` line against the actual file size and SHA-256.
- Copies the three tracked release docs into the dist folder. The README
  contents table and diagnostics section now name the new files and log path.
- The project has no `LICENSE` file. The policy docs state that the project
  license decision is pending and do not invent a license.

### Diagnostics behavior

- Default log directory: `%LOCALAPPDATA%\OpenSoulbringer\logs\`.
- Override: `OPENSOULBRINGER_LOG_DIR`.
- Disable: `OPENSOULBRINGER_LOG_DISABLED=1` (or `true`/`yes`).
- Active file: `opensoulbringer-diagnostics.log`.
- Limits: 64 KiB per file and 3 rotated files (`*.log.1` to `*.log.3`).
- Entry fields: package version, component, kind (`panic` or `error`), time,
  pid, OS/arch, panic/error summary, config path, data root, save directory,
  backtrace or cause summary, and a data-policy line.
- Log entries never read or include asset bytes, save contents, or capture
  contents. Control characters and NUL bytes are removed from summaries.
- Panic hook and top-level nonzero exit logging are wired into
  `src/main.rs` and `src/bin/opensoulbringer-launcher.rs`. The launcher skips
  log/recovery output for the normal `--validate-root` exit code 1 result.
- Recovery text states that saves were not deleted or modified, points to
  `.bak` save backups, prints the save directory or default save directory, and
  prints the diagnostic log path. Writes that fail fall back to the OS temp
  directory and never panic.
- Exit codes and `--parity` behavior are unchanged. `src/app/**` was not edited.

### Launcher setup audit

- Existing `src/launcher/**` already has the four-step first-run wizard,
  per-check required/optional status, headless `--validate-root` and
  `--print-command`, and read-only install checks. No wizard layout change was
  needed.
- Tightened headless first-run setup in `prepare_launch`: when a missing
  default or portable config is created, it now stores the normalized game
  root and adds it to `data.recent` (capped at 8). Other CLI overrides are not
  persisted, so `--parity` remains clean for later runs.
- Bad roots return before config creation, so a failed setup writes no config.
- `tests/launcher_setup.rs` uses temporary roots and `APPDATA` directories and
  compares file bytes and mtimes before/after each case.

### Verification results (follow-up)

| Command | Result |
|---|---|
| `cargo test --test release_diagnostics` | 10 passed, 0 failed |
| `cargo test --test launcher_setup --test launcher_cli --test config_root` | 5 + 6 + 7 passed, 1 ignored (`original_data_root_validates_and_detects_eriv_tpalace`) |
| `cargo build --bin opensoulbringer --bin opensoulbringer-launcher --features launcher` | succeeded, no warnings |
| `rustfmt --edition 2024` on changed Rust files | clean |
| PowerShell AST parse of `scripts/build_dist.ps1` | 0 parse errors |
| `pwsh -NoProfile -File scripts\build_dist.ps1 -StageOnly -SkipZip` | exit 0; staged docs, `version.json`, and `SHA256SUMS.txt` |

Stage-only dist contents (binaries unchanged from `54d87b6`):

| File | Size (bytes) | SHA-256 |
|---|---:|---|
| `config.example.toml` | 2,390 | `07c265c757769f0ec49bd28d16e11c50e521cf9b01242c6ff73d4688aa72abfc` |
| `DATA_POLICY.md` | 3,306 | `3e6df2efe2895acfb723ecaa739e3e0dd33d8799227b7592039971c22b3d7d04` |
| `opensoulbringer-launcher.exe` | 8,531,456 | `da154c013fbe3b3197b282cc61f7c8b9d30b24ae1419d4aa4c1bdfe9f3cf6968` |
| `opensoulbringer.exe` | 11,916,800 | `ae10eb0ec2fc9595bd6c30b445b4f014916a366d6b34f81c036c3a29dd5c262e` |
| `QUICKSTART.txt` | 2,246 | `076716207499d487dfd3125bafe1760b5f5fbd325535e03c5eacf21ca320ddf6` |
| `README.md` | 6,932 | `915bd27e4d148d5dbdd481bb73d1c432fd25ab5a18bb2cb3c465a0383d4e9e31` |
| `RELEASE_CHECKLIST.md` | 9,414 | `de554935098554fc9dfa2f04392085c6ac460bc62fda8d8280a547beb508feb1` |
| `SHA256SUMS.txt` | 829 | Lists every other dist file; does not hash itself |
| `THIRD_PARTY_NOTICES.md` | 1,707 | `6d3b07b2c2e29df70bc6236e0b8ca690134b3e9a9876898587d1f1de28792d2a` |
| `version.json` | 678 | `771f97b3b93ab6fcfd6aadd730d09b2eddfa30c717b30cb0988cf8453537ab6d` |

The staged `version.json` records `git_commit` `54d87b64ddbb2f4a6e60e6e9e53fe5a12c6381aa`,
`git_dirty: true`, and `git_dirty_file_count: 18` because other Phase 7 work
is in progress in the tree. The staged `dist/opensoulbringer-0.1.0-windows-x64.zip`
is still the old six-file archive. Do not publish the staged folder or zip.

### Remaining steps for the main agent

1. Commit all Phase 7 work, including render wave 4 and the diagnostics/setup
   changes, so the working tree is clean.
2. Run the full release build:
   ```powershell
   pwsh -NoProfile -File scripts\build_dist.ps1
   ```
3. Verify `version.json` has `git_dirty: false`, `git_commit` equals the
   release commit, `config_schema_version: 1`, and both binary hashes match
   `SHA256SUMS.txt`.
4. Run the clean-profile smoke test from the new zip as listed in
   `docs/RELEASE_CHECKLIST.md`.
5. Record the final dist file table, zip hash, smoke results, and remaining
   open bugs in this note. Keep the parity caveat until the P7.8 gate passes.
6. Decide the project license and add the full third-party license texts before
   a public release.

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
