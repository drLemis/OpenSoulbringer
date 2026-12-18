# Text and UI Implementation (Phase 5.1)

Status: Phase 5.1 implements the `.fnt` font parser, palette glyph pages, text
measurement and layout, localization lookup, structured 640x480 UI rectangles,
the main-menu selection model, and headless main-menu, HUD, and dialogue mock
rendering. The module uses only the Phase 3 renderer API and `crate::data::lang`.
No other engine module was edited.

Demo frames were generated locally under `captures/text/`:

- `captures/text/main_menu.png`
- `captures/text/main_menu_quit.png`
- `captures/text/hud.png`
- `captures/text/dialogue.png`

`captures/` is ignored by `.gitignore`. The frames are inspection artifacts
from `examples/text_demo.rs`, not source files.

## Files

| Path | Responsibility |
|---|---|
| `src/text/mod.rs` | Public module docs and re-exports |
| `src/text/error.rs` | `TextError` variants for I/O, `.fnt`, kerning, palette, page, renderer, and missing-font errors |
| `src/text/fnt.rs` | `.fnt` parser, kerning table, `Font`, `FontSet`, `FontRole` |
| `src/text/page.rs` | `Palette`, `GlyphPage`, `GlyphPages`, `FontAtlas`, UV bias helpers, case-insensitive file lookup |
| `src/text/localize.rs` | `Localizer`, `localize`, `resolve_text` over `data::lang::UniFile` |
| `src/text/layout.rs` | `TextStyle`, `TextLayout`, `GlyphQuad`, measurement, wrapping, alignment, clipping, `draw_layout`, `draw_text` |
| `src/text/ui.rs` | `UiLayout` (`MainMenuLayout`, `HudLayout`, `DialogueLayout`), main-menu items, `MainMenuAction`, `MainMenuState` |
| `src/text/render.rs` | `TextUiAssets` loader and `draw_main_menu_screen`, `draw_hud_screen`, `draw_dialogue_screen`, frame wrappers |
| `tests/text.rs` | 16 default synthetic tests |
| `tests/text_real_data.rs` | 2 ignored original-data tests gated on `SOULBRINGER_GAME_DIR` |
| `examples/text_demo.rs` | Headless 640x480 demo PNG generator |

`src/lib.rs` already declared `pub mod text;` and was not changed.

## Public API

All items are reachable from `opensoulbringer::text` and from their submodule.

### Fonts

- `parse_fnt(&[u8]) -> Result<Font, TextError>`, `load_fnt(&Path)`.
- `Font` exposes `records()`, `glyph(code)`, `glyphs(code)`, `record_count()`,
  `distinct_code_count()`, `kerning(group, next)`, `kerning_group_count()`,
  `kerning_pair_count()`, `space_width()`, `line_step(extra_leading)`, and the
  public fields `line_height`, `line_gap`, `letter_spacing`.
- `FontRecord` exposes `code`, `material`, `u`, `v`, `width`, `height`,
  `rotated`, `y_offset`, and `is_blank()`.
- `FontSet::load_dir`, `load_dir_with_width`, `load_selected`, `apply_screen_width`,
  `font`, `require`, `role`, `require_role`, `names`, `len`, `is_empty`.
- `FontRole` maps UI roles to `magc`, `hbut`, `5px*`/`16x*`, `numg`/`numr`,
  `cred`, `phil`, `mgrn`, `mred`, and `16xB` by screen width.
- Constants: `FNT_RECORD_BYTES = 32`, `FNT_RECORD_MARKER = 0xBFF7`,
  `FNT_RECORD_TAIL = 0x0065`, `FONT_MATERIAL_FIRST = 0x4E`,
  `FONT_MATERIAL_LAST = 0x51`.

### Pages and atlas

- `Palette::from_bytes`, `Palette::load`, `Palette::rgb`.
- `GlyphPage::decode`, `material`, `indices`, `rgba`, `index_at`, `rgba_at`.
- `GlyphPages::load(data_dir)` loads `RPG.PAL` and `tpage78.bin`..`tpage81.bin`.
  `GlyphPages::from_raw_pages`, `load_from_files`, `insert_page`, `page`, `rgba`,
  `iter`, `uv_rect`, and `palette` support synthetic and partial page sets.
- `FontAtlas::upload(&mut Renderer, &GlyphPages)`, `texture(material)`,
  `uv_rect(material, u, v, width, height)`, `materials`, `len`, `release`.
- UV helpers: `page_uv_unbiased`, `page_uv_biased`, `uv_from_inclusive_pixels`.
- Bias constants: `QUAD_PIXEL_BIAS = 1/32`, `UV_TEXEL_BIAS = 1/32`.
- Page constants: `PAGE_WIDTH = 256`, `PAGE_HEIGHT = 256`,
  `PAGE_FILE_BYTES = 65536`, `PALETTE_BYTES = 768`.
- Material mapping: `material_page_file(0x4E..=0x51)` returns
  `tpage78.bin`..`tpage81.bin`; `page_number_material(78..=81)` returns the
  material.

### Layout

- `TextStyle` fields: `align`, `kerning`, `letter_spacing`, `extra_leading`,
  `color`, `fallback`. Defaults: left, kerning on, spacing 0, leading 0, white,
  fallback `Some('?')`.
- `TextAlign::{Left, Right, Center}` with `code()` returning `0`, `1`, `2`.
- `measure_word`, `measure_line`, `measure_text` return pixel widths and
  `TextMetrics { width, height, line_count, line_height, line_step, missing }`.
- `layout_text(font, text, rect, style) -> TextLayout`.
- `TextLayout` exposes `rect`, `glyphs`, `lines`, `width`, `height`, `line_step`,
  `total_lines`, `visible_lines`, `missing`, `overflow`.
- `GlyphQuad` exposes `code`, `glyph_code`, `material`, `dest`, `uv`, `color`,
  `is_empty()`, and `to_quad(texture)`.
- `draw_layout(&mut Renderer, &FontAtlas, &TextLayout) -> Result<usize, RendererError>`
  draws flat 640x480 UI quads and returns the recorded quad count.
- `draw_text(&mut Renderer, &Font, &FontAtlas, text, rect, style)` performs
  layout and draw in one call.

### Localization

- `Localizer::new`, `from_uni`, `merge_uni`, `load_uni`, `load_optional_uni`,
  `lookup`, `resolve` (`Cow<str>`), `resolve_owned`, `len`, `is_empty`.
- `localize(Option<&UniFile>, key_or_literal) -> String`.
- `resolve_text(Option<&Localizer>, key_or_literal) -> Cow<str>`.
- Lookup matches full keys (`e_opt0ng`) and runtime suffixes (`opt0ng`) without
  case sensitivity. An absent key returns the input literal.

### UI layout and main menu

- `UI_LAYOUT: UiLayout` and `UiLayout::standard()` with `main_menu`, `hud`, and
  `dialogue` fields.
- `MainMenuItem`, `MainMenuAction`, `MainMenuState`.
- `MainMenuState` methods: `new`, `with_selected`, `selected_index`,
  `hovered_index`, `selected_action`, `hovered_action`, `hover_rect`,
  `selected_rect`, `set_selected`, `reset`, `quit_confirm_open`,
  `quit_confirm_yes_selected`, `pointer_move`, `pointer_click`, `key_down`,
  `key_up`, `key_left_right`, `key_enter`, `activate_selected`,
  `confirm_quit_yes`, `cancel_quit`.

`pointer_click` and `key_enter` return `Some(MainMenuAction)` for New Game,
Load Game, Options, and Credits. Quit opens a confirmation prompt and returns
`None`. The second confirmation returns `Some(MainMenuAction::Quit)`. The
model does not call session code.

### Rendering assets

- `TextUiAssets::load(&mut Renderer, data_dir)` loads fonts, font pages,
  optional localization, and existing `.b16` UI pages. It releases created
  textures if a later load fails.
- `TextUiAssets` exposes `fonts`, `atlas`, `pages`, `textures`, `localizer`,
  `texture(material)`, `palette()`, `upload_palette_page(renderer, path)`, and
  `release(renderer)`.
- `draw_main_menu_screen`, `draw_hud_screen`, `draw_dialogue_screen`,
  `draw_role_text`, `render_main_menu_frame`, `render_hud_frame`,
  `render_dialogue_frame`.
- `HudView`, `DialogueView`.

## Font format details

The parser reads a little-endian `u16` count, then `count * 32`-byte records in
file order. Each record has `code: u16`, `marker: u16`, `material: i32`,
`u, v, width, height, rotated: i32`, `y_offset: i16`, and `tail: u16`.

Validation rules:

- The file must contain the complete record table.
- Every record marker must be `0xBFF7` and every tail must be `0x0065`.
- `width` and `height` must be non-negative.
- `material` must be `0` or in `0x4E..=0x51`.
- A textured glyph must have `u >= 0`, `v >= 0`, `u + width <= 256`, and
  `v + height <= 256`.
- Remaining bytes after the record table must form a complete kerning block.

Records are sorted by code with a stable sort. Duplicate codes keep file order.
`Font::glyph(code)` returns the first record in file order. In shipped fonts,
only `0x20` is duplicated. `magc.fnt` has 11 space records in file order with
widths `4, 4, 5, 6, 7, 7, 5, 4, 5, 4, 4`. The primary space width is `4`.
`Font::glyphs(code)` iterates all variants.

Kerning block layout:

1. `u16 group_count`.
2. `group_count` entries of `u16 pair_count`.
3. Group-major 8-byte records `{u16 group_code, u16 pair_code, i32 adjust}`.

Each group repeats its `group_code` in every pair record. The parser checks
that all pair records in a group carry the same group code. The block size must
match exactly. `numg.fnt` and `numr.fnt` end after the record table and have no
kerning block.

`line_height` is `max(y_offset + height)` over all records. `line_gap` defaults
to `1`. `letter_spacing` defaults to `0`. `letter_spacing` adds to
`TextStyle::letter_spacing`.

`FontSet::load_dir_with_width` applies the loader rule at width >= 1000:
`16xy`, `16xb`, and `16xx` get `letter_spacing = -1`. At the 640-wide canvas
the UI selects `5pxy`, `5pxb`, and `5pxx` through `FontRole`.

## Glyph pages and palette

`RPG.PAL` is 768 bytes. Direct inspection of the shipped file shows every
component is in `0..=63`. These values are 6-bit VGA DAC components, not 8-bit
channel values. Using them directly makes all glyph text dark. The original
reference frame has bright gold text. `Palette::from_bytes` therefore expands
components `0..=63` with bit replication:

```text
out = (value << 2) | (value >> 4)
```

Components above `63` are kept unchanged, so synthetic 8-bit test palettes
still work. Example: palette index `232` has raw `(57, 57, 10)` and expands to
`(231, 231, 40)`. This expansion is a clean-room inference from the data and
the reference frame. The exact EXE palette-upload conversion is not yet
verified by decompilation.

Decode rules:

- Index `0` becomes `(0, 0, 0, 0)`.
- Any nonzero index becomes `(palette.r, palette.g, palette.b, 255)`.
- A page must be exactly 65,536 bytes.
- A page material must be in `0x4E..=0x51`.

Verified page zero counts from original data match the note:

| Material | File | Zero texels |
|---:|---|---:|
| `0x4E` | `tpage78.bin` | 35,989 |
| `0x4F` | `tpage79.bin` | 30,535 |
| `0x50` | `tpage80.bin` | 31,012 |
| `0x51` | `tpage81.bin` | 59,673 |

Not every page starts with index `0`. Pages `78` and `80` start with indices
`40` and `33`. Transparent texels exist elsewhere on those pages.

UV conversion uses the full 256x256 page:

```text
u0 = (u - 1/32) / 256, v0 = (v - 1/32) / 256
u1 = (u + width + 1/32) / 256, v1 = (v + height + 1/32) / 256
```

`uv_from_inclusive_pixels(u0, v0, u1, v1)` treats note endpoints as inclusive.
For example `0..=255` maps to `0.0..=1.0`.

`FontAtlas::upload` uploads each decoded RGBA page through
`Renderer::create_texture_rgba(256, 256, ...)`. On failure, it releases pages
created earlier in the call.

## Layout rules

Advance for one glyph:

```text
advance = glyph_width + (font.letter_spacing + style.letter_spacing) + step
```

`step` is `+1` by default. If kerning is on and a kerning pair exists, `step`
is the pair adjustment, replacing the `+1`. A pair adjustment of `0` therefore
advances by `glyph_width + spacing`. Kerning applies only when both glyphs
resolve to real font records.

Line step:

```text
line_step = font.line_height + font.line_gap + style.extra_leading
```

Wrapped content height:

```text
height = (line_count - 1) * line_step + font.line_height
```

Empty text has `0` lines and height `0`. A trailing newline creates a blank
line. `\r\n` and lone `\r` normalize to `\n`.

Wrapping:

- Split on explicit newlines first.
- Split each paragraph into words and whitespace runs.
- A word that would exceed the rect width starts a new line if the current line
  is non-empty.
- Drop spaces at a wrap point. Keep leading and trailing spaces of a paragraph.
- A word longer than the full rect width stays on its own line and clips to the
  text rect. The layout does not split words by character.
- Spaces advance by the primary space glyph width, or `10` when `0x20` is
  absent. Spaces have material `0` and emit no quad.

Alignment:

- Left: `x = rect.x`
- Right: `x = rect.x + rect.width - line_width`
- Center: `x = rect.x + (rect.width - line_width) * 0.5`

Visibility and clipping:

- Line `i` starts at `rect.y + i * line_step`.
- A line is visible when `rect` has positive area and
  `line.y + font.line_height <= rect.bottom()`.
- Lines below that limit stay in `lines` with `visible = false` and emit no
  glyphs. `overflow` is true when `visible_lines < total_lines`.
- Each glyph is clipped to `rect` before the `+/-1/32` pixel bias.
- The biased quad is then intersected with `rect` again. UV bounds shift by the
  removed pixel amount so the visible texel mapping stays exact. As a result,
  every emitted `dest` lies inside `rect`.

Missing glyphs:

- `layout.missing` lists missing source codes in first-occurrence order.
- If the source code is absent and `style.fallback` is `Some(code)` with a
  record present, the fallback glyph draws and metrics use that record.
- If no fallback record exists, no quad is emitted and the advance is
  `space_width + spacing + 1`.
- The fallback substitution is a clean-room behavior. The original lookup path
  for an absent glyph was not fully traced.

Rotated glyphs:

- The parser stores `rotated`. Shipped fonts use `0` for every record.
- Nonzero rotated values currently draw through the unrotated path.

## UI layout constants

### Main menu

Button rectangles are exact values from `text-ui.md` section 3.2:

| Item | Key | Rect |
|---|---|---|
| New Game | `e_opt0ng` | `(240.83, 75.94) - (398.33, 121.88)` |
| Load Game | `e_opt0lg` | `(240.83, 146.25) - (398.33, 192.19)` |
| Options | `e_optopt` | `(240.83, 216.56) - (398.33, 262.50)` |
| Credits | `e_optcrd` | `(240.83, 286.88) - (398.33, 332.81)` |
| Quit | `e_optqut` | `(240.83, 357.19) - (398.33, 403.12)` |

Approximate rectangles:

- `copyright = (220, 461, 410, 19)`. The note gives a right/bottom formula
  that depends on measured text width/height.
- `quit_prompt = (220, 159, 200, 19)`. The note gives a centered position near
  `(320, 168.75)` with limit 200.
- `quit_yes = (213, 232) - (319, 284)` and
  `quit_no = (321, 248) - (427, 284)`. The note marks exact rounding as Open.

### HUD

Tile materials and inclusive UV endpoints match section 3.3:

| Piece | Material | UV pixels | Dest |
|---|---:|---|---|
| Column top | `0x49` | `132..255, 0..255` | `(536.67, 0, 103.33, 240)` |
| Column lower | `0x49` | `0..123, 0..191` | `(536.67, 240, 103.33, 180)` |
| Column dim | `0x4B` | `140..172, 78..99` | `(543.33, 73.13, 27.5, 20.62)` |
| Bar left | `0x4A` | `0..255, 192..255` | `(0, 420, 213.33, 60)` |
| Bar middle | `0x4A` | `0..255, 96..159` | `(213.33, 420, 213.34, 60)` |
| Bar right | `0x4A` | `0..255, 16..79` | `(426.67, 420, 213.33, 60)` |
| Orb top left | `0x4A` | `33..93, 177..191` | `(27.5, 405.94) - (78.33, 420)` |
| Orb top right | `0x4A` | `161..221, 1..15` | `(560.83, 405.94) - (611.67, 420)` |
| Compass | `0x59` | `12..51, 12..51` | `(30.44, 411.85) - (76.46, 473.21)` |

Fill rectangles:

- Health base: `x = 162.67`, `y = 431.33`, height `15.56`, UV `v = 0..=13`.
- Mana base: `x = 162.67`, `y = 455.78`, height `15.55`, UV `v = 17..=30`.
- Enemy health base: `x = 355.17`, `y = 455.78`, width `122.16`,
  height `15.55`, UV `v = 0..=13`.
- Player base width is `147 * 640 / 768 = 122.5`. This matches the red bar in
  `captures/original/map-eriv.png` (about 122 pixels wide from x 163 to 284).
- A fraction `f` in `0..=1` scales dest width by `f` and UV `u1` by `147 * f`.
- Zero or negative values emit no fill. Values above `1` clamp to full.

The note hit rectangles are stored for bottom-bar buttons, six icon buttons,
right weapon arrows, move slots, COMBO, and ten lower slots. The note labels
`CUT`, `CUT LOW`, and `COMBO` use the move-slot rows. Label colors and exact
glyph baselines are approximated.

### Dialogue

- Legacy full-screen overlay rect: `(0, 0, 640, 480)`. It is retained in the
  layout struct for compatibility but is not drawn; the reference conversation
  capture has no dimming scrim.
- Letterbox bands: `(0, 0, 640, 60)` and `(0, 420, 640, 60)`.
- Portrait: `(470.5, 19.1) - (614.5, 163.1)`, and mirrored left
  `(25.5, 19.1) - (169.5, 163.1)`.
- Minimum/example one-line text box: `(353.0, 65.8) - (467.2, 116.4)`. Real
  boxes keep right edge `467.2` and wrap text at most `200` px wide; taller or
  wider content grows the box (leftward and around the example center, clamped
  below the top letterbox) instead of clipping.
- Choice rows: start at `x = 1`, `y = 122`, minimum height `20`, minimum step
  `21`, width `320`. The renderer measures each choice and stacks taller
  wrapped rows with the same 1 px gap; window hit tests use the same measured
  rows.

## Rendering behavior and approximations

Resolved from original data:

- Six main-menu tiles `fetlu`, `fetmu`, `fetru`, `feblu`, `febmu`, `febru`
  load through `create_texture_b16_page` into materials `0x66..=0x6B` and draw
  into the 213.33 x 240 cells. The rendered montage matches the reference
  client crop visually.
- HUD pages `tpage73.b16`..`tpage77.b16` and `tpage89.b16` load into materials
  `0x49..=0x4D` and `0x59`.
- Four font pages `tpage78.bin`..`tpage81.bin` load with `RPG.PAL`.
- Fonts load case-insensitively from the data directory.
- `e_panel.uni` and `Stage1.uni` feed the `Localizer`. English resolves
  `opt0ng` to "New Game" and `ah0001` to "Wake up, sir!".
- `ports/ASH.bin` can be uploaded through `upload_palette_page` and drawn in
  the portrait rect.

Placeholders and approximations:

- Missing tiles draw solid placeholder rectangles.
- Missing 8-bit pages draw placeholder fills or borders.
- Text selection/hover tint is `rgb(255, 238, 176)` over the page artwork.
  Exact original button colors are Open.
- Quit prompt panel, Yes/No box fill, and selected state are approximations.
- Letterbox bands are opaque black. The dialogue screen draws no full-screen
  dimming scrim, matching the original ferryman capture.
- A missing portrait draws a dark panel with a gold border.
- Dialogue text uses `magc`, right aligned, wrapped at `200` px max inside a
  box sized to the wrapped lines with a 3 px inset. Long lines and choices
  grow their boxes instead of truncating.
- Choice boxes size to measured wrapped text, use `magc`, and highlight the
  hovered row with a brighter border. Wrapped rows stack vertically with a
  1 px gap; hover and click hit tests use the same measured rows.
- Message box position `(y = 390, height = 22)` and its styling are
  approximations.
- The cursor sprite (`tpage82.bin`, slot `0x52`) is not loaded or drawn.
- Text draws one UI quad per glyph. There is no 10-glyph batch emulation.

## Localization details

`Localizer` indexes each `.uni` entry by lowercase full key and by lowercase
suffix after the first `_`. Duplicate keys keep the first value. `resolve`
tries the full key, then the suffix when the request contains `_`, then the
request as a suffix. Missing entries return the literal input.

The loader uses `crate::data::lang::load_uni` for parsing and error messages.
`TextUiAssets::load` loads `lang/english/e_panel.uni` and the non-`wavs`
`Stage1.uni` file when present. Missing files are skipped.

## Example commands

Default synthetic tests:

```powershell
cargo test --test text
```

Ignored real-data tests with original assets:

```powershell
$env:SOULBRINGER_GAME_DIR = 'E:\SteamLibrary\steamapps\common\Soulbringer'
cargo test --test text_real_data -- --ignored --nocapture
```

Demo PNG generation:

```powershell
cargo run --example text_demo -- --data 'E:\SteamLibrary\steamapps\common\Soulbringer\data' --out captures/text
```

`text_demo` also accepts `SOULBRINGER_GAME_DIR` instead of `--data`.

## Test results

Environment: Windows, Rust toolchain in the workspace, headless default backend
(D3D12). No original game process was launched.

| Command | Result |
|---|---|
| `cargo fmt` via `rustfmt --edition 2024` on all new text/example/test files | clean |
| `cargo check --tests --examples` | passed, 0 warnings |
| `cargo test --test text` | **16 passed, 0 failed, 0 ignored** |
| `cargo test --test text_real_data` | **0 passed, 2 ignored** (gated) |
| `SOULBRINGER_GAME_DIR=... cargo test --test text_real_data -- --ignored --nocapture` | **2 passed, 0 failed** |
| `cargo test text` | all matched tests passed |

Default test coverage in `tests/text.rs`:

- `.fnt` parse, sorted records, duplicate space handling, kerning lookup,
  no-kerning files, empty font, malformed markers/tails/sizes/materials/texels,
  truncated and malformed kerning blocks.
- Case-insensitive `FontSet` load and selected load, role file names, width
  spacing rule, missing-font errors.
- Advance, kerning replacement, spacing, line stepping, measurement, wrapping,
  blank lines, overlong words, alignment, clipping, vertical overflow, missing
  glyph fallback and missing reporting.
- Palette validation, index 0 transparency, page RGBA decode, wrong page size
  and material errors, inclusive UV conversions, bias math, atlas upload,
  tinted glyph rendering through the renderer, clipping, and release.
- Localizer full-key, suffix, case-insensitive, duplicate, merge, and literal
  fallback behavior.
- Every `UiLayout` rectangle containment, HUD tile UV endpoints, gauge scaling
  and clamping, choice row bounds, and main-menu mouse/keyboard/Quit confirm
  state transitions.
- Synthetic `TextUiAssets` load from a temporary data directory with missing
  `.b16` files, placeholder drawing, fallback font glyphs, message box, and
  dialogue placeholder border.

Real-data test coverage in `tests/text_real_data.rs`:

- Verifies 14 `.fnt` files at 110,664 bytes and `numg`/`numr` at 770 bytes.
- Verifies 16 fonts, record counts 202/24, distinct codes 192/14, space
  variants 11, kerning groups 114 and pairs 12,996, line heights, width-based
  spacing, and representative kerning pairs.
- Verifies `RPG.PAL` is 6-bit, palette expansion, all four pages and zero
  counts, transparent index 0, and opaque palette-colored texels.
- Verifies `e_panel.uni` strings ("New Game", Quit, copyright) and `Stage1.uni`
  strings ("Wake up, sir!", the Ash line).
- Verifies `"New Game"` and localized lines in their layout rectangles.
- Renders main menu, Quit prompt, HUD, and dialogue with the real Ash portrait
  to `%TEMP%/opensoulbringer_text_real_tests/*.png` and prints paths.
- Verifies HUD red/blue fill pixels, portrait pixels, texture counts, and full
  texture release.

## Remaining gaps for Phase 5

- Exact glyph and button colours for normal, hover, selected, disabled,
  dialogue, and tooltip states remain Open.
- Exact main-menu hover visuals, quit prompt box geometry, and quit return flow
  remain Open.
- Cursor sprite loading and drawing (`tpage82.bin`, slot `0x52`) is not
  implemented.
- HUD dynamic 3D icons, weapon model, slot text, slot numbers, and per-slot
  labels are not drawn. Only the baked `.b16` art, fills, documented labels,
  and message box render.
- Exact message box and tooltip geometry is a placeholder above the HUD.
- Dynamic dialogue box sizing uses a fixed 200 px wrap width and measured
  height for all shipped languages, but original screen-size/widescreen layout
  modes and the Hx-specific draw path are still approximations. Portrait
  caching slots `0x6D..=0x6F` and default no-portrait slot behavior are not
  implemented.
- Exact choice row rectangles, hover colors, and row hit testing need original
  frame captures. Current rows are placeholder geometry that fits 16 entries.
- Portrait orientation, crop, and frame assumptions were checked only visually
  with a 256x256 palette page.
- Non-English remap tables and `.ppu` fast lookup are not wired into
  `Localizer`. It reads `.uni` directly.
- Rotated glyph rendering, text-limit ellipsis, and exact leading/trailing
  space wrapping behavior are not implemented.
- The 6-bit palette expansion is inferred from data and visuals. The original
  palette upload conversion path is not verified in the EXE.
- Screen-specific layouts for load/save, options, inventory, map, quest, and
  credits are not modeled beyond the main-menu, HUD, and dialogue structures.
- `TextUiAssets` is not connected to `GameSession`, input, or the windowed loop.
  Integration belongs to the Phase 5 game-loop work.
- Glyph drawing emits one quad per glyph. Batched glyph drawing is deferred.

## Phase 6 main-menu parity fixes (2026-12-17)

The baseline `main-menu` comparison at tolerance 2 / threshold 2% fell from
**41.7256%** (128,181 / 307,200) to **35.0312%** (107,616 / 307,200). It stays
above the gate; the residual is documented below and in `docs/BUGS.md`
(`P6-BUG-004`, `P6-BUG-005`).

Changes:

- `src/text/render.rs`: `TextUiAssets` now loads a pre-composed 640 x 480
  `main_menu_background` texture when all six `fetlu/fetmu/fetru/feblu/febmu/febru`
  `.b16` pages are present. It samples each source page with the measured
  vertex-anchored nearest mapping (`floor(local_x * 1.1972)` and
  `floor(local_y * 1.0625)` inside the fractional 213.33 x 240 cells), maps
  transparent `A1R5G5B5` texels to opaque black, expands 5-bit red/blue by bit
  replication, and expands green through 6-bit RGB565 bit replication
  (`g6 = (g5 << 1) | (g5 >> 4)`). `draw_main_menu_tiles` draws this single
  texture; synthetic fixtures without the six pages still use the old six-quad
  or placeholder path. `release` releases the extra texture.
- `src/text/render.rs`: main-menu labels and the copyright line now use
  `draw_menu_glyphs`. Each glyph covers `(width + 1) x (height + 1)` pixels
  (first/last source texel centres aligned), matching the original D3D7
  rasterized glyph quads, and palette colours pass through RGB565 rounding
  (`r5 = (r + 4) >> 3`, `g6 = (g + 2) >> 2`, `b5 = (b + 4) >> 3`) before
  bit-replication expansion. Main-menu glyph tops sit one pixel higher than
  the earlier layout.
- `src/text/layout.rs`: material-0 space glyphs advance by `width + spacing`
  without the `+1` inter-glyph step. This makes the measured "New Game"
  span 75 px and the copyright span 366 px, matching the original capture.
- `src/text/ui.rs`: `MainMenuLayout::copyright` is now
  `(220, 460, 420, 19)`, so the right-aligned line starts at x=274 and reaches
  the x=639 right edge like the original. The reimplementation copyright ink
  box is `(274,463)-(639,477)` in both frames.
- `src/app/replay.rs`: replay `meta.json` no longer echoes staging paths.
  `commands` keeps flags and non-path values but replaces path-valued flags
  (`--config`, `--data-root`, `--save-dir`, `--checkpoint-dir`, `--frames-dir`,
  `--inputs`, `--save`, `--save-on-exit`) and path-looking arguments with
  `<path>`; the program argument is reduced to its file name. `replay.inputs`,
  `replay.frames_dir`, `replay.save`, and `replay.save_on_exit` become
  `<path>` when present, and `snapshot.config_path` becomes `<config>` while
  `config_sha256` and the effective settings stay intact.

Remaining main-menu mismatches (evidence from the 640 x 480 client crop):

- Background tiles: per-channel texel selection still differs by roughly one
  5-bit level around edges (`P6-BUG-005`). Neighbouring texel colours within
  a 5 x 5 window explain 97.9% of reflected pixels to +/-2 levels, which
  indicates the original D3D7 rasterizer selects some adjacent texels
  differently from the measured affine floor mapping; a general per-row or
  per-cell affine mapping does not remove this residual. The original capture
  also passes through a 16-bit RGB565 output surface, whereas the engine's
  headless renderer is RGBA8; the background texture pre-composition emulates
  the measured RGB565 green expansion.
- Main-menu labels: the stretched glyph geometry and dominant bright-yellow
  colour (`rgb(239,235,41)`) now match, but the original 16-bit capture also
  shows a second bright level (`rgb(247,235,41)`) and anti-aliased edge
  colours that vary per pixel; the flat-colour glyph path does not reproduce
  that per-pixel variation (`P6-BUG-004`). The reimplementation label ink box
  matches `(282,92)-(356,103)`.

Totals for the updated main-menu frame: exact pixels 64.9688%, differing
22.3359% by delta 3-16, 10.1449% by delta 17-64, and 3.0153% by delta >64.
Region diffs: buttons column 42.1129%, labels band 28.1019%, left background
31.5156%, right background 33.4970%, top band 29.8835%, bottom band 27.8187%,
copyright band 31.4792%, left medallion 45.8229%, right medallion 45.3125%.

Tests updated: `tests/text.rs` (space advance 4 px, copyright rect geometry,
synthetic assets have no pre-composed background), `tests/text_real_data.rs`
(17 textures while assets live: 4 atlas + 12 UI pages + pre-composed menu
background), and `tests/replay_cli.rs` (two runs with different staging
directories must write byte-identical `meta.json` with no staging paths).

## Second main-menu parity iteration (2026-12-17)

The `main-menu` comparison at tolerance 2 / threshold 2% fell from
**35.0312%** (107,616 / 307,200) to **33.9951%** (104,433 / 307,200) after
the measured 8-bit scaling and RGB565 truncation step was added to
`compose_main_menu_background` in `src/text/render.rs`.

Background colour path now:

1. Expands each `A1R5G5B5` source texel to 8-bit. Red and blue use bit
   replication `(v << 3) | (v >> 2)`. Green is first replicated from 5 to
   6 bits `(g5 << 1) | (g5 >> 4)` and then expanded from 6 to 8 bits
   `(g6 << 2) | (g6 >> 4)`.
2. Applies the measured 8-bit scaling stage
   `((v * 256 + 127) / 255).min(255)`, consistent with a 0x80
   modulate-2x path, and rounds to 8-bit.
3. Truncates to the original RGB565 16-bit output surface
   (`>> 3` red, `>> 2` green, `>> 3` blue) and expands back to 8-bit with
   bit replication. This reproduces the +1-step bright-channel variants
   (for example source `(247, 247, 255)` appears as
   `(255, 251, 255)` in the original capture).

The mapping constants are unchanged: `floor(local_x * 1.1972)` and
`floor(local_y * 1.0625)` inside the fractional 213.33 x 240 cells.

Measured result: exact pixels 66.0049%; delta 3-4 2.5641%; delta 5-8
13.0026%; delta 9-16 5.8158%; delta 17-64 10.1361%; delta >64 2.4766%.
Region diffs: buttons column 41.2298%, labels band 27.2019%, left
background 30.4180%, right background 32.1265%, top band 26.5398%, bottom
band 27.8188%, copyright band 31.4792%, copyright crop 36.4316%, left
medallion 45.2604%, right medallion 44.6667%.

Remaining cause (detailed in `docs/notes/main-menu-parity.md`): about one
third of background pixels still differ by 1-2 5-bit steps along gradients
and edges. Diagnostics show the original capture is point-like rather than
bilinear/bicubic: a transformed point-sampled source model matches about
64.5% of background pixels and beats bilinear (~59%), bicubic/Lanczos,
wider box/Gaussian kernels, mip blending, and quadratic/homography warps.
No affine or per-tile mapping reaches the residual, and the remaining
difference is attributed to an unmodeled per-pixel resampling/filter phase
in the original 640x480 windowed capture path. Text glyph colour variance
also remains (`P6-BUG-004`). Tests stay green:
`cargo test --test text` 16 passed; `cargo test --test text_real_data -- --ignored` 2 passed.
