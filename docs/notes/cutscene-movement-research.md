# Cutscene Movement Research (Issue #95)

Status: research + fix plan, 2026-12-18. Scope: in-game scripted cutscenes
and dialogue sequences. Characters currently stand still and do not animate.

> Update (#134): cutscene skip (`GameSession::skip_cutscene`) now
> fast-forwards the remaining script, capture callbacks, and finite
> `MoveC`/`LookAt` transforms instead of cancelling the sequence. See
> `docs/notes/cutscene-skip-fast-forward.md` for the implemented behavior,
> original skip-flag evidence, guards, and tests.

## 1. Executive summary

The game loop does **not** pause `GameSession::tick()` during dialogue,
speech, choice menus, or scripted cutscene VIGs. The failures come from the
script-to-AI/animation bridge:

1. **`UUComplete` is a no-op in real sessions.** `Dialogue` implements pending
   control actions (`begin_control_action`, `complete_control_action`,
   `uu_complete`), but `GameSession` never calls `begin_control_action` when
   `MoveC`/`MoveCDir`/`LookAtTurn`/`Capture`/attack commands start, and never
   calls `complete_control_action` when AI controllers or captures finish.
   Every `UUComplete <char>` therefore returns `Completed` immediately.
   The script races ahead and later `MoveC`/`LookAtTurn` commands replace the
   still-running controller, freezing characters mid-move or at stale
   positions.
2. **`Capture` has a one-tick default duration and a one-frame clip.** Most
   `Capture <char> <anim>` forms have no duration argument; `apply_capture`
   defaults to `1` tick (`100 ms`). `AnimationClip::for_capture` then builds a
   `1`-frame clip and `tick_clocks` removes the capture on the next tick.
   During a long `Say`, the capture gesture disappears almost immediately and
   the actor returns to idle.
3. **Cutscene callbacks are blocked while a script job waits.** Scheduled
   `Capture notify`/`Notifies` callbacks are deferred while `pending_job` is
   active, and `poll_vigs` is skipped while `pending_job` exists. A callback
   cannot fire during a blocking `Say`/`Wait`, so timed animation events can
   drift or fire late.
4. **`SetMCap` does not select a clip.** The runtime records the override but
   never makes it the desired clip, so scripted mocap-style animation cannot
   show unless the actor already happens to play a clip with the same name.

## 2. Windowed loop and tick gating

### What ticks during dialogue and cutscenes

- `src/app/window.rs:2211-2225` runs `step_game_tick()` every 100 ms while
  `self.in_game && self.screens.is_empty()`. There is no dialogue check.
- `src/app/window.rs:1843-1858::step_game_tick` reads movement input, then
  calls `self.audio.advance_tick(&mut self.session)` and `self.session.tick()`.
- Dialogue state (`menu_active()`, `is_speaking()`) is only used to gate input
  handling (`src/app/window.rs:1303-1305`, `1559`, `1576`, `1835`) and target
  hover/draw options (`src/app/window.rs:1926-1928`). It does not stop ticks.
- `src/app/window.rs:2178-2209`: `self.transition.is_some()` only advances
  fade clocks in `step_transition_tick`; it does not call `step_game_tick`.
  New-game/load fade-in therefore holds the first session tick until the
  transition ends. This is a short delay, not the cutscene freeze.
- `src/app/window.rs:1844`: any open screen (pause, inventory, journal)
  blocks `step_game_tick`. Pausing during a cutscene intentionally freezes
  simulation.

### Tick order and gating

`src/session/mod.rs:1193-1249::GameSession::tick()`:

- Step 0 (`1197-1201`): audio/fade/camera presentation clocks and
  `advance_animations(SESSION_TICK_MS)`.
- Step 1 (`1202-1214`): `dialogue.tick()`, decrement `PendingWait::Ticks`,
  then if `pending_job.is_some()` call `resume_pending_job_if_ready()`, else
  clear `pending_wait` when ready.
- Step 2 (`1215-1216`): `tick_ai_phase()` (`sync_ai_from_entities`, `ai.tick`,
  attack bridge, `mirror_ai_to_entities`; `src/session/ai_combat.rs:2050-2057`).
  This runs even while dialogue is speaking or a script job is pending.
- Step 3-4 (`1217-1231`): combat, `entities.tick()`, item effects, teleports.
- Step 5 (`1232-1234`): `tick_presentation_controls()` (capture timers,
  filters, scheduled capture callbacks, sight triggers).
- Step 6 (`1235-1244`): `poll_vigs()` only when
  `config.script.enabled && config.script.poll_vigs && !script_paused &&
  pending_job.is_none()`. Then message queue consumption and
  `sync_animations_from_world()`.

Survey findings:

- `pending_wait` is a *resume condition* for the suspended VM job, not a stop
  for the simulation. `PendingWait::Speech`/`Choice`/`Character`/`Clock`/
  `Fade`/`Camera`/`DoorStill` are evaluated in `wait_is_ready()`
  (`src/session/mod.rs:2076-2092`). `Wait <n>` converts to a millisecond
  clock deadline (`src/session/mod.rs:933-944`; `Wait 500` = 750 ms, see
  `tests/session_closure.rs:36-49`).
- While a VIG body is suspended on `Say`, `Wait`, or `UUComplete`,
  `pending_job` is `Some` (`src/session/mod.rs:2018-2044`). AI updates still
  run, so an already-installed `MoveTo` controller moves the actor during
  dialogue. Script polling and new VIG bodies do not run until the job ends.
- `script_paused` is set only by the script `Pause` command
  (`src/session/host.rs:830-837`) and gates only `poll_vigs`, not resume of an
  existing pending job. The shipped scripts contain no `Pause` commands, so
  this is not the cutscene root cause.
- Scheduled capture notifications in `tick_presentation_controls`
  (`src/session/mod.rs:2265-2290`) are pushed back whenever
  `pending_job.is_some()` (`2278-2281`). The same block runs
  `apply_pending_flag_sets`, then returns to tick.

## 3. Script command execution paths

### Commands that move or turn characters

`src/session/host.rs:728-750::dispatch_action_strings`:

1. `addcontrol` first calls `record_control_command(args)`.
2. `dispatch_ai_combat_action` routes AI commands and `AddControl`.
3. Presentation commands (including `Capture`, `TDCapture`, `MoveC_1tel`,
   `SetMCap`) run in `dispatch_presentation_action`.

`src/session/ai_combat.rs:2074-2095` and `2115-2156`:

- `MoveC`, `MoveCDir`, `LookAtTurn`, `LookAtTurnFollow`, `Engage`,
  `EngageAndFace`, attack controllers etc. go through
  `dispatch_ai_command()` (`1726-1750`).
- It syncs entity state to AI, calls `ai.handle_script_command()`, then on
  `Applied` calls `mirror_ai_to_entities()`. It does not touch dialogue
  pending controls.
- `src/ai/script.rs:520-553` implements `MoveC`/`MoveCDir` as a
  `MoveToController` (named position resolved through
  `spos.dat`/`tele.dat`; optional `run`/`walk`/`march`/`back` mode).
  `LookAtTurn` (`563-583`) installs a `LookAtController` with
  `Placement::Direct`, which **replaces the whole controller stack**
  (`src/ai/script.rs:673-682` -> `AiEngine::replace_controller`
  `src/ai/engine.rs:587-598`).
- `PlaceC` is executed by `EntityStore::command_placec`
  (`src/entity/script.rs:384-452`): instant position/facing change, no
  controller.
- `MoveC_1tel` is executed by `SessionScriptHost` presentation dispatch
  (`src/session/host.rs:1505-1536`): resolves destination, writes entity
  position/facing directly, syncs AI, records `TeleportMoveRecord`. Instant,
  no movement interpolation.
- `AddControl` (`src/session/host.rs:1136-1238`) records a `ControlSpec` and
  handles session-owned wrappers (`Capture`, `TDCapture`, `Filter`,
  `SetScriptFlagControl`); otherwise `try_dispatch_ai_addcontrol`
  (`src/session/ai_combat.rs:1775-1815`) schedules an AI controller.

### `UUComplete` and `Capture`

- `src/dialogue/dialogue.rs:1059-1120`: `has_pending_control`,
  `begin_control_action`, `complete_control_action`, `uu_complete`.
  `uu_complete()` returns `Completed` immediately when the character is not
  in `pending_controls`. Otherwise it returns `WaitCharacter` (or clears on
  timeout).
- `src/session/host.rs:1069-1096` converts `WaitCharacter` into
  `PendingWait::Character { char_id, timeout_ticks }`, which yields the VM.
- Grep of `src/` shows `begin_control_action` is **called only in tests**
  (`tests/dialogue.rs`, `tests/dialogue_script.rs`), never from
  `dispatch_ai_command`, `apply_capture`, or `execute_action`.
  `complete_control_action` is only a public `GameSession` method
  (`src/session/mod.rs:1709-1715`), never invoked from the tick loop or AI
  completion paths.
- `src/session/host.rs:1240-1290::apply_capture`:
  - Parses `duration_ms` as the first numeric token before `notify`/`notifies`
    and computes `duration_ticks = duration_ms.map(|ms| ms.div_ceil(100).max(1)).unwrap_or(1)`.
    The 2-argument `Capture <char> <anim>` form therefore always gets
    `duration_ticks = 1`.
  - `TDCapture`/`TCapture` dispatch (`src/session/host.rs:1587-1593`) passes
    `tokens = &args[2..]`, which includes the position id. `apply_capture`
    skips non-numeric tokens, so `TDCapture P cM_RING_BELL2 pRING_BELL 120 9
    notifies ...` records `duration_ms = 120` (2 ticks), not the intended
    timing fields (`120 9`).
  - Sets `presentation.active_captures`, `presentation.captures`,
    `entity.ai.animation`, and calls `animations.start_capture`.
  - `presentation.captures` is never cleared when the timer ends, and
    `entity.ai.animation` is also never cleared.
- `src/session/host.rs:1577-1593`: `Capture` and `TDCapture` return
  `ActionOutcome::Continue` (do not block or mark a pending control).
- `src/session/presentation.rs:850-876::tick_clocks` decrements
  `active_captures` every tick and removes entries at zero.
- `src/session/mod.rs:527-545::character_control_complete` (used by `CC-`)
  returns false while an active capture timer exists or the linked AI actor
  is not idle. This is the existing predicate that should also drive
  `UUComplete` completion.

## 4. Animation runtime and entity/AI tick

- `src/animation/mod.rs:22-27`: `SESSION_TICK_MS = 100`,
  `MOVEMENT_LINGER_MS = 300`, `DEFAULT_FRAME_DURATION_MS = 100`.
- `src/animation/mod.rs:312-359::ActorAnimationState::apply_input`: detects
  movement by comparing `last_position != input.position`, or the `moving`
  hint; sets `moving_linger_ms = 300`; applies hurt/death/attack edges.
- `src/animation/mod.rs:385-406::desired_clip`: priority is dead > capture >
  hurt > attack > moving linger > idle.
- `src/animation/mod.rs:476-536::advance`: decrements timers, clears
  `scripted_capture` when `remaining_ms == 0`, refreshes clip, advances loop
  or one-shot frame clocks. Capture one-shot frames advance by 100 ms.
- `src/animation/mod.rs:162-171::AnimationClip::for_capture`: frame count is
  `total_ms.div_ceil(100).clamp(1, 64)` with 100 ms frames. A 100 ms default
  capture is exactly 1 frame, so there is no frame progression to show.
- `src/animation/mod.rs:703-716::start_capture`: `duration_ms =
  duration_ticks.max(1) * 100`. With default 1 tick, capture is gone at the
  next `advance`.
- `src/animation/mod.rs:811-818::advance` is called at tick start
  (`src/session/mod.rs:1201`) before `sync_animations_from_world()` at tick
  end (`1244`). A capture started by a script in step 6 is visible as frame 0
  for the rest of that tick, then at the next step 0 `advance` decrements its
  100 ms timer to zero and drops it before the frame clock advances.
- `src/session/animation.rs:40-84::sync_animations_from_world` samples entity
  position/facing, AI actor velocity for `moving`, walk mode for `running`,
  active attack label/combat slot for `attacking`, and AI hurt flags. It is
  correct for AI-driven movement once position/facing actually changes.
- `src/entity/store.rs:1042-1076::EntityStore::tick`: character loop is empty
  (no per-character movement); all character position updates come from AI
  mirror (`src/session/ai_combat.rs:1618-1674`) or direct script writes.
- `src/ai/engine.rs:1465-1475::update_move_to` completes within
  `arrival_radius` (default 70) of destination, otherwise calls
  `steer_toward`; `steer_toward` moves `speed * dt` per simulation tick.
  Source controller factors are walk `2000`, run `2500` units/s. Issue #112
  calibrated ambient AI controllers to walk `480`, run `600` units/s
  (`48`/`60` units per 100 ms tick); issue #122 keeps scripted
  `MoveC`/`MoveCDir` at the source `2000`/`2500` units/s (`200`/`250` units
  per tick), sets facing to `atan2(delta.y, delta.x)`, and sets velocity.
- `src/ai/script.rs:563-583`: `LookAtTurn`/`LookAtTurnFollow` replace the
  controller stack, unlike `Face` (`555-562`) which only turns immediately.
  This replacement is the mechanism that cancels an in-progress `MoveC`.

## 5. Real-script evidence (`eriv.s`)

`E:\SteamLibrary\steamapps\common\Soulbringer\data\script\eriv.s`:

Arrival / ferryman VIG `ErivFerryVig` (`356` onward):

```text
387  MoveCDir   P     pP_POINT
388  UUComplete P
392  Capture    P     cM_POINT
394  Say        Hx0002
396  LookAtTurn ALLIS P
397  UUComplete ALLIS
399  Capture    ALLIS cM_TALK_AGREE1
401  QuickSay   ah001a
402  UUComplete ALLIS
406  MoveC      ALLIS pALLIS_JUMP
407  UUComplete ALLIS
411  Wait       2000
413  Capture    P     cM_V1_STRIDE_JETTY3_JUMP
414  UUComplete P
416  MoveC      P     pP_TALK
417  UUComplete ALLIS
419  MoveC      ALLIS pALLIS_TALK
420  UUComplete P
422  setcammoveconstant 5
423  campan     chat
428  UUSay
429  QuickSay   Hx0004
430  LookAtTurn P     pALLIS_TALK
431  UUComplete ALLIS
433  LookAtTurn ALLIS P
434  UUComplete ALLIS
436  UUSay
438  Capture    ALLIS cM_TALK_AGREE2
440  Say        ah0002
442  UUComplete ALLIS
445  Say        Hx0005
449  Capture    ALLIS cM_TIP_HAT
450  Wait       30
451  Capture    P     cM_TOSS_GENTLE
452  UUComplete P
455  UUComplete ALLIS
```

Observed behavior with current code:

- `MoveCDir P pP_POINT` installs a MoveTo controller. `UUComplete P` returns
  immediately. `Capture P cM_POINT` sets a 1-tick capture. `Say Hx0002`
  yields the script while P moves (this part can move during speech), but
  the capture is gone after one tick.
- `MoveC ALLIS pALLIS_JUMP` then `UUComplete ALLIS` (no-op) then `Wait
  2000`. After the wait, `Capture`, `MoveC P pP_TALK`, `MoveC ALLIS
  pALLIS_TALK` are issued back-to-back. `UUComplete P`/`ALLIS` do not block.
  Two ticks later `LookAtTurn P pALLIS_TALK` replaces P's active `MoveC`
  controller; `LookAtTurn ALLIS P` replaces ALLIS's active `MoveC`
  controller. Both stop before reaching their destinations. The comment at
  lines `409-410` explicitly assumes controllers can still be running and
  that `UUComplete` sequences around them.
- `MeetChant` (`1253-1291`) has the same pattern: `MoveCDir P pTALK_LAEN`
  (1257), `LookAtTurnFollow CANDICE5 P` / `LAEN P` (1258-1259), `Say` waits,
  then `MoveCDir LAEN pLAEN_RIVER` (1266), `LookAtTurnFollow CANDICE5 LAEN`
  (1267), `Capture CANDICE5 ...` (1269), `UUComplete LAEN` (1270),
  `Wait 3000` (1272), `LookAtTurn LAEN P` (1273). Without real completion
  tracking, `LookAtTurnFollow`/`LookAtTurn` can replace movement by another
  character or cancel a move before arrival, and `Capture` does not hold a
  pose through the timed dialogue.
- `RungAllisBell` (`623-629`) relies on `MoveC_1tel` (instant teleport),
  then `MoveC ALLIS pALLIS_BELL`, `UUComplete ALLIS`, then look-at turns.
  `MoveC_1tel` itself is instant correctly, but the following `MoveC` only
  reaches `pALLIS_BELL` if nothing replaces its controller.

## 6. Expected cutscene behavior

During a scripted cutscene, the session tick must continue to advance AI,
presentation clocks, and animation frames while the script VM is suspended on
`Say`, `GetChoice`, `Wait`, or `UUComplete`:

- `MoveC`/`MoveCDir`: the actor moves along the AI path at the source scripted
  walk/run speed (`2000`/`2500` units/s, with the command's optional
  run/walk mode; issue #122 keeps ambient AI calibrated at `480`/`600`
  units/s), updates entity position and facing toward the movement delta every
  tick, and plays the walk/run clip. The next script command that relies on
  arrival (`UUComplete`, a dependent `MoveC`, `LookAtTurn`, `Capture`) must
  wait until the controller stack is idle or is intentionally replaced.
- `PlaceC`/`MoveC_1tel`: position and facing change immediately (snap), no
  interpolation required for the current model.
- `LookAtTurn`/`LookAtTurnFollow`/`EngageAndFace`: actor turns to the target
  facing (updated from target position) and `UUComplete` waits for the
  non-follow look-at to complete; follow look-at remains active until
  replaced/stopped.
- `Capture`/`TDCapture`/`TCapture`: starts a capture clip that remains visible
  for its intended duration, advances its frame index across session ticks,
  holds the final/pose frame while the capture timer is active, and returns
  to idle/walk when it expires or a later capture replaces it. `UUComplete`
  waits for the capture timer and controller stack. `Capture notify` callbacks
  fire at their scheduled offsets relative to session clock even while the
  enclosing VIG waits on dialogue.
- `SetMCap`: an active override should put the actor into the named capture
  animation (respecting the freeze/run mode and frame value) or at minimum
  seed the frame when that clip is selected.
- Story timeline: during `Say` speech, the actor for the current line can be
  walking to mark, turning, or holding a capture pose as directed by the
  script; frames change every simulation tick, and the script does not run
  past a blocking `UUComplete` before the actor actually reaches its target.

## 7. Recommended code changes

### A. Wire `UUComplete` control tracking (highest priority)

1. `src/dialogue/dialogue.rs`
   - Add a read-only iterator/accessor such as
     `pub fn pending_control_names(&self) -> Vec<String>` (sorted for
     determinism) and `pub fn clear_pending_controls(&mut self)`.
2. `src/session/ai_combat.rs`
   - In `dispatch_ai_command` after `CommandOutcome::Applied` and
     `mirror_ai_to_entities()`: call
     `self.dialogue.begin_control_action(&args[0])` for commands that leave
     a running controller: `movec`, `movecdir`, `lookatturn`,
     `lookatturnfollow`, `engage`, `engageandface`, `follow`, attack
     commands (`attackdemo*`, `staticattack`, `meleeattack*`), and
     `wander*`/`restrictedwander*` when started from script. Ignore
     `DialogueError::InvalidCharacterId` only after validating the args.
   - In `try_dispatch_ai_addcontrol`: on `CommandOutcome::Applied`, call
     `begin_control_action` for the character too (covers
     `AddControl X MoveCDir ...`, `LookAtTurn`, etc.).
   - For instant/terminal commands (`face`, `stopc`, `freezec`,
     `canbehit`, `cannotbehit`, `lock`, `unlock`, `setwalktype`) do not add a
     pending control; `StopC` should complete/remove the tracked control for
     that character.
3. `src/session/host.rs`
   - In `apply_capture` (`1240-1290`): call
     `self.dialogue.begin_control_action(character)` so `UUComplete` can
     wait for captures.
   - In `MoveC_1tel` (`1505-1536`): instant teleport; do not add a pending
     control (or call begin immediately followed by completion in the same
     action) so `UUComplete` after it completes immediately.
   - In `record_control_command` for `AddControl Capture`/`TDCapture`: the
     subsequent `apply_capture` already marks the control.
4. `src/session/mod.rs::tick`
   - After `tick_presentation_controls()` (step 5, after capture timers and
     `apply_pending_flag_sets`), iterate
     `self.dialogue.pending_control_names()`; for each name where
     `self.character_control_complete(&name)` is true, call
     `self.complete_control_action(&name)`. Do this before step 6
     `poll_vigs`/next tick's `resume_pending_job_if_ready`, so `UUComplete`
     resumes only after the AI controller and/or capture timer actually
     completes.
   - `character_control_complete` already checks `active_captures` and
     `ai.actor(actor_id).is_idle()` (`src/session/host.rs:527-545`), so this
     uses the same rule as `CC-`.
   - On `load_map_impl` (`src/session/mod.rs:1399-1469`), clear pending
     controls in dialogue transient state (stale names must not survive map
     changes).
   - Consider also completing a character's pending control when
     `StopC`/`KillC`/`RemoveC` executes, and when `dialogue.tick()` expires
     a `WaitCharacter` timeout (it already removes the key at
     `src/dialogue/dialogue.rs:788-793`).
5. Result: `UUComplete ALLIS` after `MoveC ALLIS pALLIS_JUMP` yields
   `PendingWait::Character`; AI ticks move ALLIS during the wait; when the
   MoveTo controller completes on arrival, the completion scan clears the
   pending control and the VM resumes on the next tick. Later `LookAtTurn`
   and `MoveC` commands no longer cancel unfinished movement.

### B. Give `Capture` real duration and animation

1. `src/session/host.rs:1240-1290::apply_capture`
   - Replace `unwrap_or(1)` with a named deterministic default, for example
     `const DEFAULT_CAPTURE_TICKS: u32 = 10;` (1.0 s) for bare `Capture`.
     Keep explicit durations when provided (`Capture`/`TDCapture` with
     numbers) but clamp to a minimum visible window (for example 4-6 ticks)
     unless a verified original table says otherwise. Document the default
     as an approximation until the animation clip table is decoded.
   - Parse `TDCapture`/`TCapture` tokens explicitly: skip the position id
     before scanning timing fields, and keep the existing test convention
     (`TDCapture X anim pos 300` => 300 ms = 3 ticks) while preventing the
     eriv form `pRING_BELL 120 9 notifies...` from collapsing to 2 ticks.
     Until RE confirms `120 9`, choose `max(parsed_ms, MIN_CAPTURE_MS)` or
     treat the pair as duration/frame fields with a verified mapping.
   - Set `entity.ai.animation = Some(animation)` at start, and clear it when
     the corresponding capture expires (track finishing keys from
     `tick_clocks`/completion scan).
2. `src/animation/mod.rs`
   - In `AnimationClip::for_capture` (`162-171`), ensure a capture clip has
     enough frames to animate for its duration: use at least 4 frames for
     multi-tick captures (e.g. `frames = total_ms.div_ceil(100).max(4)` when
     `total_ms >= 400`, or compute frame duration from total duration with a
     sensible minimum frame count). Keep the 64-frame cap.
   - Ensure `start_capture` is not overwritten/cleared before it plays:
     duration in milliseconds must match `active_captures` ticks.
3. `src/session/presentation.rs::tick_clocks` / `GameSession::tick`
   - Return the finished capture keys from `tick_clocks` (or inspect
     `active_captures` before/after) so the session can clear
     `entity.ai.animation` and complete pending controls deterministically.
4. `src/session/host.rs::SetMCap` / `src/animation/mod.rs::desired_clip`
   - In `ActorAnimationState::desired_clip`, if `mcap_override` is active
     (and the actor is alive/not dead), prefer a capture clip named after
     `mcap.animation` (or keep the override's frame value) according to the
     `freeze`/`run` mode. At minimum apply the override on the next `sync`
     when the clip matches; currently it is only recorded and never selects
     a clip.

### C. Fix timed callbacks while a cutscene job waits

- `src/session/mod.rs:2265-2290` currently re-queues due notifications while
  `pending_job.is_some()`. Introduce a small FIFO of `due_vig_runs` (names
  and source) on `GameSession` or `PresentationState`:
  - When `tick_presentation_controls` finds a due notification and a job is
    pending, push it to `queued_vig_runs` instead of silently delaying.
  - After the active job completes (in `resume_pending_job_if_ready` or at
    the end of step 6), drain queued VIG runs when `pending_job` is `None`.
  - If callbacks must fire *during* a `Say` wait (matching original blocking
    pumps noted in `ghidra/notes/dialogue.md`), allow `run_vig_now` to queue
    a secondary VIG body for the next free tick rather than erroring with
    `"a script job is already pending"`; do not drop the callback.
- Keep deterministic ordering: sort due notifications by `(due_ms, original
  insertion order)` before dispatch.

### D. Keep window loop unchanged for dialogue, but gate player movement

- No change needed to `src/app/window.rs:2211-2225` for dialogue; it already
  ticks during speech and choice menus. Do not add a dialogue pause.
- Optional adjacent fix: `step_game_tick` (`src/app/window.rs:1847-1856`)
  applies WASD/arrow movement even while `dialogue_is_active()`. Gate
  player movement input during active dialogue/cutscene (`!dialogue_is_active()`)
  so the player cannot walk out of a scripted scene while the script is
  moving `P`.

## 8. Regression test design

### A. Synthetic scripted cutscene test (new test in `tests/session_closure.rs` or `tests/animation.rs`)

Use the existing `Fixture` in `tests/world_common.rs` and its named positions
`DM_start` and `pP_START`. The demo map is large enough for visible motion
(positions at `(100,200)` and `(150,250)` centers are close; add a farther
named position in the test fixture or use a custom `spos.dat` / `PlaceC` to
separate start and destination).

Test steps:

1. Create a session (`GameSession::new(SessionConfig::new(&fixture.root))`),
   `load_map("demo")`, spawn/place `P` and `ALLIS` (or use `PlaceC` with two
   named positions at least 400-800 units apart so movement spans multiple
   ticks at 200 units/tick).
2. Load a synthetic script source with a cutscene VIG:

```text
VIG CutsceneProbe gg_cutscene_start
  MoveC   ALLIS pFAR
  UUComplete ALLIS
  Capture ALLIS cM_TALK_AGREE1
  Say     Hx0001
  UUComplete ALLIS
END
```

   (Use a fixture text entry for `Hx0001` or `QuickSay`/`UUSay` with
   dictionary fixture; see `dialogue_fixture()` in `tests/dialogue.rs` for
   text dictionary setup, or drive with `QuickSay` and `Wait` to avoid voice
   data.)
3. Set `gg_cutscene_start`, record `ALLIS` start position and facing. Tick
   in a loop while `pending_job` is active (skipping speech at a controlled
   point after asserting movement), asserting:
   - At least two consecutive ticks record distinct `position` values for
     `ALLIS` (movement advances during the script wait; `x`/`y` change).
   - `ALLIS` animation snapshot has `kind == Walk` (or `Run`) and its
     `frame_index` or `frame_clock_ms` changes across those ticks; facing
     equals `atan2(dy, dx)` and changes toward the destination.
   - `UUComplete` does not resume early: while `pending_job` is waiting on
     `UUComplete`, the actor is still moving and `dialogue().has_pending_control("ALLIS")`
     is true; once the controller arrives, the pending control clears and
     the script advances to `Capture`/`Say`.
   - After `Capture`, the capture snapshot has `kind == Capture`,
     `pose == Some("cM_TALK_AGREE1")`, and `frame_index` advances on
     subsequent ticks; it remains active for the configured capture duration
     instead of disappearing after one tick.
   - At end, `ALLIS` is within arrival radius of `pFAR` and no script errors
     exist.
4. Add a second assertion for the cancel case: run a script with `MoveC`
   then an immediate `LookAtTurn` without `UUComplete` and verify the
   movement is intentionally replaced only when the script asks for it (this
   guards against future controller-cancel regressions).
5. Add a callback test: `Capture P cM_POINT notify 250 Callback` followed by
   `Say Hx0001` in the same VIG; assert `Callback` runs at the scheduled tick
   while the script is still suspended on speech (or is queued and runs on
   the next available tick without being lost).

### B. Existing-test updates

- `tests/session_closure_p1.rs:858-872` already checks `CC-TARGET` false
  during capture/MoveC and true after `StopC`; extend it to assert
  `UUComplete TARGET` returns `WaitCharacter` while the MoveC controller is
  active and completes only after arrival/`StopC`.
- `tests/animation.rs:118-205` currently asserts bare `Capture` expires
  after one tick; update expectations for the new default capture duration
  and add frame-advance assertions across ticks.
- `tests/session_closure.rs:573-639` tests capture notify timing; keep those
  offsets and add a "notification while pending job" case.

### C. Optional real-data check (`tests/session_closure_real_data.rs`)

Extend `original_eriv_ferry_vig_completes_with_presentation_audio_and_quest_state`
(after the existing assertions at `105-140`) to capture `ALLIS`/`P` positions
at each tick of `ErivFerryVig`, assert `MoveCDir P pP_POINT` and `MoveC
ALLIS pALLIS_JUMP`/`pALLIS_TALK` produce moving positions and walk/run
animation frames, and assert `UUComplete ALLIS` actually yields while ALLIS
is still moving. Also assert `ALLIS` is at `pALLIS_TALK` and `P` at
`pP_TALK` after the VIG completes, not frozen at earlier points.

## 9. Priority order

1. Wire `begin_control_action`/completion scan for AI controllers and
   captures (fixes frozen/interrupted movement and `UUComplete` no-op).
2. Fix capture duration/clip frames and clear expired capture animation state
   (fixes missing gestures during dialogue).
3. Fix timed callback dispatch while pending job waits (keeps dialogue
   animation events synchronized).
4. Add `SetMCap` clip selection and optional player-input gating during
   dialogue.

Approximate effort: 2-4 hours for item 1, 1-2 hours for item 2, 1-2 hours
for item 3, plus tests.
