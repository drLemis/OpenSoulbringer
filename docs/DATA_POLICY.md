# OpenSoulbringer Data Policy

Status: release policy, 2026-12-17. This file applies to the OpenSoulbringer
source tree and to the Windows x64 distribution folder and ZIP archive.

## Original game data

OpenSoulbringer is a clean-room reimplementation of the Soulbringer (2000,
Gremlin Interactive) game engine. The distribution does not include original
Soulbringer game data, save files, captures, streams, or asset-bearing files.

The user must supply a legal Soulbringer installation. The required layout has
at least:

- `data\nwobj.dat`
- `data\maps.dat`
- `data\script\*.s`
- `levels\`

The distribution files are the engine and launcher binaries, example config,
user docs, release checklist, version manifest, and checksum list. None of
these files contain original game data.

## Access to the game installation

- Root validation reads only. The launcher does not write to the selected game
  installation.
- The launcher reads `flags.dat`, `data\soul.opt`, and `data\lang.dat` for
  display and optional reference values. The launcher does not write these
  files.
- The engine reads game data from the selected root. With the default
  `[save] dir = ""` and no `--save-dir`, the engine uses
  `<game>\data\save`, which matches the original layout. Set `[save] dir` in
  the config or pass `--save-dir <DIR>` to keep saves away from the
  installation.
- Save backups are enabled by default (`[save] backups = true`). Backups use a
  `.bak` suffix beside the replaced save file.
- Config writes use atomic temp-file replacement and keep a `.bak` copy of the
  previous valid config file.

## Config and log locations

- Default config: `%APPDATA%\OpenSoulbringer\config.toml`.
- Portable config with `--portable`: `<exe_dir>\config.toml`.
- Explicit config with `--config <PATH>` or `OPENSOULBRINGER_CONFIG`.
- Diagnostic logs: `%LOCALAPPDATA%\OpenSoulbringer\logs\` by default, or the
  directory in `OPENSOULBRINGER_LOG_DIR`.
- Set `OPENSOULBRINGER_LOG_DISABLED=1` to disable diagnostic log writes.

## Diagnostic logs

Diagnostic logs are local, capped by size, and rotated to a fixed number of
files. One log entry contains the package version, component, error or panic
summary, optional backtrace or cause summary, and config, data-root, and save
paths.

Diagnostic logs never contain original game asset bytes, save contents, or
capture contents. The log writer accepts summary text and paths only. It does
not read asset files, save files, or capture files.

## Captures and parity evidence

Original captures, saves, streams, frames, and diff images stay outside tracked
files under local `captures/` or `$OPENSOULBRINGER_PARITY_DIR`. The distribution
script does not copy files from the game installation, `captures/`, or local
capture directories.

## Project license status

The repository has no `LICENSE` file as of 2026-12-17. The project license
decision is pending. This document does not grant a license for the
OpenSoulbringer source code or binaries. Do not treat a public preview as a
license grant.

Third-party dependency license information appears in
`THIRD_PARTY_NOTICES.md`. That file records license expressions reported by
`cargo metadata` for the locked dependency versions. It is not legal advice
and does not replace the full license texts of the dependencies.
