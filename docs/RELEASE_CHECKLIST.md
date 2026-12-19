# OpenSoulbringer Release Checklist

Status: release checklist for version 0.2.0, 2026-12-19. Use this checklist
before publishing a commit, tag, or GitHub release archive for Windows x64,
Linux x64, or macOS universal.

## 1. Pre-build checks

- [ ] Confirm the release scope and version. The package version in
      `Cargo.toml` matches `Cargo.lock`, the release tag, and the `--version`
      output of the engine and launcher.
- [ ] Confirm `CURRENT_SCHEMA_VERSION` in `src/config/mod.rs` matches
      `schema_version = 1` in `config.example.toml`.
- [ ] Record the branch and commit with `git rev-parse HEAD` and
      `git status --short`.
- [ ] Use a clean tree for the release candidate. Do not publish an archive
      whose `version.json` has `git_dirty: true`.
- [ ] Review `docs/STATUS.md`, `docs/FEATURE_MATRIX.md`,
      `docs/PARITY_MATRIX.md`, and `docs/BUGS.md`. Confirm the release notes
      state the parity caveats and open systems.
- [ ] Run `cargo fmt --all --check`.
- [ ] Run `cargo clippy --locked --all-targets --all-features -- -D warnings`.
- [ ] Run the default test suite on each platform:
      `cargo test --locked --lib --tests -- --test-threads=1`.
- [ ] Run targeted original-data checks with `SOULBRINGER_GAME_DIR` set to a
      legal installation. Use `--features real-data`. Confirm the original
      installation files do not change.
- [ ] Run tool tests: `python tools/test_frame_diff.py` and
      `python tools/test_parity_run.py`.
- [ ] Run the parity gate with local captures:
      `python tools/parity_run.py --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json`.
      Record every failure and open bug ID. Do not claim parity closure while
      the gate fails.
- [ ] Review `docs/DATA_POLICY.md`, `docs/THIRD_PARTY_NOTICES.md`, and
      `LICENSE`. Confirm each distribution archive includes `LICENSE`.
- [ ] Build the GUI feature target:
      `cargo build --locked --release --features launcher`.

## 2. Build release archives

Build from a clean commit. The scripts refuse to silently skip a missing
release binary, a missing expected file, a version mismatch, or a checksum
mismatch.

### Windows x64 (static CRT ZIP)

```powershell
pwsh -NoProfile -File scripts\build_dist.ps1
```

The default output is `dist/opensoulbringer-0.2.0-windows-x64/` and
`dist/opensoulbringer-0.2.0-windows-x64.zip`. The dynamic CRT option is
`pwsh -NoProfile -File scripts\build_dist.ps1 -Crt dynamic`. The default
static CRT needs no Visual C++ redistributable.

### Linux x64 (glibc 2.31+ tar.gz)

The Linux release uses `cargo-zigbuild` with Zig so the binary targets glibc
2.31 or newer regardless of the build host.

```bash
cargo install --locked cargo-zigbuild
# Install Zig 0.14.1 and put zig on PATH first.
scripts/build_dist.sh --target x86_64-unknown-linux-gnu --platform linux-x64 --zigbuild-glibc 2.31
```

The output is `dist/opensoulbringer-0.2.0-linux-x64/` and
`dist/opensoulbringer-0.2.0-linux-x64.tar.gz`.

### macOS universal (tar.gz)

Build both Apple targets on a macOS host, combine each executable with `lipo`,
and stage the archive:

```bash
export MACOSX_DEPLOYMENT_TARGET=12.0
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cargo build --locked --release --target aarch64-apple-darwin --features launcher --bin opensoulbringer --bin opensoulbringer-launcher
cargo build --locked --release --target x86_64-apple-darwin --features launcher --bin opensoulbringer --bin opensoulbringer-launcher
mkdir -p stage
lipo -create target/aarch64-apple-darwin/release/opensoulbringer target/x86_64-apple-darwin/release/opensoulbringer -output stage/opensoulbringer
lipo -create target/aarch64-apple-darwin/release/opensoulbringer-launcher target/x86_64-apple-darwin/release/opensoulbringer-launcher -output stage/opensoulbringer-launcher
chmod +x stage/opensoulbringer stage/opensoulbringer-launcher
scripts/build_dist.sh --skip-build --binary-dir stage --platform macos-universal
```

The output is `dist/opensoulbringer-0.2.0-macos-universal/` and
`dist/opensoulbringer-0.2.0-macos-universal.tar.gz`. The GitHub Actions
release workflow runs this sequence on a macOS runner for `v*` tags.

## 3. Artifact verification

Run these checks for each platform folder.

- [ ] Confirm the folder name is
      `dist/opensoulbringer-<version>-<platform>/`.
- [ ] Confirm these files are present:
      `opensoulbringer` (`.exe` on Windows),
      `opensoulbringer-launcher` (`.exe` on Windows),
      `config.example.toml`, `README.md`, `QUICKSTART.txt`, `PLAY_GUIDE.md`,
      `FEATURE_MATRIX.md`, `PARITY_MATRIX.md`, `DATA_POLICY.md`,
      `THIRD_PARTY_NOTICES.md`, `RELEASE_CHECKLIST.md`, `LICENSE`,
      `version.json`, and `SHA256SUMS.txt`.
- [ ] Confirm the folder contains no original game data, save files, capture
      images, local machine paths, or files from a game installation. Check
      file names and hashes.
- [ ] Verify `version.json` fields:
      - `manifest_version` is `1`.
      - `package_version` matches `Cargo.toml` and both `--version` outputs.
      - `config_schema_version` is `1`.
      - `target` matches the platform label.
      - `runtime` and `runtime_label` describe the selected runtime. Windows
        also records `crt` and `crt_label`.
      - `git_commit` matches `git rev-parse HEAD`.
      - `git_dirty` is `false` for a release candidate.
      - Engine and launcher sizes and SHA-256 hashes match the actual files.
- [ ] Verify version agreement:
      - Windows: `opensoulbringer.exe --version` and
        `opensoulbringer-launcher.exe --version`.
      - Linux and macOS: `./opensoulbringer --version` and
        `./opensoulbringer-launcher --version`.
      The outputs must be `opensoulbringer 0.2.0` and
      `opensoulbringer-launcher 0.2.0`.
- [ ] Verify every line in `SHA256SUMS.txt`. The format is
      `<sha256>  <size_bytes>  <filename>` for every file except
      `SHA256SUMS.txt`. Compare each line with the actual file size and hash.
- [ ] If an archive exists, verify it contains the same folder and file set
      as the staging folder. Record the archive size and SHA-256.
- [ ] Record the original game installation hash set before and after the
      smoke test. The sets must match exactly.

## 4. Clean-profile smoke test on the extracted archive

Use a temporary directory and a clean profile. Do not use Rust tools,
developer PATH entries, or developer environment variables for this test.

- [ ] Extract the archive into a temporary directory.
- [ ] Use temporary profile and config directories for the platform:
      - Windows: temporary `APPDATA`, `LOCALAPPDATA`, `USERPROFILE`, `TEMP`,
        and `TMP`.
      - Linux: temporary `XDG_CONFIG_HOME`, `XDG_STATE_HOME`, `HOME`, and
        `TMPDIR`.
      - macOS: temporary `HOME` and `TMPDIR`.
      - Remove `SOULBRINGER_GAME_DIR`, `OPENSOULBRINGER_CONFIG`,
        `OPENSOULBRINGER_ENGINE`, `OPENSOULBRINGER_PARITY_DIR`,
        `OPENSOULBRINGER_LOG_DIR`, and `OPENSOULBRINGER_FFMPEG`.
      - Limit `PATH` to system directories.
- [ ] Verify the extracted folder has the expected files and no game data.
- [ ] Validate the game root:
      `opensoulbringer-launcher --validate-root "<legal game root>"`.
      Expect exit code 0, `blocking = false`, and all required checks `ok`.
- [ ] Test a missing root, a partial root, and a wrong root. Each must print a
      clear blocking error and must not write to the root.
- [ ] Print and inspect the launch command:
      `opensoulbringer-launcher --print-command --data-root "<legal game root>"`.
      Expect exit code 0, a sibling engine path, `--config`, `--data-root`,
      and `--profile default`.
- [ ] Confirm the default config file appears in the platform config
      directory with `schema_version = 1` and the normalized game root.
      Confirm no config file exists under the game root.
- [ ] Test `--portable` from a copied folder. Confirm `config.toml` appears
      beside the copied executables and no file is written to the game root.
- [ ] Run headless play with a temporary save directory:
      `opensoulbringer play --data-root "<game root>" --map eriv --seed 0 --headless --auto-quit-after-ticks 2 --save-dir "<temp save dir>"`.
      Expect exit code 0 and save files under the temporary save directory.
- [ ] Run a deterministic replay smoke with temporary output directories.
      Expect exit code 0 and `checkpoint_*.json`, `frame_*.png`, and
      `meta.json`.
- [ ] When a desktop session and GPU are available, launch the launcher GUI.
      The first-run wizard must show per-check status. Finish setup with the
      legal game root. Launch the engine from the Play page or the printed
      command. Reach the main menu, load a save, save, exit, and reload. The
      launcher GUI path is not fully covered by automated tests.
- [ ] Confirm the log file appears in the temporary platform log directory
      after a test error or forced failure. The log contains version and
      summary fields only, with no asset bytes, save contents, or capture
      contents.
- [ ] Compare the original installation hash set with the pre-test set. The
      sets must match exactly.
- [ ] Record all commands, exit codes, log paths, and hash results in
      `docs/notes/distribution.md`.

## 5. Platform-specific acceptance

- [ ] Windows x64: full default test suite passes, static archive launches
      without the Visual C++ redistributable, and real `winmm` audio is
      available when a device exists.
- [ ] Linux x64: archive reports `runtime = "glibc-2.31"`, required GLIBC
      symbols stay at 2.31 or lower (`objdump -T opensoulbringer | grep
      GLIBC_`), headless play and replay frames pass on a Vulkan-equipped
      host, and windowed play is checked on X11 or Wayland when a desktop is
      available.
- [ ] macOS universal: `lipo -info` reports both `x86_64` and `arm64` slices
      for both executables, Metal renderer initialization works on a macOS
      host, and the version and headless commands pass.
- [ ] Document platform limits in release notes. Real audio output is Windows
      only in 0.2.0, and Linux and macOS use the silent Null fallback.

## 6. Optional GitHub release, checksums, and signing

These steps need release-owner approval and a configured remote.

- [ ] Push an annotated tag `v0.2.0` that matches `package_version` and
      `docs/releases/v0.2.0.md`. The tag push starts the `Release` workflow.
- [ ] Confirm the workflow succeeds and three archives plus a combined
      `SHA256SUMS.txt` appear in the GitHub release:
      - `opensoulbringer-0.2.0-windows-x64.zip`
      - `opensoulbringer-0.2.0-linux-x64.tar.gz`
      - `opensoulbringer-0.2.0-macos-universal.tar.gz`
- [ ] Publish checksums for the archives and optional VirusTotal results.
- [ ] Sign release binaries and archives when a code-signing certificate and
      approval exist. Record the certificate subject, timestamp authority,
      and signature verification command.
- [ ] Record the release URL, tag, commit, artifact hashes, and signing result
      in the release notes.
- [ ] Do not upload original game data, saves, captures, private paths, or
      local machine details.

## 7. Final parity release gate

Run these steps on the exact release candidate after all feature changes land.

- [ ] Confirm the full checkpoint matrix passes the 2% frame gate with
      tolerance 2 and every defined state checkpoint matches.
- [ ] Confirm the default test suite, ignored original-data suites, tool
      tests, all-map audit, playthrough segments, performance checks, and soak
      evidence are green.
- [ ] Confirm `docs/BUGS.md` has zero open blockers.
- [ ] Confirm release docs are current: `README.md`, `docs/STATUS.md`,
      `docs/FEATURE_MATRIX.md`, `docs/PARITY_MATRIX.md`, `docs/BUGS.md`,
      `docs/notes/parity-report.md`, `docs/DATA_POLICY.md`,
      `docs/THIRD_PARTY_NOTICES.md`, `docs/RELEASE_CHECKLIST.md`,
      `docs/releases/v0.2.0.md`, quickstart, and release notes.
- [ ] Confirm the clean-profile smoke test and original-install hash check
      pass for each candidate archive.
- [ ] Confirm `version.json` has `git_dirty = false` and its commit matches
      the release tag.
- [ ] Tag the candidate and record the tag, commit, archive hashes, and
      evidence archive location.
