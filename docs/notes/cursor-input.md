# Cursor visibility, RMB drag, and movement-click sparkle (P8.9.9/P8.9.10)

Date: 2026-12-19. Issues: #126 and #127.

## Original evidence

- **Cursor pages and frame table.** `data\tpage82.bin`..`tpage84.bin`
  are texture slots `0x52`..`0x54`. `SoulbringeVCnoeax.exe::FUN_00682410`
  initializes 12 cursor animation groups, each with 16 frames of 32x32 cells
  at `0x0213af08` (stride `0x24`, 192 records total). The six non-cursor pages
  in `0x52` are:
  - `0x52` rows 0-1: rotating pentagram (frames 0..15)
  - `0x52` rows 2-3: medallion face (frames 16..31)
  - `0x52` rows 4-5: rotating pointer/arrow (frames 32..47)
  - `0x52` rows 6-7: shrinking red/gold ring (frames 48..63)
  - `0x53` and `0x54`: hand, face, sword, and area-circle cursor families.
  The gameplay/UI cursor draw call at `0x5efd11` passes
  `0x0213af08 + frame*0x24` to `FUN_004a912c` and uses the 32x32 cell
  source coordinates, with the material byte set to the page slot.
- **RMB freezes the cursor.** The original input loops (`0x4493d0`,
  `0x447020`) update cursor X/Y from DirectInput relative motion, then while
  mouse button byte 1 is held (`0x03559121 & 0x80`) and the camera drag flag
  `0x006b840c` is set, call `SetCursorPos` with the pre-update X/Y and write
  those values back to `0x03559114`/`0x03559118`. Relative motion is still
  consumed by the camera path. This is the model for freezing the software
  cursor and restoring the OS pointer anchor during RMB drag.
- **Coarse HUD hit test.** `0x5171e8(x, y)` treats the right action column and
  bottom bar as HUD: `x > 5/6 * W` (widescreen off) or `y > 7/8 * H`. On the
  640x480 canvas this is `x > 533.33` or `y > 420`.
- **Cursor visibility.** `DAT_03559110` gates the software cursor draw in the
  game loop; `HideMouse`/`ShowMouse` toggle `UiToggles::mouse_visible`.
  Original windowed play uses the software cursor as the in-window pointer;
  blocking screens, dialogue/cutscene HUD-hidden states, and menus need the OS
  cursor instead.

## Implementation

- `src/app/input.rs`
  - `CursorDragState` freezes the mapped canvas cursor while RMB is held and
    returns the physical anchor for `Window::set_cursor_position`; releasing
    keeps the frozen position so the synthetic warp back to the anchor does
    not jump the software cursor. Device relative motion still drives
    `rmb_camera_rotation` and the `CameraArbiter`.
  - `CursorVisibilityState` hides the OS cursor only while focused, the
    software cursor is actually drawn, and pointer capture is inactive;
    focus loss, menus, blocking screens, dialogue/cutscene HUD-hidden states,
    `HideMouse`, `PhotoOn`, fallback rendering, and capture release restore it.
    Blocking screens suppress the software cursor draw while open so it does
    not appear under the OS-cursor screen UI.
- `src/app/window.rs`
  - `software_cursor_drawn()` matches the render3d HUD/cursor gate. Visibility
    updates are applied only on change and checked on focus/input/tick/render.
  - `handle_mouse_click` spawns `MoveClickSparkle` only for
    `WorldClickOutcome::MoveToLocation`, only outside `over_hud_canvas`, and
    only after dialogue/screen/lock/cutscene early returns. The sparkle stores
    the clicked ground point and projects it each frame so it stays attached to
    that ground point as the camera moves.
- `src/render3d/hud.rs`
  - `HudClickSparkle` renders frames from the `tpage82.bin` 16-frame ring
    (rows 6-7, 32x32 cells) at the projected ground point. One 100 ms game tick
    advances one frame; after 16 ticks the effect expires.
  - The sparkle shares the HUD/cursor visibility gate in
    `hud_state_from_session_with_sparkle`, so it never draws over dialogue or
    hidden-HUD states.

## Tests

- `src/app/input.rs`: `CursorDragState` freeze/warp/release and
  `CursorVisibilityState` transitions.
- `tests/cases/ui_text_cli/manual_input.rs`: cursor stability across RMB
  down/move/up at multiple render sizes and present options, pointer capture
  transitions, sparkle state timing, HUD/non-move click rejection, and
  projected ground-point stability across output sizes.
- `tests/cases/render_gpu/ui_scaling.rs`: sparkle frame source rectangles and
  rendering/scaling at 640x480, 1024x768, and 1024x600; frame 0/1 cell
  sampling with a cell-specific synthetic cursor page.
- `tests/cases/render_gpu/fade_transitions.rs`: sparkle hidden by `HideMouse`,
  widescreen cutscene, and dialogue speech and restored afterwards.

## Remaining gaps

- The exact original one-shot ground-click particle routine was not isolated
  to a dedicated function. The sparkle reuses the source-backed 32x32 ring
  frames from the cursor page (`tpage82.bin` rows 6-7) at the clicked ground
  point with deterministic 100 ms tick cadence.
- Native window-level cursor warp and OS hide/show behavior still needs a
  manual playtest; pure state and rendering paths are covered by tests.
