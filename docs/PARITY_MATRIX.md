# OpenSoulbringer 0.1.0 Parity Matrix

Status: 0.1.0 release matrix, 2026-12-19. This document separates pixel parity
from behavioral, data, and save parity. The release is playable, but it is not
parity-complete.

## 1. Frame parity gate

Gate definition: fewer than 2% differing pixels at 640x480 with tolerance 2.
The gate requires fewer than 6,144 differing pixels out of 307,200. A missing
capture fails the gate.

| Checkpoint or sample | Diff at tolerance 2 | Gate | Evidence |
|---|---:|---|---|
| `main-menu` (interim `text_demo` frame) | 33.9951% (104,433 / 307,200) | Fail | `docs/notes/parity-report.md` |
| `eriv-arrival`, full scene with `--camera capture` | 67.7702% (208,190 / 307,200) | Fail | `docs/notes/parity-report.md`, `docs/BUGS.md` P6-BUG-001 |
| `eriv` save-1 full frame, save camera | 71.84% | Fail | `docs/notes/render3d-wave3.md` |
| `tpalace-preview` | Not measured, original capture missing | Fail | `docs/notes/parity-report.md` |
| `dialogue-ferryman` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `hud-static` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `inventory-open` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `combat-basic` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `save-roundtrip` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `options-menu` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| `journal-open` | Pending | Fail on missing capture | `parity/checkpoints.toml` |
| Synthetic CPU reference vs GPU scene | 0.0% | Pass | `docs/notes/renderer-validation.md` |

Summary: two of ten manifest checkpoints have staged original and
reimplementation frames. Both fail the 2% gate. Eight checkpoints remain
pending. The synthetic renderer check passes at 0.0%.

Main residuals in the measured frames:

- World and camera sub-pixel or texel sampling differences.
- Player and character profile pose approximations.
- `.spt` shape types 1 through 8 falling back to normal quads.
- `.ob` shading, order ties, and wall UV or brightness differences.
- HUD gold border and fill color path, text glyph color variance, and exact
  panel art.
- Snow RNG and composition differences.
- Main-menu background resampling and label color variance.

## 2. Behavior and manual parity

The source is `docs/reference/manual-parity.md` plus the current play guide.
Status values are **match**, **implemented with gaps**, **partial**, and
**unverified**.

| Area | Manual or original fact | 0.1.0 status | Main gap |
|---|---|---|---|
| Main menu | Five entries in fixed order | Match | Pixel parity open |
| Options controls | Eight original controls with value lists | Implemented with gaps | Blood and Effects values persist but no renderer consumes them yet |
| Panel keys | I, C, M, J, F5, F6, Esc, Space | Match | Screen art parity open |
| Action keys | Six category keys, cycle keys, five action slots | Match | None for listed keys |
| General keys | Shift run, CapsLock, Z zoom, `.` skip cutscene | Match | Exact feel remains approximate |
| Camera keys | Numpad spin/front/back and F2/F3 gamma | Implemented with gaps | Camera motion curves are approximate |
| Target keys | Manual table and prose conflict | Implemented with policy default | Page-12 table is the default mapping |
| Load flow | Row click, Yes/No confirmation | Match | Art parity open |
| Save flow | Slot click, typed name, Return, confirmation, overwrite check | Match | Art parity open |
| Cursors | Seven cursor states with animated or still target | Partial | Cursor art and some target action details remain partial |
| HUD elements | Compass, health and mana bars, sidebar, three buttons | Partial | Functional clicks work, while pixel parity and some states remain open |
| Sidebar categories | Six item categories | Match | Exact original blue highlight unverified; magic book rows match exact school book ids and cast through `cast_spell` |
| Actions per object | Up to five actions with current highlight | Implemented with gaps | Exact original highlight color unverified |
| Combos | Up to 15 actions, custom name, loop start | Match | Some editor add/remove controls remain keyboard-only |
| Inventory grid | 25 visible slots | Match | Item icons and drag-drop absent |
| Inventory actions | Use, equip, drop, bags, examine, tooltips | Partial | Bags, Hex boxes, container browsing, and three drop boxes absent |
| Character stats | Combat, Strength, Speed, Magic, Health | Implemented with gaps | Derived formulas remain approximate |
| Maximum level | 41 | Match | None for the cap |
| Advancement points | Award on start and level-up, lock on panel exit | Match | Derived stat formulas remain approximate |
| Combat feedback and death | Hurt and death animation, dead input lock, retry flow | Implemented with gaps | Exact original death handler remains open |
| Journal | Quest list, completed strike-through, detail updates, back | Implemented with gaps | Live typed quest log, `qst` tile layout with fallback, completed strike-through, wrapped body scrolling, quest-chain save/load test, VIG audit triaged baseline. Gaps: `journal-open` capture parity, search/tracking/timestamps, legacy `field_a = 0` active-entry risk |
| Combat damage types | Slashing, crushing, piercing | Partial | Manual labels do not map one-to-one to verified code enum rules |
| Armor protection | Region coverage and material ratings | Partial | Hit-location and wear rules remain unverified |
| Targeting | Click or target keys, combos need target | Partial | Acquisition order and fallback collision shapes are approximations |
| Magic elements | Five elements with Seculorum | Implemented with gaps | Zero-sum `Seculorum::adjust`, normalized input bounds, resistance shift on `profile_floats[20..25]` at `0.01`/point clamped `[-1, 1]`, status consumers. Exact retail formulas remain open |
| Spell books and spells | Four named books, 11 named spells, partial list | Implemented with gaps | 13-school/63-spell catalog, exact keys/costs/requirements, manual-exact elements for listed spells, `spel` tile screen + `SPELLEX.BIN`, magic book sidebar, casting/world effects/status pipeline. Gaps: clean-room effect numbers, teacher flow, Hex-training sense gate, projectile visuals, pixel parity |
| Trade, identify, repair | Conversation entries, panel layout, restrictions | Implemented with gaps | Shop screen, original `trd` background/portrait, Buy/Sell/Repair/Identify/Give/Take pages, validated transactions. Gaps: quantity/confirm dialogs, `WillBuy`/haggle/reputation, dedicated Give/Take, exact art/icons |
| Weapon families | Seven families | Partial | Roster lives in original data and is not hard-coded |
| World names | Rathenna, three realms, places, figures | Supported via data | No independent code-native world roster |

## 3. Data, script, and save parity

| Area | 0.1.0 status | Evidence |
|---|---|---|
| Original data root access | Read-only validation, no launcher writes | `docs/DATA_POLICY.md` and setup tests |
| Normal-play script closure | 267 of 267 corpus action commands routed, zero all-map setup errors, 12 zero-use engine-only commands are explicit rejects | `docs/notes/script-closure.md`, `docs/notes/script-closure-implementation.md` |
| Scripted AI fidelity | Partial | Controller branches, sight details, pathfinding body, and some timing rules remain approximations |
| Untouched original save resave | Byte-identical with no sidecar written | `docs/notes/save-live-state.md` |
| Generated save live state | Restored from `s_live.json` schema 2 | `docs/notes/save-live-state.md` |
| Original `s_ai.sav` body | Opaque for original saves and minimal for generated saves | `docs/notes/save-live-state.md` |
| Original save-slot matrix | Partial | Depends on available local slots and tested round trips |
| Bink cutscene decode | External FFmpeg process, not native codec | `docs/notes/cutscene-playability.md` |
| FFmpeg absence behavior | Intro is skipped with a warning, and the game continues | `docs/notes/cutscene-playability.md` |
| Optional missing assets | Tolerated with warnings | `docs/notes/content-audit.md` |
| Crash and error logs | Capped rotating summary logs with no asset or save bytes | `src/diagnostics.rs` tests |
| Deterministic replay | Pass | Byte-identical replay artifacts across repeated runs for the measured checkpoint |
| Config parity guard | Pass | `--parity` rejects active parity-affecting values |

## 4. Test and verification baseline

The default test suite is split into seven executables. It opens no window, no
audio device, and needs no original data. Original-data tests compile only
with `--features real-data` and stay ignored. Manual window and device smokes
stay ignored under the `manual` target.

Default suite command:

```powershell
cargo test --lib --tests -- --test-threads=1
```

The 0.1.0 release was verified on Windows x64 with the full default suite,
real-data targeted checks, and an extracted archive smoke test. The Linux x64
glibc 2.31-targeted build passed an extracted archive smoke test with headless
play and replay frames. The macOS universal source path passed a compile check
on the Apple target, and the release workflow builds the macOS artifact on a
macOS runner.

Real-data tests need `SOULBRINGER_GAME_DIR` set to a legal installation. Some
local ignored real-data checks can fail when a local save slot is modified or
when a pre-existing object-triangle assertion fails. Use a clean save layout
for release checks.

## 5. Parity release gate

| Gate item | 0.1.0 result |
|---|---|
| 2% frame parity on all manifest checkpoints | Not met |
| All manifest original captures present | Not met, 8 pending |
| Manual quick-start route end to end | Partial, exact magic/derived formulas, container/journal polish, and automated acceptance open |
| Script closure for normal play | Met |
| Deterministic replay and parity guard | Met |
| Save integrity and untouched original round trip | Met for tested slots |
| Multi-platform release artifacts | Windows x64 and Linux x64 built, macOS universal workflow defined |
| Real audio on all platforms | Not met, Windows only |

Do not describe 0.1.0 as parity-complete. Use "playable preview" in release
notes and documentation until the frame gate, missing systems, and platform
gaps close.

## 6. Open parity blockers

The active bug log in `docs/BUGS.md` tracks the measured pixel residuals.
Remaining gameplay and release blockers live in the open Phase 8 and Phase 7
issues:

- P6-BUG-001, P6-BUG-004, P6-BUG-005, P6-BUG-006, and P6-BUG-010 for frame
  gate failures.
- P6-BUG-008, P6-BUG-009, P6-BUG-011, and P6-BUG-012 for visible world,
  character, terrain, object, and snow fidelity gaps.
- Phase 8 issues for remaining magic fidelity, epilogue and credits,
  container/journal polish, and final acceptance.
- Phase 7 issues for full capture campaign, parity closure, and long-run soak
  evidence.
