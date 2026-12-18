# Tools

Validation helpers for OpenSoulbringer. Python tools need Python 3.11+ (`tomllib`), Pillow, and numpy.

## Frame diff

`tools/frame_diff.py` compares two captured frames.

```powershell
python tools/frame_diff.py reference.png actual.png
python tools/frame_diff.py reference.png actual.png --threshold 2 --diff-out diff.png
python tools/frame_diff.py reference.png actual.png --threshold 2 --tolerance 3 --json
```

Options:

- `--threshold PERCENT`: pass when fewer than `PERCENT` percent of pixels differ. The parity gate uses `--threshold 2`.
- `--tolerance N`: ignore per-channel differences of `N` or less. Default is `0`; the parity gate uses `2`.
- `--diff-out PATH`: write a diff image. Unchanged pixels are black, and differing pixels are red.
- `--json`: print one JSON object with `total_pixels`, `differing_pixels`, `percentage`, `threshold`, `passed`, `diff_out`, `width`, and `height`.

Exit codes:

- `0`: comparison completed, and the result passed when a threshold was given.
- `1`: the differing percentage is greater than or equal to the threshold.
- `2`: input, decode, or output error.

Run the tests with `python tools/test_frame_diff.py` (20 tests at last run).

## Renderer reference scene

`tools/render_reference.py` draws the CPU reference for the fixed scene in `examples/render_scene.rs`. It uses Pillow rectangle fills and straight-alpha blending only.

```powershell
cargo run --example render_scene -- captures/renderer/gpu_scene.png
python tools/render_reference.py captures/renderer/cpu_reference.png
python tools/frame_diff.py captures/renderer/cpu_reference.png captures/renderer/gpu_scene.png --threshold 2 --tolerance 2
```

See `docs/notes/renderer-validation.md` for the Phase 3.3 validation evidence and limits.

## Parity runner

`tools/parity_run.py` evaluates the committed checkpoint manifest `parity/checkpoints.toml` against local captures. It reads replay input scripts from `parity/inputs/*.txt` (one command per line: `tick`, `wait`, `choose`, `choose_declared`, `post_message`, `move`, `move_fixed`, `skip_speech`, `skip_dialogue`, `cancel_choice`, `quit`). The full contract is in `docs/notes/parity-harness.md`.

```powershell
# List checkpoints and whether local captures are staged (exit 0; no files needed).
python tools/parity_run.py --list

# Show planned paths and selection without evaluating captures (exit 0).
python tools/parity_run.py --dry-run

# Full local gate.
python tools/parity_run.py --parity-dir captures/parity --threshold 2 --tolerance 2 --write-diff

# Evaluate selected checkpoints and write a report.
python tools/parity_run.py --only main-menu,eriv-arrival --json --report-out captures/parity/report.json

# Run configured headless replays twice and require byte-identical outputs.
python tools/parity_run.py --run-replay --verify-determinism --only eriv-arrival
```

Key options: `--manifest`, `--parity-dir`, `--only`, `--part`, `--threshold`, `--tolerance`, `--json`, `--report-out`, `--list`, `--dry-run`, `--write-diff`, `--run-replay`, `--replay-cmd TEMPLATE`, `--verify-determinism`. Exit codes: `0` passed or `--list`/`--dry-run`, `1` a checkpoint failed, `2` usage/config/manifest error. The manifest and inputs are committed; captures are never committed.

Local capture layout (gitignored under `captures/parity/`, or the directory named by `OPENSOULBRINGER_PARITY_DIR`):

```text
<parity-dir>/<checkpoint-id>/
  original/frame_<tick>.png   # 640x480 RGB/RGBA reference capture
  original/state.json         # when state_comparator = "exact"
  reimpl/frame_<tick>.png     # 640x480 RGBA from headless replay/staging
  reimpl/state.json           # when state_comparator = "exact"
  diff/frame_<tick>.png       # written by --write-diff
  meta.json                   # settings snapshot, seed, tick, dimensions, commands
  bug-ids.txt                 # optional bug IDs for this checkpoint
```

Other sample captures used during development also live under gitignored `captures/`: `captures/original/`, `captures/parity_render3d/`, `captures/game_loop/`, `captures/text/`, `captures/ui/`, `captures/launcher/`, `captures/audio/`, `captures/renderer/`, and `captures/world/`. Set `OPENSOULBRINGER_PARITY_DIR` to relocate the parity capture root without changing the manifest.

Run the runner tests with `python tools/test_parity_run.py` (28 tests at last run). The suite covers manifest/metadata validation, gate and tolerance boundaries, state comparison, `--list`/`--dry-run`/selection, diff output, replay staging, determinism checks, and exit-code behavior.

## Manual facts

`docs/reference/manual-parity-data.json` holds clean-room facts from the printed game manual with printed-page references. `docs/reference/manual-parity.md` maps them to parity checkpoints and lists current-tree gaps. The repository stores no manual prose or images.

```powershell
python tools/test_manual_facts.py
```
