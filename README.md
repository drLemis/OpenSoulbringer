# OpenSoulbringer

Clean-room Rust reimplementation of the Soulbringer (2000, Gremlin Interactive) game engine. The target is a program that loads the original `data/` folder without changes and reproduces the original gameplay and visual output.

## Status

Phases 0, 1, 2, and 3 are complete. Phase 0 covered environment setup, original-game launch verification, reference gathering, and project scaffold. Phase 1 delivered documented, validated readers for six original data formats and the `inspect` command. Phase 2 delivered the `.s` parser, script VM, host contract, Ghidra dispatch map, and all-scripts validation. Phase 3 delivered the `D3d7Lib.dll` export analysis, the `wgpu` renderer with headless frame capture and a windowed path, the 640x480 UI canvas, and the frame-diff validation tool. Phase 4 (world and gameplay) is next. See the GitHub issue tracker for the full plan.

## Quick start

```powershell
cargo build
cargo test
cargo run -- --help
cargo run -- inspect --help
```

The binary currently supports `--help`, `--version`, and the `inspect` format-validation command. Game launch options arrive in Phase 5.

Inspect one format or the entire game root:

```powershell
cargo run -- inspect --format script --data-root $env:SOULBRINGER_GAME_DIR
cargo run -- inspect --data-root $env:SOULBRINGER_GAME_DIR
```

Format reference: `docs/FORMATS.md`. Script language reference: `docs/SCRIPT_LANG.md`.

## Build speed

Dev builds use `lld-link`, `debug = 0`, and `codegen-units = 16` for fast local rebuilds. Measurements and alternatives are in `docs/notes/build-speed.md`. When you need source line information for a debug session, override the profile for one command:

```powershell
cargo build --config 'profile.dev.debug="line-tables-only"'
```

The `lld-link` setting in `.cargo/config.toml` requires `lld-link` in `PATH`.

## Data policy

Original game files, extracted assets, reference screenshots, and save files stay outside version control. Set `SOULBRINGER_GAME_DIR` to the local Soulbringer installation when later tools and tests need original data.

## Documentation

- `docs/ARCHITECTURE.md` — module boundaries and test seams.
- `docs/FORMATS.md` — format reference, populated in Phase 1.
- `docs/SCRIPT_LANG.md` — script language reference, populated in Phase 1 and Phase 2.
- `docs/RENDERER_API.md` - authoritative renderer DLL export and engine-operation reference.
- `docs/notes/renderer-implementation.md` - renderer API summary, backend behavior, and deferred work.
- `docs/notes/renderer-validation.md` - Phase 3 frame validation evidence and limits.
- `docs/reference/` - Phase 0 reference summaries.
- `docs/setup/` - environment, installation, and launch notes.
- `tools/README.md` - frame-diff and reference-scene tools.
