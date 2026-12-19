# Cutscene Skip Fast-Forward (#134)

Status: implemented in `src/session/**`, `src/script/{host,vm}.rs`,
`src/entity/door.rs`, `src/animation/mod.rs`, and `src/app/window.rs`; tests
in `tests/cases/core_session/session_closure.rs`. The original game was not
launched. Original data at `E:\SteamLibrary\steamapps\common\Soulbringer` was
read only for parity checks.

## Problem

`GameSession::skip_cutscene` previously dropped `pending_job`, `pending_wait`,
active captures, scheduled capture notifications, and pending controls. Script
lines after the first blocking wait never ran, so skipping a cutscene lost
remaining flags, items, gold, EP, quests, placement/teleport moves, triggers,
callbacks, and final actor transforms. The skip shortcut must instead play the
remaining cutscene instantaneously and apply its effects.

## Original parity evidence

From `ghidra/notes/dialogue.md`, `ghidra/notes/vm-runtime.md`, and
`ghidra/notes/gameplay-gaps.md`:

- The global skip flag is `DAT_0355910c` (`0x0355910c`), set by input handling
  `0x58d900` and cleared when the input mode returns to `0`.
- `Say` and `UUSay` wait loops pump the game loop and exit when the skip flag
  or abort query `0x689ba0` is set. `FUN_005444ac` returns early without
  changing dialogue state when the skip flag is already set on entry.
- `GetChoice` pumps until selection, skip, or abort; skip/abort forces the
  result to `0` and closes the menu. `MENUEXIT` tests `Choice == 0`. All 65
  shipped `GetChoice` sites are inside `WHILE !MenuExit` loops, so choosing the
  result `0` branch is the original skip exit path.
- `Wait` loops while `now < deadline`, skip is clear, and abort is clear, so
  the skip flag ends a time wait early. Blocking `UUComplete`,
  `UUFade`, `UUCameraComplete`, and `UUDoorStill` waits also pump the game loop
  and honor the same interrupt state.

The original flag therefore aborts presentation waits and forces the choice-0
branch, but does not by itself guarantee that an un-awaited controller or
queued callback has completed its transformation. The issue requirement is
stronger: skip must finish the remaining script and apply every side effect
once. The implementation keeps the original skip-flag semantics for dialogue
(`Say`/`QuickSay`/`UnimportantSay` become no-ops, `Choice = 0`), resolves every
blocking wait immediately, and additionally completes finite transforms and
capture callbacks before releasing cutscene presentation state.

## Implemented behavior

`GameSession::skip_cutscene` is active for `cutscene_active()`, a pending
script job or wait, dialogue speech, or an active choice menu.

1. **Skip-flag dialogue semantics.** While fast-forwarding,
   `Dialogue::set_skip_flag(true)` is active. Existing speech is cleared and
   voice stopped. Remaining `Say`/`QuickSay`/`UnimportantSay` calls return
   immediately without adding dialogue history; `GetChoice` returns `0`,
   clears rows/menu, and takes the script's `CASE 0`/exit branch. `ResetChoice`
   still sets `-1`, so `GetChoice` overwrites it with `0` on the skip result.
   Interrupt flags are restored after the fast-forward.
2. **Blocking waits resolve immediately.**
   - `Speech`: clear active speech and stop voice.
   - `Choice`: cancel with result `0`.
   - `Character` (`UUComplete`): finish the character's capture timer and
     snap/complete its finite `MoveTo` and `LookAt` controllers, then complete
     the control action.
   - `Clock` (`Wait`): complete timer-driven state without advancing the global
     tick/clock (`active_captures`, fade, camera pan, door transitions).
   - `Ticks`: complete immediately.
   - `Fade`: snap the fade to its target level.
   - `Camera`: snap the active pan to its target preset.
   - `DoorStill`: settle the door transition to its final state and ratio and
     record the `DoorTransition` event.
3. **Remaining script commands execute through the normal host.** The
   suspended `ScriptCursor` resumes in place, so VM state, `RunS`/`TryToRunS`
   call frames, `IF`/`WHILE`/`SWITCH`, `Set/Add/AddTo/Remove`, flags,
   `AwardOb`, `Gold+`/`Gold-`, `AwardEP`, `QLAdd`/`QLRemove`/`QLDelete`,
   `PlaceC`/`MoveC_1tel`/`KillC`/`RemoveC`, `Capture`, UI/presentation
   commands, and audio commands all run exactly once. Script errors are
   recorded in `script_errors` and abort only that cursor, matching normal
   execution.
4. **Finite transforms snap during fast-forward.** `MoveC`/`MoveCDir` and
   `LookAt`/`LookAtTurn` commands executed while fast-forwarding apply their
   final position/facing immediately and do not leave a controller or
   `UUComplete` pending. Controllers already running before skip are snapped in
   `snap_fast_forward_controllers` (destination and arrival facing for
   `MoveTo`; target facing for `LookAt`) and removed. Persistent non-finite
   controllers on characters touched by the skipped job are cleared during
   cleanup; player `P` controllers are always cleared so input restores.
5. **Captures and notifications complete.** New `Capture`/`TDCapture`/
   `AddControl Capture` commands during fast-forward keep the last-capture map
   and record, queue their `notify`/`Notifies` VIGs, and finish immediately
   without an active capture timer or pending control. Captures already active
   before skip are finished by expiring their timer and clearing
   `entity.ai.animation` / animation runtime state. Queued notifications are
   drained in stable `due_ms` order exactly once (`fired_notifications` and
   VIG trigger counts match normal runs); notification VIGs run through the
   same fast-forward loop so their waits and side effects also complete.
6. **Nested callbacks and loops.** Capture notification VIGs may run between
   script yields with the outer cursor suspended on a bounded stack (max 32).
   This lets loops such as `WHILE gg_callbacks < 3 / Wait 25 / ENDWHILE` see
   callback side effects and terminate. Side-effect loops such as
   `WHILE n < 4 / RunS Bump / Wait 1 / ENDWHILE` run their body the expected
   number of times. `CC-<char>` loops see finished captures/controllers; VM
   `max_loop_iterations`/`max_steps` and a 250,000-iteration outer guard bound
   malformed or externally-driven waits (`WHILE !ISDEAD-X / Wait 500`).
7. **Cleanup.** After the script and notifications finish, skip stops voice,
   clears widescreen (`false`), restores `PlayerControl on`, clears
   photo/mouse/HUD toggles, restores `NormalCam`, snaps fade to `0`, clears
   light-radius overrides, cancels captures, clears scheduled notifications
   and pending controls, removes scripted controllers from touched actors,
   mirrors AI back to entities, syncs animations, and drains audio events.
   World side effects (flags, inventory, gold, EP, quests, positions, teleports,
   triggers, door states, map state) are preserved.

## Live script flag visibility

`AwardEP` and `ChangeXP` read flag values through host actions. Because the
session moves the VM out of `GameSession` while resuming a cursor, the VM now
syncs a snapshot of its variable table to the host before every action
(`ScriptHost::sync_variables`). `SessionScriptHost` stores it in
`active_script_variables`; combat command dispatch reads that snapshot instead
of the temporarily empty `GameSession::vm`. This makes `Set xp / AwardEP xp`
in the same resume step apply EP normally during accelerated playback and
normal play.

## Limitations and guards

- Fast-forward does not advance `tick`, timer atoms (`ONESEC`, `FIVESEC`, ...),
  or wall-clock `clock_ms`; loops that wait only on timer atoms or on
  simulation events that cannot happen without world ticks (for example
  `WHILE !ISDEAD-X / Wait 500`) hit the VM loop limit and continue after the
  loop. No world simulation time is fabricated.
- Teleport rectangle triggers are checked by the normal tick loop; skip does
  not run arbitrary world ticks. Explicit scripted moves (`MoveC_1tel`,
  `PlaceC`, `MoveC`) and their recorded teleport/arrival state are applied.
- `recording` and other intentionally persistent non-cutscene presentation
  state set by script commands is left as set; only cutscene lock state
  (widescreen, player control, camera, fade, light radii, captures, controllers,
  pending controls) is cleared.
- Notification delivery is accelerated to the script's fast-forward timeline
  and ordered by `due_ms` with insertion-order tie break; it does not advance
  the real session clock.

## Tests

- `tests/cases/core_session/session_closure.rs` (9 focused tests):
  `skip_cutscene_fast_forwards_all_effects_waits_callbacks_and_cleans_up`
  (flags, MoveC/MoveC_1tel/PlaceC/LookAt, AwardOb/gold/EP/quest log/AddControl
  trigger, capture notifications, callback-wait loop, side-effect loop,
  `GetChoice` skip branch, fade/camera/door waits, cleanup, exact counts,
  determinism),
  `skip_cutscene_matches_normal_completion_world_effects`,
  `skip_cutscene_finishes_preexisting_capture_and_movement_wait`,
  `skip_cutscene_normalizes_timers_before_speech_resume_and_choice_skip`,
  `skip_cutscene_orders_notifications_against_wait_deadlines`,
  `skip_cutscene_preserves_blocked_move_and_move_facing_rules`,
  `skip_cutscene_preserves_intentional_final_state_and_persistent_controller`,
  `skip_cutscene_records_script_errors_and_abnormals_without_pending_state`,
  `skip_cutscene_bounds_waiting_loop_and_leaves_no_pending_state`, and updated
  existing cutscene skip/lock tests.
- Existing real-data console test (`debug_console_real_data`) exercises
  `skip-cutscene` fast-forwarding a real `TalkToAllis` choice loop.
