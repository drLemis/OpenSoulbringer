# OpenSoulbringer

Clean-room Rust reimplementation of the Soulbringer (2000, Gremlin Interactive) game engine. The target is a program that loads the original `data/` folder without changes and reproduces the original gameplay and visual output.

## Status

Phases 0 through 4 are complete. Phase 5 is mostly complete: the engine has a playable loop, deterministic headless replay, windowed play, text/UI screens, the shared config and launcher (headless plus feature-gated GUI), the `D3d7Lib` adapter, and the audio/cutscene backend. Phase 6 is in progress: scripts are closed with zero unsupported normal-play commands, saves are hardened, the first opt-in QoL batch and UI screens are implemented, and the oblique terrain/object/sprite/HUD renderer is being tuned against the original. The 2% frame-parity gate is not yet met: the `eriv` full frame with the capture camera differs by about 67.8% at tolerance 2, and the main menu differs by about 35%. See `docs/STATUS.md` for the current dashboard and `docs/notes/parity-report.md` for measured checkpoints. Issue tracking: #38 (Phase 6) with P6.1-P6.8 sub-issues; Phase 5 was #33.

## Quick start

Prerequisites: Rust toolchain, Windows, and Python 3.11+ with Pillow and numpy for the parity tools. Set `SOULBRINGER_GAME_DIR` to the local Soulbringer installation when a command or test needs original data.

```powershell
$env:SOULBRINGER_GAME_DIR = 'C:\path\to\Soulbringer'

cargo build
cargo test --lib --tests
cargo run -- --help
cargo run -- inspect --help
```

Original-data tests are `#[ignore]`d. Run the relevant suites with `--ignored` and `SOULBRINGER_GAME_DIR` set; see `docs/STATUS.md` for the last recorded totals and commands.

### Launcher

The launcher binary is headless by default. The GUI needs the optional `launcher` feature and compiles `eframe`/`egui`/`glow`/`rfd` on first build.

```powershell
# Headless: validate a game root or print the engine command JSON.
cargo run --bin opensoulbringer-launcher -- --help
cargo run --bin opensoulbringer-launcher -- --validate-root $env:SOULBRINGER_GAME_DIR
cargo run --bin opensoulbringer-launcher -- --print-command --config C:\path\to\config.toml

# GUI.
cargo run --bin opensoulbringer-launcher --features launcher -- --config C:\path\to\config.toml
```

Config selection order: `--config <PATH>` > `OPENSOULBRINGER_CONFIG` > `--portable` (`<exe_dir>\config.toml`) > `%APPDATA%\OpenSoulbringer\config.toml`. The launcher and engine share this TOML config (`schema_version = 1`, profiles, `[qol]` options).

### Engine play

```powershell
# Windowed play on a map.
cargo run -- play --data-root $env:SOULBRINGER_GAME_DIR --map eriv

# Load save slot 1 with a chosen camera; skip the intro cutscene.
cargo run -- play --data-root $env:SOULBRINGER_GAME_DIR --load save-1 --camera capture --skip-intro

# Headless smoke run with a temporary save directory and parity guard.
cargo run -- play --data-root $env:SOULBRINGER_GAME_DIR --load save-1 --headless --auto-quit-after-ticks 1 --save-dir $env:TEMP\opensb-save --parity
```

Play accepts `--config`, `--portable`, `--profile`, `--data-root`, `--set key=value`, `--backend <auto|d3d12|vulkan>`, `--width`, `--height`, `--windowed`, `--headless`, `--save-dir`, `--language`, `--map`, `--load`, `--seed`, `--auto-quit-after-ticks`, `--skip-intro`, `--camera <save|default|capture>`, and `--parity`. Severity of exit codes: `0` success, `2` CLI/config error or `--parity` rejection, `1` runtime failure.

### Deterministic replay

`replay` is headless and produces deterministic checkpoint JSON, PNG frames, and `meta.json`:

```powershell
cargo run -- replay `
  --data-root $env:SOULBRINGER_GAME_DIR `
  --inputs parity/inputs/eriv-arrival.txt `
  --load save-1 --camera capture `
  --checkpoint-dir captures\game_loop\eriv-check `
  --frames-dir captures\game_loop\eriv-check `
  --checkpoint-ticks 100 --parity --seed 0 --ticks 100
```

Replay accepts `--inputs <FILE>`, `--checkpoint-dir`, `--frames-dir`, `--checkpoint-ticks`, `--ticks`, `--seed`, `--map`, `--load`, `--camera`, `--save-on-exit`, `--render`, `--width`/`--height`, and `--parity`. Headless play and replay use a null sound backend and ignore QoL present-pass options (window-only presentation settings); `--parity` still rejects every active parity-affecting option before startup. Input script format and output layout are in `docs/notes/game-loop-implementation.md` and `docs/notes/parity-harness.md`.

### Inspect

Format validation still works on one format or the whole game root:

```powershell
cargo run -- inspect --format script --data-root $env:SOULBRINGER_GAME_DIR
cargo run -- inspect --data-root $env:SOULBRINGER_GAME_DIR
```

### Parity tools

```powershell
python tools/parity_run.py --list
python tools/parity_run.py --only main-menu,eriv-arrival --write-diff --json
python tools/frame_diff.py original.png actual.png --threshold 2 --tolerance 2 --json
python tools/test_frame_diff.py
python tools/test_parity_run.py
```

The gate is strictly under 2% differing pixels at 640x480 with `--tolerance 2`. The manifest is `parity/checkpoints.toml` and replay inputs are `parity/inputs/*.txt`. Local captures stay under `captures/` (gitignored): `captures/original/`, `captures/parity/` (or `$OPENSOULBRINGER_PARITY_DIR`), `captures/parity_render3d/`, `captures/game_loop/`, `captures/text/`, `captures/ui/`, `captures/launcher/`, `captures/audio/`, `captures/renderer/`, and `captures/world/`. Original captures and saves are never committed.

## Build speed

Dev builds use `lld-link`, `debug = 0`, and `codegen-units = 16` for fast local rebuilds. Measurements and alternatives are in `docs/notes/build-speed.md`. When you need source line information for a debug session, override the profile for one command:

```powershell
cargo build --config 'profile.dev.debug="line-tables-only"'
```

The `lld-link` setting in `.cargo/config.toml` requires `lld-link` in `PATH`. The launcher GUI is optional: `eframe`, `egui/glow`, and `rfd` compile only with `--features launcher`, so default builds, tests, and the headless launcher stay free of GUI dependencies. The first feature build takes about a minute on the reference machine.

## Data policy

Original game files, extracted assets, reference screenshots, and save files stay outside version control. Set `SOULBRINGER_GAME_DIR` to the local Soulbringer installation when tools or tests need original data. Use `--save-dir` or `[save] dir` for test and development saves so that the original installation is not modified. Local captures, parity frames, and diff images are gitignored under `captures/` or `$OPENSOULBRINGER_PARITY_DIR`.

## Documentation

- `docs/STATUS.md` - current status dashboard, feature matrix, parity metrics, verification commands, limitations, and issue pointers.
- `docs/ARCHITECTURE.md` - module map, dependency direction, and test seams.
- `docs/FORMATS.md` - format reference.
- `docs/SCRIPT_LANG.md` - script language reference.
- `docs/RENDERER_API.md` - authoritative renderer DLL export and engine-operation reference.
- `docs/BUGS.md` - parity, fidelity, and robustness bug log.
- `docs/notes/` - implementation and research notes; start with `stage-6-plan.md`, `game-loop-implementation.md`, `launcher-implementation.md`, `render3d-wave3.md`, `render-parity.md`, and `parity-report.md`.
- `docs/reference/` - Phase 0 reference summaries and `manual-parity.md` / `manual-parity-data.json` (clean-room facts extracted from the printed manual, see `DATA_POLICY.md`).
- `docs/setup/` - environment, installation, and launch notes.
- `tools/README.md` - frame-diff, parity runner, and reference-scene tools.
- `ghidra/README.md` - Ghidra notes and analysis scripts for the original binaries.
- `parity/checkpoints.toml` and `parity/inputs/` - committed parity manifest and replay inputs.
