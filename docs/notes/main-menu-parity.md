# Main-menu parity diagnostics (2026-12-17)

Checkpoint: `main-menu`, frame 0, 640 x 480.

- Original: `captures/parity/main-menu/original/frame_0.png` (640x480 client
  crop of the 656x519 window grab).
- Reimplementation: `captures/parity/main-menu/reimpl/frame_0.png` from
  `examples/text_demo.rs`, staged from `captures/text/main_menu.png`.
- Gate command:
  `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`.

## Results

| Step | Differing pixels | % at tolerance 2 |
|---|---:|---:|
| First parity baseline | 128,181 / 307,200 | 41.7256% |
| First pass (tile pre-compose + glyph geometry) | 107,616 / 307,200 | 35.0312% |
| Second pass (8-bit scale + RGB565 truncation path) | 104,433 / 307,200 | 33.9951% |

The second pass changed only `compose_main_menu_background` in
`src/text/render.rs`:

1. Expand source `A1R5G5B5` to 8-bit (green via 5-to-6-bit replication then
   6-to-8-bit replication).
2. Scale with `((v * 256 + 127) / 255).min(255)`.
3. Truncate to RGB565 (`>> 3`, `>> 2`, `>> 3`) and bit-replicate back to
   8-bit.

Tolerance distribution after the second pass: exact 66.0049%, delta 3-4
2.5641%, delta 5-8 13.0026%, delta 9-16 5.8158%, delta 17-64 10.1361%,
delta >64 2.4766%.

Region breakdown after the second pass:

| Region | Rect | Diff pixels / total | % of region |
|---|---|---:|---:|
| Full frame | `(0,0)-(640,480)` | 104,433 / 307,200 | 33.9951% |
| Buttons column | `(160,55)-(500,430)` | 52,568 / 127,500 | 41.2298% |
| Button labels band | `(255,65)-(405,425)` | 14,689 / 54,000 | 27.2019% |
| Left background | `(0,0)-(160,480)` | 23,361 / 76,800 | 30.4180% |
| Right background | `(500,0)-(640,480)` | 21,589 / 67,200 | 32.1265% |
| Top band | `(0,0)-(640,55)` | 9,342 / 35,200 | 26.5398% |
| Bottom band | `(0,430)-(640,480)` | 8,902 / 32,000 | 27.8188% |
| Copyright band | `(0,450)-(640,480)` | 6,044 / 19,200 | 31.4792% |
| Copyright text crop | `(240,455)-(620,480)` | 3,461 / 9,500 | 36.4316% |
| Left medallion | `(0,180)-(160,300)` | 8,690 / 19,200 | 45.2604% |
| Right medallion | `(480,180)-(640,300)` | 8,576 / 19,200 | 44.6667% |

## Diagnostic evidence

The original capture is on the exact RGB565 grid: red/blue each use only the
32 bit-replication values and green only the 64 bit-replication values. This
confirms a 16-bit RGB565 display/backbuffer capture, not a 32-bit surface.

Source and mapping checks:

- Source pages `fetlu/fetmu/fetru/feblu/febmu/febru.b16` decode as
  `A1R5G5B5`; contact sheet matches the main-menu artwork. The `.bin` files
  use a different (red/green-tinted) palette and do not match.
- Global and per-tile affine nearest fits converge to
  `scale_x ≈ 1.197`, `scale_y ≈ 1.0627`, offsets near 0; all six tiles agree.
  Per-tile maximization over the six cells yields 64-71% pixel agreement.
  A wider search over scale `1.0..1.4`, vertical `0.9..1.2`, and offsets
  `±5` texels stays at ~66%.
- Full 6-parameter affine fits (including shear/rotation terms) and
  quadratic/homography warp fits do not improve agreement; subpixel phase
  correlation between original and reimplementation is 0.0-0.1 px in nearly
  all 48 x 48 blocks.

Filtering models tested against the original with the measured colour path:

- Point sampling with the best affine map: ~65.8% in the left strip
  (background-only ~64.5% after the colour pass).
- Bilinear sampling (expanded 8-bit before interpolation, transform after,
  optimised by continuous L1): ~59-60%; median continuous error is tiny, but
  edge/high-detail pixels carry large residuals.
- Single-axis interpolation, bicubic/Lanczos (`order=3/5`), box or Gaussian
  pre-blur, mip/trilinear blends, and quantisation variants (round-to-nearest,
  +4-bit rounding, raw 5/6-bit interpolation) all stay at or below the point
  model.

Residual character:

- 48.4% of frame pixels are in 3 x 3 constant source words; those mostly
  agree exactly (95-99% for flat low colours), confirming the colour path for
  dark/flat texels.
- The remaining mismatches are concentrated on gradients, gold ring edges,
  medallions, and button frames (see the diff image). Roughly 8% of pixels
  exceed the local transformed source channel range, and ~25% do not equal
  any single nearby transformed source texel even within a 4 x 4 window.
- Repeating the same source word at different pixels sometimes yields two
  outputs differing by one 5-bit step in one channel (e.g. `b5=23` producing
  both `189` and `198`), yet the output is constant across adjacent pixels in
  runs, so simple ordered dithering is not observed. This is consistent with
  the original using a per-pixel resampling/filter phase that selects or
  blends neighbouring texels at sub-texel offsets that no affine or
  low-order warp reproduces.

## Remaining gaps

- Background: ~34% of pixels still differ, dominated by texel selection /
  filter phase along high-contrast art edges. The exact original D3D7
  rasterizer sampling phase/precision was not recovered from the capture.
- Text: label/copyright glyph geometry and colour are close, but the original
  16-bit capture shows per-pixel bright colour variants (for example
  `rgb(239,235,41)` and `rgb(247,235,41)`) not emitted by the flat-colour
  glyph path (`P6-BUG-004` open).
- The reimplementation frame remains an interim `text_demo` example until
  menu-mode replay capture lands.

## Verification

- `cargo test --test text`: 16 passed, 0 failed.
- `cargo test --test text_real_data -- --ignored --nocapture`: 2 passed.
- `rustfmt --edition 2024 --check src/text/render.rs`: clean.
- `python tools/parity_run.py --parity-dir captures/parity --only main-menu --write-diff --json`:
  metadata passed, frame diff 33.9951% (104,433 / 307,200), exit 1 (gate
  still failed).
