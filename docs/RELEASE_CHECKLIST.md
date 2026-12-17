# OpenSoulbringer Release Checklist

Status: release checklist for the Windows x64 preview distribution, 2026-12-17.
Use this checklist before publishing a commit, tag, or GitHub release artifact.

## 1. Pre-build checks

- [ ] Confirm the release scope and version. The package version in
      `Cargo.toml` (`0.1.0`) matches the `--version` output of the engine and
      launcher.
- [ ] Confirm the config schema version. `CURRENT_SCHEMA_VERSION` in
      `src/config/mod.rs` and `schema_version` in `config.example.toml` are both
      `1`.
- [ ] Record the branch and commit:
      `git rev-parse HEAD` and `git status --short`.
- [ ] Use a clean tree for the release candidate. Do not accept a dirty
      manifest for publication. If the tree is dirty, rebuild after the
      changes are committed.
- [ ] Review `docs/BUGS.md` and `docs/STATUS.md`. Record open blockers and the
      parity status in the release notes.
- [ ] Run format check: `cargo fmt --check`.
- [ ] Run the default test suite: `cargo test`.
- [ ] Run the ignored original-data tests with a valid install:
      set `SOULBRINGER_GAME_DIR` to the install root and run
      `cargo test -- --ignored`. Verify that the install files do not change.
- [ ] Run tool tests: `python tools/test_frame_diff.py` and
      `python tools/test_parity_run.py`.
- [ ] Run the parity gate with local captures:
      `python tools/parity_run.py --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json`.
      Record every failure and open bug ID. Do not publish a candidate that
      claims parity closure while the gate fails.
- [ ] Run launcher and setup checks:
      `cargo test --test launcher_setup --test launcher_cli --test config_root --test release_diagnostics`.
- [ ] Build the GUI feature target:
      `cargo build --bin opensoulbringer-launcher --features launcher`.
- [ ] Review `docs/DATA_POLICY.md` and `docs/THIRD_PARTY_NOTICES.md`. Confirm
      the project license decision and the pending full license-text package.

## 2. Build the distribution

Use PowerShell 7 from the repository root.

```powershell
# Default build: static CRT, dist folder, version manifest, SHA256SUMS.txt, and ZIP.
pwsh -NoProfile -File scripts\build_dist.ps1

# Optional dynamic CRT build.
pwsh -NoProfile -File scripts\build_dist.ps1 -Crt dynamic

# Skip ZIP creation.
pwsh -NoProfile -File scripts\build_dist.ps1 -SkipZip
```

For docs and manifest staging only, without a release cargo build:

```powershell
pwsh -NoProfile -File scripts\build_dist.ps1 -StageOnly -SkipZip
```

`-StageOnly` reuses release binaries from the existing dist folder, or from
`target\release` if the dist folder has no binaries. It does not run
`cargo build`.

Confirm the script exits with code 0. The script must fail on a missing
release binary, a missing expected dist file, a version mismatch between the
binaries and `Cargo.toml`, or a failed cargo build.

## 3. Artifact verification

- [ ] Confirm the dist folder is
      `dist/opensoulbringer-<version>-windows-x64/`.
- [ ] Confirm these files are present:
      `opensoulbringer.exe`, `opensoulbringer-launcher.exe`,
      `config.example.toml`, `README.md`, `QUICKSTART.txt`, `PLAY_GUIDE.md`,
      `DATA_POLICY.md`, `THIRD_PARTY_NOTICES.md`, `RELEASE_CHECKLIST.md`,
      `version.json`, and `SHA256SUMS.txt`.
- [ ] Confirm the dist folder contains no original game data, save files,
      capture images, local paths to captures, or files from
      `E:\SteamLibrary` and similar installs. Check file names and hashes.
- [ ] Verify `version.json` fields:
      - `manifest_version` is `1`.
      - `package_version` matches `Cargo.toml` and both `--version` outputs.
      - `config_schema_version` is `1`.
      - `git_commit` matches `git rev-parse HEAD`.
      - `git_dirty` is `false` for a candidate. If `true`, rebuild after a
        commit.
      - `crt` and `crt_label` record the selected CRT mode.
      - Engine and launcher sizes and SHA-256 hashes match the actual files.
- [ ] Verify version agreement:
      ```powershell
      .\dist\opensoulbringer-0.1.0-windows-x64\opensoulbringer.exe --version
      .\dist\opensoulbringer-0.1.0-windows-x64\opensoulbringer-launcher.exe --version
      ```
      The outputs must be `opensoulbringer 0.1.0` and
      `opensoulbringer-launcher 0.1.0`.
- [ ] Verify `SHA256SUMS.txt` lines. The format is
      `<sha256>  <size_bytes>  <filename>` for every file except
      `SHA256SUMS.txt`. Compare every line with
      `Get-FileHash <file> -Algorithm SHA256`.
- [ ] If the ZIP exists, verify the archive contains the same folder and file
      set as the dist folder. Record the ZIP size and SHA-256.
- [ ] Record the original game installation file hashes before and after the
      smoke test. The hash set must match exactly.

## 4. Clean-profile smoke test on the extracted ZIP

Use a temporary directory and a clean profile. Do not use Rust tools, a
developer PATH, or developer environment variables for this test.

- [ ] Create a temporary directory. Extract
      `dist/opensoulbringer-0.1.0-windows-x64.zip` into it.
- [ ] Start a clean environment with:
      - temporary `APPDATA`
      - temporary `LOCALAPPDATA`
      - temporary `USERPROFILE`
      - temporary `TEMP` and `TMP`
      - no `SOULBRINGER_GAME_DIR`, `OPENSOULBRINGER_CONFIG`,
        `OPENSOULBRINGER_ENGINE`, `OPENSOULBRINGER_PARITY_DIR`, or
        `OPENSOULBRINGER_LOG_DIR`
      - PATH limited to Windows system directories
      - no Rust toolchain on PATH.
- [ ] Verify the extracted folder has the expected files and no game data.
- [ ] Validate the game root:
      `opensoulbringer-launcher.exe --validate-root "<legal game root>"`.
      Exit code 0, `blocking = false`, all required checks `ok`.
- [ ] Test a missing root, a partial root, and a wrong root. Each must print a
      clear blocking error and must not write to the root.
- [ ] Print and inspect the launch command:
      `opensoulbringer-launcher.exe --print-command --data-root "<legal game root>"`.
      Exit code 0, sibling engine program path, `--config`, `--data-root`,
      `--profile`.
- [ ] Confirm the config exists at
      `<temp APPDATA>\OpenSoulbringer\config.toml` and contains `schema_version = 1`
      and the normalized game root. Confirm no config file exists under the
      game root.
- [ ] Test `--portable` from a copied dist folder in a temporary directory.
      Confirm `config.toml` appears beside the copied executables and no file
      is written to the game root.
- [ ] Launch the launcher GUI from the dist folder. The first-run wizard must
      show per-check status. Finish setup with the legal game root.
- [ ] Launch the engine from the Play page, or run the printed command. Reach
      the main menu.
- [ ] Load a save, play for a short time, save, exit, and reload the save.
      Record the save directory and verify backups (`.bak`) if a save was
      replaced.
- [ ] Confirm the save directory choice: use `[save] dir` or `--save-dir` to
      keep saves outside the game installation.
- [ ] Trigger or inspect a diagnostic log path:
      `<temp LOCALAPPDATA>\OpenSoulbringer\logs\opensoulbringer-diagnostics.log`.
      Confirm the log contains version and summary fields only. Confirm it has
      no asset bytes, save contents, or capture contents.
- [ ] Compare the original installation hash set with the pre-test set. The
      sets must match exactly.
- [ ] Record all commands, exit codes, log paths, and hash results in
      `docs/notes/distribution.md`.

## 5. Optional GitHub release, checksums, and signing

These steps are optional and need release-owner approval.

- [ ] Create a tag that matches `package_version` and the release notes.
- [ ] Attach the ZIP, `SHA256SUMS.txt`, and release notes to the GitHub
      release.
- [ ] Publish a checksum for the ZIP:
      `Get-FileHash dist\opensoulbringer-0.1.0-windows-x64.zip -Algorithm SHA256`.
- [ ] Sign the release binaries and the ZIP when a code-signing certificate
      and approval exist. Record the certificate subject, timestamp authority,
      and signature verification command.
- [ ] Record the release URL, tag, commit, artifact hashes, and signing result
      in the release notes.
- [ ] Do not upload original game data, saves, captures, private paths, or
      local machine details.

## 6. Final P7.8 release gate

Run these steps on the exact candidate ZIP after all feature changes land.

- [ ] Confirm the full checkpoint matrix passes the 2% frame gate with
      tolerance 2 and every defined state checkpoint matches.
- [ ] Confirm the default test suite, ignored original-data suites, tool
      tests, all-map audit, playthrough segments, performance checks, and soak
      evidence are green.
- [ ] Confirm `docs/BUGS.md` has zero open blockers.
- [ ] Confirm release docs are current: `README.md`, `docs/STATUS.md`,
      `docs/BUGS.md`, `docs/notes/parity-report.md`,
      `docs/notes/stage-7-plan.md`, `docs/DATA_POLICY.md`,
      `docs/THIRD_PARTY_NOTICES.md`, `docs/RELEASE_CHECKLIST.md`, quickstart,
      and release notes.
- [ ] Confirm the clean-profile smoke test and original-install hash check
      pass for the exact candidate ZIP.
- [ ] Confirm `version.json` has `git_dirty = false` and its commit matches
      the release tag.
- [ ] Tag the candidate and record the tag, commit, ZIP hash, and evidence
      archive location.
