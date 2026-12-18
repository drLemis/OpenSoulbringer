# Launcher and Shared Settings Implementation (Issue #37)

Status: implementation note, 2026-12-17. The shared settings layer
(`opensoulbringer::config`), the headless launcher core (`opensoulbringer::launcher`),
the `opensoulbringer-launcher` binary, the optional `eframe`/`egui` GUI (`--features launcher`),
and the GUI screenshot automation are implemented. No engine file outside `src/lib.rs`
(module declarations) was changed. The original game was not launched and no file in the
original installation was written.

Design reference: `docs/notes/launcher-design.md` (issue #37). QoL policy:
`docs/notes/qol-research.md`. Sample GUI captures:
`captures/launcher/01-play.png` through `captures/launcher/08-setup.png`.

## Files

| Path | Role |
|---|---|
| `src/config/mod.rs` | Schema types, defaults, TOML parse/save, validation, profiles, precedence, effective settings, option registry access, snapshot, `--set` |
| `src/config/error.rs` | `ConfigError` variants and messages |
| `src/config/paths.rs` | `ConfigEnv`, config path selection, portable path, atomic write, SHA-256 |
| `src/config/root.rs` | Game/data-root normalization, required/optional checks, install flavor, read-only `flags.dat`/`soul.opt` references |
| `src/config/registry.rs` | Typed option metadata registry (labels, help, hook, parity impact/affecting, default) |
| `src/config/snapshot.rs` | `SettingsSnapshot`, active parity-affecting derivation, parity badges |
| `src/launcher/mod.rs` | Profiles, recent roots, engine command, launch metadata, spawn without shell, `LauncherError` |
| `src/launcher/args.rs` | Shared CLI parser, `Tab`, usage text |
| `src/launcher/ui.rs` | GUI app, window title, screenshot runner, shared UI widgets |
| `src/launcher/ui_pages.rs` | Seven pages and the first-run wizard |
| `src/bin/opensoulbringer-launcher.rs` | Always-built headless binary entry point; GUI only with `launcher` feature |
| `tests/config.rs` | 16 schema/precedence/parity/save tests |
| `tests/config_root.rs` | 7 synthetic root/flavor/read-only tests + 1 ignored original-data test |
| `tests/launcher.rs` | 12 core tests (profiles, recents, commands, metadata, errors) |
| `tests/launcher_cli.rs` | 6 headless binary tests + 1 feature-gated screenshot usage test |
| `Cargo.toml` | Always: `serde`, `serde_json`, `toml 0.8`, `sha2`. Optional feature `launcher`: `eframe 0.38` (`default-features = false`, `glow`, `default_fonts`), `rfd 0.18` |

## Build and run

Headless builds and tests stay free of GUI dependencies:

```powershell
cargo build --bin opensoulbringer-launcher
cargo run --bin opensoulbringer-launcher -- --help
cargo run --bin opensoulbringer-launcher -- --print-command --config C:\path\to\config.toml
cargo run --bin opensoulbringer-launcher -- --validate-root E:\SteamLibrary\steamapps\common\Soulbringer
```

GUI build (first build compiles eframe/egui/glow/rfd, about one minute on this machine):

```powershell
cargo run --bin opensoulbringer-launcher --features launcher -- --config C:\path\to\config.toml
cargo run --bin opensoulbringer-launcher --features launcher -- --tab qol
```

Screenshot automation (captures the selected tab, or all tabs when `--tab` is omitted,
then exits with `--screenshot-exit`):

```powershell
cargo run --bin opensoulbringer-launcher --features launcher -- `
  --config C:\path\to\config.toml `
  --screenshot-dir captures\launcher --screenshot-exit
```

Without `--features launcher`, starting the binary without a headless flag prints a build
hint and exits 2. On this machine the feature build succeeded and the screenshot run exited
0 with all seven tab images saved.

## Config file

### Location and precedence

- Default: `%APPDATA%\OpenSoulbringer\config.toml`.
- Selection order: `--config <PATH>` > `OPENSOULBRINGER_CONFIG` > `--portable`
  (`<exe_dir>\config.toml`) > `%APPDATA%`.
- `--config` and `--portable` together are a usage/config error.
- An explicit `--config` or `OPENSOULBRINGER_CONFIG` path that does not exist is an error for
  both the engine and the launcher. A missing default or portable file uses defaults; the
  launcher creates it on the first save/launch/`--print-command` when needed.
- Missing `APPDATA` without an explicit path returns `MissingAppData` rather than writing to
  the current directory.
- Value precedence: defaults < base config < active profile overrides < environment
  (`SOULBRINGER_GAME_DIR` -> `data.root`, `OPENSOULBRINGER_ENGINE` -> engine executable) <
  CLI flags and `--set`. Typed flags beat `--set` for the same key.

### File format decisions

- Versioned TOML with `schema_version = 1`.
- **Unknown keys/sections are preserved**, not rejected. Every section and profile partial
  has a flattened `extra: BTreeMap<String, toml::Value>`; unknown top-level keys/tables live in
  `Config.extra`. A config from a newer build is not silently destroyed by a rewrite.
- A missing `schema_version` is treated as version 1, marked `needs_rewrite`, and reported as a
  warning. `LoadedConfig::save_migrated` copies the old file to `config.toml.v1.bak` before
  writing. `schema_version = 0` and non-integer versions are validation/parse errors. Versions
  above 1 are rejected with `UnsupportedSchemaVersion`; the GUI opens a read-only error view
  and does not overwrite the file. The migration chain is a loop ready for future versions.
- Writes are atomic: `<name>.tmp` in the same directory, flush/sync, then rename. A previous
  valid file is copied to `config.toml.bak` before replacement. An invalid existing file is
  never used as the backup source.
- Unknown keys inside profile sections are preserved too; unknown override keys are ignored
  during merge.

### Schema and defaults

```toml
schema_version = 1
profile = "default"            # active profile name

[data]
root = ""                      # game root or data folder; "" = unset
recent = []                    # normalized game roots, most recent first, max 8

[render]
backend = "auto"               # "auto" | "d3d12" | "vulkan"
output = "windowed"            # "windowed" | "headless"
width = 640                    # 1..=8192 (MAX_DIMENSION)
height = 480

[display]
mode = "windowed"              # "windowed" | "borderless" | "fullscreen"
width = 640                    # 1..=8192; window client size
height = 480
keep_aspect = false            # present-pass 4:3 letterbox
integer_scale = false          # pixel-perfect integer scale
sharp_bilinear = false         # sharp-bilinear filter
vsync = true
frame_limit = 0                # 0..=1000 fps; 0 keeps original uncapped pacing
window_persist = false

[audio]
master = 1.0                   # 0.0..=1.0
music = 0.75                   # shipped soul.opt reference 75
sfx = 1.0                      # shipped soul.opt reference 100
voice = 0.75                   # shipped soul.opt reference 75
mute_on_focus_loss = false

[save]
dir = ""                       # "" = original <game>\data\save + data\save.dat
atomic = true
backups = true
quicksave = false

[language]
current = "auto"               # auto follows data\lang.dat without writing it;
                               # english|dutch|french|german|italian|spanish

[qol]
key_rebinding = false
mouse_sensitivity = 1.0        # 0.1..=10.0
invert_x = false
invert_y = false
pointer_capture = false
dialogue_log = false
number_choices = false
subtitle_contrast = "original" # original | outline | backing
inventory_sort = "original"    # original | name | category
inventory_filter = false
item_tooltips = false

# Partial overrides; each section uses the same field names as the base section.
[profiles.speedrun]
[profiles.speedrun.render]
backend = "vulkan"
[profiles.speedrun.qol]
dialogue_log = true
```

Default decisions that differ from or refine the design sketch:

- **Renderer output defaults to `windowed` in config for normal play.** `RenderConfig::default()`
  remains `Headless` for renderer tests; `EffectiveSettings::to_render_config()` maps the
  config values (`BackendSetting::Auto` -> `BackendPreference::Auto`).
- **Audio defaults are 75/100/75 from `data\soul.opt`** mapped as music 0.75, SFX 1.0, voice
  0.75, master 1.0. The launcher does not read or write `soul.opt` unless the user clicks
  "Import from soul.opt"; the engine still gets SFX/MUSIC gates from `flags.dat`.
- **Save hardening defaults on** (`atomic = true`, `backups = true`) because it does not change
  native bytes or frame output (`qol-research.md`); `quicksave = false` stays opt-in.
- **Every `[qol]` option defaults to original behavior.** Display present-pass options live in
  `[display]` (one owner per key; the Graphics page and QoL page edit the same fields).
  `[qol]` holds input/UI/inventory options. Total 29 registry entries (render/display/audio/
  save/language/QoL) drive badges, help, and parity.
- **Profiles** are field-by-field partial overrides in the same file. `default` always exists
  even without a `[profiles.default]` table (a `default` table is allowed and overrides base).
  `recent` is never overridden by a profile. Profile names: 1-32 ASCII letters, digits, `_`,
  `-`. Unknown active profile is an error listing available names; deleting the active
  profile selects `default`.
- **Unknown keys preserved** instead of rejecting typos, as required for forward
  compatibility. Invalid typed values and ranges still fail with source/key context.

### Effective settings and API

- `Config::load_file(path) -> LoadedConfig` (missing file returns defaults with `exists=false`).
- `Config::resolve(&ResolveRequest) -> ResolvedConfig` (alias `Config::load_effective`):
  selects path, loads/migrates in memory, chooses active profile, applies profile, env, and
  CLI tiers, validates every tier, computes parity metadata and config SHA-256. `--parity`
  returns `ConfigError::ParityBlocked { active }` when any parity-affecting option is
  non-default.
- `ResolvedConfig` exposes `effective`, `base_config`, `config_path`, `config_exists`,
  `config_sha256`, `schema_version` info, `warnings`, `parity_affecting`, `parity_ok()`,
  `snapshot()`, `to_render_config()`, `to_audio_volumes()`, and `missing_data_root_message()`.
- `EffectiveSettings` exposes `validate_with_source`, `parity_affecting()`, `parity_ok()`,
  `to_render_config()`, `to_audio_volumes()`, `to_config()`.
- `Config::commit_effective_changes(profile, previous, edited)` writes UI edits back to base
  sections (default profile without a `profile.default` table) or the active profile's partial
  override, preserving unknown keys.
- `CliOverrides` has `config`, `portable`, `profile`, `data_root`, `backend`, `headless`,
  `windowed`, `width`, `height`, `save_dir`, `language`, `sets: Vec<(String, String)>`,
  `parity`. `apply_set` supports all scalar schema keys except `data.recent`.

### Parity metadata and snapshot

`parity_affecting` is derived from registry metadata, not stored in TOML. Active entries are
ordered as in the registry and formatted as `key=value`.

- Blocking when non-default: `render.width`, `render.height`, `display.keep_aspect`,
  `display.integer_scale`, `display.sharp_bilinear`, `display.vsync`, `display.frame_limit`,
  `qol.key_rebinding`, `qol.mouse_sensitivity`, `qol.invert_x`, `qol.invert_y`, `qol.dialogue_log`,
  `qol.number_choices`, `qol.subtitle_contrast`, `qol.inventory_sort`,
  `qol.inventory_filter`, `qol.item_tooltips`, `language.current`.
- Non-blocking: `render.backend`, `render.output`, `display.mode`, `display.width`,
  `display.height`, `display.window_persist`, `qol.pointer_capture`,
  `audio.mute_on_focus_loss`, `save.atomic`, `save.backups`, `save.quicksave`.

Default config produces an empty list. `SettingsSnapshot` JSON shape:

```json
{
  "schema_version": 1,
  "profile": "default",
  "config_path": "C:\\Users\\...\\OpenSoulbringer\\config.toml",
  "config_sha256": "<hex>",
  "effective": { "schema_version": 1, "profile": "default", "data": {}, "render": {}, "display": {}, "audio": {}, "save": {}, "language": {}, "qol": {} },
  "parity_affecting": []
}
```

`effective` serializes the full resolved sections. Launch metadata writes
`launch-metadata.json` beside the active config with `snapshot`, `command`, `data_root`, and
`profile`.

## Data-root validation

- `normalize_root(input) -> ResolvedRoot { input, game_root, data_dir }` accepts:
  - a game root containing a `data` child directory (case-insensitive), including partial
    layouts so validation can report missing required items;
  - a folder named `data` containing `nwobj.dat`, `maps.dat`, or `script/` (parent is game
    root);
  - a folder holding `nwobj.dat` at top level (parent is game root).
- Existing directories with none of these shapes, files, and missing paths return
  `RootError`; `validate_root` converts them into a blocking report with `error`, never a panic.
- Required checks (blocking): `data\nwobj.dat` (non-empty, parsed with `data::nwobj`),
  `data\maps.dat` (parsed with `world::MapsTable::parse_bytes`), `data\script\*.s` (directory
  with at least one `.s`; zero-byte scripts are valid), `levels\` (at least one child
  directory).
- Optional checks (never block; zero-byte files are `Ok`): `flags.dat` (parsed to gate
  values), `data\lang.dat`, `data\lang\`, `data\soul.opt` (reference volumes), `data\save.dat`,
  `data\save\` (slot list), `data\intro.bik`, `data\wavs\`.
- Install flavor is informational: file markers outrank path markers. GOG markers include
  `goggame-*` entries and the GOG-patched pair `patch.dll` + `SoulbringeVCnoeax.exe`; Steam
  markers are `steam_api.dll`, `steam_api64.dll`, `steam_appid.txt`, or a path under
  `steamapps\common`. Conflicting GOG and Steam file markers produce `Unknown`; a valid layout
  with no markers is `Retail`. Evidence lines are retained (for example the Steam path plus
  the GOG-patched precedence note on this machine).
- `read_flags_reference` and `read_soul_opt_reference` are read-only helpers used by the Audio
  page. Validation and reference reads never write to the data root; a test snapshots file
  bytes and modification times before and after validation.

## Launcher core

- Recent roots: `add_recent_root` validates, normalizes to the game root, deduplicates
  case-insensitively, inserts at index 0, caps at 8; invalid roots are rejected before
  insertion. `remove_recent_root`, `validate_recent_root`, and `set_data_root` are provided.
  Existing recent entries that later fail validation are still shown with an error badge.
- Profiles: `profile_names`, `create_profile`, `duplicate_profile`, `delete_profile`,
  `select_profile`, `reset_config` (preserves `recent` unless requested to clear).
- Engine command: `build_engine_command` returns `EngineCommand { program, args, cwd }` with
  exact argument array `--config <abs config> --data-root <normalized game root> --profile
  <active profile>` and `cwd = game root`. The engine executable defaults to
  `<exe_dir>\opensoulbringer.exe`; override with `--engine <PATH>` or
  `OPENSOULBRINGER_ENGINE` (CLI wins).
- `prepare_launch(request, engine_override, write_config_if_missing)` resolves settings,
  validates the root, optionally writes a missing default/portable config or migrates the
  active config (with backup), and returns `LaunchPlan { resolved, command, report,
  metadata_path }`. `write_metadata()` writes `LaunchMetadata`; `spawn()` writes metadata then
  uses `std::process::Command` with an argument array (no shell) and reports OS spawn errors
  as `LauncherError::Spawn`. `spawn_command` is also public for direct use.

## Launcher binary

Always built as `opensoulbringer-launcher`.

Headless flags:

- `--print-command [--config ...] [--portable] [--profile ...] [--data-root ...] [--engine ...]
  [--set key=value]... [--backend ...] [--headless|--windowed] [--width N] [--height N]
  [--save-dir DIR] [--language LANG] [--parity]` — resolves settings, validates root, prints
  pretty JSON `{program, args, cwd}`, exit 0. Errors exit 2 with blocking checks on stderr.
  Engine override flags are applied for resolution, included in the snapshot logic, and
  forwarded in canonical form after the base `--config/--data-root/--profile` arguments so the
  engine can apply the same overrides. Missing default/portable config is created before the
  command is printed.
- `--validate-root <DIR>` — prints the validation report JSON and exits 0 when valid or 1 when
  blocking/unresolved. Cannot be combined with `--print-command`.
- `--help`/`-h`, `--version`/`-V`.

GUI flags (need `--features launcher`):

- `--tab <play|data|graphics|audio|qol|advanced|about>` opens directly on that tab (aliases
  `datafiles`, `data-files`, `files` accepted).
- `--screenshot-dir <DIR>` captures the selected tab, or all seven tabs when `--tab` is absent,
  as `NN-<slug>.png` (`01-play.png`, `02-data.png`, ...), then stays open unless
  `--screenshot-exit` is passed. `--screenshot-exit` without `--screenshot-dir` is a usage
  error (exit 2).
- The window title is `OpenSoulbringer Launcher — <current tab>` (`Setup` during the wizard)
  and is updated on every tab change, so external capture tools can identify the page.
- Without a headless flag and without the feature, the binary prints the build hint and exits
  2.

## GUI pages and behavior

The GUI uses eframe 0.38 (`glow` backend) and rfd 0.18 for native folder picking. It is a thin
layer over `config` and `launcher`:

- **Left navigation:** fixed 216 px sidebar with the brand/version, seven tabs, config
  source, parity status, schema version, and read-only note. The width keeps every label
  and value on one line.
- **Status bar:** active profile, save state/errors, install flavor + game root, parity gate
  summary.
- **Play:** profile selector, validation-ready card with flavor/root/evidence, Launch and
  Quit buttons (Launch disabled while invalid or read-only), command preview from the same
  builder as `--print-command`, diagnostics (config path/source/existence/schema, launch
  metadata path, engine path, parity list, warnings). Launch saves config, prepares the plan,
  writes metadata, spawns the engine without a shell, and shows the PID or spawn error.
- **Data Files:** root text field, Browse, Apply, Rescan; recent roots with validation badges,
  Use/Remove; candidate validation card for invalid picks that are not saved; full validation
  table with required/optional states, paths on hover, flavor evidence.
- **Graphics:** backend, output mode, output width/height with bounds and presets, display
  window mode/size, keep-aspect, integer scale, sharp-bilinear, VSync, frame limit, window
  persist, parity badges, section reset.
- **Audio:** Master/Music/SFX/Voice sliders (percent labels, stored 0-1), mute on focus loss,
  read-only `flags.dat` gates and `soul.opt` reference, explicit "Import from soul.opt" button.
- **QoL:** presentation toggles (also on Graphics), input/camera options, dialogue/UI options
  with labels, descriptions, defaults on hover, parity badges, and reset to defaults.
- **Advanced:** config path/mode/schema, Open config folder, profile selector/create/
  duplicate/delete (default protected), save directory (Apply/Clear/Browse), atomic/backups/
  quicksave, language selector, reset all with inline confirmation and optional clearing of
  recents, environment/CLI hints.
- **About:** versions, stack/feature note, data policy, parity policy, screenshot/automation
  commands, project info.
- **First-run wizard:** four steps (Welcome, Select folder with Browse/recents, Validation
  with Back/Rescan/Next, Finish) shown when the config is missing, the root is empty, or the
  saved root fails validation. Finish saves root + recent + default profile and opens Play.
  Cancel before Finish writes nothing.
- **Save on change:** edits are diffed against the previous effective snapshot; valid changes
  write the config atomically (with `.bak`), update validation, and show "Saved". Invalid
  values are rejected and reverted with an error. Read-only/future-version configs show a
  fatal view and never write.
- **Read-only install:** no code writes under the data root. `flags.dat`, `soul.opt`,
  `lang.dat`, and saves are only read.

## Screenshot automation

The GUI uses `egui::Context::request_screenshot` (`ViewportCommand::Screenshot` +
`ScreenshotCallback`) with the glow backend framebuffer on Windows; no extra image crate is
needed because the existing `png` dependency writes the RGBA `ColorImage` (`resolution()` +
`as_raw()`) directly. Each selected tab moves to the next after the image callback completes
and an 8-frame settle wait; with `--screenshot-exit` the viewport closes after the last
capture. Failures are printed to stderr and do not panic. The screenshot run also prints
`launcher: captured <path>` lines to stderr.

Generated sample images (gitignored under `captures/` like other capture artifacts):

- `captures/launcher/01-play.png`
- `captures/launcher/02-data.png` (real install validation: 611 placed objects / 58 map entries /
  69 scripts / 58 levels; GOG-patched evidence in a Steam library path)
- `captures/launcher/03-graphics.png`
- `captures/launcher/04-audio.png`
- `captures/launcher/05-qol.png`
- `captures/launcher/06-advanced.png`
- `captures/launcher/07-about.png`
- `captures/launcher/08-setup.png` (first-run wizard captured with an empty isolated APPDATA
  and no config file)

The sample run used the temp config
`C:\Users\Lemis\AppData\Local\Temp\opencode\launcher-demo\config.toml` with
`[data] root = 'E:\SteamLibrary\steamapps\common\Soulbringer'` and `--engine` set to
`E:\Code\OpenSoulbringer\target\debug\opensoulbringer.exe`. Validation and reference reads
only. The install was not modified.

Latest screenshot regeneration (2026-12-17, after the 216 px sidebar change):

```powershell
cargo build --bin opensoulbringer-launcher --features launcher
$env:SOULBRINGER_GAME_DIR = 'E:\SteamLibrary\steamapps\common\Soulbringer'
target\debug\opensoulbringer-launcher.exe `
  --config C:\Users\Lemis\AppData\Local\Temp\opencode\launcher-demo\config.toml `
  --engine E:\Code\OpenSoulbringer\target\debug\opensoulbringer.exe `
  --screenshot-dir captures\launcher --screenshot-exit
# Setup wizard: temporary APPDATA with no config, --tab play, then copy 01-play.png
target\debug\opensoulbringer-launcher.exe `
  --tab play --screenshot-dir <temp>\wizard\shots --screenshot-exit
Copy-Item <temp>\wizard\shots\01-play.png captures\launcher\08-setup.png
```

The seven-tab run exited 0 and printed `launcher: captured ...` for `01-play.png` through
`07-about.png`. The wizard run exited 0 and wrote the same 94264-byte setup image. All
eight PNGs are 1140x820. The sidebar now shows `Config` / `cli` and `Original files are
read-only.` on single lines. A one-tab run can be done with
`--tab graphics --screenshot-dir ... --screenshot-exit` (produces `01-graphics.png`).

## Tests and verification

Executed on this machine (Windows, MSVC, cargo 1.100.0, rustc 1.100.0):

| Command | Result |
|---|---|
| `rustfmt --edition 2024` on all new/changed Rust files | clean |
| `cargo test --features launcher --test config --test config_root --test launcher --test launcher_cli` (isolated target dir to avoid other agents' build locks) | 16 + 8 (7 pass, 1 ignored) + 12 + 6 passed; 0 failed |
| `cargo test --test config --test config_root --test launcher --test launcher_cli` (default features, isolated target dir) | 16 + 7 (+1 ignored) + 12 + 6 (+1 feature-gated absent) passed; 0 failed |
| `cargo test --test config_root -- --ignored --nocapture` with `SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer` | passed: root valid, maps.dat resolves `eriv` and `tpalace`, `nwobj.dat` has `tpalace` placements |
| `cargo build --bin opensoulbringer-launcher --features launcher` (isolated target dir) | succeeded, no warnings |
| GUI screenshot run `--config <temp> --engine <target\debug\opensoulbringer.exe> --screenshot-dir captures\launcher --screenshot-exit` | exit 0; all 7 tab PNGs 1140x820; setup PNG captured separately |
| `rustfmt --edition 2024 --check src/launcher/ui.rs` (2026-12-17 sidebar change) | clean |
| `cargo test --test launcher --test launcher_cli` (2026-12-17 sidebar change) | 12 + 6 passed; 0 failed |
| `cargo test --features launcher --test launcher --test launcher_cli` (2026-12-17 sidebar change) | 12 + 6 passed; 0 failed |
| Launcher `--print-command` to engine `play` headless acceptance (2026-12-17) | see "Engine CLI integration" below; exit 0 |
| Full `cargo test` default features (isolated target dir to avoid shared build locks) | all targets passed, 0 failed; only data-dependent `#[ignore]` tests skipped (including the 1 ignored original-data root test); doctest passed |

Test coverage by area:

- `tests/config.rs`: defaults; TOML round trip preserving unknown top-level keys/sections and
  profile keys; missing schema version rewrite with `.v1.bak`; future/zero/non-int schema
  rejection without file modification; config path precedence/conflict/missing APPDATA;
  explicit missing vs default missing; precedence matrix (base < profile < env < CLI, typed
  flag beats `--set`, `--set` beats profile); unknown/invalid profile names; partial profile
  inheritance; every parity-affecting key blocks and metadata matches; non-blocking keys;
  `--parity` guard; `--set` validation/errors and headless/windowed conflict; validation
  errors name source/key; atomic saves with `.bak`; commit to base vs profile; snapshot
  JSON/hash/parity/round-trip.
- `tests/config_root.rs`: valid game/data folder normalization; case-variant names; every
  required missing/invalid case (empty/malformed nwobj, maps, scripts, levels), zero-byte
  `.s`; bad shapes no panic; no file/mtime modification; GOG/Steam/Retail/conflict/
  GOG-patched-over-Steam-path flavors; optional checks and read-only `flags.dat`/`soul.opt`
  reference reads; ignored original-data test.
- `tests/launcher.rs`: recents dedupe/cap/remove/validation; profile create/duplicate/delete/
  select and default protection; reset preserving recents; set_data_root; exact command
  program/args/cwd/JSON round trip/spaces; engine resolution precedence; prepare/write
  metadata snapshot; no-root/invalid-root errors; missing default config creation vs explicit
  missing error; spawn error without shell; metadata written before failed spawn.
- `tests/launcher_cli.rs`: help/version; print-command JSON with spaces/profile; forwarding
  `--set`/typed flags and parity rejection; error exit codes for explicit missing config,
  no root, invalid root, `--config`+`--portable`, unknown arg/tab; validate-root JSON/exit
  0/1; combined headless conflict; no-feature build hint; feature-gated screenshot flag usage
  error.

## Engine CLI integration (verified against Phase 5.1)

Phase 5.1 (commit `f239e21`) added `src/app/cli.rs`. The engine now parses
`opensoulbringer [play] ...`. The launcher command
`--config <abs config> --data-root <game root> --profile <profile>` and the forwarded override
flags use the same spellings as the engine parser. No launcher-side flag mismatch was found.
No engine-side change was required.

Verification commands (PowerShell, 2026-12-17, working directory `E:\Code\OpenSoulbringer`):

```powershell
$env:SOULBRINGER_GAME_DIR = 'E:\SteamLibrary\steamapps\common\Soulbringer'
$verify = Join-Path $env:TEMP 'opencode\launcher-verify'
# config.toml contains schema_version = 1 and [data] root = 'E:\SteamLibrary\steamapps\common\Soulbringer'
target\debug\opensoulbringer-launcher.exe --print-command `
  --config $verify\config.toml --engine target\debug\opensoulbringer.exe
# Printed args: --config <config> --data-root <game root> --profile default
target\debug\opensoulbringer.exe --config $verify\config.toml `
  --data-root E:\SteamLibrary\steamapps\common\Soulbringer --profile default `
  --headless --auto-quit-after-ticks 2 --save-dir $verify\save
target\debug\opensoulbringer-launcher.exe --print-command --config $verify\config.toml `
  --engine target\debug\opensoulbringer.exe --set qol.dialogue_log=false `
  --width 800 --height 600 --backend auto --language english --save-dir $verify\save-overrides
# Engine run with the printed args plus --headless --auto-quit-after-ticks 2
target\debug\opensoulbringer-launcher.exe --print-command --config $verify\config.toml `
  --engine target\debug\opensoulbringer.exe --parity
# Engine run with the printed args plus --headless --auto-quit-after-ticks 2 --save-dir $verify\save-parity
target\debug\opensoulbringer-launcher.exe --validate-root E:\SteamLibrary\steamapps\common\Soulbringer
```

Results:

- Plain launch command: launcher exit 0. Engine exit 0 and printed
  `play(headless): map=eriv ticks=2 slot=-1 saved=...\save\save\save-1`. It wrote
  `s_main.sav`, `s_script.sav`, and `s_ai.sav` under the temporary save directory.
- Override launch command: launcher exit 0. Engine accepted `--set`, `--backend`, `--width`,
  `--height`, `--save-dir`, and `--language`, then exited 0.
- `--parity` launch command: launcher exit 0. Engine accepted `--parity` with the clean
  config and exited 0.
- `--validate-root`: exit 0, `blocking = false`, `flavor = "gog"`, and
  `resolved.game_root = E:\SteamLibrary\steamapps\common\Soulbringer`.
- No file under the original game folder changed. A recursive `LastWriteTime` check on
  `E:\SteamLibrary\steamapps\common\Soulbringer` found no files modified in the previous
  20 minutes.

Remaining engine-side gaps (from `docs/notes/game-loop-implementation.md`):

- `[qol]` options (`dialogue_log`, `key_rebinding`, `mouse_sensitivity`, `invert_x`,
  `invert_y`, `pointer_capture`, `subtitle_contrast`, `inventory_sort`, `inventory_filter`,
  `item_tooltips`) are parsed, validated, persisted, and `--parity` guarded, but their
  engine hooks are not implemented. `qol.number_choices` is read by the windowed overlay
  only.
- Present-pass display options (`keep_aspect`, `integer_scale`, `sharp_bilinear`,
  `window_persist`) have no presenter hook yet.
- `[save] atomic` and `[save] backups` are parsed and validated, but engine save writes do
  not honor them yet.
- The engine writes saves under `<data-root>\data\save` when `[save] dir` is empty. The
  verification runs passed `--save-dir` (or a config save directory) in `%TEMP%`. The
  launcher GUI Launch passes no `--save-dir` by default, so set `[save] dir` to a writable
  non-install directory before a real GUI launch.
- The Phase 6 parity work (real menu/UI layout, oblique world renderer, audio device, save
  hardening) remains open. See `game-loop-implementation.md`.

Other intentional gaps:

- Migration chain has only the missing-version -> v1 path because current schema is 1;
  future schema bumps must add `migrate_table` arms.
- `[qol]` keys are modeled and persisted with metadata/descriptions. Their engine hooks
  (input layer, dialogue overlay, inventory views, present shader, window persistence) are
  not implemented yet. The UI only edits configuration, not game state.
- `--screenshot-dir` captures tabs; the first-run wizard is captured only as the single
  current wizard view (when the config is invalid/missing) and does not auto-advance wizard
  steps.
- `--set data.root` does not unescape TOML escapes in quoted paths; prefer `--data-root` or
  unquoted paths.
- The launcher GUI Launch spawns the engine and reports its PID, but it does not monitor the
  engine process or capture its output. No original install files were modified or tested
  in the game.
