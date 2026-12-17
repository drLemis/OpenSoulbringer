# OpenSoulbringer

Clean-room Rust reimplementation of the Soulbringer (2000, Gremlin Interactive) game engine. The target is a program that loads the original `data/` folder without changes and reproduces the original gameplay and visual output.

## Status

Phase 0 is complete: environment setup, original-game launch verification, reference gathering, and project scaffold. Phase 1 (data formats) is in progress. Game systems arrive in later phases. See the GitHub issue tracker for the full plan.

## Quick start

```powershell
cargo build
cargo test
cargo run -- --help
cargo run -- inspect --help
```

The binary currently supports `--help`, `--version`, and the `inspect` format-validation command. Game launch options arrive in Phase 5.

Inspect one format from the configured game root:

```powershell
cargo run -- inspect --format script --data-root $env:SOULBRINGER_GAME_DIR
```

## Data policy

Original game files, extracted assets, reference screenshots, and save files stay outside version control. Set `SOULBRINGER_GAME_DIR` to the local Soulbringer installation when later tools and tests need original data.

## Documentation

- `docs/ARCHITECTURE.md` — module boundaries and test seams.
- `docs/FORMATS.md` — format reference, populated in Phase 1.
- `docs/SCRIPT_LANG.md` — script language reference, populated in Phase 1 and Phase 2.
- `docs/RENDERER_API.md` — renderer API reference, populated in Phase 3.
- `docs/reference/` — Phase 0 reference summaries.
- `docs/setup/` — environment, installation, and launch notes.
