# Parallel GPU test stability

## Symptom

A default parallel `cargo test` run intermittently exited with
`STATUS_HEAP_CORRUPTION` (`0xc0000374`) or `STATUS_ACCESS_VIOLATION`
(`0xc0000005`) in GPU test binaries such as `tests/d3d7.rs` and
`tests/renderer_extensions.rs`. The same tests passed with
`cargo test -- --test-threads=1`.

## Reproduction

- `cargo test --test d3d7` with default test threads failed in 3 of the first
  7 runs.
- `cargo test --test d3d7 -- --test-threads=8` failed in 2 of 30 runs. Runs
  with 1, 2, and 4 test threads passed in the sampled runs.
- Six `d3d7` processes run at the same time, each with
  `--test-threads=1`, passed 5 rounds (30 process runs, 390 tests).
- A small probe with 12 threads that created and dropped renderers failed
  with both `WGPU_DX12_COMPILER=fxc` and `WGPU_DX12_COMPILER=dxc`.
- The same probe on the Vulkan backend passed.

The failure occurred inside one test binary when several test threads
created and dropped separate D3D12 devices in one process. It was not a
cross-process driver conflict.

## Root cause

Debug builds enable `wgpu::InstanceFlags::from_build_config()`, which returns
`DEBUG | VALIDATION | VALIDATION_INDIRECT_CALL`. The renderer passed these
flags to every `wgpu::Instance`. For DX12, the `VALIDATION` flag makes
wgpu-hal call `ID3D12Debug::EnableDebugLayer`.

The Windows D3D12 debug layer (`D3D12SDKLayers.dll`) is process-global. It
is not safe for concurrent device and resource creation or destruction on
different threads. A minimal wgpu probe reproduced the crash in 2 of 10
runs with the debug flags and in 0 of 10 runs with empty flags. A vectored
exception handler caught the fault inside `D3D12SDKLayers.dll`, called from
`d3d12.dll` during wgpu device resource setup.

The fault was not in the shader compiler. Both FXC and DXC failed at the same
rate while the debug flags were active.

## Fix

`src/renderer/gpu.rs` now computes instance flags with
`instance_flags_for_backend`. For the DX12 backend it removes
`VALIDATION` and `GPU_BASED_VALIDATION`. It keeps `DEBUG` and the other
build-config flags. `instance_for_backend` uses this helper, so headless and
windowed renderers share the fix.

Regression tests:

- `src/renderer/gpu.rs`: `d3d12_instance_flags_disable_process_global_debug_layer`
  checks that DX12 flags never contain `VALIDATION` or
  `GPU_BASED_VALIDATION`.
- `tests/renderer_extensions.rs`: `renderers_can_be_created_and_dropped_concurrently`
  creates and renders with four independent renderers on four threads.

No cross-process test lock is necessary. The crash came from the
process-global D3D12 debug layer, and disabling it fixes every test binary
that uses `Renderer`.

## Verification

- Renderer probe with the fix: 20 runs of `render 12 4 d3d12` (960
  renderers) and 15 runs of `create 12 5 d3d12` (900 renderers) passed with
  0 failures.
- `cargo test --test d3d7 -- --test-threads=8`: 12 of 12 runs passed.
- Mixed concurrent test binaries: 3 rounds of 8 parallel processes
  (`d3d7`, `renderer`, `renderer_extensions`, and `world_render`, two copies
  each) passed with 24 process runs and 0 failures.
- `cargo test` with default parallel settings: 3 consecutive complete runs
  passed with exit 0 (22.5 s, 22.6 s, and 30.8 s). The `d3d7`,
  `renderer`, `renderer_extensions`, `world_render`, and `text` binaries
  passed in each run. Two earlier attempts stopped at link time with
  `permission denied` because concurrent repository builds held the test
  executables. They did not fail a test.
- Ignored tests: `cargo test --test renderer_windowed -- --ignored` passed
  (1 test). `cargo test --test app_window -- --ignored` passed (3 tests).
- The default run does not include the ignored `renderer_windowed` and
  `app_window` tests. They use one device in one process, so the parallel
  multi-device race does not apply. The windowed path gets the same flag
  fix through `instance_for_backend`.
