# Parity Report (Phase 6)

Report date: 2026-12-17 (Wave 0 baseline).

Status: harness and manifest are in place. The local original-capture gate is not green. No original captures are committed to the repository; all local captures live under `captures/parity/` or `$OPENSOULBRINGER_PARITY_DIR` and are gitignored.

## Gate command

```powershell
python tools/parity_run.py --manifest parity/checkpoints.toml --parity-dir captures/parity --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json
```

Gate definition: `python tools/frame_diff.py <original> <reimpl> --threshold 2 --tolerance 2 --json`. A frame passes only when differing pixels are strictly below 2% (fewer than 6,144 of 307,200 pixels) at tolerance 2. Frames must be 640x480. Metadata must declare dimensions 640x480, profile `"default"`, and empty `parity_affecting`. State checkpoints (`state_comparator = "exact"`) require JSON equality between `original/state.json` and `reimpl/state.json`.

## Environment and baseline evidence

- Date: 2026-12-17.
- Platform: Windows, Python 3.11+ (`tomllib`), Pillow, numpy; local oracle install at `E:\SteamLibrary\steamapps\common\Soulbringer` (GOG-patched build in a Steam library path).
- Original capture method: verified windowed/soundless recipe in `docs/setup/windowed-soundless.md` section 8 (`Config.ini` windowed 640x480 client, `Device=4`, `flags.dat SFX=0 MUSIC=0`, `SkipIntro=1`, 640x480 client crop at `(8,31)-(648,511)`).
- Synthetic renderer gate from `docs/notes/renderer-validation.md`: CPU reference vs GPU scene 0 differing pixels (0.0%), pass; shifted negative control 8,960 differing pixels (2.9167%), fail. `python tools/test_frame_diff.py`: 20 tests passed. `python tools/test_parity_run.py`: 28 tests passed. `python tools/parity_run.py --list` lists all 10 checkpoints and exits 0 (all captures pending locally).
- Replay input scripts match the format in `src/app/replay_input.rs`; replay commands in the manifest match `opensoulbringer replay --inputs ... --checkpoint-dir ... --frames-dir ... --checkpoint-ticks ... --parity --seed ... --ticks ...` in `src/app/cli.rs`/`replay.rs`. `meta.json` from replay (`snapshot`, top-level `parity_affecting`, `dimensions`, `seed`, `tick`, `replay`) is accepted by the metadata validator; `checkpoint_<tick>.json` is accepted as the staged state JSON for `exact` checkpoints.

## Checkpoint results

Legend: `pending` = capture not staged or replay not available; `open bug` = an open bug is linked; measured baseline is recorded when a diagnostic pair exists.

| Checkpoint | Part | Category | Status | Frame diff (threshold 2%, tolerance 2) | State | Bug IDs / notes |
|---|---|---|---|---|---|---|
| `main-menu` | P6.1 | menu | Pending staging; interim mock available | Not measured in parity directory. Original `captures/original/main-menu-windowed.png` is 656x519; client crop `(8,31)-(648,511)` is 640x480. Reimpl interim `captures/text/main_menu.png` is 640x480 from `examples/text_demo.rs`. | n/a | Launch path tracked by `P6-BUG-003`; main-menu replay capture pending. |
| `eriv-arrival` | P6.3 | world | Open bug; diagnostic baseline measured | **97.1768%** (298,527 / 307,200) — FAIL. Diagnostic pair: `captures/original/map-eriv.png` vs `captures/world/eriv.png`. Direct rerun on 2026-12-17 with current preview reports 97.1595% (298,474 / 307,200). | n/a | `P6-BUG-001`, `P6-BUG-002`. Orthographic top-down preview lacks oblique camera, sprites, HUD, fonts, and lighting. |
| `tpalace-preview` | P6.3 | world | Pending capture | Not measured. Diagnostic preview `captures/world/tpalace.png` exists; no original reference staged. | n/a | Initial checkpoint defined; full P6.3 renderer required. |
| `hud-static` | P6.1 | hud | Pending capture | Not measured. `captures/text/hud.png` is a mock only, not a replay capture. | n/a | Replay capture pending P6.1 UI/replay events. |
| `dialogue-ferryman` | P6.1 | dialogue | Pending capture | Not measured. `captures/text/dialogue.png` is a mock only. | n/a | Related `P6-BUG-002`; original capture pending. |
| `inventory-open` | P6.1 | inventory | Pending capture | Not measured. | exact, pending `state.json` | Inventory screen P6.1. |
| `combat-basic` | P6.4 | combat | Pending capture | Not measured. Pinned tick 100; no tolerance loosening. | n/a | Encounter route pending P6.4. |
| `save-roundtrip` | P6.6 | save | Pending capture | Not measured. | exact, pending `state.json` | Save/reload state and byte checks P6.6. |
| `options-menu` | P6.1 | menu | Pending capture | Not measured. | n/a | Options screen P6.1. |
| `journal-open` | P6.1 | journal | Pending capture | Not measured. | n/a | Quest log/journal screen P6.1/P6.2. |

## Current measured baseline details

### `eriv-arrival` / `main-menu` (2026-12-17)

- **eriv:** Phase 4.1 `render_world` preview vs original client crop: 298,527 differing pixels of 307,200 = **97.1768%** at tolerance 2 and threshold 2%, exit 1 (FAIL). Recorded gap: `docs/notes/world-implementation.md`; bug `P6-BUG-001`. The preview is an orthographic top-down diagnostic render and is not pixel parity. No matching headless replay capture exists yet (`P6-BUG-002`).
- **main-menu:** original reference exists locally as a 656x519 window capture with title bar (`captures/original/main-menu-windowed.png`); the 640x480 client crop at `(8,31)-(648,511)` is the comparison frame. The interim reimplementation frame `captures/text/main_menu.png` exists from `examples/text_demo.rs`; it has not been staged under a parity directory or measured in this report. The launcher launch path is tracked by `P6-BUG-003`; the engine CLI is present in the working tree, but the launch-to-main-menu check is still open.

## Open bugs

| ID | Severity | Status | Checkpoint | Owner | Summary |
|---|---|---|---|---|---|
| `P6-BUG-001` | blocker (gate failure) | open | `eriv-arrival` | P6.3 | `eriv` world preview differs 97.1768% (298,527 / 307,200). |
| `P6-BUG-002` | blocker | open | `eriv-arrival`, `dialogue-ferryman` | P6.8, P6.1 | No matching headless replay checkpoint for the original `eriv` arrival/dialogue/HUD capture. |
| `P6-BUG-003` | blocker | open | `main-menu` | P5.1, P6.7 | Launcher GUI launch reaches engine argument rejection until `--config/--data-root/--profile` is wired. |

## Pending work and next steps

1. The P5.1 game-loop CLI and replay front end are present in the working tree (`src/app/`); verify the real replay command (`python tools/parity_run.py --run-replay --verify-determinism --only eriv-arrival`), stage originals and replay outputs, and replace interim captures. Close `P6-BUG-002` and `P6-BUG-003` only after the relevant checkpoint/launch verification passes.
2. Stage the main-menu original client crop and an interim reimplementation frame; record the first measured main-menu diff as a bug if it fails the gate.
3. Capture original reference frames for `tpalace-preview`, `hud-static`, `dialogue-ferryman`, `inventory-open`, `combat-basic`, `save-roundtrip`, `options-menu`, and `journal-open` with the windowed/soundless recipe; record `meta.json` and state snapshots.
4. Run `python tools/parity_run.py --run-replay --verify-determinism --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json` at each part boundary. Missing captures and nondeterministic replays fail.
5. Triage and close open blocking bugs in owning parts, rerunning each bug's checkpoint and blast radius before `verified`. Add checkpoint rows as screens and states become reachable, aiming for the stage-exit set of at least 10 passing checkpoints across menus, HUD, dialogue, world areas, combat, quests, inventory, journal, and cutscenes.
6. Run manual checks: launcher flow, full main path, every menu, combat, transitions, dialogue, audio, cutscene, save, exit, and reload. Record results here and complete the release checklist.
