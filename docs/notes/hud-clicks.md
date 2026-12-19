# HUD mouse hit-testing and click routing (#125)

Status: implemented on the windowed gameplay path.

## Hit-test sources

`src/render3d/hud.rs` defines the 640x480 HUD geometry and `hud_hit_test`.
The helper uses the source-backed rectangles in `UI_LAYOUT.hud`
(`ghidra/notes/text-ui.md` section 3.3) and the live overlay geometry from
`HudState`:

- Bottom bar: compass, inventory, hit points, mana, options, enemy, enemy hit
  points, character/portrait, and right orb rectangles. The interactive
  buttons are compass, inventory, character, and options. The gauges and the
  locked right orb consume the click without an action.
- Right column: weapon previous, weapon box, and weapon next arrows. Six
  category icon rectangles map to `SidebarCategory::ALL` order. Five move-slot
  rectangles map to action slots `0..=4`. The COMBO row opens the combo editor.
  Ten lower slot rectangles map to combo buttons `0..=9`.
- Live overlays: top-center combo buttons, sidebar category/object rows, and
  the five sidebar action rows. The action rows use the same rectangles as the
  source move slots.
- Combo editor overlay: clicking the name row starts rename. Clicking the left
  or right half of the combo-name list cycles the current combo. Clicking an
  action row selects it. Clicking the loop marker toggles the loop start.
  Clicks outside the editor panel are still consumed because the editor is
  modal.

## Click priority and scaling

Open screens handle clicks first. Dialogue choices and active speech handle
clicks second. The live HUD handles clicks third. World click-to-move,
interact, pickup, talk, and attack handlers receive a click only when
`hud_hit_test` returns `None`.

The source coarse HUD test `0x5171E8` consumes every click in the right column
(`x > 5/6 * W`) or the bottom bar (`y > 7/8 * H`) even when the pixel has no
button action. The window passes `cursor_to_canvas` pointers to
`hud_hit_test`, so the hit test uses the same 640x480 canvas as drawing.
`hud_hit_test_output` maps surface coordinates through `present_rect` for
letterbox and integer-scale present modes. Tests cover 640x480, 1024x768,
1024x600 non-4:3 output, aspect-preserving bars, and integer scale.

A HUD click clears `left_button_down` before the tick, so hold-to-move cannot
replace a HUD click with a world ground destination. A locked gameplay state
still consumes HUD clicks but does not run button actions, except for the
modal combo editor.

## Dispatch

`src/app/hud_click.rs` maps each hit to session calls:

- Inventory, character, options, and combo editor hits ask the window to open
  the existing manual panel.
- Category icons select the category. Weapon arrows cycle objects in the
  category. The weapon box and action rows activate the current or selected
  action slot.
- Combo buttons call `GameSession::activate_combo_button`, which keeps the
  combat-only rule.
- Combo editor clicks call the existing `ComboEditorState` methods. Loop
  changes persist through `persist_combo_editor`.

## Remaining gaps

- The original stuck-compass state is not modeled. A compass click shows
  "The compass is not stuck." and is consumed.
- The locked right orb consumes the click. It does not open a screen.
- Combo editor add, remove, and new-combo controls still use the keyboard
  bindings because the overlay does not draw buttons for them.
- The window still ignores the display cursor sprite state from #126/#127
  work. This change only routes clicks and does not change cursor visibility
  or RMB capture behavior.
