# OpenSoulbringer 0.1.0 Feature Matrix

Status: 0.1.0 release matrix, 2026-12-19. The matrix lists what works in the
windowed game and what stays partial or absent. See `docs/PLAY_GUIDE.md` for
controls and `docs/PARITY_MATRIX.md` for parity measurements.

Status values:

- **Implemented**: The feature works in normal play and has automated test
  coverage.
- **Partial**: The core behavior works, but documented fidelity or workflow
  gaps remain.
- **Core only**: Library or data logic exists without a complete window path.
- **Not implemented**: The feature is absent or deferred.

## 1. Platform support

| Area | Windows x64 | Linux x64 | macOS universal | Notes |
|---|---|---|---|---|
| Build target | `x86_64-pc-windows-msvc` | `x86_64-unknown-linux-gnu` (glibc 2.31 target) | `x86_64-apple-darwin` + `aarch64-apple-darwin` | Linux uses `cargo-zigbuild` with glibc 2.31. macOS uses a universal binary with `lipo`. |
| Release archive | `.zip` | `.tar.gz` | `.tar.gz` | Built from clean tagged source |
| Renderer | Direct3D 12, Vulkan | Vulkan | Metal | `--backend auto` selects the native backend |
| Windowed play | Win32 via `winit` | X11 or Wayland via `winit` | Cocoa via `winit` | Windowed play needs a desktop session |
| Launcher GUI | `eframe` Glow + `rfd` | `eframe` Glow + `rfd` XDG portal | `eframe` Glow + native `rfd` | Headless launcher flags work on every platform |
| Real audio output | `winmm` mixer backend | Silent Null fallback | Silent Null fallback | Real audio on Linux and macOS is deferred |
| Intro and cutscene video | FFmpeg executable | FFmpeg executable | FFmpeg executable | Discovery order: env var, sibling file, then `PATH` |
| Config directory | `%APPDATA%\OpenSoulbringer` | `$XDG_CONFIG_HOME` or `~/.config`, then `OpenSoulbringer` | `~/Library/Application Support/OpenSoulbringer` | `--config` and `--portable` override the default |
| Log directory | `%LOCALAPPDATA%\OpenSoulbringer\logs` | `$XDG_STATE_HOME` or `~/.local/state`, then `OpenSoulbringer/logs` | `~/Library/Logs/OpenSoulbringer/logs` | `OPENSOULBRINGER_LOG_DIR` overrides the default |
| 0.1.0 verification | Default test suite, release build, extracted archive smoke test | Release build, extracted archive smoke test | Compile check and CI release build workflow | macOS runtime smoke needs a macOS host |

Platform notes for 0.1.0:

- Windows x64 is the primary development and validation platform.
- Linux x64 targets glibc 2.31 or newer. The runtime needs glibc, a Vulkan
  loader and driver, and an X11 or Wayland desktop session for windowed play.
  The build uses Zig through `cargo-zigbuild` so the binary does not depend on
  the build machine's newer glibc.
- macOS universal covers Intel and Apple Silicon. The release workflow builds
  both architectures and joins them with `lipo`.
- Linux and macOS use a silent audio backend in 0.1.0. The game runs, but SFX,
  music, voice, and cutscene audio produce no sound.
- Other targets are source-build experiments in 0.1.0. FreeBSD and mobile
  targets are not release targets. Windows ARM64 can run the x64 build under
  emulation.

## 2. Game and engine features

| Area | Status | Current behavior | Main gaps |
|---|---|---|---|
| Original data loading | Implemented | Reads `data/`, `levels/`, scripts, maps, `.b16`, `.ty7`, `.ob`, `.spt`, `actions.dat`, `cinfo.dat`, saves, localization, audio assets | Some optional or absent assets are approximated or logged |
| Main menu and startup | Implemented | New Game, Load Game, Options, Credits, Quit, intro skip, confirmations | Main-menu pixel parity is open |
| Launcher and config | Implemented | Headless `--validate-root` and `--print-command`, setup wizard GUI, schema 1 TOML, profiles, atomic config saves, recent roots | GUI launch path is not fully covered by automated window tests |
| Deterministic replay | Implemented | Headless `replay`, input scripts, checkpoint JSON, frames, `meta.json`, parity guard | Parity gate still fails on measured checkpoints |
| Data inspection | Implemented | `inspect` format validation and game-root checks | Diagnostics only, not a gameplay surface |
| Movement and exploration | Implemented | WASD and arrows, click-to-move, run, wall slide, collision, height-aware paths, carts, teleport triggers, follow camera | Camera easing and some collision narrow phases are approximations |
| Camera controls | Implemented | Follow and script cameras, cuts, pans, centering, preset lookup, RMB orbit, Numpad spin/front/back, zoom, gamma | Exact original easing and collision behavior remain open |
| Cursor and mouse input | Implemented | Seven cursor contexts, software cursor, OS cursor hide in play, stable RMB drag, context clicks, movement-click ring sparkle | Exact original cursor art and target actions remain partial |
| HUD interaction | Implemented | Bottom buttons, right-column controls, sidebar clicks, combo buttons, combo editor mouse controls, scaled hit testing, no world fall-through | Compass stuck state, locked right orb, and some editor buttons remain keyboard-only or consumed |
| Dialogue | Partial | Voiced part splitting, WAV-backed timing, choices, number keys, history log, speech skip, portraits | Portrait art and exact layout are approximated |
| Scripted cutscenes | Partial | Camera cuts and pans, actor captures, fades, input locks, cutscene skip, scripted speed, marker suppression, intro video | Exact animation and timing details remain approximate |
| World interaction | Implemented | Pick up, drop, examine, containers and take-all, doors, keys, carts, travel, hidden objects | No hover container list screen yet, and cart/door art uses basic markers |
| Combat | Partial | Targeting, target keys, action profiles, melee range/cone, damage, enemy aggro and retaliation, hurt/death clips, game-over and retry | Magic integration, exact timing edge cases, collision shapes, and richer visual effects remain open |
| Action sidebar and combos | Implemented | Six categories, five actions, action slots, 10 combo buttons, 15-action combos, rename, loop marker, stop rules | Exact original highlight colors and some combo editor buttons remain open |
| Inventory and equipment | Partial | 25-slot backpack, use, equip, unequip, drop, examine, filter, click buttons, defense and weapon effects | Item icons, drag and drop, bags and containers, Hex boxes, and shop UI are absent |
| Character panel and advancement | Implemented | Five stats, level and XP, point spend and refund, live stat updates, persistence | Exact derived health, mana, defense, and Seculorum formulas remain open |
| Journal and quests | Partial | Quest list, completed strike-through, detail body, bookmark return | Full quest-chain audit and all-map VIG polling remain open |
| Magic and spellbooks | Partial | Data hooks, inventory use, statuses, timed effects, mana-related foundations | Full spellbook UI, teacher flow, Seculorum, and world spell effects remain open |
| Trade, repair, and identify | Core only | Shop and trade math, stock, pricing, repair, and identify models with tests | Shop UI and conversation entry are absent |
| Death, game over, and ending | Partial | Hurt/death clips, dead-player input lock, game-over prompt, Retry, Load Game, Quit | Epilogue, original credits, and ending screens remain open |
| Save and load | Partial | Slot screens, typed names, confirmations, atomic writes, backups, quicksave, original `save-1`, generated `s_live.json` schema 2 | `s_ai.sav` body remains opaque or minimal, and the original slot matrix is limited |
| HUD presentation | Partial | Base HUD, action sidebar, action slots, combo bar, messages, enemy bar, compass needle, weapon box, fade overlay, snow | Pixel parity, exact HUD art, weapon model, and selection rules remain open |
| Audio | Partial | Windows `winmm` 32 kHz mixer, music, SFX, voice parts, ambient and emitter `wsfx`, attached SFX, cutscene audio sync, focus mute | Linux and macOS use silent audio in 0.1.0, and 3D pan and reverb remain open |
| Screens and options | Partial | Pause, Inventory, Character, Journal, Combo, Save, Load, Options, Credits, Message, Game Over | Pixel parity is approximate, and some panel flows remain simplified |
| QoL options | Implemented (off by default) | Display scaling, frame limit, window persistence, language, rebinding, mouse sensitivity and inversion, pointer capture, dialogue log, number choices, subtitle contrast, inventory sorting and filtering, item tooltips, quicksave | Texture upscaling and mod support are deferred |
| Diagnostics | Implemented | Capped rotating logs, panic hooks, recovery text, install-safe save guidance, path context | Logs are summary-only by design |
| Mod support and texture upscaling | Not implemented | Research notes and deferred tickets exist | Tracked under the deferred Phase 9 mod work |

## 3. Feature matrix by release claim

| Claim | 0.1.0 status | Evidence |
|---|---|---|
| Playable opening slice | Supported | New Game starts on the `eriv` boat, runs the ferry intro, and reaches the pier, dialogue, combat, inventory, character screen, doors, and saves |
| Full manual quick-start route | Partial | Most loop pieces exist, but magic, shop UI, and some container and journal flows remain open |
| Original script compatibility | Implemented for normal play | Script closure covers all normal-play corpus commands, and 12 zero-use engine-only commands are explicit rejects |
| Original save compatibility | Partial | Untouched original saves preserve bytes, while generated live state uses the `s_live.json` sidecar |
| Multi-platform desktop build | Supported for Windows, Linux, and macOS | See section 1 for per-platform status and limits |
| Real audio on every platform | Not supported | Real output works on Windows only in 0.1.0 |
| Pixel-parity closure | Not supported | The 2% frame gate fails on measured checkpoints |
| Mod support | Not supported | Deferred to Phase 9 |

## 4. Deferred work after 0.1.0

- Complete magic, spellbooks, statuses, and world item effects.
- Build the shop, trade, repair, and identify UI with conversation entry.
- Finish journal, quest-chain verification, and all-map VIG polling.
- Present the epilogue, credits, and ending screens.
- Run the final vertical-slice acceptance, rebuild, and documentation sync.
- Close the frame parity campaign and the remaining fidelity bugs.
- Add real audio output for Linux and macOS, and 3D pan and reverb on all
  platforms.
- Add layered mod support and optional modular texture upscaling.
