# Movement Speed Calibration and Input Lock (Issues #112 / #114)

Status: implemented on `fix-move-lock`, 2026-12-19.

## Movement speed (#112)

The 100 ms session tick uses these calibrated speeds:

| Actor | Walk | Run | Step per 100 ms tick |
|---|---|---|---|
| Player manual/click | 480 units/s | 720 units/s | 48 / 72 |
| NPC AI `MoveC` / controllers | 480 units/s | 600 units/s | 48 / 60 |

- `src/app/window.rs`: `MOVE_STEP_FIXED = 48.0`, `RUN_STEP_FIXED = 72.0`.
  The previous values were 96/144 (960/1440 units/s, 3.75 map cells/s walking).
  Click/hold movement uses the same fixed steps and arrival clamp as before.
- `src/ai/engine.rs`: `AiConfig::default().walk_speed = 480.0`,
  `run_speed = 600.0`, keeping `speed_scale = 1.0` so per-test custom speed
  overrides remain independent. The original controller constants are
  `2000.0f` (`0x1007d974`) and `2500.0f` (`0x1007d978`) with a `1.25` run:walk
  ratio; the calibrated defaults apply a `0.24` scale to `480/600` so NPC walk
  matches player walk, NPC run stays below player run, and the source ratio is
  preserved.
- Evidence: `eriv.s` `ErivFerryVig` moves `P`/`ALLIS` over named positions
  (`pP_POINT` -> `pP_TALK` ~842 units, `pALLIS_JUMP` -> `pALLIS_TALK`
  ~1133 units, `pP_TALK` -> `pP_END` ~4872 units) with `UUComplete` waits.
  At 48 units/tick the long walk-away takes ~100 ticks instead of ~25; the
  opening cutscene still completes within the real-data camera test budget
  (finished tick 1664 on original `eriv` data) with all movement milestones.
- Collision/wall-slide (`GameSession::move_player`), click arrival clamping,
  AI path arrival radius, and deterministic replay remain unchanged.

## Input lock (#114)

`GameSession::player_input_locked()` is true when any of these hold:

- `cutscene_active()` (widescreen, active captures, pending character
  controls, scheduled capture notifications, Character/Fade/Camera waits);
- `!dialogue.player_control()` (`PlayerControl off`);
- dialogue `menu_active()` or `is_speaking()`;
- `player_script_controlled()`: player `P` has an active AI controller or
  `AiBehaviorMode::Scripted`.

`GameSession::skip_cutscene()` now also restores `PlayerControl on`, so `.`
skip returns control cleanly even when the script that issued
`PlayerControl off` was dropped.

Window gating (`src/app/window.rs`):

- `player_keyboard_step` and `player_click_step` return zero/`None` while
  locked or dead; `step_game_tick` passes the session lock and clears click
  state while locked.
- `handle_mouse_click` returns while `player_input_locked()` (after dialogue
  choice/speech priority), so world clicks, click-to-move, and hold-to-move are
  blocked; LMB press state is not armed while locked.
- Attack/interact/examine/take-all/use-key/drop/target actions and action-slot
  priority also use the lock; open screens/panels and the combo editor remain
  blocked as before.
- Scripted AI controllers (`MoveC`, `LookAtTurn`, captures) still update and
  move actors while the player lock is active.

## Tests

- `tests/cases/ui_text_cli/manual_input.rs`:
  `player_and_npc_walk_run_speeds_are_calibrated_for_100ms_tick`,
  `session_lock_suppresses_keyboard_and_click_movement_until_released`
  (speech, choice, widescreen cutscene, `PlayerControl off`, restoration).
- `tests/cases/core_session/session_closure.rs`:
  `scripted_cutscene_locks_player_input_moves_actors_and_restores_control`
  (scripted `MoveC` moves while locked, `.` skip and normal completion both
  restore control).
- `src/app/window.rs` unit tests updated for 48/72 steps and lock gating.
- `tests/cases/core_data/ai_script.rs` updated for calibrated walk pacing.
- Real-data checks with `SOULBRINGER_GAME_DIR`:
  `real_data_eriv_ferry_cutscene_camera_cuts_pans_and_captures`,
  `original_eriv_*` (12 tests), and
  `camera_relative_movement_uses_rotated_yaw_on_real_eriv_pier` passed.
