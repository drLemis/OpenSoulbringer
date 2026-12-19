# OpenSoulbringer {{VERSION}} - {{PLATFORM_TITLE}}

OpenSoulbringer is a clean-room reimplementation of the Soulbringer
(2000, Gremlin Interactive) game engine. It loads a legal original Soulbringer
installation without changes.

**This release does not contain original Soulbringer game data.** You must
point it at your own legal Soulbringer installation. The launcher reads the
installation only during validation. The engine reads game data from the root
you select.

## Requirements

{{PLATFORM_REQUIREMENT}}
{{GRAPHICS_REQUIREMENT}}
{{RUNTIME_REQUIREMENT}}
- A legal Soulbringer installation with at least:
  - `data/nwobj.dat`
  - `data/maps.dat`
  - `data/script/*.s`
  - `levels/`
- Optional: FFmpeg for the intro video and other Bink cutscenes. Set
  `OPENSOULBRINGER_FFMPEG`, place `ffmpeg` (`ffmpeg.exe` on Windows) beside the
  engine executable, or add `ffmpeg` to `PATH`.

## Contents

| File | Purpose |
|---|---|
| `opensoulbringer{{EXE_SUFFIX}}` | Engine (`play`, `replay`, `inspect`) |
| `opensoulbringer-launcher{{EXE_SUFFIX}}` | Launcher GUI and headless modes |
| `config.example.toml` | Example configuration matching schema version 1 |
| `QUICKSTART.txt` | Short quick-start text |
| `PLAY_GUIDE.md` | Player controls, screens, saves, combat, and known limits |
| `FEATURE_MATRIX.md` | Feature status by system and platform |
| `PARITY_MATRIX.md` | Pixel and behavior parity status |
| `DATA_POLICY.md` | Data, write, config, log, and license policy |
| `THIRD_PARTY_NOTICES.md` | Dependency versions and license metadata |
| `RELEASE_CHECKLIST.md` | Release verification checklist |
| `LICENSE` | MIT License |
| `version.json` | Release manifest: version, config schema, commit, and hashes |
| `SHA256SUMS.txt` | SHA-256, byte size, and file name for each file |
| `README.md` | This file |

OpenSoulbringer is licensed under the MIT License. See `LICENSE` and
`THIRD_PARTY_NOTICES.md`.

{{PLATFORM_NOTES}}

## Quick start

1. Keep both executables in the same folder. The launcher finds the sibling
   engine by default.
2. Start `opensoulbringer-launcher{{EXE_SUFFIX}}`. On first run, select your
   Soulbringer folder in the setup page, or pass `--data-root` explicitly.
3. Use `--portable` to store `config.toml` beside the executables.
4. Optional: copy `config.example.toml` to the app config directory and edit
   `[data] root`.

{{QUICK_START_COMMANDS}}

The launcher and engine share the TOML config (`schema_version = 1`,
profiles, and `[qol]` options). Selection order is `--config <PATH>` >
`OPENSOULBRINGER_CONFIG` > `--portable` > platform config directory.

## Engine commands

{{ENGINE_COMMAND_EXAMPLES}}

Exit codes are `0` for success, `2` for a CLI/config error or `--parity`
rejection, and `1` for a runtime failure.

`--parity` rejects any active parity-affecting setting, such as non-default
`[render]`, `[display]`, or `[qol]` values.

## Configuration and logs

Config and log locations:

- Windows config: `%APPDATA%\OpenSoulbringer\config.toml`
- Windows logs: `%LOCALAPPDATA%\OpenSoulbringer\logs\`
- Linux config: `$XDG_CONFIG_HOME/OpenSoulbringer/config.toml` or
  `~/.config/OpenSoulbringer/config.toml`
- Linux logs: `$XDG_STATE_HOME/OpenSoulbringer/logs/` or
  `~/.local/state/OpenSoulbringer/logs/`
- macOS config: `~/Library/Application Support/OpenSoulbringer/config.toml`
- macOS logs: `~/Library/Logs/OpenSoulbringer/logs/`

`OPENSOULBRINGER_CONFIG` selects an explicit config file.
`OPENSOULBRINGER_LOG_DIR` overrides the log directory.
`OPENSOULBRINGER_ENGINE` overrides engine executable discovery.
`SOULBRINGER_GAME_DIR` sets the game root for commands and tests.

Saves default to `<game>/data/save`. Use `--save-dir <DIR>` or `[save] dir`
to keep saves outside the original installation. The launcher never writes to
the game installation.

## Release status

This 0.2.0 release is a playable preview, not parity-complete. The default
test suite passes and the main game loop is playable. The 2% frame-parity gate
is not met. `FEATURE_MATRIX.md` and `PARITY_MATRIX.md` list exact status.

Key limitations in 0.2.0:

- Pixel parity gate not met. The `eriv` capture-camera frame differs by about
  67.8%, and the main-menu sample differs by about 34.0%.
- Epilogue and credits, exact magic/trade/journal fidelity polish, and full
  parity closure remain open work.
- Real audio output is available on Windows only. Linux and macOS builds use
  a silent Null audio fallback in this release.
- Cutscene video and intro decoding need an external FFmpeg executable.
- Generated saves store live runtime state in an `s_live.json` sidecar. The
  original `s_ai.sav` body remains opaque or minimal.

See `docs/STATUS.md`, `docs/BUGS.md`, and `docs/notes/parity-report.md` in the
source repository for full evidence.

## Verification

{{VERIFICATION_EXAMPLES}}

`SHA256SUMS.txt` uses three whitespace-separated columns:
`<sha256>  <size_bytes>  <filename>`.
