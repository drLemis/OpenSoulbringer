# Camera Arbiter and Player Camera Controls (P8.2.1)

Status: implemented in `src/app/camera.rs`, `src/app/terrain.rs`,
`src/app/window.rs`, `src/app/replay.rs`, `src/session/presentation.rs`,
`src/session/host.rs`, and `src/renderer/windowed.rs`. The original game was
not launched.

## 1. Precedence

`CameraArbiter` resolves the render camera each frame:

- Explicit static preferences (`save`, `default`, `capture`, and replay `auto`)
  return the `select_camera` decision unchanged. Script camera commands and
  player camera controls never change these poses, so existing capture frames
  stay byte-identical.
- `follow` resolves the live session `CameraState` and player controls.

## 2. Script camera semantics

`cam.dat` presets come from the level `TextData` (`CamSpot` eye/target). Named
targets fall back to active characters (case-insensitive script id, including
`P`) and `spos.dat`/`tele.dat` points.

| State | Resolution |
|---|---|
| No script override | Follow camera centered on `P` with the default geometry. |
| `CamCut <name> [angle]` | Cut immediately to a `cam.dat` preset or follow geometry around a named target. Optional angle sets yaw for player/point targets. |
| `CamPan <name>` | Interpolate linearly from the previous pose to the target over `SetCamMoveConstant` ticks (default 1, clamped 1..60). On completion `CameraState` copies the target to `current_preset` and clears `moving`. |
| `CamCentre <target>` | Shift the active camera target to the named character/point and preserve the eye-target offset. |
| `FreeCam` | Latch the current raw script pose and stop following the player. |
| `NormalCam` | Clear preset/centre/lock state and return to follow. |
| `CamNLock <angle>` | Follow the player with locked yaw (degrees converted to radians). |
| `SetCamMoveConstant [n]` | Store the pan duration constant. |
| `SetCamMoveNormal [n]` | Return to normal move mode and cancel an active pan. |
| `UUCameraComplete` | Existing session wait on `CameraState::moving`, now matching the interpolated move duration. |

`CameraState::tick` counts down `move_remaining_ticks`; `move_total_ticks`
records the pan duration used by the arbiter fraction. Completion and
`PendingWait::Camera` clearing use the same `moving` flag.

## 3. Player controls

- Numpad 4/6 and right-mouse drag add yaw/pitch offsets to dynamic poses.
- Numpad 8/2 set yaw so the camera sits in front of or behind the character
  using the player facing angle.
- `Z` multiplies dynamic camera zoom by `1.35` while held; releasing `Z`,
  moving the player, losing focus, or entering a new map resets zoom.
- `F2`/`F3` adjust `GammaControl` in `0.1` steps from `0.6` to `1.8`.
  `WindowPresenter::set_gamma` applies it in the windowed present fragment
  shader only; headless renderer output and replay frames ignore gamma.

`TerrainView::apply_camera` keeps the existing 128-unit follow rebuild
threshold and rotation/zoom rebuild triggers, while script cuts/pans rebuild
immediately on pose changes. `TerrainView::draw_scene` projects characters for
`Follow` and `Script` sources and keeps the fixed placeholder composition for
static sources.

## 4. Tests

Synthetic tests in `tests/camera_arbiter.rs`:

- `synthetic_script_cut_pan_centre_modes_and_camera_complete` covers cut,
  3-tick pan interpolation, `UUCameraComplete`, `CamCentre`, `FreeCam`,
  `NormalCam`, `CamNLock`, and player/point targets.
- `static_camera_preferences_ignore_script_camera_and_controls` covers
  capture/default/auto/save precedence and fallback.
- `player_camera_controls_change_dynamic_view_only` covers yaw/pitch/zoom,
  front/behind yaw, and static-mode isolation.
- `terrain_view_applies_script_camera_and_returns_to_follow` renders a
  synthetic scene before/after a cut and after returning to follow.
- `gamma_control_round_trips_through_neutral` covers gamma stepping/clamps.

Ignored original-data test:
`real_data_eriv_cam_dat_cut_pan_and_camera_complete` loads `eriv` plus its
`cam.dat` and exercises `pos100` cut, `chat` pan over 4 ticks, completion, `P`
cut with 90-degree lock, `CamCentre`, and `NormalCam`.

## 5. Limits

- Camera easing curves are linear over session ticks; original interpolation
  curve constants remain open research.
- Script pan duration uses `SetCamMoveConstant` as a tick count (clamped to
  60); exact original units remain open.
- `FreeCam` holds the pose without a collision/free-fly controller.
- Gamma affects only the windowed present pass, not headless replay output.
