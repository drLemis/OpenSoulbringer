# Movement Speed Calibration and Input Lock (Issues #112 / #114 / #122)

Status: implemented on `fix-move-lock`, 2026-12-19; scripted cutscene pacing
restored on `fix-scripted-move-speed`, 2026-12-19.

## Movement speed (#112, #122)

The 100 ms session tick uses these speeds:

| Actor | Walk | Run | Step per 100 ms tick |
|---|---|---|---|
| Player manual/click | 480 units/s | 720 units/s | 48 / 72 |
| Ambient NPC AI controllers | 480 units/s | 600 units/s | 48 / 60 |
| Scripted `MoveC` / `MoveCDir` | 2000 units/s | 2500 units/s | 200 / 250 |

- `src/app/window.rs`: `MOVE_STEP_FIXED = 48.0`, `RUN_STEP_FIXED = 72.0`.
  The previous values were 96/144 (960/1440 units/s, 3.75 map cells/s walking).
  Click/hold movement uses the same fixed steps and arrival clamp as before.
- `src/ai/engine.rs`: `AiConfig::default().walk_speed = 480.0`,
  `run_speed = 600.0`, keeping `speed_scale = 1.0` so per-test custom speed
  overrides remain independent. Ambient controllers (Engage, Wander, Follow,
  Attack) keep this calibration so normal NPC walking matches the player and
  running does not outrun the player. The original controller constants are
  `2000.0f` (`0x1007d974`) and `2500.0f` (`0x1007d978`), multiplied in the
  original constructor by the actor speed scale `[DAT_100a5c00+0x1c]`
  (default `1.0`). The source `MoveC`/`MoveCDir` commands install the
  approach controller directly, so issue #122 restored their source speeds in
  `AiConfig::scripted_walk_speed = 2000.0` and `scripted_run_speed = 2500.0`
  (200/250 units per 100 ms tick, 1.25 run:walk ratio) instead of applying the
  #112 `0.24` ambient calibration to cutscene markpoint travel.
- `MoveC`/`MoveCDir` still use the source arrival radius `70.0` and the #116
  step-ignoring path/steering variants, so pier/terrain steps do not block a
  scripted move. The real-data `eriv` and `faith` paths below are direct
  segment paths (no A* detour).
- Real-script timing evidence:
  - `eriv.s` `ErivFerryVig`: `pP_TALK` center -> `pP_END` center is
    ~4872 units (`MoveC P pP_END`, line 542). At source scripted walk speed
    the ~4802-unit trip after the 70-unit arrival radius takes 25 ticks
    (~2.5 s) instead of ~101 ticks (~10.1 s) at 480 units/s.
  - `faith.s` `FestivalOfLights`: `pBART_FEST` center -> `pBART_LEAVE_FEST`
    center is ~6192 units (`MoveCDir BARTH pBART_LEAVE_FEST`, line 1012).
    At source scripted walk speed the trip takes 31 ticks (~3.1 s) instead of
    ~128 ticks (~12.8 s) at 480 units/s; `run` takes 25 ticks (~2.5 s).
  - The script's `Wait 2000` / `Wait 4000` timings now line up with
    characters reaching or clearing their markpoints instead of lingering.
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

`GameSession::skip_cutscene()` fast-forwards the remaining script and then
restores `PlayerControl on`, clears scripted controllers on touched actors and
the player, and snaps finite `MoveC`/`LookAt` transforms to their final
destination/facing. `.` therefore returns control cleanly even when the script
that issued `PlayerControl off` was suspended at a wait.
See `docs/notes/cutscene-skip-fast-forward.md`.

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
  `player_manual_and_scripted_walk_run_speeds_are_calibrated_for_100ms_tick`,
  `session_lock_suppresses_keyboard_and_click_movement_until_released`
  (speech, choice, widescreen cutscene, `PlayerControl off`, restoration).
- `tests/cases/core_data/ai_script.rs`:
  `ambient_controllers_keep_calibrated_speeds_while_movec_uses_source_speed`
  (ambient EngagePoint/run 48/60 per tick; scripted MoveC/run 200/250).
- `tests/cases/core_session/session_closure.rs`:
  `scripted_cutscene_locks_player_input_moves_actors_and_restores_control`
  (scripted `MoveC` moves while locked, `.` skip and normal completion both
  restore control),
  `scripted_cutscene_moves_and_animates_during_waits_and_captures` and
  `scripted_cutscene_completion_is_deterministic`.
- `src/app/window.rs` unit tests cover the 48/72 manual steps and lock gating.
- `tests/cases/core_data/ai_script.rs` checks scripted MoveC/MoveCDir modes
  and arrival facing/radius.
- Real-data checks with `SOULBRINGER_GAME_DIR`:
  `tests/cases/real_data/cutscene_speed_real_data.rs`:
  `real_data_eriv_intro_road_walk_reaches_p_end_in_source_time` (deterministic
  25-tick road walk) and
  `real_data_faith_apothecary_leaving_town_reaches_markpoint_in_source_time`
  (deterministic 31-tick walk / 25-tick run with arrival facing);
  `real_data_eriv_ferry_cutscene_camera_cuts_pans_and_captures`,
  `original_eriv_*`, and
  `camera_relative_movement_uses_rotated_yaw_on_real_eriv_pier` passed.
