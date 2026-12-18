# Render parity P6.3 wave 3: iterative HUD, fill, label, snow, and camera tuning

Date: 2026-12-17. Follow-up to `docs/notes/render3d-wave2.md`. Scope stayed
within `src/render3d/**`, `tests/render3d*.rs`, `examples/render3d_*.rs`,
captures under `captures/parity_render3d/`, and this note. No parity gate is
claimed (full-frame diff is still far above 2% at tolerance 2).

Dynamic HUD state added later in P8.1.4 is recorded in
`docs/notes/hud-feedback.md` (script messages, enemy bar, compass needle, and
equipped weapon display).

## Diagnostics: `eriv_full_capture_camera.png` vs `captures/original/map-eriv.png`

Diff heatmap saved as `captures/parity_render3d/eriv_full_capture_camera_diff.png`.
Wave-2 baseline region breakdown (RGB tolerance 2):

| Region | Pixels | Diff > 2 | MAE | Δ 1-4 | Δ > 16 |
|---|---:|---:|---:|---:|---:|
| Full | 307,200 | 68.17% | 13.00 | 2.9% | 33.2% |
| World `x<536,y<420` | 225,120 | 71.45% | 10.15 | 3.2% | 31.2% |
| Right column `x>=536,y<420` | 43,680 | 51.71% | 17.70 | 1.4% | 34.0% |
| Bottom bar `y>=420` | 38,400 | 67.64% | 24.32 | 2.3% | 44.2% |

Dominant remaining error clusters:

- **World**: road cobble (`94.0%` diff, MAE 11.9), house wall (`94.4%`, MAE
  17.5), snow bank (`83.6%`, MAE 7.4), crates/barrel (`84-97%`), player
  placeholder (`98%`, MAE 25). Sky is 99.4% exact. Block matching shows the
  camera is aligned within 0-1 px (house window columns exact, rows 1 px
  shorter; roof/snow best shift `(0,0)`; road center `(1,0)`).
- **HUD**: right column top strip (`74%`, MAE 21-24), icon grid (`80%`),
  lower column (`~42%`, MAE 14-16), bottom-bar border rows (`89%`, MAE 44),
  health/mana fills (`73-83%`), orb interiors (`55-77%`, MAE 22-30).
- **Largest single missing content**: the player sprite is still a
  `Brigand1` part-stack placeholder; reference player pixel colours are not in
  the shipped `ER1`/`ER2` b16 page decode under either green expansion tested.

HUD study findings (all measured, no change adopted where it worsened):

- Reference right-column flat rows match page 73 exact palette colours
  (`100%` on black rows), while the gold border rows contain colours that are
  not in the page palette but are mostly within one RGB565 quantization step.
  This is consistent with a filtered/modulated or dithered HUD path, not a
  simple UV/translation error.
- `FilterMode::Linear` for all HUD quads worsened right column diff
  `51.71% -> 57.89%` and bottom `67.64% -> 69.69%`; nearest is better.
- Decoding b16 green as `g5 << 1` (dropping the replication bit) changed
  right column `51.71% -> 51.82%`, bottom `67.64% -> 67.77%`; reverted.
- `tpage73.b16` and `tpage75.b16` are near-duplicate column pages; page 73 is
  closer. `tpage74.b16` and `tpage76.b16` do not contain the reference
  bottom-bar gold-border colours directly.

## Changes applied

1. **Camera refinement** (`camera.rs`): full-resolution colour MAE fit on
   terrain + objects (player/cursor/HUD masked) moved the capture camera from
   eye `(12102.3, 4545.9, 1485.0)`, target `(14883.8, 4525.7, 128.7)` to eye
   `(12103.55, 4544.64, 1483.12)`, target `(14877.73, 4526.06, 132.41)`.
   World diff `71.45% -> 70.96%`, world MAE `10.15 -> 9.71`.
2. **Objects sampled nearest** (`objects.rs`): `.ob` batches changed from
   linear to nearest filtering. Exactly reduces full-frame tolerance-2 diff
   (`68.17% -> 68.04%` before other changes) and matches the sharp reference
   wall/roof/crate texels better; linear had lower MAE but more wrong pixels.
3. **Gauge fills** (`hud.rs`): the source strips are 15 rows (`0..=14` and
   `17..=31`), not 14; destinations now match the measured reference
   interiors: health `(162.67, 432.0, 122.5, 14.0)`, mana
   `(162.67, 456.8, 122.5, 13.5)`, enemy `(355.17, 456.8, 122.16, 13.5)`.
   Mana fill MAE `19.1 -> 10.7`; health MAE `13.5` (was `13.0`); bottom
   `67.64% -> 67.43%`.
4. **HUD labels** (`hud.rs`): white tint now preserves the font-page palette
   colours; label baselines moved to measured reference positions: `CUT`
   `y=103`, `CUT LOW` `y=119.9`, `COMBO` `y=193.9`. Ink alignment: `CUT LOW`
   x `570..602` exact, `COMBO` x `574..598` vs `573..598`; label MAE dropped
   (`CUT` 11.7 -> 9.6, `COMBO` 35 -> 26.5). Reference `CUT` glyph height is
   6 px vs the 5 px `5pxy` glyph path; the 1 px glyph height difference remains.
5. **Snow overlay** (`compose.rs`): default particles `140 -> 110`, mostly
   1x1 with 1/8 at 2x2, brightness `150..240`, alpha 225, matching the small
   reference specks better. Sky diff `14.8% -> 13.2%`, full -0.03%.
6. **HUD/fill diagnostics** documented above; no per-pixel masks or reference
   pixels hardcoded.

## Measured results (tolerance 2 / threshold 2)

| Sample / region | Wave 2 | Wave 3 | Change |
|---|---:|---:|---:|
| Full capture frame | 68.17% | **67.77%** | -0.40 |
| World capture | 71.45% | **70.96%** | -0.49 |
| Right column | 51.71% | **51.61%** | -0.10 |
| Bottom bar | 67.64% | **67.43%** | -0.21 |
| Terrain-masked world | 73.11% | **72.78%** | -0.33 |
| Full capture MAE | 13.00 | **12.57** | -0.43 |
| Full save-1 frame | 71.95% | **71.84%** | -0.11 |
| Save-1 world | 76.60% | **76.51%** | -0.09 |
| Save-1 bottom bar | 67.69% | **67.48%** | -0.21 |

Current full capture frame breakdown: world `70.96%` (MAE 9.71), right column
`51.61%` (MAE 17.43), bottom bar `67.43%` (MAE 23.84). Sub-regions: road
`94.03%`/MAE 11.70, snow `82.36%`/7.09, house `67.90%`/12.13, right_mid
`40.28%`/13.39, right_low `45.10%`/17.36, bottom_m `65.33%`/21.82.

Samples updated: `captures/parity_render3d/eriv_full_capture_camera.png`,
`eriv_full_save1_camera.png`, `eriv_full_capture_camera_diff.png`.

## Tests

- `cargo test --test render3d`: **18 passed, 0 failed**.
- `cargo test --test render3d_real_data -- --ignored --nocapture`: **3 passed,
  0 failed** (snow count assertion updated to 110).
- `cargo fmt` run.

## Remaining gaps

1. **HUD colour/filter path**: flat black rows are exact; colored/gold borders
   and fills contain ±1 RGB565-step variants not produced by direct nearest or
   bilinear sampling of the decoded pages. Likely a D3D7 filtering/modulation
   or dithering state not yet identified; this dominates the right column and
   bottom bar residuals. Compass/weapon sword remain approximate. P8.1.4 added
   dynamic compass needle and equipped-item shapes; the original HUD colour
   and filter path remains open.
2. **Camera sub-pixel pose**: within 0-1 px of reference landmarks, but
   high-frequency cobble/snow textures flip texels under tolerance 2.
3. **Player character**: `.ty7` profile/part assembly and the exact arrival
   profile/pose remain unresolved; current `Brigand1` stack is a placeholder.
4. **Object pass**: object lighting `0x0041e028`, order-table ties, and wall
   panel brightness/UV offsets still differ (house wall MAE 16.5).
5. **`.spt` types `1..8`** still use the normal-quad fallback (none visible in
   the capture view, 11 skipped on the default camera).
6. **Snow RNG**: deterministic generator does not reproduce original
   `CueSnow` positions/timing.
