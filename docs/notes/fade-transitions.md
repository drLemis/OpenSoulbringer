# Fades and Scene Transition Presentation (Phase 8 P8.2.2, Issue #65)

Status: implemented 2026-12-18.

## Files touched

- `src/session/presentation.rs`: fade helpers (`alpha`, `restart_from`,
  `snap_to`, `is_visible`, `is_opaque`), `TRANSITION_FADE_TICKS`, transition
  fade-in helper, and presented sword state.
- `src/session/mod.rs`: public fade clock helpers and map-load transition
  restart after per-map presentation reset.
- `src/session/traversal.rs`: same-map teleport transition fade restart.
- `src/app/common.rs`: full-canvas fade overlay, teleport-name overlay, script
  HUD message overlay, HUD suppression (`PhotoOn`, `Widescreen`, active speech,
  and choice menus), and HUD message view.
- `src/app/terrain.rs`: HUD state uses `HideMouse` and `SwordState`; `PhotoOn`
  and conversation/cutscene state skip the render3d HUD/cursor composition and
  hide the software cursor.
- `src/app/window.rs`: windowed fade-out/fade-in transition state for New Game,
  load slot, quickload, and quit; cursor visibility sync; fade/HUD/teleport
  overlays in the window frame.
- `src/app/replay_input.rs`, `src/app/replay.rs`: explicit deterministic replay
  commands `fade <target> [duration_ticks]` and `palfade [black|rpg|<level>]`.
- `tests/fade_transitions.rs`, `tests/app_window.rs`: state, frame, replay, and
  windowed smoke coverage.
- `docs/PLAY_GUIDE.md`: player-facing notes for fades and script presentation.

## Fade overlay

`presentation.fade.level` is clamped to `0..=100`. The overlay alpha is
`round(level * 255 / 100)`, implemented with integer rounding. `level == 0`
issues no renderer draw command, so default replay and capture frames stay
byte-identical. A non-zero level draws a black full-screen rectangle in 640x480
UI canvas units with `Renderer::draw_ui_rect` after the world, HUD, dialogue,
status line, and screen stack. The overlay is drawn in the window frame, the
headless/replay game frame, and menu-mode replay frames.

## Tick model and transitions

Fade progress stays on the deterministic session clock: `PresentationState`
ticks `FadeState` once per 100 ms session tick. `UUFade` yields
`PendingWait::Fade` until `fade.active` is false, so the wait ends on the same
tick that renders the target opacity.

`TRANSITION_FADE_TICKS` is 4 ticks (400 ms):

- Initial `load_map` calls from the replay, headless, and test paths do not
  start a fade.
- Loading a replacement map (`travel_to_map` or another `load_map` while a map
  is active) resets per-map presentation and then fades in from opaque black to
  level 0 over 4 ticks. If a script fade already targets or reached opaque
  black, that black state is preserved so the script keeps control of the
  fade-out.
- Same-map teleports restart the same fade-in from opaque black.
- Windowed New Game, Load Game, quickload, and auto-loads fade from black. The
  windowed transition state pauses simulation ticks, advances only the fade
  clock once per 100 ms during the transition, and fades out to black before
  performing a load or quit action. Quit saves and exits after the fade-out
  completes.

Replay frames for existing default/capture camera runs are unchanged because
the default fade level is 0 and initial map loads do not start a fade. Replay
can opt into fades with the explicit input events:

```text
tick 0 fade 100 4
tick 1 palfade black
```

## Script presentation toggles

- `PhotoOn`: hides the gameplay HUD and software cursor composition while
  dialogue text remains visible. `PhotoOff` restores the HUD.
- `Widescreen` cutscene state, active dialogue speech, or an active choice menu
  hides the gameplay HUD and software cursor (`hud_visible_from_session` is
  false). Clearing the flag/finishing dialogue restores normal gameplay HUD.
- `HideMouse`: passes `cursor = None` to the render3d HUD state and hides the
  window cursor when pointer capture is inactive. `ShowMouse` restores the
  software cursor and window cursor.
- `ShowTeleportNames`: draws a small top-left panel listing active-map
  `tele.dat` destination names with marker squares and text when UI assets are
  loaded. `HideTeleportNames` removes the overlay.
- `SwordState`: `UndrawSword`/`UndrawSwordRemember` hides the HUD weapon-box
  sword silhouette; `DrawSword`/`DrawSwordRemember` shows it. Before any script
  sword command the legacy drawn-by-default silhouette stays visible for
  parity.
- Script `Message`/`MessageId` HUD messages show the latest active message in
  the text HUD and in a small render3d HUD message box, and expire with their
  session-tick duration.

## Limitations

- Fade curves and units remain the documented deterministic linear session
  model; exact original palette/renderer fade curves are still open RE (G4).
- `PalFade` changes the screen fade overlay, not the palette lookup tables.
- Teleport names are a readable list panel, not world-projected labels.
- Windowed transition timing uses real-time 100 ms steps and is not recorded in
  replay input.
