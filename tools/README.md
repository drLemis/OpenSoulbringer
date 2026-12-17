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
