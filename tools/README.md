# Tools

Validation helpers for OpenSoulbringer.

## Frame diff

`tools/frame_diff.py` compares two captured frames. It needs Python 3, Pillow, and numpy.

```powershell
python tools/frame_diff.py reference.png actual.png
python tools/frame_diff.py reference.png actual.png --threshold 2 --diff-out diff.png
python tools/frame_diff.py reference.png actual.png --threshold 2 --tolerance 3 --json
```

Options:

- `--threshold PERCENT`: pass when fewer than `PERCENT` percent of pixels differ. The parity gate uses `--threshold 2`.
- `--tolerance N`: ignore per-channel differences of `N` or less. Default is `0`.
- `--diff-out PATH`: write a diff image. Unchanged pixels are black, and differing pixels are red.
- `--json`: print one JSON object with `total_pixels`, `differing_pixels`, `percentage`, `threshold`, `passed`, `diff_out`, `width`, and `height`.

Exit codes:

- `0`: comparison completed, and the result passed when a threshold was given.
- `1`: the differing percentage is greater than or equal to the threshold.
- `2`: input, decode, or output error.

Run the tests with `python tools/test_frame_diff.py`.

## Renderer reference scene

`tools/render_reference.py` draws the CPU reference for the fixed scene in `examples/render_scene.rs`. It uses Pillow rectangle fills and straight-alpha blending only.

```powershell
cargo run --example render_scene -- captures/renderer/gpu_scene.png
python tools/render_reference.py captures/renderer/cpu_reference.png
python tools/frame_diff.py captures/renderer/cpu_reference.png captures/renderer/gpu_scene.png --threshold 2 --tolerance 2
```

See `docs/notes/renderer-validation.md` for the Phase 3.3 validation evidence and limits.
