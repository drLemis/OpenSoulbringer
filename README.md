# OpenSoulbringer

[![Latest release](https://img.shields.io/github/v/release/drLemis/OpenSoulbringer?sort=semver)](https://github.com/drLemis/OpenSoulbringer/releases/latest)
[![License: MIT](https://img.shields.io/github/license/drLemis/OpenSoulbringer)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20%7C%20macOS-blue)](#platforms)
[![CI](https://github.com/drLemis/OpenSoulbringer/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/drLemis/OpenSoulbringer/actions/workflows/ci.yml)
[![Rust edition](https://img.shields.io/badge/Rust-2024-orange?logo=rust)](https://www.rust-lang.org/)
OpenSoulbringer is a clean-room Rust reimplementation of the Soulbringer
(2000, Gremlin Interactive) game engine. It loads a legal original Soulbringer
installation without changes. The project targets faithful gameplay, data,
and visual behavior.

**OpenSoulbringer does not contain original Soulbringer game data.** You must
supply your own legal installation.

## Download latest

[![Download for Windows](https://img.shields.io/badge/Download-Windows%20x64-0078D6?style=for-the-badge&logo=windows&logoColor=white)](https://github.com/drLemis/OpenSoulbringer/releases/latest/download/opensoulbringer-0.2.0-windows-x64.zip)

[![Download for Linux](https://img.shields.io/badge/Download-Linux%20x64-FCC624?style=for-the-badge&logo=linux&logoColor=black)](https://github.com/drLemis/OpenSoulbringer/releases/latest/download/opensoulbringer-0.2.0-linux-x64.tar.gz)

[![Download for macOS](https://img.shields.io/badge/Download-macOS%20Universal-000000?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/drLemis/OpenSoulbringer/releases/latest/download/opensoulbringer-0.2.0-macos-universal.tar.gz)

[![All releases](https://img.shields.io/badge/All%20releases-GitHub-181717?style=for-the-badge&logo=github&logoColor=white)](https://github.com/drLemis/OpenSoulbringer/releases/latest)

Archives contain the engine, launcher, `LICENSE`, `version.json`,
`SHA256SUMS.txt`, and release docs. No original game data is included.
Checksums and release notes are on the [Releases page](https://github.com/drLemis/OpenSoulbringer/releases/latest).

Quick links: [Play Guide](docs/PLAY_GUIDE.md) | [Feature Matrix](docs/FEATURE_MATRIX.md) | [Parity Matrix](docs/PARITY_MATRIX.md) | [Release Notes](docs/releases/v0.2.0.md) | [Report an Issue](https://github.com/drLemis/OpenSoulbringer/issues)

## 0.2.0 release status

Version 0.2.0 is a playable preview release, not a parity-complete release.
The main game loop is playable from the launcher or engine command line. The
default test suite passes and the deterministic replay tools work. The 2%
frame-parity gate is not met yet.

| Summary | Status |
|---|---|
| Playable opening slice | Supported: New Game, ferry intro, pier, dialogue, combat, inventory, character screen, doors, saves |
| Default automated test suite | Pass on Windows x64 |
| Pixel parity gate | Not met: `eriv` capture frame about 67.8%, main-menu sample about 34.0% |
| Original script closure for normal play | Met: 267 of 267 corpus action commands routed |
| Multi-platform desktop builds | Windows x64, Linux x64, and macOS universal |
| Real audio output | Windows only in 0.2.0, Linux and macOS use a silent fallback |
| Remaining major systems | Epilogue and credits, exact magic/trade/journal fidelity polish, parity closure |

See `docs/FEATURE_MATRIX.md` for the full feature matrix and
`docs/PARITY_MATRIX.md` for the full parity matrix.

## Platforms

Tier 1 release targets are the three desktop systems that run the windowed
game. The 0.2.0 build and packaging scripts cover these targets.

| Platform | Target | Renderer | Status in 0.2.0 |
|---|---|---|---|
| Windows 10 or 11 x64 | `x86_64-pc-windows-msvc` | Direct3D 12 or Vulkan | Primary platform. Full test suite and release build pass. The release workflow builds the archive. Real `winmm` audio works. |
| Linux x64 | `x86_64-unknown-linux-gnu` (glibc 2.31+) | Vulkan | GNU/Linux build targeting glibc 2.31 or newer. Windowed play uses X11 or Wayland. The release workflow builds the archive. Audio uses the silent fallback. |
| macOS Intel and Apple Silicon | Universal `x86_64` + `aarch64` | Metal | The release workflow builds a universal archive on macOS. Audio uses the silent fallback. |

Other platform notes:

- Linux x64 also covers Steam Deck and SteamOS in desktop mode. Those systems
  need a working Vulkan driver and a desktop session.
- Windows ARM64 can run the Windows x64 build through x64 emulation. A native
  ARM64 build is not a 0.2.0 release target.
- Linux ARM64, FreeBSD, and mobile systems are source-build experiments or
  out of scope for 0.2.0.
- macOS builds need macOS 12 or newer for the universal binary target used by
  the release workflow.
- The optional launcher GUI uses `eframe` with the Glow backend and `rfd` for
  folder selection. On Linux it uses X11 or Wayland and the XDG desktop portal.
- The engine needs FFmpeg for the intro video and other Bink cutscenes. Set
  `OPENSOULBRINGER_FFMPEG`, place `ffmpeg` beside the engine executable, or
  add it to `PATH`.

## Quick start

1. Extract the release archive for your platform.
2. Start `opensoulbringer-launcher.exe` on Windows or
   `./opensoulbringer-launcher` on Linux and macOS.
3. Select your Soulbringer installation folder in the setup page. You can also
   pass `--data-root <DIR>` to the launcher or engine.
4. Use `--portable` to keep `config.toml` beside the executables. Without
   `--portable`, the launcher and engine use the platform config directory.
5. Keep saves outside the original installation with `--save-dir <DIR>` or
   `[save] dir` in `config.toml`.

Example engine launch:

```powershell
# Windows PowerShell
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --save-dir "$env:TEMP\opensoulbringer-save"
```

```bash
# Linux or macOS
./opensoulbringer play --data-root "/path/to/Soulbringer" --save-dir "$HOME/opensoulbringer-save"
```

Play controls, screens, camera modes, combat rules, and save behavior are in
`docs/PLAY_GUIDE.md`. Press `Esc` for Options, `I` for Inventory, `C` for
Character, `J` for Journal, `M` for Combos, `F5` for Save, and `F6` for Load.
New Game starts on the `eriv` boat and runs the ferry intro. The `.` key
fast-forwards an active cutscene and applies its remaining effects. Left click
moves or acts on the hovered world target.
Right mouse drag orbits the camera.

### Launcher and configuration

The launcher binary runs headless by default. Build it with the optional
`launcher` feature to include the `eframe` GUI.

```powershell
# Headless checks (Windows paths shown).
.\opensoulbringer-launcher.exe --help
.\opensoulbringer-launcher.exe --validate-root 'C:\path\to\Soulbringer'
.\opensoulbringer-launcher.exe --print-command --config .\config.example.toml --data-root 'C:\path\to\Soulbringer'

# GUI from a source build.
cargo run --bin opensoulbringer-launcher --features launcher -- --config C:\path\to\config.toml
```

Config path selection order:

1. `--config <PATH>`
2. `OPENSOULBRINGER_CONFIG`
3. `--portable` (`config.toml` beside the executable)
4. Platform config directory:
   - Windows: `%APPDATA%\OpenSoulbringer\config.toml`
   - Linux: `$XDG_CONFIG_HOME/OpenSoulbringer/config.toml` or
     `~/.config/OpenSoulbringer/config.toml`
   - macOS: `~/Library/Application Support/OpenSoulbringer/config.toml`

The launcher and engine share this TOML config (`schema_version = 1`,
profiles, and `[qol]` options). `config.example.toml` lists every setting with
its default. Diagnostic logs use the platform log directory:

- Windows: `%LOCALAPPDATA%\OpenSoulbringer\logs\`
- Linux: `$XDG_STATE_HOME/OpenSoulbringer/logs/` or
  `~/.local/state/OpenSoulbringer/logs/`
- macOS: `~/Library/Logs/OpenSoulbringer/logs/`

`OPENSOULBRINGER_LOG_DIR` overrides the log directory.
`OPENSOULBRINGER_LOG_DISABLED=1` disables log writes.

### Engine commands

```powershell
.\opensoulbringer.exe --version
.\opensoulbringer.exe --help

# Windowed play on a map.
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv

# Headless smoke run.
.\opensoulbringer.exe play --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "$env:TEMP\opensb-save"

# Deterministic headless replay with checkpoint JSON and PNG frames.
.\opensoulbringer.exe replay --data-root 'C:\path\to\Soulbringer' --map eriv --seed 0 --ticks 2 --checkpoint-ticks 2 --checkpoint-dir "$env:TEMP\opensb-check" --frames-dir "$env:TEMP\opensb-check" --parity --quiet

# Inspect original data formats.
.\opensoulbringer.exe inspect --help
```

`play` accepts `--config`, `--portable`, `--profile`, `--data-root`,
`--set key=value`, `--backend <auto|d3d12|vulkan|metal>`, `--width`, `--height`,
`--windowed`, `--headless`, `--save-dir`, `--language`, `--map`, `--load`,
`--seed`, `--auto-quit-after-ticks`, `--skip-intro`,
`--camera <save|default|capture|follow>`, and `--parity`.

`replay` accepts `--inputs <FILE>`, `--checkpoint-dir`, `--frames-dir`,
`--checkpoint-ticks`, `--ticks`, `--seed`, `--map`, `--load`, `--camera`,
`--save-on-exit`, `--render`, `--width`/`--height`, `--menu`,
`--menu-screen`, and `--parity`. See `docs/notes/replay-events.md` for input
script syntax and output layout.

Exit codes are `0` for success, `2` for a CLI/config error or `--parity`
rejection, and `1` for a runtime failure. `--parity` rejects any active
parity-affecting setting.

## Feature matrix

Status values are **implemented**, **partial**, **core only**, and **not
implemented**. The authoritative matrix is `docs/FEATURE_MATRIX.md`.

| Area | Status | Summary |
|---|---|---|
| Data formats and scripts | Implemented | Reads original data root, scripts, maps, textures, sprites, objects, saves, localization, and audio assets. Script closure covers normal play. |
| Launcher, config, and replay | Implemented | Headless launcher, GUI setup wizard, schema 1 TOML profiles, deterministic replay, data inspection, parity guard, diagnostics |
| Movement, camera, and input | Implemented | Keyboard and click movement, collision, follow and script cameras, HUD clicks, cursor states, stable RMB drag, movement-click sparkle |
| World interaction and inventory | Partial | Pickup, drop, examine, containers, doors, keys, carts, equip, unequip, filters, character advancement, and shop/trade screens. Item icons, bags, container browsing, and exact screen art remain open. |
| Dialogue and cutscenes | Partial | Voiced dialogue with part timing and choices, stale-row cleanup, scripted camera and fades, fast-forward cutscene skip, intro video, and smooth windowed presentation interpolation. Some art, timing, and animation details remain approximate. |
| Combat and combos | Partial | Targeting, action profiles, attack animation phases, enemy aggro and retaliation, action sidebar, 15-action combos, death and game-over flow. Exact timing, collision shapes, and status fidelity remain open. |
| RPG systems | Partial | Inventory, equipment, character stats, journal and typed quest log, all-map VIG polling, 13-school spell catalog and spell screen, casting and statuses, Seculorum, and shop/trade screens. Exact magic and trade fidelity, teacher flow, and quantity dialogs remain open. |
| Saves | Partial | Slot screens, confirmation flow, atomic writes, backups, quicksave, untouched original save preservation, generated `s_live.json` sidecar. `s_ai.sav` body remains opaque or minimal. |
| Audio | Partial | Windows `winmm` mixer with music, SFX, voice, ambient `wsfx`, and cutscene audio sync. Linux and macOS use silent audio in 0.2.0. 3D pan and reverb remain open. |
| Debug console and presentation options | Implemented | Paused in-game debug console (`docs/notes/debug-console.md`), opt-in UI text scale and contrast with launcher controls (`docs/notes/text-readability.md`), and smooth windowed interpolation | Default present parity is unchanged |
| Rendering and HUD | Partial | Full scene composition, character profiles, snow, HUD, cursor, fade overlay, and launcher present pass. Pixel parity remains open. |
| Mod support and texture upscaling | Not implemented | Deferred to later work. |

## Parity matrix

The parity gate requires fewer than 2% differing pixels at 640x480 with
tolerance 2. The authoritative matrix is `docs/PARITY_MATRIX.md`.

| Checkpoint or sample | Frame diff | Gate |
|---|---:|---|
| `main-menu` (interim sample) | 33.9951% | Fail |
| `eriv-arrival` with `--camera capture` | 67.7702% | Fail |
| `eriv` save-1 full frame, save camera | 71.84% | Fail |
| Remaining 8 manifest checkpoints | Pending or missing capture | Fail |
| Synthetic CPU reference vs GPU scene | 0.0% | Pass |

Behavioral parity is broader than the frame gate. Most manual quick-start
actions work in 0.2.0. The full manual route still needs epilogue and credits,
exact magic/trade/journal fidelity polish, and final acceptance work.
The active pixel residuals are tracked in `docs/BUGS.md`. The full manual
audit is in `docs/reference/manual-parity.md`.

## Build from source

Prerequisites:

- Stable Rust with edition 2024 support.
- Windows: the MSVC build tools and `lld-link` on `PATH` for the configured
  fast linker.
- Linux: a C linker, X11 or Wayland runtime libraries, and Vulkan for
  windowed play.
- macOS: Xcode command line tools. Build both Apple targets and combine them
  with `lipo` for a universal binary.
- Python 3.11+ with Pillow and numpy for parity tools and original-data tests.

```powershell
cargo build --release --features launcher
cargo test --lib --tests -- --test-threads=1
cargo run -- --help
cargo run -- inspect --help
```

`--features launcher` compiles the optional launcher GUI. Default builds stay
lean and produce a headless-capable launcher binary.

Original-data tests stay ignored by default. Compile them with
`--features real-data` and set `SOULBRINGER_GAME_DIR` to a legal installation:

```powershell
$env:SOULBRINGER_GAME_DIR = 'C:\path\to\Soulbringer'
cargo test --features real-data --test real_data -- --ignored --nocapture
cargo test --features real-data --test research_audit -- --ignored --nocapture
```

Some local ignored tests can fail against a modified local `save-1` or a
pre-existing object-triangle assertion. Use a clean save layout for release
checks.

### Build release archives

Windows static-CRT ZIP:

```powershell
pwsh -NoProfile -File scripts\build_dist.ps1
```

Linux and macOS staging script:

```bash
# Linux x64 build targeting glibc 2.31 or newer.
# Requires zig on PATH and cargo-zigbuild (cargo install --locked cargo-zigbuild).
scripts/build_dist.sh --target x86_64-unknown-linux-gnu --platform linux-x64 --zigbuild-glibc 2.31

# macOS universal staging after building both targets with cargo and lipo.
scripts/build_dist.sh --skip-build --binary-dir stage --platform macos-universal
```

Each script writes a platform folder under `dist/`, `version.json`,
`SHA256SUMS.txt`, `LICENSE`, the tracked release documents, and a compressed
archive. The GitHub Actions release workflow runs the same packaging for
Windows x64, Linux x64, and macOS universal on a `v*` tag.

### Verification tools

```powershell
python tools/parity_run.py --list
python tools/parity_run.py --only main-menu,eriv-arrival --write-diff --json
python tools/frame_diff.py original.png actual.png --threshold 2 --tolerance 2 --json
python tools/test_frame_diff.py
python tools/test_parity_run.py
```

The manifest is `parity/checkpoints.toml` and replay inputs live in
`parity/inputs/`. Local captures stay under `captures/` or
`$OPENSOULBRINGER_PARITY_DIR` and are never committed.

## Data policy and license

OpenSoulbringer is licensed under the MIT License. See `LICENSE` and
`THIRD_PARTY_NOTICES.md`.

Original game files, extracted assets, reference screenshots, and save files
stay outside version control. The distribution scripts never copy files from a
game installation, `captures/`, or local capture directories.
`docs/DATA_POLICY.md` defines the write policy for config, logs, saves, and
diagnostics.

## Documentation

- `docs/PLAY_GUIDE.md` - player quick start, controls, screens, cameras, saves,
  and known limits.
- `docs/FEATURE_MATRIX.md` - feature status by system and platform.
- `docs/PARITY_MATRIX.md` - frame and behavior parity status, gate results,
  and open blockers.
- `docs/releases/v0.2.0.md` - 0.2.0 release notes.
- `docs/STATUS.md` - current development dashboard and verification commands.
- `docs/ARCHITECTURE.md` - module map, dependency direction, and test seams.
- `docs/FORMATS.md` and `docs/SCRIPT_LANG.md` - data format and script
  references.
- `docs/RENDERER_API.md` - renderer DLL export and engine-operation reference.
- `docs/BUGS.md` - parity, fidelity, and robustness bug log.
- `docs/notes/` - implementation and research notes, including
  `parity-report.md`, `render3d-wave3.md`, `hud-clicks.md`, `cursor-input.md`,
  `close-range-combat.md`, and `start-transitions.md`.
- `docs/reference/manual-parity.md` - clean-room manual fact audit.
- `docs/notes/distribution.md` - packaging details and verification records.
- `docs/RELEASE_CHECKLIST.md` - release verification checklist.
- `tools/README.md` - frame-diff, parity runner, and reference tools.
- `ghidra/README.md` - Ghidra notes and analysis scripts.
- `parity/checkpoints.toml` and `parity/inputs/` - parity manifest and replay
  inputs.
