# UI, Sprite, and Screen-Overlay Scaling (P8.7.1)

The original game authors HUD art, character sprite quads, cursor placement, target
markers, and most screen-space markers on a fixed 640x480 canvas. The renderer's UI
draw path maps canvas rectangles to the output frame with:

```text
output_x = canvas_x * output_width  / 640
output_y = canvas_y * output_height / 480
```

`Renderer::draw_ui_quad`, `draw_ui_quad_with_state`, `draw_ui`, and `draw_ui_rect`
apply that mapping for both destination rectangles and UVs; clipping uses the
separate output-pixel clip stack or the canvas helpers `set_ui_clip_rect` /
`push_ui_clip_rect`. `output_to_ui_point` is the inverse mapping for converting a
projected output anchor back into canvas units.

## Draw paths

- **HUD** (`src/render3d/hud.rs`): tiles, gauge fills, labels, slot dots, weapon
  silhouettes, compass, message boxes, and the software cursor use the UI draw path.
- **Sprites** (`SpriteCache::draw_quad` in `src/render3d/sprites.rs`): character
  parts are world-space quads projected with `Projection::for_output` into output
  pixels and drawn as depth-tested world triangles. They scale with output size
  and camera distance through camera projection rather than a fixed canvas height.
- **Follow characters** (`src/app/terrain.rs`): valid `.ty7` profiles compose
  world-space quads from the skeleton, world position, and camera; geometry is
  culled by projected quad bounds. Missing-profile or missing-page fallback
  markers remain canvas-authored UI rects around the projected feet anchor.
- **Target indicators** (`src/app/terrain.rs`) and **presentation markers**
  (`src/app/presentation.rs`): door, cart, fire, FX, ambient fly/prop, and dove
  rectangles are authored in canvas units around the converted anchor.
  `SetInsideLightRadius` and `SetOutsideLightRadius` update simulation state
  only and draw no overlay; cutscene skip and game-over retry clear that state.
- **Snow** (`render3d::draw_snow_overlay`, used by `TerrainView::draw_scene` and
  `render_full_frame`): deterministic particles are authored on the full
  640x480 virtual canvas and drawn with `draw_ui_rect`, so positions and sizes
  cover the full output and scale proportionally at any resolution, including
  non-4:3 sizes. Previously snow was generated in output pixels capped to
  536x420, which confined it to the top-left of larger windows.
- **Raw output-pixel draws** remain only for size-driven effects such as rain.
  Snow now uses the UI canvas path.

## Cursor hit-testing

`cursor_to_canvas` maps a window pointer through the present rect to 640x480 canvas
units. `target_character_at_screen_position` projects characters at the renderer
output size and converts the projected anchor to canvas units before comparing it
with the pointer, so hover/click tests match the scaled target indicators at any
output size or present rect.

## Tests

`tests/ui_scaling.rs` renders the synthetic HUD, cursor, message box, and a sprite
quad at 640x480, 1024x768, and 1024x600 and checks proportional bounds.
`tests/render3d.rs` checks that deterministic snow covers the full output
proportionally at 640x480, 1024x768, and 1024x600.
`tests/world_presentation.rs` checks a fire marker around its projected anchor at
the same sizes, and `tests/combat_targeting.rs` checks scaled pointer hit-testing.

## Text readability scaling

The opt-in `qol.ui_text_scale` (`1.0..=2.0`) and `qol.ui_text_contrast` options
affect the text-layer canvas draw path (menus, dialogue, journal, options,
inventory, slot list, shop, spell, HUD text overlays, and modal panels), not the
World/Output scaling formula above. The render3d HUD also receives the same
`TextRenderOptions` in windowed play. Destination glyph quads, wrapping, line
steps, visible counts, and hit-test rectangles scale/reflow from the loaded font
metrics while source font-page texels keep their original 256 x 256 UV
coordinates. Slot rows contain name+detail, spell rows reduce visible rows and
wrap name/cost, console capacity is shared between renderer and state layout,
and wrapped copyright/prompt/popup text fits its panel. Non-default readability
enables the sharp-bilinear present blit (taking precedence over explicit
`display.sharp_bilinear = false`) so the enlarged 640 x 480 canvas stays crisp.
Defaults remain 1.0/off and byte-identical. See `docs/notes/text-readability.md`.
