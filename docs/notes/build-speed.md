# Windows Build-Speed Notes

Scope: find the fastest reliable dev rebuild setup for this repo on the target machine. All measurements ran in a throwaway crate outside the repo at `C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench` (dependencies: `clap` with `derive`, `regex`, `serde_json`, `syn` with `full`/`extra-traits`; 33 crates total). The repo itself was not built or modified.

Definitions:

- **clean build**: delete the target dir, then run `cargo build` (includes all dependencies).
- **touch rebuild**: update the mtime of `src/main.rs`, then run `cargo build`. Cargo recompiles only the root crate and links.
- Ranges are min-max. "med6" is the median of 6 interleaved touch rebuilds (best signal; one config per round, order reversed on even rounds). Other touch medians use 3 runs. Clean medians use 3 interleaved runs when available, otherwise 2 runs.
- System noise is real on this machine: single runs showed occasional 4-13 s spikes. Interleaved medians and minimums are the useful numbers.

## Toolchain and linker inventory

| Item | Version / path |
|---|---|
| rustc / cargo | 1.100.0 stable (0ef1bc386 2026-11-09), LLVM 23.1.5, host `x86_64-pc-windows-msvc` |
| CPU | Intel Core i7-4930K, 6 cores / 12 threads |
| Default linker (`link.exe`) | MSVC 14.52.37025 from VS 18 BuildTools (`...\VC\Tools\MSVC\14.52.37025\bin\Hostx64\x64\link.exe`), not in PATH by default |
| `lld-link.exe` | LLD 22.1.0 (LLVM), `C:\Program Files\LLVM\bin\lld-link.exe`, in PATH |
| `rust-lld.exe` | LLVM 23.1.5 in the Rust sysroot (`...\stable-x86_64-pc-windows-msvc\lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe`), not in PATH; needs the full path as `linker` |
| Build cache | Dependencies fetched with `cargo fetch` before timing; network time not included |

## Tested configurations

All configurations use the dev profile. Defaults: `debug = 2`, `incremental = true`, `codegen-units = 256`, `opt-level = 0`.

| Config | Linker | dev debug | Other | Clean (s) | Touch rebuild (s) | Rebuild speed |
|---|---|---|---|---:|---:|---|
| baseline | `link.exe` | 2 | default | 20.01 med3 (17.23-21.89) | 2.56 med6 (2.20-13.63); first set 2.59 med3 | 1.00x |
| debug0-link | `link.exe` | 0 | default | 17.24 avg2 (16.96-17.52) | 2.08 med3 (2.04-2.30) | 1.23x |
| debug1-link | `link.exe` | 1 | default | 18.56 avg2 (18.00-19.12) | 2.42 med3 (2.35-2.73) | 1.06x |
| lld-debug2 | `lld-link` | 2 | default | 20.14 med3 (17.42-22.09) | 2.29 med6 (2.19-9.06) | 1.12x |
| lld-debug1 | `lld-link` | 1 | default | 18.73 avg2 (18.19-19.27) | 2.08 med3 (2.04-2.11) | 1.23x |
| lld-debug0 | `lld-link` | 0 | default | 17.02 avg2 (15.85-18.19) | 2.10 med6 (1.86-4.08) | 1.22x |
| lld-linetables | `lld-link` | `line-tables-only` | default | 16.18 med3 (15.94-17.98) | 2.00 med6 (1.90-2.13) | 1.28x |
| lld-debug0-cgu16 | `lld-link` | 0 | `codegen-units = 16` | 16.78 med3 (15.96-17.03) | 1.80 med6 (1.72-1.92); first set 1.74 med3 | 1.42x |
| lld-debug0-cgu16-noinc | `lld-link` | 0 | cgu 16, `incremental = false` | not measured | 1.77 med6 (1.63-1.88) | 1.45x |
| lld-deps0-root2 | `lld-link` | 2 root, 0 deps | `[profile.dev.package."*"] debug = 0` | 15.58 avg2 (15.46-15.70) | 1.97 med6 (1.89-2.18) | 1.30x |
| lld-deps0-linetbl | `lld-link` | `line-tables-only` root, 0 deps | `[profile.dev.package."*"] debug = 0` | 16.03 avg2 (15.80-16.26) | 2.06 med3 (1.86-2.20) | 1.24x |
| lld-debug0-fixed | `lld-link` | 0 | `-C link-arg=/FIXED` | 15.63-28.0 (one outlier run) | 2.05 med3 (1.81-2.23) | no gain |
| lld-debug2-fixed | `lld-link` | 2 | `-C link-arg=/FIXED` | 18.58 avg2 (17.65-19.51) | 2.35 med6 (2.27-2.66) | no gain |
| rustlld-debug0 | `rust-lld.exe` | 0 | default | 15.85 avg2 (15.55-16.14) | 2.00 med6 (1.90-2.24) | 1.28x |
| rustlld-debug2 | `rust-lld.exe` | 2 | default | 17.80 avg2 (17.66-17.94) | 2.40 med3 (2.17-2.80) | 1.07x |
| linkincr-debug2 | `link.exe` | 2 | `-C link-arg=/INCREMENTAL -C link-arg=/OPT:NOREF` | 20.02 avg2 (19.54-20.51) | 4.08 med3 (3.40-4.94) | 0.63x (slower) |
| lldincr-debug2 | `lld-link` | 2 | `-C link-arg=/INCREMENTAL -C link-arg=/OPT:NOREF` | 19.23 avg2 (16.89-21.57) | 2.31 med3 (2.29-2.44) | 1.11x (same as lld-debug2) |

Binary artifacts:

| Config | `build-speed-bench.exe` bytes | Base relocations |
|---|---:|---:|
| baseline | 4,888,064 | 11,327 |
| lld-debug0-cgu16 | 4,272,128 | 11,386 |
| lld-debug2-fixed | 4,863,488 | 0 |

## Findings

- **Clean build is dominated by compiling dependencies, not linking.** `lld-link` alone does not reduce clean time (20.14 s vs 20.01 s). `debug = 0` with `codegen-units = 16` reduces it to 16.78 s (about 16% less; ranges overlap slightly). The remaining time is rustc compiling 33 crates.
- **Debug info dominates touch rebuild time.** Baseline 2.56 s. `lld-link` with default `debug = 2` gives 2.29 s (about 11% faster); `lld-link` plus `debug = 0` gives 2.10 s; `debug = 0` plus `codegen-units = 16` gives 1.80 s (about 30% faster than baseline; minimum 1.72 s vs 2.20 s, 22% faster on best runs).
- **`debug = "line-tables-only"` is accepted on stable 1.100.0** (rustc and Cargo both accept it for `x86_64-pc-windows-msvc`) and yields a PDB with line tables. Touch rebuild median: 2.00 s, about 0.2 s slower than `debug = 0`.
- **Keeping root debug info is a reasonable middle ground.** `[profile.dev.package."*"] debug = 0` with root `debug = 2` gives 1.97 s touch rebuild; root `line-tables-only` with deps `debug = 0` gives 2.06 s.
- **`codegen-units = 16` helps the root crate rebuild.** Every cgu-16 run (1.72-1.92 s) was faster than every `debug = 0` cgu-256 run (1.86-4.08 s) in the interleaved round. `codegen-units = 256` is the dev default because incremental compilation is on.
- **`incremental = true` makes no difference for this tiny root crate** (1.80 s vs 1.77 s with `incremental = false`), but keep it enabled for the future multi-module crate.
- **`-C relocation-model=static` alone does nothing on MSVC.** Probe binaries with it still had the `DYNAMIC_BASE` flag and the same number of relocations. `/DYNAMICBASE:NO` removes the `DYNAMIC_BASE` flag but keeps the relocations. `/FIXED` (with or without `relocation-model=static`) strips all base relocations (`IMAGE_FILE_RELOCS_STRIPPED`, 0 relocations) and removes `DYNAMIC_BASE`, but did not make the link faster (2.35 s vs 2.29 s). Do not use these: they disable ASLR and add a security risk for no measurable gain.
- **`/DEBUG:FASTLINK` is not supported by the installed toolchains.** MSVC `link.exe` warns `LNK4315: /DEBUG:FASTLINK is no longer supported. Using /DEBUG:FULL instead.` and `lld-link` warns `/debug:fastlink unsupported; using /debug:full`. Not usable.
- **`/INCREMENTAL` does not help.** rustc passes `/OPT:REF`, so `link.exe` ignores `/INCREMENTAL` unless `/OPT:NOREF` is also passed. With `/OPT:NOREF`, `link.exe` rebuilds took 4.08 s median (slower than baseline) and the binary grew to 7.94 MB. `lld-link` ignores `/INCREMENTAL` when REF is enabled, and with `/OPT:NOREF` gave the same time as plain `lld-link` (2.31 s) with a larger binary (6.26 MB).
- **`split-debuginfo = "packed"` is accepted but has no effect on MSVC.** The PDB is already emitted as a separate file next to the exe; no extra split-debug files appear.
- **`lld-link` (LLVM 22.1.0) and `rust-lld.exe` (LLVM 23.1.5) are equivalent within noise** (`debug = 0`: 2.10 s vs 2.00 s med6; `debug = 2`: 2.29 s vs 2.40 s). `lld-link` is the simpler choice because it is already in PATH and does not need a toolchain-specific full path.
- **`opt-level` for dependencies was not benchmarked** because it does not affect touch rebuild time (deps are not recompiled) and only increases clean build time.

## Recommended settings

`Cargo.toml`:

```toml
[profile.dev]
debug = 0
codegen-units = 16
```

`.cargo/config.toml`:

```toml
[target.x86_64-pc-windows-msvc]
linker = "lld-link"
```

Measured result: touch rebuild drops from 2.56 s to 1.80 s median (about 1.42x faster, 30% less wall time). Clean build drops from 20.01 s to 16.78 s median (about 16% less).

If you need line numbers in backtraces and debuggers, use one of these instead:

```toml
[profile.dev]
debug = "line-tables-only"   # 2.00 s median
codegen-units = 16
```

```toml
[profile.dev]
debug = 2                    # 1.97 s median with the lld-deps0-root2 setup
codegen-units = 16

[profile.dev.package."*"]
debug = 0
```

The last setup keeps full debug info for this repo's own code and drops it only for dependencies.

## Caveats

- **Release and CI are unaffected.** `[profile.dev]` applies only to dev and test builds (`cargo build`, `cargo test`, `cargo run`). Release keeps its own profile settings. The `linker = "lld-link"` setting applies to every profile for the `x86_64-pc-windows-msvc` target only; CI or other machines need `lld-link` in PATH, or must not use that config. `RUSTFLAGS` changes force a full rebuild of all dependencies; prefer profile and config settings.
- **Debug symbols and tools.** With `debug = 0`, the PDB contains no line information for the root crate. Debuggers, profilers, crash-dump analysis, and symbolized backtraces cannot map addresses to source lines. Switch to `debug = "line-tables-only"` (about +0.2 s per rebuild) or the dependency-only override when you need source-level debugging. `debug = "line-tables-only"` gives file and line for backtraces but no local variables.
- **Security: do not disable ASLR.** `/FIXED` and `/DYNAMICBASE:NO` remove address-space layout randomization. They gave no measurable speedup here. If you ever test them, keep them in a dev-only config and never in release.
- **Larger dependency graphs.** Link time was about 1 s of each 2.5 s rebuild with this 33-crate bench. With `wgpu` and a larger root crate, the link stage will take a larger share, so `lld-link` and `debug = 0` should help more than the numbers above show. This is not measured yet.

## Exact commands used

```powershell
rustc -vV
cargo -V
& "C:\Program Files\LLVM\bin\lld-link.exe" --version

# Bench crate: clap derive + regex + serde_json + syn in Cargo.toml, then pre-fetch
cargo fetch --manifest-path C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\Cargo.toml

# Full matrix: 2 clean builds and 3 touch rebuilds per config (results.csv, full.log)
pwsh -NoProfile -File C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\bench.ps1 -CleanRuns 2 -RebuildRuns 3

# Interleaved touch rounds: 6 rounds, order reversed on even rounds (focus.csv)
pwsh -NoProfile -File C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\focus.ps1 -Rounds 6

# Interleaved clean-build rounds: 3 rounds (clean.csv)
pwsh -NoProfile -File C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\clean.ps1 -Rounds 3

# Touch rebuild step inside the scripts
(Get-Item src\main.rs).LastWriteTime = Get-Date
cargo build --manifest-path C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\Cargo.toml --target-dir <target>

# Single-config example with the recommended settings
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = "lld-link"
$env:CARGO_PROFILE_DEV_DEBUG = "0"
$env:CARGO_PROFILE_DEV_CODEGEN_UNITS = "16"
cargo build --manifest-path C:\Users\Lemis\AppData\Local\Temp\opencode\build-speed-bench\Cargo.toml --target-dir <target>
```

Flag probes (on a tiny no-dependency probe crate in the same temp folder):

```powershell
# Rejected or ignored flags showed linker warnings
cargo build   # with RUSTFLAGS="-C link-arg=/DEBUG:FASTLINK"           -> LNK4315 / lld: unsupported
cargo build   # with RUSTFLAGS="-C link-arg=/INCREMENTAL"             -> LNK4075: ignored due to /OPT:REF
cargo build   # with RUSTFLAGS="-C link-arg=/INCREMENTAL -C link-arg=/OPT:NOREF"
cargo build   # with RUSTFLAGS="-C linker=lld-link -C relocation-model=static"
cargo build   # with RUSTFLAGS="-C linker=lld-link -C link-arg=/DYNAMICBASE:NO"
cargo build   # with RUSTFLAGS="-C linker=lld-link -C link-arg=/FIXED"
cargo build   # with CARGO_PROFILE_DEV_DEBUG="line-tables-only"
cargo build   # with CARGO_PROFILE_DEV_SPLIT_DEBUGINFO="packed"

# Inspect PE flags and base relocations
& "C:\Program Files\LLVM\bin\llvm-readobj.exe" --file-headers <exe>
& "C:\Program Files\LLVM\bin\llvm-readobj.exe" --coff-basereloc <exe>
```

`--coff-basereloc` entry counts: baseline 11,327 relocations and `DYNAMIC_BASE` set; `relocation-model=static` 11,323 relocations and `DYNAMIC_BASE` still set; `/DYNAMICBASE:NO` 11,323 relocations and `DYNAMIC_BASE` cleared; `/FIXED` 0 relocations, `RELOCS_STRIPPED` set, `DYNAMIC_BASE` cleared.
