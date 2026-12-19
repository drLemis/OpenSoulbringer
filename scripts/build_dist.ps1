#requires -Version 7.0
<#
.SYNOPSIS
Build the OpenSoulbringer Windows x64 release distribution folder.

.DESCRIPTION
Rebuilds the engine and launcher release binaries, then creates
dist/opensoulbringer-<version>-windows-x64/ with the executables, example
config, license, user docs, feature and parity matrices, version.json, and
SHA256SUMS.txt. The distribution never contains original Soulbringer game
data; only files built here or generated from this script are copied.

.PARAMETER Crt
C runtime linkage for the release binaries: 'static' (default, self-contained
/MT build) or 'dynamic' (default MSVC runtime DLLs required).

.PARAMETER SkipZip
Do not create dist/opensoulbringer-<version>-windows-x64.zip.

.PARAMETER StageOnly
Skip cargo build and reuse existing release binaries from the dist folder or
target\release. Regenerate docs, version.json, and SHA256SUMS.txt only.

.EXAMPLE
pwsh -NoProfile -File scripts\build_dist.ps1

.EXAMPLE
pwsh -NoProfile -File scripts\build_dist.ps1 -Crt dynamic -SkipZip

.EXAMPLE
pwsh -NoProfile -File scripts\build_dist.ps1 -StageOnly -SkipZip
#>
[CmdletBinding()]
param(
    [ValidateSet('static', 'dynamic')]
    [string]$Crt = 'static',

    [switch]$SkipZip,

    [switch]$StageOnly
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$LASTEXITCODE = 0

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
$configModule = Join-Path $repoRoot 'src\config\mod.rs'
if (-not (Test-Path -LiteralPath $configModule -PathType Leaf)) {
    throw "Cannot find config schema module at $configModule."
}
$schemaMatch = Select-String -LiteralPath $configModule -Pattern 'pub const CURRENT_SCHEMA_VERSION:\s*u32\s*=\s*(\d+)\s*;' | Select-Object -First 1
if (-not $schemaMatch) {
    throw "Cannot read CURRENT_SCHEMA_VERSION from $configModule."
}
$configSchemaVersion = [int]$schemaMatch.Matches[0].Groups[1].Value
$distName = "opensoulbringer-$version-windows-x64"
$distRoot = Join-Path $repoRoot 'dist'
$distDir = Join-Path $distRoot $distName
$zipPath = Join-Path $distRoot "$distName.zip"

if ($Crt -eq 'static') {
    $crtLabel = 'static CRT (+crt-static)'
} else {
    $crtLabel = 'dynamic CRT (MSVC runtime DLLs required)'
}

$gitCommand = Get-Command git -ErrorAction SilentlyContinue
if (-not $gitCommand) {
    throw 'Cannot read git commit: git was not found on PATH.'
}
$gitCommit = (& git -C $repoRoot rev-parse HEAD 2>$null | Select-Object -First 1)
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace([string]$gitCommit)) {
    throw 'Cannot read git commit: git rev-parse HEAD failed.'
}
$gitCommit = ([string]$gitCommit).Trim()
$gitStatusLines = @(& git -C $repoRoot status --porcelain 2>$null | Where-Object { $_ -match '\S' })
if ($LASTEXITCODE -ne 0) {
    throw 'Cannot read git status: git status --porcelain failed.'
}
$gitDirty = $gitStatusLines.Count -gt 0
$gitDirtyCount = $gitStatusLines.Count

if ($StageOnly) {
    Write-Host "Staging OpenSoulbringer $version ($crtLabel) without a cargo build..."
} else {
    if ($Crt -eq 'static') {
        $env:RUSTFLAGS = '-C target-feature=+crt-static'
    } else {
        $env:RUSTFLAGS = ''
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
}

$releaseDir = Join-Path $repoRoot 'target\release'
$engineExe = Join-Path $releaseDir 'opensoulbringer.exe'
$launcherExe = Join-Path $releaseDir 'opensoulbringer-launcher.exe'

if (-not $StageOnly) {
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
} else {
    $distEngine = Join-Path $distDir 'opensoulbringer.exe'
    $distLauncher = Join-Path $distDir 'opensoulbringer-launcher.exe'
    $engineSource = $null
    $launcherSource = $null
    if ((Test-Path -LiteralPath $distEngine -PathType Leaf) -and (Test-Path -LiteralPath $distLauncher -PathType Leaf)) {
        $engineSource = $distEngine
        $launcherSource = $distLauncher
    } elseif ((Test-Path -LiteralPath $engineExe -PathType Leaf) -and (Test-Path -LiteralPath $launcherExe -PathType Leaf)) {
        $engineSource = $engineExe
        $launcherSource = $launcherExe
    } else {
        throw 'StageOnly requires release binaries in the dist folder or target\release.'
    }
    if (-not (Test-Path -LiteralPath $distDir)) {
        New-Item -ItemType Directory -Path $distDir -Force | Out-Null
    }
    if (-not $engineSource.Equals($distEngine, [System.StringComparison]::OrdinalIgnoreCase)) {
        Copy-Item -LiteralPath $engineSource -Destination $distEngine -Force
    }
    if (-not $launcherSource.Equals($distLauncher, [System.StringComparison]::OrdinalIgnoreCase)) {
        Copy-Item -LiteralPath $launcherSource -Destination $distLauncher -Force
    }
}

function Assert-VersionOutput {
    param(
        [Parameter(Mandatory)][string]$ExePath,
        [Parameter(Mandatory)][string]$Expected
    )
    $LASTEXITCODE = 0
    $output = (& $ExePath '--version' 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) {
        throw "Version check failed for $ExePath (exit code $LASTEXITCODE): $output"
    }
    if ($output -ne $Expected) {
        throw "Version mismatch for $ExePath`: got '$output', expected '$Expected'."
    }
}

Assert-VersionOutput -ExePath (Join-Path $distDir 'opensoulbringer.exe') -Expected "opensoulbringer $version"
Assert-VersionOutput -ExePath (Join-Path $distDir 'opensoulbringer-launcher.exe') -Expected "opensoulbringer-launcher $version"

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

if ($Crt -eq 'static') {
    $crtRequirement = 'No Visual C++ redistributable is required (static CRT build).'
} else {
    $crtRequirement = 'Microsoft Visual C++ Redistributable for Visual Studio 2015-2022 (x64) is required (dynamic CRT build).'
}

$windowsQuickStart = @'
```powershell
.\opensoulbringer-launcher.exe --data-root 'C:\path\to\Soulbringer'
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --save-dir "$env:TEMP\opensoulbringer-save"
```
'@

$windowsEngineExamples = @'
```powershell
.\opensoulbringer.exe --version
.\opensoulbringer.exe --help
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "$env:TEMP\opensb-save"
.\opensoulbringer.exe replay --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "$env:TEMP\opensb-check" --frames-dir "$env:TEMP\opensb-check" --parity --quiet
.\opensoulbringer.exe inspect --help
```
'@

$windowsVerification = @'
```powershell
Get-FileHash .\opensoulbringer.exe -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```
'@

$windowsLauncherChecks = @'
     .\opensoulbringer-launcher.exe --validate-root 'C:\path\to\Soulbringer'
     .\opensoulbringer-launcher.exe --print-command --config config.example.toml --data-root 'C:\path\to\Soulbringer'
     .\opensoulbringer-launcher.exe --help
'@

$windowsEngineCommands = @'
     .\opensoulbringer.exe --version
     .\opensoulbringer.exe --help
     .\opensoulbringer.exe play --data-root "C:\path\to\Soulbringer" --map eriv
     .\opensoulbringer.exe play --data-root "C:\path\to\Soulbringer" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "%TEMP%\opensb-save"
     .\opensoulbringer.exe replay --data-root "C:\path\to\Soulbringer" --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "%TEMP%\opensb-check" --frames-dir "%TEMP%\opensb-check" --parity --quiet
     .\opensoulbringer.exe inspect --help
'@

function Render-ReleaseTemplate {
    param(
        [Parameter(Mandatory)][string]$TemplatePath,
        [Parameter(Mandatory)][string]$OutputPath,
        [Parameter(Mandatory)][hashtable]$Tokens
    )
    if (-not (Test-Path -LiteralPath $TemplatePath -PathType Leaf)) {
        throw "Missing release template: $TemplatePath"
    }
    $text = Get-Content -LiteralPath $TemplatePath -Raw
    foreach ($key in $Tokens.Keys) {
        $text = $text.Replace("{{$key}}", [string]$Tokens[$key])
    }
    Write-DistText -Path $OutputPath -Content $text
}

$readmeTokens = @{
    VERSION = $version
    PLATFORM_TITLE = 'Windows x64'
    PLATFORM_REQUIREMENT = '- Windows 10 or 11, x64.'
    GRAPHICS_REQUIREMENT = '- Direct3D 12 or Vulkan graphics adapter (DX12 and Vulkan backends).'
    RUNTIME_REQUIREMENT = "- $crtRequirement"
    PLATFORM_NOTES = 'This archive contains the Windows x64 engine and launcher executables. The launcher GUI uses eframe with the Glow backend.'
    EXE_SUFFIX = '.exe'
    QUICK_START_COMMANDS = $windowsQuickStart
    ENGINE_COMMAND_EXAMPLES = $windowsEngineExamples
    VERIFICATION_EXAMPLES = $windowsVerification
}
$quickstartTokens = @{
    VERSION = $version
    PLATFORM_TITLE = 'Windows x64'
    PLATFORM_NOTES = 'Windows 10 or 11, x64. Real winmm audio output is enabled on this platform. The launcher GUI uses OpenGL through eframe.'
    LAUNCHER_COMMAND = '     .\opensoulbringer-launcher.exe'
    LAUNCHER_CHECKS = $windowsLauncherChecks
    ENGINE_COMMANDS = $windowsEngineCommands
}

Render-ReleaseTemplate -TemplatePath (Join-Path $repoRoot 'docs\release\README.template.md') -OutputPath (Join-Path $distDir 'README.md') -Tokens $readmeTokens
Render-ReleaseTemplate -TemplatePath (Join-Path $repoRoot 'docs\release\QUICKSTART.template.txt') -OutputPath (Join-Path $distDir 'QUICKSTART.txt') -Tokens $quickstartTokens

$trackedConfig = Join-Path $repoRoot 'config.example.toml'
if (-not (Test-Path -LiteralPath $trackedConfig -PathType Leaf)) {
    throw "Missing tracked config example: $trackedConfig"
}
Copy-Item -LiteralPath $trackedConfig -Destination (Join-Path $distDir 'config.example.toml') -Force
$trackedLicense = Join-Path $repoRoot 'LICENSE'
if (-not (Test-Path -LiteralPath $trackedLicense -PathType Leaf)) {
    throw "Missing tracked license file: $trackedLicense"
}
Copy-Item -LiteralPath $trackedLicense -Destination (Join-Path $distDir 'LICENSE') -Force

$trackedDocs = [ordered]@{
    'PLAY_GUIDE.md' = Join-Path $repoRoot 'docs\PLAY_GUIDE.md'
    'FEATURE_MATRIX.md' = Join-Path $repoRoot 'docs\FEATURE_MATRIX.md'
    'PARITY_MATRIX.md' = Join-Path $repoRoot 'docs\PARITY_MATRIX.md'
    'DATA_POLICY.md' = Join-Path $repoRoot 'docs\DATA_POLICY.md'
    'THIRD_PARTY_NOTICES.md' = Join-Path $repoRoot 'docs\THIRD_PARTY_NOTICES.md'
    'RELEASE_CHECKLIST.md' = Join-Path $repoRoot 'docs\RELEASE_CHECKLIST.md'
}
foreach ($entry in $trackedDocs.GetEnumerator()) {
    if (-not (Test-Path -LiteralPath $entry.Value -PathType Leaf)) {
        throw "Missing tracked release document: $($entry.Value)"
    }
    Copy-Item -LiteralPath $entry.Value -Destination (Join-Path $distDir $entry.Key) -Force
}

$distEngine = Join-Path $distDir 'opensoulbringer.exe'
$distLauncher = Join-Path $distDir 'opensoulbringer-launcher.exe'
foreach ($exe in @($distEngine, $distLauncher)) {
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) {
        throw "Missing expected dist binary: $exe"
    }
}
$engineInfo = Get-Item -LiteralPath $distEngine
$launcherInfo = Get-Item -LiteralPath $distLauncher
$engineHash = (Get-FileHash -LiteralPath $distEngine -Algorithm SHA256).Hash.ToLowerInvariant()
$launcherHash = (Get-FileHash -LiteralPath $distLauncher -Algorithm SHA256).Hash.ToLowerInvariant()
$runtimeKind = if ($Crt -eq 'static') { 'msvc-static-crt' } else { 'msvc-dynamic-crt' }
$manifest = [ordered]@{
    manifest_version = 1
    package = 'opensoulbringer'
    package_version = $version
    config_schema_version = $configSchemaVersion
    target = 'windows-x64'
    runtime = $runtimeKind
    runtime_label = $crtLabel
    crt = $Crt
    crt_label = $crtLabel
    git_commit = $gitCommit
    git_dirty = $gitDirty
    git_dirty_file_count = $gitDirtyCount
    engine = [ordered]@{
        file = 'opensoulbringer.exe'
        size_bytes = $engineInfo.Length
        sha256 = $engineHash
    }
    launcher = [ordered]@{
        file = 'opensoulbringer-launcher.exe'
        size_bytes = $launcherInfo.Length
        sha256 = $launcherHash
    }
}
$manifestText = ($manifest | ConvertTo-Json -Depth 4)
$manifestPath = Join-Path $distDir 'version.json'
Write-DistText -Path $manifestPath -Content $manifestText

$manifestReload = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
if ([int]$manifestReload.manifest_version -ne 1) {
    throw "Version manifest mismatch: manifest_version is '$($manifestReload.manifest_version)', expected 1."
}
if ([string]$manifestReload.package_version -ne $version) {
    throw "Version manifest mismatch: package_version is '$($manifestReload.package_version)', expected '$version'."
}
if ([int]$manifestReload.config_schema_version -ne $configSchemaVersion) {
    throw "Version manifest mismatch: config_schema_version is '$($manifestReload.config_schema_version)', expected $configSchemaVersion."
}
if ([string]$manifestReload.git_commit -ne $gitCommit) {
    throw "Version manifest mismatch: git_commit is '$($manifestReload.git_commit)', expected '$gitCommit'."
}
$engineReloadHash = (Get-FileHash -LiteralPath $distEngine -Algorithm SHA256).Hash.ToLowerInvariant()
$launcherReloadHash = (Get-FileHash -LiteralPath $distLauncher -Algorithm SHA256).Hash.ToLowerInvariant()
if ([string]$manifestReload.engine.sha256 -ne $engineReloadHash -or [int64]$manifestReload.engine.size_bytes -ne $engineInfo.Length) {
    throw 'Version manifest mismatch: engine size or SHA-256 does not match opensoulbringer.exe.'
}
if ([string]$manifestReload.launcher.sha256 -ne $launcherReloadHash -or [int64]$manifestReload.launcher.size_bytes -ne $launcherInfo.Length) {
    throw 'Version manifest mismatch: launcher size or SHA-256 does not match opensoulbringer-launcher.exe.'
}

$preChecksumFiles = @(
    'opensoulbringer.exe',
    'opensoulbringer-launcher.exe',
    'config.example.toml',
    'README.md',
    'QUICKSTART.txt',
    'PLAY_GUIDE.md',
    'FEATURE_MATRIX.md',
    'PARITY_MATRIX.md',
    'DATA_POLICY.md',
    'THIRD_PARTY_NOTICES.md',
    'RELEASE_CHECKLIST.md',
    'LICENSE',
    'version.json'
)
$expectedFiles = @($preChecksumFiles + @('SHA256SUMS.txt'))
foreach ($name in $preChecksumFiles) {
    $path = Join-Path $distDir $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Missing expected dist file: $path"
    }
}
$unexpected = @(Get-ChildItem -LiteralPath $distDir -File | Where-Object { $_.Name -notin $expectedFiles } | Sort-Object Name)
if ($unexpected.Count -gt 0) {
    $names = ($unexpected | ForEach-Object { $_.Name }) -join ', '
    throw "Unexpected file(s) in dist folder: $names"
}

$distFiles = Get-ChildItem -LiteralPath $distDir -File | Where-Object { $_.Name -ne 'SHA256SUMS.txt' } | Sort-Object Name
$sumLines = [System.Collections.Generic.List[string]]::new()
foreach ($file in $distFiles) {
    $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    $sumLines.Add(("{0}  {1}  {2}" -f $hash, $file.Length, $file.Name))
}
$sumPath = Join-Path $distDir 'SHA256SUMS.txt'
Write-DistText -Path $sumPath -Content ($sumLines -join "`n")

foreach ($name in $expectedFiles) {
    $path = Join-Path $distDir $name
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) {
        throw "Missing expected dist file after checksum generation: $path"
    }
}
$verifiedSums = @(Get-Content -LiteralPath $sumPath | Where-Object { $_ -match '\S' })
if ($verifiedSums.Count -ne ($expectedFiles.Count - 1)) {
    throw "SHA256SUMS.txt has $($verifiedSums.Count) lines, expected $($expectedFiles.Count - 1)."
}
foreach ($line in $verifiedSums) {
    if ($line -notmatch '^([0-9a-f]{64})  (\d+)  (.+)$') {
        throw "Malformed SHA256SUMS.txt line: $line"
    }
    $expectedHash = $Matches[1]
    $expectedSize = [int64]$Matches[2]
    $fileName = $Matches[3]
    $filePath = Join-Path $distDir $fileName
    if (-not (Test-Path -LiteralPath $filePath -PathType Leaf)) {
        throw "SHA256SUMS.txt names a missing dist file: $fileName"
    }
    $actualInfo = Get-Item -LiteralPath $filePath
    $actualHash = (Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualInfo.Length -ne $expectedSize -or $actualHash -ne $expectedHash) {
        throw "SHA256SUMS.txt mismatch for $fileName."
    }
}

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
