# Renderer Validation (Phase 3.3)

Status: Phase 3 renderer validation has two levels. The GPU renderer matches an independent CPU reference scene and the frame-diff gate passes or fails as expected. Screenshot parity against the original game at matching frames is not yet possible because the game loop and world renderer integration arrive in Phase 4 and Phase 5, and the original soulbringer-modern draw-call log is not in the repository. See "Limitations" below.

## Evidence

Environment: Windows 10, GTX 1660 SUPER, Rust 1.100.0, wgpu 31.0.1, D3D12 backend resolved by `BackendPreference::Auto`. Pillow 12.2.0 and numpy 2.5.0 for the frame diff.

| Check | Command | Result |
|---|---|---|
| Renderer tests | `cargo test renderer` | 36 passed, 0 failed, 2 ignored |
| Full default suite | `cargo test` | 129 library passed (1 ignored), 4 CLI, 9 inspect CLI, 13 renderer integration, 3 script commands; all pass |
| Sample frame | `cargo test --test renderer renderer_sample_png_ignored -- --ignored --nocapture` | 1 passed; wrote `sample_<pid>.png` (320x240 RGBA) |
| Windowed smoke test | `cargo test --test renderer_windowed -- --ignored --nocapture` | 1 passed; 320x240 D3D12 window presented 3 frames |
| Synthetic scene | `cargo run --example render_scene -- captures/renderer/gpu_scene.png` | wrote 640x480 RGBA frame |
| CPU reference | `python tools/render_reference.py captures/renderer/cpu_reference.png` | wrote 640x480 CPU reference |
| CPU vs GPU, parity gate | `python tools/frame_diff.py captures/renderer/cpu_reference.png captures/renderer/gpu_scene.png --threshold 2 --tolerance 2 --json` | 0 differing pixels (0.0%), exit 0, pass |
| CPU vs GPU, channel delta | pixel comparison | max per-channel delta 1; 56,032 of 1,228,800 channels differ by 1 from integer blend rounding; 0 pixels differ at tolerance 1 |
| Frame-diff negative control | `python tools/frame_diff.py captures/renderer/gpu_scene.png captures/renderer/gpu_scene_shifted.png --threshold 2 --json` | 8,960 differing pixels (2.9167%), exit 1, fail |
| Frame-diff unit tests | `python tools/test_frame_diff.py` | 20 tests passed |

## Synthetic scene coverage

`examples/render_scene.rs` renders one fixed 640x480 frame on the headless D3D12 target:

- Clear color.
- Depth-tested world layer: far solid blue quad at `z = 0.8`, textured synthetic `.b16` page at `z = 0.5` with nearest sampling and a transparent quadrant, near solid yellow quad at `z = 0.2`.
- Flat screen layer clipped by a pushed scissor rectangle.
- 640x480 UI canvas layer: translucent bar, translucent button, and an opaque UI quad using a UV sub-rectangle of the `.b16` texture.

`tools/render_reference.py` draws the same scene with plain Pillow rectangle fills and straight-alpha blending. It shares no renderer code and no GPU path. The CPU and GPU frames differ by at most one channel level, from integer versus float blend rounding.

The `--variant shifted` scene moves the near world quad and the UI button. The frame diff reports 2.9167% differing pixels, which is above the 2% parity gate and exits 1. This is the negative control for the diff gate.

Generated PNGs live under `captures/renderer/` (gitignored). Regenerate them with the commands in the table.

## Reproducible commands

```powershell
cargo test renderer
cargo test --test renderer renderer_sample_png_ignored -- --ignored --nocapture
cargo test --test renderer_windowed -- --ignored --nocapture
cargo run --example render_scene -- captures/renderer/gpu_scene.png
cargo run --example render_scene -- captures/renderer/gpu_scene_shifted.png --variant shifted
python tools/render_reference.py captures/renderer/cpu_reference.png
python tools/frame_diff.py captures/renderer/cpu_reference.png captures/renderer/gpu_scene.png --threshold 2 --tolerance 2 --diff-out captures/renderer/diff_cpu_vs_gpu.png --json
python tools/frame_diff.py captures/renderer/gpu_scene.png captures/renderer/gpu_scene_shifted.png --threshold 2 --json
python tools/test_frame_diff.py
```

## Limitations

- **No original draw stream:** Phase 3.3 in `START_HERE.md` asks for the soulbringer-modern debug log of draw calls and a screenshot comparison against the original game at matching frames. That log is not in the repository, and `docs/reference/soulbringer-modern.md` records reference claims only. The original menu capture `captures/original/main-menu.png` is a 2560x1440 borderless frame from the original executable; Phase 3 has no game loop, UI layout, font renderer, or frame scheduler that can reproduce it.
- **Renderer coverage:** the synthetic scene uses solid and textured quads, nearest sampling, straight-alpha blending, one scissor clip, world depth, and the 640x480 canvas mapping. Order-table sorting, buckets, per-material blend state, the font/text pipeline, palette and other D3D7 texture formats, and the 76 export adapters are Phase 3.1/Phase 4 work and are not in this comparison.
- **Follow-up gate:** once Phase 4 renders a real map frame, and once Phase 5 runs the game loop in a window, capture a matching original frame with the windowed/soundless recipe (`docs/setup/windowed-soundless.md`) and run `tools/frame_diff.py --threshold 2`. If a draw-call log becomes available, replay it through the renderer before the full game loop exists.
