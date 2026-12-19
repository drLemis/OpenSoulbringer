# World presentation state consumer

Date: 2026-12-18. Issue: #61 (P8.1.3).

## What changed

The app now reads `PresentationState` during `TerrainView::draw_scene` each
tick. Script and session state now changes the rendered scene.

- **Weather and snow:** `weather_visual_state` resolves `CueSnow`, `CueRain`,
  `CueHail`, `CueMist`, `CueSand`, and `SetWeather`. A map with no weather
  state keeps the legacy snow default so existing fixture and parity frames do
  not change, unless the player is indoors. An explicit cue gates snow and
  rain. `CueSnow 0 0` removes snow. `CueSnow 4 50` enables snow.
- **Indoor suppression:** `GameSession::player_is_indoors` combines two
  source-backed rules. First, `active_level_clears_weather` checks the active
  level script for the 8-argument all-zero `SetWeather 0 0 0 0 0 0 0 0` command
  in `SETUP` or `TempSetup`; all 29 original interior/dungeon level scripts
  clear weather this way, which also keeps snow off when an original save is
  loaded without a live-state sidecar or when level hooks are skipped. Second,
  `player_in_indoor_area` checks the player's `areas.dat` zones: original
  outdoor maps with same-map building interiors mark them with the interior
  ambient zone names `int` (`eriv`, `nforest`, `obelisk`, `hadesrim`, `dune`,
  and others) or `intwind` (`jake`, `shdock`, `southsq`), and `jake` also uses
  `justinside`; explicit `ext`/`outside` zones win if rectangles overlap. When
  indoors, all precipitation is suppressed regardless of outdoor cues.
- **Doors:** `door_visual_states` exposes the active-map door state, closed
  ratio, matched object placement indices, and interpolated center. Component
  triples use serialized order `(x, height, y)` and ground order
  `(x, y, height)`. Matched door objects use `closed_ratio` to interpolate
  position and rotation through `build_objects_with_placements` (shortest
  wrapped angle). This fixes `eriv` `smithdr.ob` smithy leaves and `door1.ob`
  placement. Doors without a loaded model use a small projected panel marker.
  Closed and locked doors block `move_player` and line of sight with their
  oriented `.col` leaf shape, with a 32-unit center fallback. Open doors do not
  block. Multi-component doors use the nearest component for interaction
  range. See `docs/notes/collision-doors.md`.
- **Carts:** `cart_visual_states` exposes cart id, position, direction, and
  move count. A cart that matches a `.dat` placement moves that object model.
  Other carts use a projected crate marker. `MoveCart` changes the visible
  position on the next frame.
- **Swaps:** `SwapObj` replaces matching placement model names in command
  order. `SwapModel` changes the marker color name for matching characters.
- **Liquids and water type:** `SetLiquid` and `SetWaterType` draw a
  deterministic lower-screen liquid band. Lava names and `water_type = 2` use
  a warm color. Other water types use blue or teal.
- **Fires and FX:** `AddBigFire` draws a flame marker at its world position.
  `FX_Torch` draws a smaller flame at its coordinates. Other `FX_*` and
  `DoAction` records draw a projected spark marker at their coordinates or at
  the player when no coordinates exist.
- **Doves and ambient props:** `PlaceDove`/`MoveDove`/`CircleDove` draw a
  marker at the resolved named point or `spos`/`tele` position. Dove flight
  interpolates over its five ticks. Ambient frog, fly, kraken, and beehive
  records draw colored markers. Light-radius commands
  (`SetInsideLightRadius`, `SetOutsideLightRadius`,
  `RestoreInsideLightRadius`, `RestoreOutsideLightRadius`) update
  session/predicate state in `PresentationState::light_radii` only and draw no
  overlay.

## Determinism and compatibility

- Fixture maps without these presentation states keep the same snow options
  and the same base object mesh. Extra overlays skip empty state.
- Marker and particle output uses only session tick, record order, and fixed
  colors. Repeated frames with the same state are byte-identical.
- Existing static camera modes keep the existing terrain, object, character,
  snow, and HUD draw order. New overlays draw only when state exists.
- `render3d` changes are additive: `DoorComponent::interpolated_position`,
  `DoorComponent::interpolated_angle`, and
  `build_objects_with_placements`. Existing object sampling and terrain code
  are unchanged.
- `toggle_nearest_door` and `open_nearest_door` now update `closed_ratio` with
  the state change.

## Tests

`tests/world_presentation.rs` covers:

- `CueSnow 0 0` removes snow and `CueSnow 4 50` restores it.
- `int`, `intwind`, and `justinside` indoor areas suppress outdoor snow; moving
  the player back outside restores the legacy outdoor snow.
- A level script `SetWeather 0 0 0 0 0 0 0 0` suppresses legacy snow even when
  no runtime weather state exists.
- Snow particles cover the full output proportionally at 640x480, 1024x768, and
  1024x600.
- Opening a door changes state, closed ratio, position, and frame pixels.
- Remote door opening interpolates `closed_ratio` across ticks and blocks
  player movement until open.
- `MoveCart` changes the rendered cart position and moving back restores the
  frame.
- A fixture with no presentation state keeps legacy snow and placements.
- Rain, liquid, fire, FX markers, doves, ambient props, and `SwapObj` each
  change scene pixels. Light-radius state updates and restores without
  changing rendered pixels.

## Limitations

- Liquid rendering is a deterministic screen band because the original liquid
  surface geometry is not decoded yet.
- Door and cart markers are basic fallback visuals. Full original `.ob`
  transforms work only when the level supplies the model and a matching
  placement.
- `SwapObj` matches model names, not the original internal object references.
  `SwapModel` changes marker color only.
- `SetWeather` field meanings and exact original weather curves remain
  approximated. Fields `0..=4` map to rain, hail, snow, mist, and sand.
- Indoor suppression uses the original level-script weather clear and indoor
  `areas.dat` zone names; it does not yet raytrace roof/sky visibility.
  Same-map interiors not tagged with those original zones may still show
  outdoor weather.
- FX markers show record position and timing classes only. Exact original
  effect sprites and durations remain open research.
- Door blocking uses the `.col` leaf rectangle with a 32-unit center fallback
  when no `.col` shape exists. It is not a full solved collision response for
  every rotated corner. See `docs/notes/collision-doors.md` for movement
  collision, roof/wall step limits, and `.col` blocking.
