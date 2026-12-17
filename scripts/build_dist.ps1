#requires -Version 7.0
<#
.SYNOPSIS
Build the OpenSoulbringer Windows x64 release distribution folder.

.DESCRIPTION
Rebuilds the engine and launcher release binaries, then creates
dist/opensoulbringer-<version>-windows-x64/ with the executables, example
config, user docs, and SHA256SUMS.txt. The distribution never contains
original Soulbringer game data; only files built here or generated from this
script are copied.

.PARAMETER Crt
C runtime linkage for the release binaries: 'static' (default, self-contained
/MT build) or 'dynamic' (default MSVC runtime DLLs required).

.PARAMETER SkipZip
Do not create dist/opensoulbringer-<version>-windows-x64.zip.

.EXAMPLE
pwsh -NoProfile -File scripts\build_dist.ps1

.EXAMPLE
pwsh -NoProfile -File scripts\build_dist.ps1 -Crt dynamic -SkipZip
#>
[CmdletBinding()]
param(
    [ValidateSet('static', 'dynamic')]
    [string]$Crt = 'static',

    [switch]$SkipZip
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not (Test-Path -LiteralPath (Join-Path $repoRoot 'Cargo.toml') -PathType Leaf)) {
    throw "Cannot find Cargo.toml at repo root '$repoRoot' (expected script under scripts/)."
}

$cargoToml = Join-Path $repoRoot 'Cargo.toml'
$versionMatch = Select-String -LiteralPath $cargoToml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1
if (-not $versionMatch) {
    throw "Cannot read package version from $cargoToml."
}
$version = $versionMatch.Matches[0].Groups[1].Value
$distName = "opensoulbringer-$version-windows-x64"
$distRoot = Join-Path $repoRoot 'dist'
$distDir = Join-Path $distRoot $distName
$zipPath = Join-Path $distRoot "$distName.zip"

if ($Crt -eq 'static') {
    $env:RUSTFLAGS = '-C target-feature=+crt-static'
    $crtLabel = 'static CRT (+crt-static)'
} else {
    $env:RUSTFLAGS = ''
    $crtLabel = 'dynamic CRT (MSVC runtime DLLs required)'
}

Write-Host "Building OpenSoulbringer $version ($crtLabel)..."
Push-Location $repoRoot
try {
    & cargo build --release --bin opensoulbringer --bin opensoulbringer-launcher --features launcher
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE."
    }
} finally {
    Pop-Location
}

$releaseDir = Join-Path $repoRoot 'target\release'
$engineExe = Join-Path $releaseDir 'opensoulbringer.exe'
$launcherExe = Join-Path $releaseDir 'opensoulbringer-launcher.exe'
foreach ($exe in @($engineExe, $launcherExe)) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Expected release binary not found: $exe"
    }
}

if (Test-Path -LiteralPath $distDir) {
    Remove-Item -LiteralPath $distDir -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}
New-Item -ItemType Directory -Path $distDir -Force | Out-Null

Copy-Item -LiteralPath $engineExe -Destination (Join-Path $distDir 'opensoulbringer.exe') -Force
Copy-Item -LiteralPath $launcherExe -Destination (Join-Path $distDir 'opensoulbringer-launcher.exe') -Force

$utf8NoBom = [System.Text.UTF8Encoding]::new($false)
function Write-DistText {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string]$Content
    )
    $normalized = $Content.Replace("`r`n", "`n").Replace("`n", [Environment]::NewLine)
    if (-not $normalized.EndsWith([Environment]::NewLine)) {
        $normalized += [Environment]::NewLine
    }
    [System.IO.File]::WriteAllText($Path, $normalized, $utf8NoBom)
}

$configExample = @'
# OpenSoulbringer example configuration (schema_version = 1).
# Copy this file to %APPDATA%\OpenSoulbringer\config.toml, or use it with
# --config <PATH>. In portable mode (--portable) the config file is
# config.toml next to the executable.
#
# Every value below is the built-in default except [data] root, which is a
# placeholder. Set root to your legal Soulbringer installation directory, or
# pass --data-root <DIR> on the command line.

schema_version = 1
profile = "default"

[data]
# Game root (contains data\ and levels\) or its data folder.
# Windows paths can use single-quoted TOML literal strings.
root = 'C:\path\to\Soulbringer'
# Normalized game roots, most recent first, max 8.
recent = []

[render]
backend = "auto"               # "auto" | "d3d12" | "vulkan"
output = "windowed"            # "windowed" | "headless"
width = 640                    # 1..=8192
height = 480                   # 1..=8192

[display]
mode = "windowed"              # "windowed" | "borderless" | "fullscreen"
width = 640
height = 480
keep_aspect = false
integer_scale = false
sharp_bilinear = false
vsync = true
frame_limit = 0                # 0..=1000 fps; 0 keeps original uncapped pacing
window_persist = false

[audio]
master = 1.0                   # 0.0..=1.0
music = 0.75
sfx = 1.0
voice = 0.75
mute_on_focus_loss = false

[save]
# Empty keeps the original <game>\data\save layout. Set a directory here or
# pass --save-dir <DIR> to keep test or normal saves away from the install.
dir = ""
atomic = true
backups = true
quicksave = false

[language]
# "auto" follows data\lang.dat without writing it.
current = "auto"               # auto | english | dutch | french | german | italian | spanish

[qol]
# Every option defaults to original behavior. Non-default values in the
# parity-affecting set are rejected by --parity.
key_rebinding = false
mouse_sensitivity = 1.0        # 0.1..=10.0
invert_y = false
pointer_capture = false
dialogue_log = false
number_choices = false
subtitle_contrast = "original" # original | outline | backing
inventory_sort = "original"    # original | name | category
inventory_filter = false
item_tooltips = false

# Optional partial profile overrides use the same field names as above:
# [profiles.speedrun.render]
# backend = "vulkan"
# [profiles.speedrun.qol]
# dialogue_log = true
'@

$readme = @'
# OpenSoulbringer {{VERSION}} - Windows x64

OpenSoulbringer is a clean-room reimplementation of the Soulbringer
(2000, Gremlin Interactive) game engine.

**This release does not contain original Soulbringer game data.** You must
point it at your own legal Soulbringer installation. The launcher only reads
the installation during validation; the engine reads game data from the root
you select.

## Requirements

- Windows 10 or 11, x64.
- A graphics adapter that supports Direct3D 12 or Vulkan (the renderer uses
  `wgpu` with DX12 and Vulkan backends).
- {{CRT_REQUIREMENT}}
- A legal Soulbringer installation with at least:
  - `data\nwobj.dat`
  - `data\maps.dat`
  - `data\script\*.s`
  - `levels\`

## Contents

| File | Purpose |
|---|---|
| `opensoulbringer.exe` | Engine (`play`, `replay`, `inspect`) |
| `opensoulbringer-launcher.exe` | Launcher GUI and headless modes |
| `config.example.toml` | Example configuration matching schema version 1 |
| `QUICKSTART.txt` | Short quick-start text |
| `README.md` | This file |
| `SHA256SUMS.txt` | SHA-256, byte size, and file name for each file |

## Quick start

1. Keep `opensoulbringer.exe` and `opensoulbringer-launcher.exe` in the same
   folder. The launcher finds the sibling engine by default.
2. Run `opensoulbringer-launcher.exe`. On first run, use the setup page to
   select your Soulbringer folder, or pass `--data-root` explicitly:

   ```powershell
   .\opensoulbringer-launcher.exe --data-root 'C:\path\to\Soulbringer'
   ```

   Use `--portable` to store the config beside the executables as
   `config.toml` instead of `%APPDATA%\OpenSoulbringer\config.toml`.

3. Optional: copy `config.example.toml` to
   `%APPDATA%\OpenSoulbringer\config.toml` and edit `[data] root`. The example
   has a placeholder path and cannot run until you edit it or pass
   `--data-root`.

Default config location: `%APPDATA%\OpenSoulbringer\config.toml`.
Selection order: `--config <PATH>` > `OPENSOULBRINGER_CONFIG` >
`--portable` (`<exe_dir>\config.toml`) > `%APPDATA%`.

## Launcher headless flags

```powershell
.\opensoulbringer-launcher.exe --version
.\opensoulbringer-launcher.exe --help
.\opensoulbringer-launcher.exe --validate-root 'C:\path\to\Soulbringer'
.\opensoulbringer-launcher.exe --print-command --config .\config.example.toml --data-root 'C:\path\to\Soulbringer'
```

`--validate-root` prints a JSON report and exits 0 when the root is valid and
1 when it is not. `--print-command` prints the engine command as JSON
(`program`, `args`, `cwd`) and exits 0.

Engine executable lookup order:
1. `--engine <PATH>`
2. `OPENSOULBRINGER_ENGINE` environment variable
3. `opensoulbringer.exe` in the same folder as `opensoulbringer-launcher.exe`

The launcher starts the engine without a shell and sets the working directory
to the normalized game root.

## Engine commands

```powershell
# Help and version.
.\opensoulbringer.exe --version
.\opensoulbringer.exe --help

# Windowed play from a map.
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv

# Headless play smoke run; keep saves outside the game install.
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "$env:TEMP\opensb-save"

# Deterministic headless replay with checkpoint JSON and PNG frames.
.\opensoulbringer.exe replay --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "$env:TEMP\opensb-check" --frames-dir "$env:TEMP\opensb-check" --parity --quiet

# Inspect original data formats.
.\opensoulbringer.exe inspect --help
```

Exit codes: `0` success, `2` CLI/config error or `--parity` rejection, `1`
runtime failure.

`--parity` rejects any active parity-affecting setting (non-default
`[render]`/`[display]`/`[qol]` values, among others).

## Saves and the original installation

The launcher does not write to the game installation. The engine may write
saves under `<game>\data\save` when `[save] dir` is empty and `--save-dir` is
not passed, matching original layout. Use `--save-dir <DIR>` or set
`[save] dir` to keep saves elsewhere. Backups of replaced saves are enabled
by default (`[save] backups = true`).

## Known limitations

This is an early preview release; it is not parity-complete.

- **Frame parity gate not met.** The gate requires under 2% differing pixels
  at 640x480 with tolerance 2. The `eriv` capture-camera frame differs by
  about 67.8%, the `eriv` save-camera frame by about 71.8%, and the main menu
  by about 35%. No gameplay or menu checkpoint passes the gate yet.
- **Gameplay fidelity gaps.** AI grid search/pathfinding, combat timing,
  collision narrow phase, timed-effect formulas, bomb/spell callbacks, and
  loot/shop edges remain partial.
- **Save compatibility gaps.** `s_ai.sav` is an opaque wrapper; generated
  live AI bodies and typed restore are not supported.
- **Audio and cutscenes.** Basic mixer, script forwarding, and intro video
  presentation work; cutscene audio/video sync, ambient/attached SFX
  scheduling, and 3D pan remain open.
- **Text and UI.** Screens are functional; exact panel art/text pixel parity
  is not complete.
- **Launcher GUI.** The GUI is included in this build. Headless flags are
  covered by automated tests; GUI launch-to-window path is not fully
  exercised by automated tests.

See `docs/STATUS.md`, `docs/BUGS.md`, and `docs/notes/parity-report.md` in the
source repository for details.

## Verification

```powershell
Get-FileHash .\opensoulbringer.exe -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

`SHA256SUMS.txt` uses three whitespace-separated columns:
`<sha256>  <size_bytes>  <filename>`.
'@

$quickstart = @'
OpenSoulbringer {{VERSION}} - Windows x64 quick start
=====================================================

This release does NOT include original Soulbringer game data.
You need your own legal Soulbringer installation containing:
  data\nwobj.dat, data\maps.dat, data\script\*.s, levels\

1. Run the launcher:
     opensoulbringer-launcher.exe

   Select your Soulbringer folder in the setup page, or start with:
     opensoulbringer-launcher.exe --data-root "C:\path\to\Soulbringer"

2. Configuration file (shared by launcher and engine):
     %APPDATA%\OpenSoulbringer\config.toml
   Selection order: --config <PATH> > OPENSOULBRINGER_CONFIG >
   --portable (config.toml next to the executables) > %APPDATA%.
   config.example.toml shows every schema_version = 1 setting with defaults.
   Its [data] root is a placeholder; edit it or pass --data-root.

3. Launcher headless checks:
     opensoulbringer-launcher.exe --validate-root "C:\path\to\Soulbringer"
     opensoulbringer-launcher.exe --print-command --config config.example.toml --data-root "C:\path\to\Soulbringer"
     opensoulbringer-launcher.exe --help

   Engine lookup: --engine <PATH> > OPENSOULBRINGER_ENGINE >
   opensoulbringer.exe next to the launcher.

4. Engine commands:
     opensoulbringer.exe --version
     opensoulbringer.exe --help
     opensoulbringer.exe play --data-root "C:\path\to\Soulbringer" --map eriv
     opensoulbringer.exe play --data-root "C:\path\to\Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "%TEMP%\opensb-save"
     opensoulbringer.exe replay --data-root "C:\path\to\Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "%TEMP%\opensb-check" --frames-dir "%TEMP%\opensb-check" --parity --quiet
     opensoulbringer.exe inspect --help

5. Keep saves away from the game install with --save-dir <DIR> or
   [save] dir in the config. The launcher never writes to the install.

Known limitations: this is a preview build. The 2% frame-parity gate is not
met (eriv capture-camera frame differs by about 67.8%, main menu by about
35%); AI, combat, audio/cutscene sync, some save paths, and exact UI parity
remain incomplete. See README.md for details.
'@

$readme = $readme.Replace('{{VERSION}}', $version)
if ($Crt -eq 'static') {
    $crtRequirement = 'No Visual C++ redistributable is required (static CRT build).'
} else {
    $crtRequirement = 'Microsoft Visual C++ Redistributable for Visual Studio 2015-2022 (x64) is required (dynamic CRT build).'
}
$readme = $readme.Replace('{{CRT_REQUIREMENT}}', $crtRequirement)
$quickstart = $quickstart.Replace('{{VERSION}}', $version)

Write-DistText -Path (Join-Path $distDir 'config.example.toml') -Content $configExample
Write-DistText -Path (Join-Path $distDir 'README.md') -Content $readme
Write-DistText -Path (Join-Path $distDir 'QUICKSTART.txt') -Content $quickstart

$distFiles = Get-ChildItem -LiteralPath $distDir -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | Sort-Object Name
$sumLines = [System.Collections.Generic.List[string]]::new()
foreach ($file in $distFiles) {
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumLines.Add(("{0}  {1}  {2}" -f $hash, $file.Length, $file.Name))
}
Write-DistText -Path (Join-Path $distDir 'SHA256SUMS.txt') -Content ($sumLines -join "`n")

if (-not $SkipZip) {
    Compress-Archive -Path $distDir -DestinationPath $zipPath -CompressionLevel Optimal -Force
}

Write-Host ''
Write-Host "Distribution folder: $distDir"
Get-ChildItem -LiteralPath $distDir -File | Sort-Object Name | ForEach-Object {
    Write-Host ("  {0,-32} {1,12:N0} bytes" -f $_.Name, $_.Length)
}
if (-not $SkipZip) {
    $zipInfo = Get-Item -LiteralPath $zipPath
    Write-Host ("Zip:                 {0} ({1:N0} bytes)" -f $zipInfo.FullName, $zipInfo.Length)
}
Write-Host ''
Write-Host 'SHA256SUMS.txt:'
Get-Content -LiteralPath (Join-Path $distDir 'SHA256SUMS.txt') | ForEach-Object { Write-Host "  $_" }
