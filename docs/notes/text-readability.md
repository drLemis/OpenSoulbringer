# UI Text Scaling and Contrast Readability (#133)

This note covers the opt-in global UI text scale and UI text contrast options.
Both options are off by default so existing default frames, replay captures,
headless output, and save bytes stay identical.

## Configuration

| Key | Default | Accepted values | Parity |
|---|---|---|---|
| `qol.ui_text_scale` | `1` (`1.0`) | finite float in `1.0..=2.0`; recommended `1.0`, `1.25`, `1.5`, `2.0` | Medium; non-default blocks `--parity` |
| `qol.ui_text_contrast` | `false` | `true` / `false` | Medium; non-default blocks `--parity` |

`--set` examples:

```text
opensoulbringer play --set qol.ui_text_scale=1.5
opensoulbringer play --set qol.ui_text_contrast=true
opensoulbringer play --set qol.ui_text_scale=2.0 --set qol.ui_text_contrast=true
```

Both keys are also accepted in `config.toml` and profile
`[profiles.<name>.qol]` overrides, and `commit_effective_changes` persists
changed values to the base or profile section:

```toml
[qol]
ui_text_scale = 1.5
ui_text_contrast = true
```

Values outside `1.0..=2.0` or non-finite values fail config validation and
`--set` parsing with the key in the error message. `--parity` rejects either
option when it differs from its default. The launcher GUI exposes both controls
under `QoL` (`--tab qol`) → `Dialogue and UI`: `UI text scale` is a bounded
`1.0..=2.0` slider with `1.00×`/`1.25×`/`1.50×`/`2.00×` presets (default
`1.00×`) and `UI text contrast` is a checkbox (default off). Each control shows
a parity badge (non-default values block `--parity`) and help text, and
`Reset QoL to defaults` restores scale `1.0` and contrast `false`. Launcher
edits persist to the base config or active profile and apply on the next
launch. The in-game Options screen does not expose these two controls; edit the
config or use `--set`.

## Text scale behavior

`TextRenderOptions { scale, contrast }` is carried by `TextUiAssets`
(`load_with_options`; `load` keeps the default). The scale is stored on loaded
`Font` values and used by the text layout helpers, so source `.fnt` record
widths/heights/UV texels are never mutated:

- Advances, kerning/letter spacing, line height, line stepping, wrapping widths,
  visible-line counts, scroll limits, glyph destination quads, and menu/tooltip/
  console text all use the scaled canvas metrics.
- Glyph source UVs still address the original 256 x 256 font pages with the
  existing `1/32` pixel/texel corner guard.
- `scale = 1.0` uses the original arithmetic and emits byte-identical quads and
  frames. Headless replay and `render` helpers do not read these options unless
  a caller explicitly loads assets with non-default options.
- `InventoryState`, `JournalState`, and `SpellState` store hit/scroll scale in
  permille (`u16`). Recommended values (`1.0`, `1.25`, `1.5`, `2.0`) are exact;
  arbitrary scales round to the nearest `0.001` in state hit-testing/scroll
  counts while drawing uses the exact float. Scale `1.0..=2.0` is clamped in
  geometry helpers.

### Reflow at a glance

Layout reflows from the scaled line metrics rather than only enlarging glyphs:

- **Dialogue and choices**: boxes and choice rows are measured/grown from
  wrapped scaled text metrics; the dialogue log title/rows reflow inside its
  fixed panel with a capacity computed from the scaled row step.
- **Main menu**: custom palette-rasterized glyphs scale to their destination
  quads; item labels fall back to the interface font when a wrapped main-menu
  line does not fit the fixed button rect; the copyright rectangle uses the
  wrapped content height `(lines - 1) * line_step + line_height` and the Quit
  prompt/labels choose a fitting font inside the prompt area.
- **Journal (`qst` vanilla and fallback)**: header title/subtitle/back geometry,
  left entry list row pitch and visible count, detail title, body rect, body
  wrap/scroll limit, and scrollbar track all use scaled metrics. `JournalState`
  keeps the same visible entry count for hit-testing and view slicing.
- **HUD text layer**: text-HUD labels and message boxes (including the windowed
  HUD message overlay and teleport-name overlay) size from scaled line heights;
  message boxes measure wrapped text and grow upward so multi-line messages stay
  inside the box. The render3d in-world HUD (`HudAssets`/`draw_hud`) loads with
  the same `TextRenderOptions` in windowed play, so sidebar/status/message/label
  text scales and contrasts too.
- **Slot list**: row pitch and height are derived from the scaled name +
  detail line heights, and the name/detail text rectangles are contained inside
  each row (no detail overwrite by the next opaque row box). Hit-testing uses
  the same `slot_row_rect_for` geometry.
- **Options, inventory, shop, character, game over, pause, message, credits**:
  buttons fall back to the smaller interface font when a scaled main-menu line
  would not fit a fixed button height; row/list pixels and visible counts are
  scale-aware. Shop action-button boxes, hit rects, and labels share the same
  scaled rectangles; fallback boxes are drawn at those scaled positions.
- **Confirmation/popup prompts**: overwrite/load/save and pause-quit prompts use
  a scaled prompt area above the buttons and choose MainMenu or Interface so the
  wrapped prompt fits. The save-name-entry panel grows vertically at large
  scales so its wrapped hint fits; the message popup title/body use fitted rects
  and its Ok button stays inside the panel.
- **Spell screen**: row pitch and visible-row count are scale-aware
  (`5`, `4`, `3` rows at `1.25`/`1.5`/`2.0` via the scaled two-line name/cost
  requirement); each name and mana-cost line has its own wrapped area up to two
  lines. `SpellState` carries the same scale so selection/scrolling and pointer
  hit-testing use matching rows and visible count.
- **Debug console**: `console_layout_for_scale` is shared by the renderer and
  `DebugConsoleState` for header/input/footer positions and output capacity
  (10 original lines; `9`/`7`/`5` at `1.25`/`1.5`/`2.0`). `DebugConsoleState`
  pages by that capacity and exposes `set_text_scale`; the view slices output,
  scroll limits, hidden-above, and PageUp/PageDown steps from the same capacity.
  Windowed setup calls `self.console.set_text_scale(assets.text_scale())`
  alongside `self.screens.set_text_scale(assets.text_scale())` in
  `GameWindowApp::create_windowed_renderer`, so state pagination and rendered
  capacity match.
- **Window status line**: `draw_status_line` uses `status_line_rects_for`; the
  default rectangle `(40, 430, 560, 36)` and inner `(46, 434, 548, 28)` stay
  exact at scale `1.0`, while larger scales measure wrapped interface text at
  inner width `548`, grow the box upward with bottom fixed at `466` by
  `(metrics.height + 12).max(36)`, and clamp at the canvas top (`y >= 0`).

### Known layout limits

- The 5 x 5 shop stock grid and narrow inventory list columns keep fixed canvas
  cell/column widths; at large scales (especially `2.0`) long item names can wrap
  or truncate within a cell and the equipped/detail panes show fewer lines.
- Spell rows show at most two wrapped lines for a name and two for the cost;
  longer unbreakable strings are clipped inside their row rectangle.
- The message popup body and credits list have fixed panel height; at `2.0`
  very long text shows fewer lines (the message Ok button and name-entry hint
  still fit).
- The render3d HUD sidebar fixed tile/row boxes can still clip at the largest
  scale even though its text uses the scaled font metrics/contrast.
- Extremely long window status messages clamp at the canvas top rather than
  expanding past the screen; lines beyond the clamped box are clipped inside its
  inner text rectangle (no panic).

## Contrast behavior

`qol.ui_text_contrast = true` turns on the opt-in readability draw path:

- `draw_role_text` / `draw_layout_with_options` draw a dark `1`-canvas-pixel
  outline/shadow pass (eight offsets) before the normal glyphs. The default
  `false` path records no extra quads.
- Journal text on the light `qst` parchment uses a darker glyph tint in addition
  to the outline; selected rows keep their highlight. The fallback dark journal
  panel keeps its white/selected tints and uses only the outline. The dialogue
  log, HUD labels/messages, choices, options, inventory, spell, console, and
  other panels get the outline pass. Main-menu entries get a dark backing box
  when contrast is on.
- Existing `qol.subtitle_contrast` (`original` / `outline` / `backing`) remains
  independent for default contrast. When global contrast is on, its eight-offset
  outline already covers `SubtitleContrast::Outline`, so the legacy subtitle
  shadow copies are skipped (no duplicate 72-quad-per-glyph pass); `Backing`
  still draws its rectangle.
- Contrast cost is opt-in and roughly nine glyph quad draws per visible glyph
  (eight outline quads plus normal); it is not enabled on default/parity frames.

## Windowed presentation

When either readability option is non-default, the windowed presenter enables
the existing sharp-bilinear present shader
(`present_options_from_display_and_qol`) so the scaled 640 x 480 canvas stays
crisp when stretched to a larger window. Precedence: readability non-default
forces `sharp_bilinear = true`; an explicit `display.sharp_bilinear = false`
does not disable it while readability is on (the default config still maps to
the original linear stretch). Explicit `[display] keep_aspect` / `integer_scale`
flags are preserved. Headless and replay frames are unaffected.

## Tests

- `tests/cases/ui_text_cli/readability.rs`: config defaults/validation/`--set`/
  parity registry, profile commit persistence, presenter mapping; scaled metrics
  with unchanged source UVs; scaled/contrast deterministic frames for menu,
  dialogue, choices, HUD, options, inventory, journal (`qst` tiles), spell,
  console, dialogue log, and remaining modal screens; slot/spell row
  containment and scaled hit-testing; console capacity/paging without skipped
  lines; multi-line copyright, prompt/popup/name-entry fit; shop button/fallback
  alignment, wrapped HUD message boxes, and window status-line box growth;
  subtitle outline deduplication; journal contrast darkening.
- `tests/cases/ui_text_cli/launcher_cli.rs` and `src/launcher/ui_pages.rs`
  unit tests: launcher `--print-command` forwards readability `--set` overrides
  and enforces `--parity`; UI text scale clamp/preset helpers stay in
  `1.0..=2.0`.
- `tests/cases/ui_text_cli/text.rs`, `ui_screens.rs`, `journal_ui.rs`,
  `spell_ui.rs`, `shop_ui.rs`, `debug_console.rs`: existing default frames and
  layout expectations remain unchanged.
- `tests/cases/real_data/readability_real_data.rs` (ignored): real fonts, `qst`
  journal, `spel` spell screen, map session, real dialogue/localized text;
  default vs `1.5`, `2.0`, and contrast frames are deterministic and differ;
  real copyright/journal/spell/slot/dialogue/HUD bounds and contrast darkening
  are checked.

Run the focused checks:

```text
cargo test --locked --test ui_text_cli readability -- --test-threads=1
cargo test --locked --test ui_text_cli -- --test-threads=1
cargo test --locked --test core_data config -- --test-threads=1
SOULBRINGER_GAME_DIR=<game root> cargo test --locked --features real-data --test real_data readability_real_data -- --ignored --nocapture
```
