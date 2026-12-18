# Parity Harness (P6.8 Wave 0)

Status: implemented 2026-12-17. Committed files hold the checkpoint manifest, replay input scripts, runner, tests, bug log, and report template. Original captures, reimplementation frames, state snapshots, diff images, and capture metadata stay under `captures/parity/` (gitignored) or `$OPENSOULBRINGER_PARITY_DIR`.

Related notes:

- `docs/notes/stage-6-plan.md` sections 5.1-5.4 (manifest, capture layout, bug log, 2% gate, no-QoL rule).
- `docs/notes/renderer-validation.md` (synthetic renderer gate and `tools/frame_diff.py` behavior).
- `docs/notes/launcher-implementation.md` (config `SettingsSnapshot`, `profile`, `parity_affecting`).
- `docs/setup/windowed-soundless.md` (verified original windowed/soundless capture recipe).

## Quick start

```powershell
# Show checkpoints and whether local captures are staged (exit 0, no files needed).
python tools/parity_run.py --list

# Show planned paths and selection without evaluating captures (exit 0).
python tools/parity_run.py --dry-run

# Full local gate (requires captures; missing files fail with exit 1).
python tools/parity_run.py --parity-dir captures/parity --threshold 2 --tolerance 2 --write-diff

# Evaluate selected checkpoints and write a JSON report.
python tools/parity_run.py --only main-menu,eriv-arrival --json --report-out captures/parity/report.json

# Run headless replays where a replay command is configured, twice for determinism.
python tools/parity_run.py --run-replay --verify-determinism --only hud-static
```

Run the runner tests and the existing diff tests:

```powershell
python tools/test_parity_run.py
python tools/test_frame_diff.py
```

## CLI options and exit codes

| Option | Meaning |
|---|---|
| `--manifest PATH` | Manifest path. Default `parity/checkpoints.toml`. Input scripts resolve from `<manifest-dir>/inputs/`. |
| `--parity-dir DIR` | Local capture root. Default `$OPENSOULBRINGER_PARITY_DIR` when set, else `captures/parity`. |
| `--only ID[,ID...]` | Select checkpoint IDs (repeatable, comma-separated). Unknown IDs exit 2. |
| `--part PART[,PART...]` | Select checkpoints by part (repeatable, comma-separated, case-insensitive). |
| `--threshold PERCENT` | Gate threshold; pass only when differing percentage is strictly below it. Default 2. |
| `--tolerance N` | Ignore per-channel differences `<= N`. Default 2. |
| `--json` | Print the full report as JSON instead of the text summary table. |
| `--report-out PATH` | Write the JSON report to PATH (works with or without `--json`). |
| `--list` | List checkpoints and capture readiness; exit 0 even when captures are missing. |
| `--dry-run` | Show selected checkpoints and planned fields; exit 0 even when captures are missing. |
| `--write-diff` | Write diff images to `<parity-dir>/<id>/diff/<frame>`. |
| `--run-replay` | Run `reimpl_command` or `--replay-cmd` for each selected checkpoint and stage outputs. |
| `--replay-cmd TEMPLATE` | Replay command template overriding checkpoint `reimpl_command`. |
| `--verify-determinism` | With `--run-replay`, run twice and require byte-identical frame/meta/state hashes. Without `--run-replay` this is a usage error (exit 2). |

Exit codes:

- `0`: every selected checkpoint passed, or `--list` / `--dry-run` completed.
- `1`: any selected checkpoint failed: missing capture, input script, meta, or state file; metadata rejection; frame gate failure; dimension mismatch; state mismatch; replay command failure; or nondeterministic replay output.
- `2`: usage or configuration error: invalid arguments, missing or malformed manifest, unsupported schema, invalid template, unknown checkpoint, invalid threshold/tolerance, or report write error.

Expected failures print `error: ...` to stderr (or appear in the JSON/text report) without a Python traceback.

## Manifest schema

`parity/checkpoints.toml` starts with `schema_version = 1`. Optional top-level `gate_threshold` (default 2.0) and `gate_tolerance` (default 2) are fallbacks when CLI options are not passed. The `[[checkpoints]]` array is non-empty and IDs are unique slugs matching `[a-z0-9][a-z0-9_-]*`.

| Field | Required | Meaning |
|---|---|---|
| `id` | yes | Stable checkpoint ID and capture directory name. |
| `title` | yes | Short human title. |
| `part` | yes | Owning part, for example `P6.1`, `P6.3`, `P6.6`. |
| `category` | yes | `menu`, `world`, `hud`, `dialogue`, `inventory`, `combat`, `save`, `journal`, and so on. |
| `setup` | yes | Scenario setup: save/slot, profile, seed, input route, capture tick. |
| `input_script` | yes | Replay input script path relative to `parity/inputs/` (no absolute path or `..`). |
| `seed` | yes | Deterministic replay seed (integer). |
| `capture_tick` | yes | Primary pinned tick for capture (integer >= 0). |
| `expected_frames` | yes | Non-empty list of capture filenames matching `frame_<tick>.png`. |
| `state_comparator` | no | `none` (default) or `exact`. `exact` compares `original/state.json` with `reimpl/state.json`. |
| `capture_mode` | no | `replay`, `example`, `manual`, `pending`, etc. Informational for capture planning. Default `replay`. |
| `reimpl_command` | no | Replay command template used by `--run-replay` when `--replay-cmd` is not given. |
| `notes` | no | Original capture recipe, reimplementation recipe, status, and bug links. |
| `replay_ticks` | no | Tick count passed to `{ticks}`; defaults to `capture_tick`. |

`state_comparator = "exact"` requires both `original/state.json` and `reimpl/state.json` to exist, parse as JSON, and compare equal. Discrete values (inventory slots/counts, equipment, flags, quest log, dialogue/menu state, save fields) must be represented in those files. Missing or invalid JSON fails the checkpoint.

## Capture directory layout

```text
<parity-dir>/<checkpoint-id>/
  original/frame_<tick>.png   # 640x480 RGBA PNG reference
  original/state.json         # when state_comparator = "exact"
  original/notes.md           # optional manual observations
  reimpl/frame_<tick>.png     # 640x480 RGBA PNG from headless --parity capture
  reimpl/state.json           # when state_comparator = "exact"
  diff/frame_<tick>.png       # written by --write-diff via frame_diff.py
  meta.json                   # settings snapshot, seed, tick, dimensions, commands
  bug-ids.txt                 # optional bug IDs opened against this capture
```

`bug-ids.txt` is read when present. One ID per line is preferred (comments after `#` and blank lines are ignored; commas/whitespace also split IDs). Bug IDs appear in the text table and JSON report.

## Metadata validation (`meta.json`)

A single `meta.json` at `<parity-dir>/<id>/meta.json` is required for each checkpoint. It must parse as a JSON object and satisfy all of these checks:

1. **Dimensions:** every declared frame dimension must be 640x480, and at least one pair must exist. Supported shapes:
   - top-level `width`/`height`;
   - top-level `dimensions`, `resolution`, `frame_size`, or `frame_dimensions` as `{ "width": 640, "height": 480 }`, `[640, 480]`, or `"640x480"`;
   - nested `capture`, `frame`, `replay`, `output`, `video`, `original`, `reimpl`, or `recording` objects with `width`/`height` or a dimensions field;
   - `frames[]` entries with `width`/`height`;
   - `settings_snapshot.effective.render.width`/`height` when present.
2. **Parity list:** at least one `parity_affecting` field (or `active_parity_affecting`) must exist at top level or inside `settings_snapshot` / `snapshot` / `config_snapshot` / `settings`; it must be a JSON list and must be empty. A non-empty list is rejected and names every active entry.
3. **Default profile:** at least one profile field (`profile`, `active_profile`, or `config_profile`) must exist at top level or inside a snapshot object (or `effective.profile`); every declared profile must be `"default"`.
4. **Scenario match when present:** `seed` must equal the manifest seed, `tick`/`capture_tick` must equal `capture_tick`, `ticks`/`replay_ticks` must equal `replay_ticks`, and `checkpoint`/`checkpoint_id` must equal the checkpoint ID. These fields are optional, but mismatches fail the checkpoint.

Flat and nested snapshots are both accepted. The documented `SettingsSnapshot` shape from `src/config/snapshot.rs` (`schema_version`, `profile`, `config_path`, `config_sha256`, `effective`, `parity_affecting`) can be the top-level object or placed under `settings_snapshot` or `snapshot` (the replay front end in `src/app/replay.rs` writes it under `snapshot` with top-level `parity_affecting`, `dimensions`, `seed`, `tick`, `commands`, and `replay` summary). Capture metadata may also include `capture_method`, `commands`, `original`, and `reimpl`.

## Gate rules

- Each expected frame pair is checked for actual PNG dimensions 640x480 before comparison. Wrong dimensions fail the checkpoint.
- Comparison invokes `python tools/frame_diff.py <original> <reimpl> --threshold 2 --tolerance 2 --json` (with `--diff-out` when `--write-diff` is set). A pixel differs when any channel differs by more than tolerance 2. A frame fails when the differing percentage is `>= 2%` (6,144 of 307,200 pixels) or when `frame_diff.py` exits 1 or 2.
- Default static, menu, UI, HUD, dialogue, inventory, journal, and world checkpoints use threshold 2% and tolerance 2 with no region masks. Pinned animated frames use the same rule.
- Do not loosen tolerance, scale, filter, or crop frames to pass a checkpoint. Any future region mask or tolerance exception needs a decision record, a `quirk` bug entry, and approval noted in the parity report.
- No QoL in parity frames: captures use the default parity profile, all `[qol]` keys at original defaults, and headless `--parity`. The runner rejects non-empty `parity_affecting`, non-default profiles, and non-640x480 frames.
- Missing captures, metadata, input scripts, or required state files fail by default. Use `--list` or `--dry-run` only to inspect readiness; there is no allow-missing bypass.

## Replay integration contract

`--run-replay` executes a command template without a shell. Tokens are split with `shlex` (quotes preserved then removed) before placeholder substitution, so paths with spaces inside quotes stay one argument.

Placeholders:

- `{checkpoint}`: checkpoint ID.
- `{seed}`: manifest seed.
- `{ticks}`: manifest `replay_ticks` (default `capture_tick`).
- `{tick}`: manifest `capture_tick`.
- `{out_dir}`: staging output directory for this run (created before launch).
- `{input_script}`: absolute path to `parity/inputs/<input_script>`.
- `{parity_dir}`: parity root.
- Extras: `{checkpoint_dir}` (`<parity-dir>/<id>`), `{frames_dir}` (same as `{out_dir}`), `{manifest}`.

The runner also sets environment variables: `OPENSOULBRINGER_PARITY_DIR`, `OPENSOULBRINGER_CHECKPOINT_ID`, `OPENSOULBRINGER_CHECKPOINT_DIR`, `OPENSOULBRINGER_INPUT_SCRIPT`, `OPENSOULBRINGER_OUT_DIR`, `OPENSOULBRINGER_REPLAY_SEED`, and `OPENSOULBRINGER_REPLAY_TICKS`.

Expected replay CLI contract (`opensoulbringer replay`, implemented in `src/app/replay.rs`, input parser in `src/app/replay_input.rs`):

```text
opensoulbringer replay --inputs <input-script> [--load <slot-or-folder> | --map <id>]
  --checkpoint-dir <DIR> --frames-dir <DIR> --checkpoint-ticks <tick>
  --ticks <N> --seed <N> --parity [--quiet]
```

The manifest uses this template for replay checkpoints (with `--load save-1` for eriv/save checkpoints and `--map tpalace` for `tpalace-preview`):

```text
opensoulbringer replay --inputs {input_script} --load save-1 --checkpoint-dir {out_dir} --frames-dir {out_dir} --checkpoint-ticks {tick} --parity --seed {seed} --ticks {ticks}
```

The replay mode is headless, uses the resolved default parity profile with `--parity`, fixed seed, and an explicit tick count. It writes into `{out_dir}`:

- every expected frame (`frame_<tick>.png`, 640x480 RGBA) via `--frames-dir`;
- `checkpoint_<tick>.json` via `--checkpoint-dir` (the state snapshot/tick record);
- `meta.json` in `--checkpoint-dir`, with the `SettingsSnapshot` under `snapshot`, top-level `parity_affecting`, `seed`, `tick`, `dimensions`, `commands`, and `replay` summary;
- `state.json` if a future replay mode writes it directly; the runner also accepts `checkpoint_<tick>.json` (or a single `checkpoint_*.json`) as the staged state file and copies it to `reimpl/state.json` for `state_comparator = "exact"`.

If the game-loop CLI changes a flag name, update only `reimpl_command` in `parity/checkpoints.toml` or pass `--replay-cmd`. The harness substitutes `{input_script}` and exports `OPENSOULBRINGER_INPUT_SCRIPT`; the input script format matches `src/app/replay_input.rs` (`tick`, `wait`, and the supported replay events listed below).

Runner replay behavior:

1. Run the command once, or twice when `--verify-determinism` is set, into separate temporary staging directories.
2. Verify every expected frame exists in staging, and that `meta.json` exists either in staging or at the checkpoint root; for `exact` state checkpoints, require staging `state.json` or `checkpoint_<tick>.json`.
3. With `--verify-determinism`, hash every expected frame, `meta.json`, and (when required) the state JSON; any byte difference fails the checkpoint as nondeterministic and nothing is promoted.
4. Copy staging frames to `<parity-dir>/<id>/reimpl/`, the staged state JSON to `reimpl/state.json`, and staging `meta.json` to `<parity-dir>/<id>/meta.json` (replacing an older root meta when the replay emits one).
5. Then run normal metadata, state, and frame checks.

A missing replay command is a checkpoint failure (exit 1) when `--run-replay` is set. Unknown template placeholders or malformed quoting are usage/config errors (exit 2).

## Input script format

`parity/inputs/*.txt` matches the replay input parser in `src/app/replay_input.rs`. One command per line, UTF-8, `#` comment lines ignored:

```text
tick <n>                  # set the scheduling tick for following events
tick <n> <event> [args]   # schedule one event at tick <n>
wait [n]                  # advance the scheduling tick by n (default 1)
<event> [args]            # schedule an event at the current tick
```

Supported events (`docs/notes/replay-events.md` is the full reference):

| Event | Meaning |
|---|---|
| `choose <row>` / `choose_row <row>` | Select a dialogue choice row (0-based). |
| `choose_declared <n>` | Select the choice with declared index byte `n`. |
| `post_message <text>` / `postmsg <text>` | Queue a dialogue message topic. |
| `move <dx_cells> <dy_cells>` / `move_cells ...` | Move player `P` by a world delta in cells (float accepted, scaled by 256). |
| `move_fixed <dx> <dy>` | Move player `P` by raw 24.8 fixed-point world units. |
| `skip_speech` | Skip the active speech line. |
| `skip_dialogue` | Skip/cancel speech and choice menu. |
| `cancel_choice` | Cancel an active choice menu with result `0`. |
| `open_screen <name>` | Open `main`, `load`, `save`, `options`, `inventory`, `journal`, `pause`, or `credits`. |
| `open_inventory` / `open_journal` / `open_options` / `open_load` / `open_save` / `open_pause` / `open_credits` | Screen shortcuts. |
| `close_screen` | Pop the top open screen. |
| `screen_move <dx> <dy>`, `screen_next`, `screen_prev` | Navigate the top screen. |
| `screen_activate` / `screen_confirm`, `screen_back` / `screen_cancel`, `screen_yes`, `screen_no`, `screen_toggle` | Deliver logical input to the top screen. |
| `menu_move <dx> <dy>`, `menu_activate` / `menu_confirm`, `menu_back` / `menu_cancel` | Navigate/activate the main menu. |
| `save_slot <slot-or-name>` | Save to a slot (`0..=4`, `save<N>`, or `save.dat` slot name); requires `--save-dir <scratch>`. |
| `load_slot <slot-or-name>` / `load <target>` | Load a slot, folder name (`save-1`), or directory. |
| `fade <target> [duration_ticks]` | Start a deterministic screen fade to opacity `target` (`0..=100`) over the given session ticks (default 1). |
| `palfade [black\|rpg\|<level>]` | Run the script `PalFade` command and update the fade overlay. |
| `use_item <id-or-name>` | Use a player backpack item through `GameSession::use_item`. |
| `equip <id-or-name>` / `equip_item <id-or-name>` | Equip a player backpack item through `GameSession::equip_item`. |
| `quit` | Stop the replay after events at that tick are applied. |

An event scheduled at tick `n` is applied after `n` completed simulation ticks and before tick `n + 1` advances. Map selection (`--map`), save loading (`--load save-1`), and tick/capture selection (`--ticks`, `--checkpoint-ticks`) are replay CLI arguments and are documented in each script header and checkpoint `setup`. In normal gameplay replay, the simulation pauses while a screen is open; closing the screen resumes ticking.

Menu-mode capture launches the replay directly into the real main menu/screen draw path with the default profile and frozen simulation: `--menu` starts on the main menu (default New Game selection) and `--menu-screen <name>` opens a named screen, with `--parity`, `--checkpoint-ticks`, `--frames-dir`, and `--checkpoint-dir` working as in gameplay replay. `--load` is rejected with `--menu`/`--menu-screen`; `--map` in menu mode is used only if a `menu_confirm` event starts New Game. Unknown or unsupported events are parse errors with the source line number; `attack`, `cast`, and `use_skill` remain unsupported until `GameSession` exposes a deterministic player-action API. `parity/inputs/*.txt` comments that mention `open_inventory`, `open_journal`, or `attack_nearest` stay commented until the owning scripts/manifest are updated.

## Local oracle workflow

1. **Original capture (manual, local only):** follow the verified windowed/soundless recipe in `docs/setup/windowed-soundless.md` section 8:
   - `%APPDATA%\GOG\SoulBringer\Config.ini`: `[Video] Windowed=1`, `WindowWidth=640`, `WindowHeight=480`, `ScaleMode=0`; `[Misc] SkipIntro=1`.
   - `%APPDATA%\GOG\SoulBringer\LauncherConfig.ini`: `Device=4`.
   - `flags.dat`: `SFX=0`, `MUSIC=0`; keep `SkipIntro=1`.
   - Launch `SoulbringeVCnoeax.exe` from the game root, keep the window foreground, capture the window, and crop the 640x480 client area `(8,31)-(648,511)`. Do not scale, filter, or average frames.
   - Restore `flags.dat`, `Config.ini`, and `LauncherConfig.ini` to their baseline hashes after the run (`docs/setup/windowed-soundless.md` section 8.6). Never edit the original install permanently.
2. **Stage originals:** save `original/frame_<tick>.png` (and `original/state.json` when exact) under `<parity-dir>/<id>/`. Copy only local captures; `captures/` is gitignored and original game art/saves must never be committed.
3. **Write `meta.json`:** record original capture method, dimensions 640x480, default profile, empty `parity_affecting`, seed, tick, commands, and save/setup used. Keep the full settings snapshot.
4. **Produce reimplementation captures:** run `python tools/parity_run.py --run-replay --verify-determinism ...` once the replay CLI is available, or stage interim/example outputs manually for diagnostic baselines with clear notes. Repeated runs must be byte-identical; otherwise open a bug.
5. **Gate:** run `python tools/parity_run.py --threshold 2 --tolerance 2 --write-diff --json --report-out captures/parity/report.json`. Record results and open bugs in `docs/BUGS.md` and `docs/notes/parity-report.md`.
6. **Reverify fixes:** after fixing a bug, rerun its checkpoint and every checkpoint in its blast radius; record the rerun command and result before moving to `verified`.

## Original capture recipe notes by checkpoint

| Checkpoint | Original reference / recipe | Reimplementation interim |
|---|---|---|
| `main-menu` | Crop `captures/original/main-menu-windowed.png` (656x519) client area `(8,31)-(648,511)` to 640x480. | `examples/text_demo.rs` -> `captures/text/main_menu.png` (640x480 mock). |
| `eriv-arrival` | `captures/original/map-eriv.png` (640x480 client crop after ferryman dialogue). Known gap `P6-BUG-001`. | `cargo run --example render_world -- <game-root> eriv captures/world/eriv.png` diagnostic preview only. |
| `tpalace-preview` | Pending windowed/soundless 640x480 client crop in `tpalace`. | `cargo run --example render_world -- <game-root> tpalace captures/world/tpalace.png` diagnostic preview only. |
| `hud-static` | Pending gameplay HUD 640x480 client crop. | Pending replay; `captures/text/hud.png` mock is not staged as parity. |
| `dialogue-ferryman` | Pending first stable `ER_JETTY` ferryman dialogue frame. Related `P6-BUG-002`. | Pending replay; `captures/text/dialogue.png` mock is not staged as parity. |
| `inventory-open` | Pending inventory screen capture plus discrete `state.json`. | Pending replay. |
| `combat-basic` | Pending pinned attack tick capture. | Pending replay; same 2%/tolerance 2 gate. |
| `save-roundtrip` | Pending save/reload view capture plus discrete `state.json`. | Pending replay; untouched saves must round-trip byte-identically. |
| `options-menu` | Pending default Options screen capture. | Pending replay. |
| `journal-open` | Pending quest log/journal screen capture. | Pending replay. |

## Tests

`tools/test_parity_run.py` uses `unittest` with temporary directories and Pillow synthetic 640x480 images. It covers a passing synthetic checkpoint, small diff pass below 2%, gate failure at `>= 2%`, tolerance 2 boundaries, dimension mismatch (metadata and frames), missing capture/meta/state, `parity_affecting` rejection, non-default profile rejection, nested and flat metadata shapes, state pass/mismatch, `bug-ids.txt`, JSON/text output, `--list`, `--dry-run`, `--only`, `--part`, `--write-diff`, report output, replay staging, repeat-determinism with a stub command, nondeterministic rejection, and usage/config errors exiting 2. `python tools/test_frame_diff.py` remains the diff-tool suite.
