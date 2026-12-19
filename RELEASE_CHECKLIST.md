# Release Checklist for OpenSoulbringer 0.2.0

The detailed multi-platform checklist lives in
[`docs/RELEASE_CHECKLIST.md`](docs/RELEASE_CHECKLIST.md). It covers Windows
x64, Linux x64, and macOS universal builds, artifact checks, clean-profile
smoke tests, and release publishing.

Summary for a `v0.2.0` tag:

- Confirm `Cargo.toml`, `Cargo.lock`, `config.example.toml`, and both binaries
  report version `0.2.0` and schema version `1`.
- Run formatting, Clippy, the default suite, tool tests, targeted real-data
  checks, and the parity gate. Record known parity failures.
- Build Windows x64 with `pwsh -NoProfile -File scripts\build_dist.ps1`.
- Build Linux x64 with Zig and `cargo-zigbuild`:
  `scripts/build_dist.sh --target x86_64-unknown-linux-gnu --platform linux-x64 --zigbuild-glibc 2.31`.
- Build macOS universal with `lipo` and
  `scripts/build_dist.sh --skip-build --binary-dir stage --platform macos-universal`.
- Confirm each archive has `LICENSE`, the tracked docs, `version.json` with
  `git_dirty: false`, valid `SHA256SUMS.txt` entries, and no game data or
  private paths.
- Smoke-test each extracted archive with clean profile directories. Confirm
  the original game installation hashes do not change.
- Test the launcher GUI and windowed play on a desktop host when available.
- Push an annotated tag `v0.2.0`; the `Release` GitHub workflow builds the
  three archives and publishes the release with a combined archive checksum
  list. Confirm the release notes state the 2% frame-parity gate failure, the
  Windows-only real audio limit, and the remaining open systems.
