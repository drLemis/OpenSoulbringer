# OpenSoulbringer QoL Research

Status: research note, 2026-12-17. No code was changed. The original game was not launched.
Scope: optional Quality-of-Life (QoL) roadmap for OpenSoulbringer. Policy is parity first, QoL later.

## 1. Policy and parity gate

- **Every QoL feature is opt-in and off by default.** Default configuration must match the original game and pass the 2% frame-diff parity gate (`tools/frame_diff.py --threshold 2 --tolerance 2`; see `docs/notes/renderer-validation.md`).
- **Separate QoL state from parity state.** Put all QoL switches in one `[qol]` config section plus CLI overrides. Record the full option set in parity-capture metadata. A parity capture must fail if any parity-affecting option is on.
- **Do not write QoL settings into original game files by default.** Store OpenSoulbringer settings under the user config directory. Read `data/soul.opt`, `data/lang.dat`, and `data/save/` only as inputs unless the user opts into native compatibility writes.
- **Keep native save compatibility.** QoL saves keep the original `s_main.sav`, `s_ai.sav`, `s_script.sav`, and `save.dat` formats. Extra metadata, previews, and backups use sidecar files.
- **Presentation changes stay in the present pass.** Scaling, filters, gamma, and colorblind matrices belong in the windowed present shader or window sizing. Headless `Renderer::end_frame` and the 640x480 virtual canvas stay unchanged.
- **UI additions must not mutate game state.** Dialogue logs, sorting views, tooltips, and overlays read snapshots from game modules. They must not reorder `Inventory` slots, change script flags, advance ticks, or consume RNG.

### Parity impact scale

| Impact | Meaning |
|---|---|
| None | No change to pixels, simulation, script state, or save bytes. |
| Low | Window/input/presentation only, or additive UI that can be hidden and is off by default. |
| Medium | Changes UI layout, font metrics, extra persistent UI state, or optional save/browser behavior. |
| High | Changes world projection, world visuals, simulation timing, gameplay rules, or original save bytes. |

### Features that break the 2% gate if left on

- Non-integer scaling, stretched aspect ratio, sharp bilinear, FSR1/NIS, shader upscaling, CRT/gamma/colorblind filters, or any filtering change on the 640x480 canvas.
- Widescreen/FOV projection changes, camera distance/zoom/rotation changes, and camera smoothing.
- High-resolution textures, redrawn font pages, font metric scaling, UI scaling, text size changes, or different font selection.
- Damage numbers, message/dialogue log overlays, quest markers, minimaps, combat feedback overlays, or any HUD addition rendered into default frames.
- Uncapped simulation timing, different tick cadence, input smoothing that changes cursor/camera samples, or any script/combat/AI/pathfinding change.
- Data override folders, script/asset hot reload active during a capture, or an
  open debug console. The debug console (#129) is now an always-compiled
  windowed-only developer tool with no config key or `--parity` gate and no
  replay events. Its commands mutate live state and its overlay changes
  windowed frames. Keep it closed and do not run its commands during parity
  captures.

## 2. External findings

### Player complaints and missing conveniences

- **Camera and navigation.** Reviews call the camera awkward, limited by black fog and short view distance, and prone to switching to an unhelpful overhead view near walls [1][2][6][7]. One review notes the camera cannot see through walls in interiors [7]. The compass is described as imperfect [2].
- **No real map.** GameSpot states Soulbringer has no real in-game map function and that large, visually similar areas are easy to get lost in [1][2].
- **Journal lacks detail.** Multiple reviews describe one-line quest entries that omit where to go and who to talk to [2][4][5].
- **Inventory and interface friction.** GameRevolution calls inventory handling a major chore, with slow unequip, potion use, and spell casting, and notes spell descriptions are only readable back at the magic castle [3]. A GOG user review lists tiny inventory, limited save slots, and irritating targeting [8].
- **Targeting and pathfinding.** Reviewers report misclicks selecting the ground instead of a monster, small ground items, poor pathfinding, stop-start movement, and attacks that miss because the character stops short [2][7]. GOG/Steam players also report slow menu/inventory opens on modern rigs [8].
- **Key rebinding absent.** Old PC Gaming notes the default keys cannot be reconfigured [2]. PCGamingWiki lists no remapping or mouse sensitivity support for the original [9]. Camera controls use right mouse drag and keypad [1][7].
- **High-resolution UI scaling.** At 1024x768 and above the original shrinks HUD objects and pixelates the interface relative to the screen [7]. The reference notes say text is drawn at 1:1 font pixels, so glyphs become 6-14 px tall at 4K unless scaled [13]. Peixoto's patch advertises high resolution without shrinking the HUD or menus [9].
- **Audio and language.** The original already has separate Music, Sound FX, and Speech volume sliders in `data/soul.opt` [9] (see `windowed-soundless.md`). The Steam language switcher does not work; players edit `data/lang.dat` and copy voice folders manually [9]. The German version removes blood effects [9].
- **Voice and text.** Dialogue is voiced and has on-screen dialogue text and letterboxing (see `windowed-soundless.md`). Reviews praise voice acting [4]; one calls text hard to read in menus at high resolution [7].

### Technical and preservation complaints

- **Widescreen is stretched or pillarboxed.** PCGamingWiki says widescreen resolutions are selectable but stretched from 4:3, and the GOG version is pillarboxed [9]. `soulbringer-modern` fixes widescreen projection and notes that CPU-side projection prevents fixing widescreen in renderer transforms alone [13].
- **Frame rate too high breaks the game.** The GOG patch caps frames at 16 ms (62.5 FPS); the game runs too fast above 60 FPS and can glitch (`compatibility-research.md`, [11][12]). DX7 does not enable VSYNC on its own [11][12].
- **Startup, crashes, and alt-tab.** Community patches address startup hangs, black intro videos, launcher crashes, and alt-tab hangs on modern NVIDIA drivers [11][12]. Exclusive fullscreen can crash on alt-tab in the modded setup [13]. The `ai.dll` access violation around `+0x32B54` is reported under DDrawCompat and is tangled with GOG hooks (`compatibility-research.md`, [13]).
- **Saves are fragile.** Save data lives under `<game>\data\save\` [9]. The game expects slot folders to exist or saves do not move into slots [13]. Visiting Load Game with no `data\save\save.dat` creates an empty five-row table; clicking an empty row exits the game through `doerrorexit()` (`windowed-soundless.md`).
- **Multiple monitors.** Launcher/device selection can fail when a DX7 entry from a non-primary monitor is selected (`compatibility-research.md`, [13]).
- **Community patches show demand for display and input fixes.** UCyborg's patch adds real fullscreen, restores F2/F3 gamma, and fixes dgVoodoo/startup issues [11][12]. `soulbringer-modern` adds widescreen, HD textures, HD font pages, display modes, a settings menu, and mouse speed options [13].

### Benchmark: comparable reimplementations

OpenMW, Daggerfall Unity, and Modern Morrow provide optional QoL that defaults to original behavior or prompts before enabling deviations. Examples: GUI scaling, font size, controller support, autosave/quicksave limits, free GUI scaling, quest journal clocks, weapon swing modes, optional quest markers, and "opt-in because they deviate from vanilla" [15][16][17]. Use the same pattern: separate optional settings, no default gameplay drift.

## 3. QoL item catalogue

Effort: S = small, M = medium, L = large. Status: Early = implement with or alongside the Phase 5 game loop; Later = after core parity and UI are stable; Stretch = optional or high-risk.

### 3.1 Display and rendering

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Integer scaling / pixel-perfect present | Dulls uneven pixels on high-DPI displays | Off; 1x/auto | Low | S | `WindowPresenter` in `src/renderer/windowed.rs`: compute letterbox viewport and texel-snapped UVs in the fullscreen blit shader | Early |
| Aspect-preserve present (4:3 letterbox) | Stretched 16:9 distortion on widescreen monitors | Off (original stretch) | Low | S | Same present pass; viewport rectangle in shader or `SurfaceConfiguration`; keep UI canvas mapping unchanged | Early |
| Sharp bilinear / bilinear present filter | Soft or blocky upscaling at non-integer sizes | Off (current linear blit) | Low | S | Present shader only; replace `source_sampler` choice with sharp-bilinear shader variant; headless render untouched | Early |
| FSR1 / NIS / shader upscaling in present pass | Cheap higher-quality upscale at 4K | Off | Low | M | Present pass in `windowed.rs`; add shader modules, input is the 640x480 (or native mode) offscreen texture; never touch `Renderer::end_frame` output | Later |
| Resolution list and 4:3 modes | Original launcher modes are limited and awkward on modern monitors | Off; default 640x480 windowed or desktop 4:3 | Low | S | `RenderConfig` + winit window size; expose original 4:3 modes plus arbitrary window sizes up to `MAX_DIMENSION` (8192) | Early |
| Window / borderless / fullscreen modes | Exclusive fullscreen and alt-tab are fragile | Default windowed; fullscreen opt-in | Low | S-M | `WindowedOptions` / winit `Fullscreen` mode in `windowed.rs`; borderless uses desktop monitor size; never exclusive by default | Early |
| Frame pacing, VSync, uncapped present | Original speed breaks above 60 FPS; stutter on modern displays | Off; deterministic tick cadence | Medium (High if tick changes) | M | Main loop in Phase 5: fixed simulation tick + present interpolation off by default; `PresentMode::Fifo` default, `Auto`/`Immediate` opt-in; never change script/combat tick order | Early |
| Window persistence and monitor selection | Window lands on the wrong monitor or loses size | Off; default primary monitor | Low | S | winit monitor/window position save in user config; restore size/position/monitor after validating it still exists | Early |
| Gamma / brightness and colorblind matrix | Dark scenes and color-only HUD cues | Off | Low | S-M | Present shader in `windowed.rs`; optional gamma, contrast, and daltonization matrix; original gamma keys remain available | Later |
| High-res textures via override folder | 256x256 `.b16` pages look blocky at 4K | Off; original `.b16` | High | M-L | Override loader feeding `Renderer::create_texture_rgba`; page-size metadata; original A1R5G5B5 alpha preserved; separate item for override system | Later |
| Redrawn HD font pages / upscaled font pages | Font pages are 256x256 1-bit glyph atlases | Off | High | M-L | `text/page.rs` + override texture; keep `.fnt` texel rectangles and metrics; 4x/8x RGBA atlas replaces tpage78-81 only | Later |
| Widescreen / FOV projection | Stretched 4:3 world or cropped FOV on 16:9 | Off (original projection) | High | M | CPU projection in `world/render.rs`/session camera: scale x so vertical FOV stays fixed (`xscale = 0.8 * zoom * (3H)/(4W)` family [13]); honor `Dialogue::set_widescreen` flag semantics | Later |
| UI scale / canvas scaling | HUD shrinks relative to high-resolution world | Off (1:1 canvas) | High | M | Text/UI layer over 640x480 canvas: scale canvas to a viewport inside output or scale tiles (layout rework); renderer keeps `ui_to_output_rect`; affects hit-testing coordinates | Later |
| CRT/scanline or sharpness optional filter | Personal preference | Off | Low | S | Present pass only | Stretch |

Notes:
- The current windowed blit uses linear sampling and stretches the 640x480 canvas to the full output frame on 4:3 and 16:9 (`renderer-implementation.md`). Keep that as the default for parity; QoL present modes wrap around it.
- Headless capture must always bypass present-pass options and return the exact offscreen frame.

### 3.2 Input and camera

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Action-based input layer with key rebinding | Original keys cannot be reconfigured [2][9] | Original bindings | Low | M | New `input` module (Phase 5): map physical keys/scancodes to actions; menus use original layout; rebind UI in options screen; save to user config | Early |
| Rebindable mouse buttons and wheel | Right-drag camera and clicks fixed | Original bindings | Low | S | Same `input` module; bind actions for left click, right camera drag, wheel zoom if enabled | Early |
| Mouse sensitivity, invert Y, raw input | No in-game mouse settings; modern pointer acceleration | Off; original speed | Low | S | `input` module: scale relative deltas, clamp, raw mouse motion where supported; capture samples from injected input unchanged by default | Early |
| Modern pointer capture and release | Cursor drift, loss of focus, hidden OS cursor conflicts | On only in focused game window | Low | S | winit: grab/confine cursor during right-drag camera, release on focus loss or menu, `CursorGrabMode`/`CursorVisible`; keep in-game star cursor in parity | Early |
| Smooth mouse/camera | Jerky camera rotation with high polling mice | Off | Medium | S | Optional low-pass filter in input/camera delta path; default raw deltas; off in replay | Later |
| Camera distance / zoom | Short view distance and tight framing [1][2] | Off; original distance | High | M | Session camera + CPU projection; change camera distance/zoom scalar only, not collision or auto-overhead logic; test wall occlusion and click targeting | Later |
| Camera rotation options | Original only rotates limited arcs and auto-switches overhead [1] | Off | High | M | Session camera; allow free rotation/full-circle and disable auto-overhead opt-in; changes visibility and click targets, so off by default | Stretch |
| Gamepad support | No controller support in original; desktop/Steam Deck play | Off | Low | L | New input backend (e.g. `gilrs`); map stick to virtual cursor, buttons to actions; on-screen prompts optional; never changes simulation | Later |
| Hold-to-move / click-to-move alternative | Original is click-to-move point-and-click [1][7] | Not added | Medium | M | Not required: original has no hold-to-move. A "hold to walk toward cursor" option would change pathing/input cadence; keep out of first batch, evaluate only on request | Stretch |

Notes:
- Reproducible replay/capture must feed the input layer through a recorded event stream, not through OS devices. Rebinding must not change recorded replay behavior when replay provides actions directly.

### 3.3 UI and UX

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Dialogue log / history | Dialogue disappears after each line; players miss text or want to re-read | Off (toggle key/button) | Low-Medium | S-M | `src/dialogue/dialogue.rs`: append `LineView`/speaker/text to an in-memory ring buffer; expose in `DialogueView`; panel drawn in dialogue view; clear on new conversation; never touches script state | Early |
| Choice readability: numbered choices and keyboard select | Choice rows can be hard to scan or click | Off | Low | S | `Dialogue` already has `ChoiceView`, `hover_choice_at`, `click_choice_at`; add display row numbers, contrast backing, and optional number-key selection | Early |
| Dialogue subtitle contrast/size | Text hard to read on bright scenes; small at high resolution | Off | Medium | S-M | Dialogue text draw path in `text`/renderer: outline/shadow, dark backing box, optional font-size step; does not change `Dialogue` timing | Early |
| Text size / crisp text rendering | Original bitmap fonts are small and pixelated on modern screens [7][13] | Off | High | M | `src/text/fnt.rs` metrics + glyph quad emission: scale metrics and texel rects together, or use HD font pages; wrapping must use real measurements [13] | Later |
| Journal / quest log readability and search | Journal entries are terse and hard to scan [2][4][5] | Off (view-only helper) | Medium | M | `e_qltext.uni` text via `data::lang`; `QUESTLOG` lives in opaque section of `s_script.sav`; add readable layout, filters, and search over available text; do not invent objectives | Later |
| Dialogue-derived journal notes | Journal omits where/whom; players forget leads | Off | Medium | M | Append recent `Dialogue` speaker/line summaries to a sidecar QoL journal file keyed by save identity; clearly labelled as QoL notes, not script quest data | Later |
| Inventory sorting and filtering | Finding items in a 25-slot backpack and containers is slow [3][8] | Off | Low | S-M | View-layer only over `InventorySnapshot`/`ItemSnapshot`: sort by category, name, weight, value, durability; filtering; never reorder `Inventory` slots or change saves | Early |
| Item comparison tooltips | Comparing weapons/armor requires memorizing or moving items | Off | Low | S | `ItemDef` fields (`weight`, `value`, `durability`, `armor_rating`, `armor_coeff`, class/flags); compare equipped item via `Equipment::combat_lookup`; show only verified fields; do not show unknown formulas | Early |
| Container auto-sort | Containers become cluttered | Off | Medium | M | View-only sort first; physical reorder changes `Inventory` slot order and save layout, so add only as explicit action with opt-in | Later |
| Shop convenience: bulk buy/sell and price clarity | Shop UI requires repeated clicks; clear price help is missing | Off | Medium | M | `src/inventory/shop.rs`: `Shop` stock, `base_value`, `buy_factor`, `sell_factor`, `gold_add/gold_sub`. Pricing UI formula is still open in `inventory-implementation.md`; verify formula before showing derived prices or total cost; bulk actions use existing stock/gold rules and confirm totals | Later |
| Clearer combat/attack feedback | Players are unsure why an attack missed or did not start [2][7] | Off | Medium | M | Emit combat events from `src/combat/`; UI cue for "out of range", "target lost", "attack started", "hit/miss"; does not change attack resolution or timing | Later |
| Damage numbers toggle | No numeric damage feedback | Off | Medium | S | Consume combat events; draw floating text in screen layer; never alter combat or RNG | Later |
| Message log | `PostMsg` topics and system messages are transient | Off | Low-Medium | S | `Dialogue::message_queue` snapshot plus session events; scrollback panel; no script side effects | Later |
| Map / minimap overlay | No in-game map; areas are easy to get lost in [1][2] | Off | Medium-High | L | Read `world` map grid/heights and `NWOBJ` placements; draw player marker, discovered areas, and `e_tnames.uni` labels from `data::lang`; clearly label as QoL addition; does not change world state | Later |
| Quest markers | Players lose track of objectives [2][4][5] | Off | High | L | Requires decoded quest state (`QUESTLOG` opaque in `s_script.sav`) and script flag mapping; without that data, markers would guess; do not ship early; mark parity-breaking | Stretch |
| Colorblind / high-contrast HUD cues | Pre-rendered HUD art uses color-only bars and bulbs | Off | Low-Medium | M | Present-pass color matrix plus optional text/label overlays over HUD snapshots; baked sprites cannot be re-laid out generically | Later |
| Remappable HUD layout | HUD panels are baked into 640x480 tiles | Not planned | High | L | HUD geometry and hit tests are fixed canvas regions [13], `text-ui.md`; movable HUD would require new layout and hit testing; keep as stretch only | Stretch |

Notes:
- Sorting, filtering, tooltips, and logs operate on snapshots. Keep the original `Inventory` slot order authoritative for saves and script commands.
- Spell descriptions are localized in `e_objact.uni`/panel files (`lang.md`); a "read spell description anywhere" panel is a small, view-only QoL item if the UI data is wired. It addresses the complaint that spells can only be studied at the magic castle [3]. Add as part of journal/help polish.

### 3.4 Saves and stability

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Atomic save writes and rolling backups | Crash during save can corrupt slot files | On (no frame impact) | None | S | `src/save/mod.rs` file helpers: write temp files in slot directory, sync/rename, keep `.bak` of previous bundle and `save.dat`; native bytes unchanged | Early |
| Validation on load and before overwrite | Bad or truncated saves fail late or overwrite good data | On | None | S | Reuse `SaveData::read_from`, `SaveError`, `s_ai` validation, `SaveDat::parse`; validate all parts before replacing files; show clear errors instead of exiting | Early |
| Empty-slot load guard | Original exits the game through `doerrorexit()` when an empty slot row is clicked (`windowed-soundless.md`) | On | None | S | Save/load menu: disable empty rows, show "empty slot"; no crash | Early |
| Quicksave / quickload | Saving requires walking through menus | Off (keybound) | Low-Medium | S-M | Bind action in input layer; call session save adapter with `write_save_with_slot_metadata` on a QoL slot; separate from original auto/temp slots; full native bundle | Early |
| Rotating autosave / extra autosave slots | Only a single auto save; mistakes cost progress | Off | Medium | M | Session snapshot at safe tick boundaries (area transition/menu); write QoL slot bundle; no script/tick changes; keep original slot `-1` behavior | Later |
| Extended save slots and browser | Five menu slots in `save.dat`; no metadata beyond name/level/time (`save-implementation.md`) | Off | Medium | M | QoL browser over QoL sidecar index, each slot storing native bundle in own folder; leave `save.dat` and original five rows intact; allow importing original slots | Later |
| Save metadata and screenshot preview | Slot list gives little context | Off | Low | S | Sidecar JSON next to slot (game time, area, playtime, screenshot of 640x480 UI frame); never alter native save bytes; sidecar ignored by original | Later |
| Portable / user save directory | Saves under game folder break read-only installs and cloud sync [9] | Off (default `data/save`) | Low | S | `src/save/paths.rs`: add configurable save root (`--save-dir`); default stays original layout; migrate/copy explicit only | Early |
| Crash recovery of interrupted saves | Leftover temp files or crash during area transition | Off | Low | S | Scan for unfinished temp bundle and offer recovery from backup/autosave; use sidecar markers | Later |
| Alt-tab, focus loss, and device-loss recovery | Original can hang on alt-tab; device loss breaks textures/surfaces [11][12][13] | Safe defaults on | None | M | `windowed.rs` and `gpu.rs`: handle `Lost`/`Outdated`, recreate surface/device, re-upload from CPU texture cache, pause/hold state on focus loss; release input keys | Early |
| Window/multi-monitor persistence | Launcher or window can open on wrong display (`compatibility-research.md`) | Off; primary monitor | Low | S | winit monitor enumeration; validate saved monitor before restore | Early |
| Menu/inventory responsiveness | Players report 1-2 s pauses opening menus on modern rigs [8] | On (preloading) | None | M | Preload panel tiles, font pages, item models, and icons during loads; keep simulation paused behavior unchanged | Later |

Notes:
- The save module preserves unknown and opaque sections byte-for-byte (`save-implementation.md`). QoL backup/metadata must not change those bytes.
- The original has an automatic save (slot `-1`) and temporary save/reload (slot `-2`) (`save-implementation.md`). QoL quicksave should use a separate slot so it does not overwrite either.

### 3.5 Audio

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Master / music / SFX / voice sliders and mute | Original has three volume sliders; no master/mute or modern mixer UI [9] (see `windowed-soundless.md`) | Original mix; extras off | None to frame parity | M | New Phase 5 `audio` module: four buses, defaults read from user config or `soul.opt`; do not overwrite `data/soul.opt` unless opted in | Early |
| Mute audio on focus loss | Alt-tabbed game keeps playing | Off | None | S | winit focus events -> audio bus mute/pause; default off for parity | Early |
| Subtitles/captions for non-dialogue sound | Dialogue has text; important sound cues have no captions | Off | Low | M | Audio event tags -> caption overlay; respects on-screen text clarity options; dialogue text itself already exists and does not need a new subtitle system | Later |
| Audio device selection / restart | Device changes and exclusive-mode issues | Off | None | M | Audio backend device enumeration and re-init; no frame impact | Later |

### 3.6 Accessibility

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Key rebinding and alternative bindings | Fixed original keys [2][9] | Original bindings | Low | M | Shared with input layer item; add conflict detection and reset-to-default | Early |
| Text size / scalable UI text | Small bitmap text at high resolution [7][13] | Off | High | M | `text` metrics + optional HD font pages; UI layout must re-measure and re-wrap; validate fixed panels for clipping [13] | Later |
| Hold/toggle options | Some actions require holding keys/buttons (camera drag, sprint-like keys) | Off | Low-Medium | S-M | Input layer action state: toggle for camera drag and any hold-to-repeat actions; never changes action timing for original bindings | Later |
| Motion / scaling / contrast options | Camera auto-switching, smooth motion, and dark scenes cause discomfort | Off | Medium | S-M | Camera options + present filter + UI contrast; no screen shake data exists in notes, do not invent one | Later |
| Runtime language selection | Steam switcher broken; manual `lang.dat` edit required [9] | Follow `data/lang.dat` | Low-Medium | M | `src/data/lang.rs`, `dialogue::TextDictionary`, voice folder scan, `ProfileRegistry`; reload dictionary/profiles at main menu; handle `*_remap.dat` unknown and Italian `.ppu` anomalies by reading `.uni` directly (`lang.md`) | Later |
| Subtitles / dialogue text contrast and background | Hard-to-read text on busy backgrounds | Off | Medium | S-M | Dialogue text renderer only; no timing change | Early |

### 3.7 Developer, modding, and power-user

| Item | Problem solved | Default | Parity | Effort | Implementation hook | Status |
|---|---|---|---|---|---|---|
| Data override folder / load order | Modding and testing assets requires editing original data | Off; ignored in parity captures | High if populated | M | Layered asset loader (override root before game root) for scripts, textures, `.fnt`, `.uni`, map files; log all overrides; hash overrides in capture metadata | Later |
| Asset hot reload and script reload | Slow iteration on textures/text/scripts | Off; dev builds only | High | L | File watch + safe-point reload of textures/text; script reload must rebuild VM state and cannot be assumed script-safe; gate behind dev flag | Stretch |
| Debug console / commands (#129) | Testing and diagnosis need state inspection | Closed; opens in game with Backquote | Low if closed; open overlay changes windowed frames | M | Implemented windowed-only developer console over `GameSession` commands (`src/session/debug.rs`, `src/app/console.rs`, `src/text/console.rs`, `docs/notes/debug-console.md`). Always compiled, with no config key or `--parity` gate and no replay events. Commands mutate live session/save state, so keep it closed and out of parity captures | Implemented |
| Deterministic replay / capture CLI | Parity gate requires reproducible scenes and input | Off by default; CLI opt-in | None | M | Extend CLI (`src/lib.rs`/Phase 5 loop): `--replay <file> --capture <png>` with seed, input events, save checkpoint, and full option snapshot; matches architecture replay seam | Early |
| Headless batch validation | Checking saves/scenes/scripts at scale | CLI opt-in | None | S-M | Extend `inspect` and add batch scene/save validation; reuse `SaveData::read_from` and renderer headless target | Early |
| TTS / localization helper tooling | Voiced dialogue and 6 languages are hard to validate | Off | None | L | Text export/import helpers from `.uni`; optional TTS for dialogue lines in dev/accessibility mode; never writes original files | Stretch |

## 4. Top 10 recommendations

1. **Build the QoL config framework and parity guard first.** One `[qol]` section, default off, option snapshot in capture metadata, fail parity run if parity-affecting options are on.
2. **Present-pass display options (S, low parity):** integer scaling, aspect-preserve letterbox, sharp-bilinear, resolution list, window/borderless/fullscreen, monitor/window persistence. Keep offscreen 640x480 capture untouched.
3. **Action-based input layer with key/mouse rebinding and pointer capture (M, low parity):** fixes the documented lack of key remapping and camera drag friction without changing default bindings.
4. **Fixed-tick frame pacing and VSync option (M, medium):** decouple presentation FPS from deterministic simulation ticks; original runs too fast above 60 FPS.
5. **Save hardening (S, none):** atomic temp-write/rename, rolling backups, validate-before-load, and empty-slot load guard (avoids original `doerrorexit`).
6. **Quicksave and optional user/portable save directory (S-M, low-medium):** native-format QoL slot and sidecar metadata; never overwrite original auto/temp slots or `save.dat` by default.
7. **Dialogue log/history + choice readability + subtitle contrast (S-M, low-medium):** in-memory ring buffer over `DialogueView`; no script/VM change.
8. **Inventory view-only sorting/filtering and item comparison tooltips (S, low):** snapshot views over `InventorySnapshot`/`ItemDef`; never reorder authoritative slots.
9. **Audio buses with master/music/SFX/voice sliders and focus-loss mute (M, none to frames):** match original three sliders by default, add master/mute off by default.
10. **Deterministic replay/capture CLI and headless validation (M, none):** makes every later QoL change testable against the parity gate and protects the 2% gate.

## 5. Recommended first QoL batch

Low risk, high value, ships alongside the Phase 5 game loop:

1. QoL config section, CLI overrides, and parity-capture option snapshot.
2. Display present options: integer scaling, aspect-preserve present, sharp-bilinear, resolution list, window/borderless/fullscreen, window/monitor persistence.
3. Input layer: key and mouse rebinding, sensitivity, invert Y, pointer capture/release, default bindings identical to original.
4. Fixed simulation tick with VSync option and optional uncapped present.
5. Save hardening: atomic writes, rolling backups, load validation, empty-slot guard.
6. Quicksave (native QoL slot) plus optional user save directory.
7. Dialogue log/history, numbered/keyboard choices, subtitle contrast.
8. Inventory view-only sorting/filtering and verified-field item comparison tooltips.
9. Audio bus framework with four sliders and mute-on-focus-loss.
10. Replay/capture CLI and headless batch validation hooks.

## 6. Later and stretch list

- **Later:** FSR1/NIS or shader upscaling; gamma/colorblind present filters; widescreen/FOV projection; UI/font scaling and HD font pages; camera distance/zoom; extended save browser with previews; rotating autosaves; journal readability/search and dialogue-derived notes; shop convenience once pricing formula is verified; combat feedback and damage numbers; message log; map/minimap overlay; captions for non-dialogue sound; runtime language selection; data override folder; menu preloading.
- **Implemented since this research:** the debug console (#129) as an
  always-compiled windowed-only developer tool. It has no config key or
  `--parity` gate and no replay events. Keep it closed during captures and do
  not run its commands in parity runs (`docs/notes/debug-console.md`).
- **Implemented since this research:** opt-in global UI text scale and text
  contrast readability (`qol.ui_text_scale` in `1.0..=2.0`, default `1.0`;
  `qol.ui_text_contrast`, default `false`) with layout reflow (dialogue,
  journal, menus, HUD text, inventory, slot list, shop, spell rows, console
  capacity/paging, prompts/popups), darker journal tint/outline contrast with
  subtitle-outline deduplication, hit-testing alignment, parity guard entries,
  and automatic sharp-bilinear windowed presentation when enabled (takes
  precedence over `display.sharp_bilinear = false`). Defaults remain original
  pixels; see `docs/notes/text-readability.md` (#133).
- **Stretch:** gamepad support; camera free rotation/no auto-overhead; quest markers (needs decoded quest state); remappable HUD layout; physical container auto-sort; asset/script hot reload; TTS/localization helpers; hold-to-move alternative.

## 7. What NOT to do

- Do not enable any visual, UI, input, audio, or save QoL feature by default.
- Do not change gameplay balance: damage, hit chance, attack range, cooldowns, enemy AI, pathfinding, shop prices, drop rates, XP, gold, stat formulas, or item durability.
- Do not "fix" original behavior in parity mode: no pathfinding reroute, no auto-targeting fix, no hit-timing change, no script flag rewrite.
- Do not change script semantics or VM timing: no silent skipping of `Say`/`Wait` states, no reordering of tick/predicate evaluation, no RNG consumption for cosmetic features.
- Do not add, remove, or rewrite quest text, dialogue, or scripts as QoL. Dialogue-derived notes must stay separate and clearly labelled.
- Do not alter native save bytes or overwrite original `data/save/`, `data/soul.opt`, `data/lang.dat`, or `flags.dat` in default mode.
- Do not render QoL overlays into headless parity frames or let present-pass filters affect `Renderer::end_frame`.
- Do not claim quest markers, maps, high-res assets, or pricing formulas exist before the underlying data and formulas are verified.

## 8. Sources

External sources accessed 2026-12-17:

1. GameSpot, "Soulbringer Review" (Andrew Park, 2000-08-04): https://www.gamespot.com/reviews/soulbringer-review/1900-2611997
2. Old PC Gaming, "Soulbringer (2000)": https://oldpcgaming.net/soulbringer
3. GameRevolution, "Soulbringer Review": https://www.gamerevolution.com/review/33076-soulbringer-review
4. RPGFan, "Soulbringer Review" (Brian Cavner, 2002-07-12): https://www.rpgfan.com/review/soulbringer
5. IGN, "Soulbringer" (2000-07-18): https://www.ign.com/articles/2000/07/18/soulbringer
6. GamesFirst archive, "Soulbringer" (Greg Matthews, 2000): http://gamesfirst.com/articles/2000/soulbringer
7. Gamatomic, "Test - Soulbringer": https://www.gamatomic.com/reviews/93/soulbringer
8. GOG.com, Soulbringer store page user reviews: https://www.gog.com/en/game/soulbringer
9. PCGamingWiki, "Soulbringer": https://www.pcgamingwiki.com/wiki/Soulbringer
10. GOG forum, "New patch for better compatibility with modern systems": https://www.gog.com/forum/soulbringer/new_patch_for_better_compatibility_with_modern_systems
11. VOGONS, "Soulbringer Better DirectX Compatibility Patch": https://www.vogons.org/viewtopic.php?t=52121
12. PCGamingWiki Community file 844, "Soulbringer Better DirectX Compatibility Patch": https://community.pcgamingwiki.com/files/file/844-soulbringer-better-directx-compatibility-patch
13. `soulbringer-modern` repository and README: https://github.com/Exo-MDR-CD2000/soulbringer-modern (local summary: `docs/reference/soulbringer-modern.md`)
14. Steam Community, "remake :: Soulbringer General Discussions": https://steamcommunity.com/app/283310/discussions/0/2245552086110092503
15. OpenMW documentation, "Advanced Settings Configuration": https://openmw.readthedocs.io/en/stable/reference/modding/settings and "GUI Settings": https://openmw.readthedocs.io/en/latest/reference/modding/settings/GUI.html
16. UESP, "Daggerfall Mod:Daggerfall Unity/Settings": https://en.uesp.net/wiki/Daggerfall_Mod:Daggerfall_Unity/Settings
17. r/Morrowind, "Modern Morrow Update: Optional Quest Markers, Compass, and QOL" (optional QoL defaults to off): https://www.reddit.com/r/Morrowind/comments/1yg6pvp

Local project references:

- `docs/notes/renderer-implementation.md`, `docs/notes/renderer-validation.md`, `docs/RENDERER_API.md`
- `docs/reference/soulbringer-modern.md`
- `docs/setup/compatibility-research.md`, `docs/setup/windowed-soundless.md`
- `docs/notes/save.md`, `docs/notes/save-implementation.md`
- `docs/notes/inventory-implementation.md`, `docs/notes/dialogue-implementation.md`, `docs/notes/lang.md`, `docs/notes/map-format.md`
- `ghidra/notes/text-ui.md`, `ghidra/notes/save-serialization.md`
