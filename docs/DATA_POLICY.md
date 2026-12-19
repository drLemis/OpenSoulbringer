# OpenSoulbringer Data Policy

Status: release policy, 2026-12-19. This policy applies to the OpenSoulbringer
source tree and to all 0.2.0 release folders and archives for Windows x64,
Linux x64, and macOS universal.

## Original game data

OpenSoulbringer is a clean-room reimplementation of the Soulbringer (2000,
Gremlin Interactive) game engine. The distribution does not include original
Soulbringer game data, save files, captures, streams, or asset-bearing files.

The user must supply a legal Soulbringer installation. The required layout has
at least:

- `data/nwobj.dat`
- `data/maps.dat`
- `data/script/*.s`
- `levels/`

The distribution files are the engine and launcher binaries, example config,
license, user docs, feature and parity matrices, release checklist, version
manifest, and checksum list. None of these files contain original game data.

## Access to the game installation

- Root validation reads only. The launcher does not write to the selected game
  installation.
- The launcher reads `flags.dat`, `data/soul.opt`, and `data/lang.dat` for
  display and optional reference values. The launcher does not write these
  files.
- The engine reads game data from the selected root. With the default
  `[save] dir = ""` and no `--save-dir`, the engine uses
  `<game>/data/save`, which matches the original layout. Set `[save] dir` in
  the config or pass `--save-dir <DIR>` to keep saves away from the
  installation.
- Save backups are enabled by default (`[save] backups = true`). Backups use a
  `.bak` suffix beside the replaced save file.
- Config writes use atomic temp-file replacement and keep a `.bak` copy of the
  previous valid config file.

## Config and log locations

Platform config directories:

- Windows: `%APPDATA%\OpenSoulbringer\config.toml`
- Linux: `$XDG_CONFIG_HOME/OpenSoulbringer/config.toml` when
  `XDG_CONFIG_HOME` is absolute, otherwise
  `$HOME/.config/OpenSoulbringer/config.toml`
- macOS: `$HOME/Library/Application Support/OpenSoulbringer/config.toml`

Portable config with `--portable` uses `<exe_dir>/config.toml`. Explicit
config uses `--config <PATH>` or `OPENSOULBRINGER_CONFIG`.

Platform log directories:

- Windows: `%LOCALAPPDATA%\OpenSoulbringer\logs\`
- Linux: `$XDG_STATE_HOME/OpenSoulbringer/logs/` when `XDG_STATE_HOME` is
  absolute, otherwise `$HOME/.local/state/OpenSoulbringer/logs/`
- macOS: `$HOME/Library/Logs/OpenSoulbringer/logs/`

Set `OPENSOULBRINGER_LOG_DIR` to override the log directory. Set
`OPENSOULBRINGER_LOG_DISABLED=1` to disable diagnostic log writes.

The legacy `APPDATA` and `LOCALAPPDATA` environment variables still override
the default config and log roots when set on non-Windows systems.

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
scripts do not copy files from the game installation, `captures/`, or local
capture directories.

## Project license

OpenSoulbringer is licensed under the MIT License. See `LICENSE` in the
repository and in each distribution archive. `THIRD_PARTY_NOTICES.md` records
direct dependency versions and license expressions from `cargo metadata`.
Cargo.lock records the full locked dependency graph. The full text of the MIT
license applies to OpenSoulbringer source and binaries.
