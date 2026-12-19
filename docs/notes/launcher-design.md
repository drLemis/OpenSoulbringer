# OpenSoulbringer Launcher and Engine Settings Design

Status: design note for issue #37, sub-issue of #33. No code was changed. The original game was not launched. No launcher setting or original file was tested.

Scope: choose the launcher form, define the shared settings schema, define data-root validation, define engine CLI integration, and divide implementation into phases. This note builds on the current Phase 3 renderer, Phase 4 session, Phase 5.1 text layer, Phase 5.3 audio work, and the QoL policy in `docs/notes/qol-research.md`.

## 1. Summary and recommendations

| Topic | Recommendation |
|---|---|
| Launcher form | Second binary `opensoulbringer-launcher` in the same package. Not a subcommand. The UI shell is behind an optional `launcher` Cargo feature. Headless launcher code builds always. |
| UI stack | `eframe`/`egui` in the `launcher` feature. Use its `glow` backend by default to avoid a version clash with `wgpu 31.0.1`. Add `rfd` for a native folder picker. |
| Shared settings module | New library module `opensoulbringer::config` with no UI or GPU dependencies. Both binaries use it. |
| Config file | Versioned TOML at `%APPDATA%\OpenSoulbringer\config.toml`. Explicit `--config <PATH>` or `--portable` (`<exe_dir>\config.toml`) overrides the path. |
| Precedence | Built-in defaults < base config < active profile overrides < environment < CLI. Config path selection: `--config` > `OPENSOULBRINGER_CONFIG` > `--portable` > `%APPDATA%`. |
| Data root | Accept a game root or its `data` folder. Normalize to the game root. Validate required files, report optional files, and detect install flavor. Flavor never gates launch. |
| Engine launch | Launcher builds `opensoulbringer --config <path> --data-root <root> --profile <name>` with `std::process::Command`, not a shell. |
| QoL and parity | All QoL keys live in `[qol]` and default to original behavior. Option metadata stores a derived parity flag. A parity capture fails when an enabled option is parity-affecting. |
| Original install | Read-only. The launcher writes only to the config directory or an explicit portable path. |

## 2. OpenMW launcher research

OpenMW is the closest reference for this issue. Its launcher is a Qt program (`apps/launcher/maindialog.cpp`) that edits `openmw.cfg`, `settings.cfg`, and `launcher.cfg` under the user config directory. The engine reads the same files. OpenMW also supports extra config directories through `--config`, and portable installs that place config and user data in a chosen folder (OpenMW "Paths" documentation).

Useful OpenMW patterns:

- **Launcher and engine share config files.** The launcher writes; the engine reads and applies the same options. The launcher does not pass one flag per setting.
- **Explicit pages.** OpenMW exposes Play, Data Files, Settings (sub-tabs such as Video, Audio, Gameplay), Import, and About. Our tabs map to the same user tasks.
- **First-run setup.** When game data is absent, OpenMW offers an installation wizard or prompts the user to select data. A bad path gives an error before launch, not after startup.
- **Browse plus validation.** The user selects a folder. The launcher checks that data is present and shows what is missing.
- **Recent folders and persistent launcher state.** The launcher remembers window state and recent choices.
- **Profiles via override sets.** OpenMW stores content-list profiles in `launcher.cfg` and supports per-profile config directories. We need a smaller version: named partial overrides in one TOML file.
- **Portable mode is opt-in.** Default files stay in the user config directory.

OpenMW patterns that do not fit:

- **Content lists, plugin load order, master validation, and BSA archives.** Soulbringer has no plugin files or load-order system. Its data layout is fixed: `data/` and `levels/`. "Data Files" becomes a data-root validation page.
- **Import wizard for `Morrowind.ini` and registry detection.** Out of scope. We do not copy or change a retail install.
- **Multi-file config merge stack with `--replace` list semantics.** Overkill. One TOML file with partial profiles and CLI overrides is sufficient.
- **Installer/downloader and automatic game-file fixes.** Out of scope. The user supplies the original install.
- **OpenMW graphics features** (shaders, post-processing, distant terrain) and **Qt**. We have our own `wgpu` renderer and need a small settings UI.
- **Many default config directories** (local, global, user, XDG, Flatpak). Target Windows first. `%APPDATA%` plus explicit `--config` and `--portable` covers this issue.

References: OpenMW paths documentation (`https://openmw.readthedocs.io/en/stable/reference/modding/paths.html`), launcher sources (`https://github.com/OpenMW/openmw/blob/master/apps/launcher/maindialog.cpp`, `https://github.com/OpenMW/openmw/blob/master/components/config/launchersettings.hpp`), and OpenMW launcher comparison notes (`https://openmw.readthedocs.io/en/stable/reference/modding/differences.html`).

## 3. Binary, module, and UI architecture

### 3.1 Separate binary vs subcommand

Use a separate binary named `opensoulbringer-launcher`.

| Reason | Detail |
|---|---|
| Process isolation | The launcher can spawn and watch `opensoulbringer.exe`. A launcher error cannot corrupt a running game. |
| Optional UI | The UI stack is behind `--features launcher`. `cargo build` and `cargo test` stay fast, as required by `docs/notes/build-speed.md`. |
| Shared code | Both binaries depend on the same library module for schema, validation, and command construction. No duplicated settings code. |
| Headless tests | The launcher binary has headless modes (`--print-command`, `--validate-root`). Tests never start `eframe`. |
| No arg clash | A subcommand would make `opensoulbringer launcher` fight with `inspect` and with future replay/capture modes. |

Do not use a workspace split in this issue. Keep the existing single package and add a second binary target.

Proposed layout:

| Path | Responsibility | Built when |
|---|---|---|
| `src/config/mod.rs` | Schema types, defaults, parse/validate, migration, config path resolution, precedence resolver, option registry | Always |
| `src/config/paths.rs` | Config directory lookup (`%APPDATA%`), portable path, atomic save, backup | Always |
| `src/config/root.rs` | Game-root/data-dir normalization, validation report, install flavor, recent roots | Always |
| `src/config/snapshot.rs` | Settings snapshot and parity-affecting list | Always |
| `src/launcher/mod.rs` | Headless launcher core: profiles, engine command construction, launch metadata | Always |
| `src/bin/opensoulbringer-launcher/main.rs` | CLI parsing, headless modes, UI launch | Always (small) |
| `src/bin/opensoulbringer-launcher/ui.rs` | `eframe` pages and widgets | `--features launcher` only |

Cargo additions:

- Always: `serde` with `derive`, `toml`, `serde_json` (for metadata). These are small relative to `wgpu`.
- Feature `launcher`: `eframe` (default `glow` renderer), `rfd`.
- `[[bin]] name = "opensoulbringer-launcher"` has no `required-features`. Without the feature, it still supports `--print-command` and `--validate-root`. A plain UI start prints a clear message and exits 2.

### 3.2 UI technology

Options considered:

| Option | Pro | Con | Verdict |
|---|---|---|---|
| `eframe`/`egui` (default `glow`) | Immediate mode fits live validation and save-on-change. Pure Rust. Native file dialog through `rfd`. Small UI code. | Extra compile time behind a feature. | **Recommended.** |
| `eframe` with `wgpu` backend | Reuses the `wgpu` stack. | `eframe` may pin a different `wgpu` version than `31.0.1`. Risk of duplicate or downgraded GPU stack. | Avoid until versions match. |
| `winit` + `wgpu` + own widgets with `text` module | No new UI crate. Reuses renderer. | The `text` module is a 640x480 game bitmap-font layer. Text fields, scrolling, DPI scaling, focus, and accessibility would be new work. | Not recommended for an optional launcher. |
| Native Win32 dialogs | Small Windows dependency. | Platform-specific, poor fit for tabs and live validation, extra unsafe code. | Not recommended. |
| Web UI or Tauri | Flexible layout. | Extra runtime, local server or webview dependency, larger security surface. | Not recommended. |

Keep the game `text` module out of the launcher. The launcher is a host tool. It must not load game fonts, glyph pages, or the 640x480 canvas.

### 3.3 Headless seam

The UI calls the same core functions as the headless modes:

```text
ui.rs ──> config::Config (load/save/validate/apply)
      ──> config::root::validate_root
      ──> launcher::build_engine_command
```

Tests call `config` and `launcher` directly, or run the launcher binary with `--print-command`. No test starts `eframe` or opens a window.

## 4. Settings schema

### 4.1 File locations and portable mode

| Mode | Path |
|---|---|
| Default | `%APPDATA%\OpenSoulbringer\config.toml` (Roaming AppData) |
| Explicit | `--config <PATH>` on either binary, or `OPENSOULBRINGER_CONFIG` |
| Portable | `--portable` selects `<exe_dir>\config.toml`. Explicitly opt-in. Never auto-detected. |
| Backups | `config.toml.bak` beside the active config (last valid file), plus `config.toml.v<N>.bak` before migration |
| Launch metadata | `%APPDATA%\OpenSoulbringer\launch-metadata.json` (or beside the portable config) |

Rules:

- `--config` and `--portable` are mutually exclusive. Reject both with exit code 2.
- An explicit `--config` that does not exist is an error for the engine and the launcher. A missing default config means "use defaults".
- If `APPDATA` is missing, return a clear error instead of writing to the current directory.
- The launcher writes the config. The engine never writes or migrates it during normal play. This avoids races and keeps read-only installs safe.
- Writes are atomic: write `config.toml.tmp` in the same directory, flush, then rename over `config.toml`. Keep a `.bak` copy first when the old file is valid.

### 4.2 Proposed TOML schema (version 1)

```toml
schema_version = 1
profile = "default"

[data]
root = ""                  # game root, absolute, "" = not configured
recent = []                # root paths, most recent first, max 8

[render]
backend = "auto"           # "auto" | "d3d12" | "vulkan"
output = "windowed"        # "headless" | "windowed"
width = 640                # 1..=8192
height = 480               # 1..=8192

[display]
mode = "windowed"          # "windowed" | "borderless" | "fullscreen"

[audio]
master = 1.0               # 0.0..=1.0
music = 1.0
sfx = 1.0
voice = 1.0

[save]
dir = ""                   # "" = original <game>\data\save and data\save.dat

[language]
current = "auto"           # "auto" reads data\lang.dat; else english|dutch|french|german|italian|spanish

[qol]
window_scale = "stretch"   # "stretch" | "integer"
present_aspect = "stretch" # "stretch" | "preserve"
present_filter = "linear"  # "linear" | "nearest" | "sharp_bilinear"
vsync = true
uncapped_present = false
window_persist = false
mute_on_focus_loss = false
dialogue_log = false
number_choices = false
inventory_sort = "original" # "original" | "name" | "category"

# Optional profile overrides. Each table has the same shape as the sections above.
[profiles.speedrun.render]
backend = "vulkan"

[profiles.speedrun.qol]
dialogue_log = true
```

### 4.3 Key mapping to existing types

| Section key | Type and default | Existing type or hook |
|---|---|---|
| `schema_version` | `u32`, `1` | New. Reject values above the current version. |
| `profile` | `String`, `"default"` | New. Selected profile name. |
| `data.root` | `PathBuf`, `""` | Feeds `SessionConfig::data_root` (`src/session/config.rs`, Phase 5 work in progress). |
| `data.recent` | `Vec<PathBuf>`, `[]` | Launcher UI list. Order is recency. |
| `render.backend` | `"auto"\|"d3d12"\|"vulkan"\|"metal"`, `"auto"` | `BackendPreference::{Auto,D3D12,Vulkan,Metal}` in `src/renderer/config.rs`. |
| `render.output` | `"headless"\|"windowed"`, `"windowed"` | `OutputMode::{Headless,Windowed}`. Config default is `windowed` for play; `RenderConfig::default()` stays `Headless` for tests. |
| `render.width`, `height` | `u32`, `640`, `480` | `RenderConfig::{width,height}`. Validate 1..=`MAX_DIMENSION` (8192) through the same rules as `RenderConfig::validate`. |
| `display.mode` | `"windowed"\|"borderless"\|"fullscreen"`, `"windowed"` | Maps to winit window mode in `src/renderer/windowed.rs`. Never exclusive by default. |
| `audio.master/music/sfx/voice` | `f32`, `1.0`, range `0.0..=1.0` | `AudioVolumes { master, music, sfx, voice }` in `src/audio/events.rs`, sanitized with `AudioVolumes::sanitized`. |
| `save.dir` | `PathBuf`, `""` | New override for `src/save/paths.rs`. Empty keeps `resolve_data_dir` + `save.dat` + `save\save<slot>`. |
| `language.current` | enum or `"auto"`, `"auto"` | `data::lang` selector and `Localizer` (`src/text/localize.rs`); `AudioEngineConfig::voice_language` in `src/audio/engine.rs`. `"auto"` follows `data\lang.dat` without writing it. |
| `[qol]` keys | See 4.4 | Option registry in `src/config`. |

Audio gates: the engine keeps reading `flags.dat` through `FlagsFile`/`load_flags` (`src/audio/flags.rs`) and `AudioEngineConfig::from_flags`. The launcher shows the current `SFX`, `MUSIC`, and `FRONTEND` gates as read-only data. It never writes `flags.dat` or `data\soul.opt`.

Audio defaults: schema defaults are unity gain to match `AudioVolumes::default()`. On first run the Audio page may show `data\soul.opt` values as read-only reference and offer an explicit "Import from soul.opt" button. It must not import silently.

### 4.4 `[qol]` option registry and parity flag

Each QoL option has one registry entry:

```text
key, type, default, section, label, help,
implementation_hook, parity_impact (None/Low/Medium/High),
parity_affecting (bool)
```

`parity_affecting = true` means a non-default value blocks parity captures. The flag is metadata, not a user-editable TOML field. A config cannot claim to be parity-safe. The resolver computes the effective option set, then lists every option whose value differs from its default and whose `parity_affecting` is true.

First-batch keys (from `docs/notes/qol-research.md`):

| Key | Type | Default | Hook | Impact | Blocks parity capture when non-default |
|---|---|---|---|---|---|
| `window_scale` | `stretch`\|`integer` | `stretch` | `WindowPresenter` in `src/renderer/windowed.rs` | Low | Yes |
| `present_aspect` | `stretch`\|`preserve` | `stretch` | `WindowPresenter` | Low | Yes |
| `present_filter` | `linear`\|`nearest`\|`sharp_bilinear` | `linear` | `WindowPresenter` | Low | Yes |
| `vsync` | bool | `true` | Main loop present mode (`PresentMode::Fifo`) | Medium | Yes |
| `uncapped_present` | bool | `false` | Main loop | High | Yes |
| `window_persist` | bool | `false` | winit window position and size | Low | No |
| `mute_on_focus_loss` | bool | `false` | winit focus + audio bus mute | None | No |
| `dialogue_log` | bool | `false` | `DialogueView` overlay | Low-Medium | Yes |
| `number_choices` | bool | `false` | Dialogue choice rendering | Low | Yes |
| `inventory_sort` | `original`\|`name`\|`category` | `original` | View-only over `InventorySnapshot` | Low | Yes |

Notes:

- `window_persist` and `mute_on_focus_loss` do not block the 2% frame gate. They do not change rendered frames or simulation.
- Headless `Renderer::end_frame` must not read present-pass QoL options. The guard is stricter than the headless path: present options block parity captures even though headless frames bypass them.
- Later options (`resolution modes`, `gamma`, `widescreen`, `font scale`, other UI items) enter the same registry when their hook lands. Do not expose a key in the UI before its hook exists.
- Adding a new key with a default is compatible for readers of old configs. Bump `schema_version` for removed keys, renamed keys, or changed meaning.

### 4.5 Profiles

- `profile` names the active profile. `--profile <NAME>` overrides it.
- `default` always exists. An absent `[profiles.default]` table means no overrides.
- Profile names: 1-32 characters, ASCII letters, digits, `_`, and `-`.
- A profile table contains optional partial sections with the same field names as the top-level sections. Merge is field by field. An absent field inherits the base config.
- Arrays such as `data.recent` stay in the base config. Do not override `recent` per profile.
- An unknown active profile is an error with the list of available names.
- Deleting the active profile switches to `default` first.
- The resolved snapshot records `profile` and the effective values, not the raw TOML.

### 4.6 Versioning and migration

- Missing `schema_version`: treat as version 1 and mark the file for a rewrite with the field added. Warn in the launcher.
- `schema_version == 1`: read normally.
- `schema_version > 1`: reject with a clear error ("config written by a newer OpenSoulbringer"). Engine exits 2. Launcher shows read-only error and does not overwrite the file.
- Older schema migration runs as a chain `vN -> vN+1` over a parsed TOML value. Before rewriting, save `config.toml.vN.bak`. Apply migrations in memory, validate, then write atomically. The engine does not migrate; it reports "run the launcher to migrate this config" when it sees an older version.
- Unknown fields: reject by default with the key name and TOML location. This catches typos. Keep this as a confirmation item in section 12.

### 4.7 Precedence

Value precedence, lowest to highest:

1. Built-in defaults (table in 4.3 and 4.4).
2. Base config file sections.
3. `[profiles.<active>]` partial overrides.
4. Environment:
   - `SOULBRINGER_GAME_DIR` -> `data.root` (existing convention in `src/inspect.rs` and tests).
   - `OPENSOULBRINGER_CONFIG` -> config file path (not a setting value).
5. CLI:
   - Explicit typed flags (for example `--data-root`, `--backend`, `--headless`, `--width`, `--height`, `--save-dir`, `--language`, `--capture`, `--parity`).
   - `--set <dotted.key>=<value>` for other schema keys, repeatable.
   - If a typed flag and `--set` name the same key, the typed flag wins.

Selection inputs:

- Config path: `--config` > `OPENSOULBRINGER_CONFIG` > `--portable` (`<exe_dir>\config.toml`) > `%APPDATA%\OpenSoulbringer\config.toml`.
- Active profile: `--profile` > config `profile` > `"default"`.
- Data root: `--data-root` > `SOULBRINGER_GAME_DIR` > profile `data.root` > base `data.root` > unset.

Invalid values at any tier fail resolution with the source named (for example "profile 'speedrun', key render.width: expected 1..=8192"). No partial launch with an invalid value.

## 5. Data-root validation

### 5.1 Normalization

Store the normalized game root in `data.root`. Accept both a game root and its `data` folder, case-insensitively, like `find_child_ci` in `src/save/paths.rs`:

| Input shape | Result |
|---|---|
| Has `data\nwobj.dat` (any case) | Game root = input. |
| Input folder name is `data` (any case) and holds `nwobj.dat`/`maps.dat`/`script` | Game root = parent. |
| Holds `nwobj.dat` at top level | Data folder. Game root = parent. |
| Has a `data` child directory but required files are missing | Treat as game root and report the missing files. |
| Existing directory with neither shape | Error: "not a Soulbringer game or data folder". |

Return `ResolvedRoot { input, game_root, data_dir }`. Do not require `canonicalize`; normalize to an absolute path lexically. Keep the user's path for display. Case-insensitive lookup is required because the shipped tree mixes cases such as `NWOBJ.DAT` and `nwobj.dat`.

### 5.2 Validation report

Use a structured report, not a single boolean:

```text
ValidationReport {
  resolved: Option<ResolvedRoot>,
  flavor: InstallFlavor + evidence,
  required: Vec<Check { name, path, state, message }>,
  optional: Vec<Check { name, path, state, message }>,
  blocking: bool,
}
```

Required checks (blocking):

| Check | Rule | Existing reader |
|---|---|---|
| `data\nwobj.dat` | File exists, size > 0, parses | `data::nwobj::parse_file` |
| `data\maps.dat` | File exists, parses | `world::MapsTable::load` (`src/world/maps.rs`) |
| `data\script\*.s` | Directory with at least one `.s` file | Count only; zero-byte shipped `mirespit.s` is valid |
| `levels\` | Directory with at least one child directory | Count only; level data uses `levels\<level>\...` |

Optional checks (report only, never block):

- `flags.dat` in game root (`src/audio/flags.rs`).
- `data\lang.dat` and `data\lang\<language>\` (`docs/notes/lang.md`).
- `data\soul.opt`.
- `data\save.dat` and `data\save\`.
- `data\intro.bik` and `data\wavs\`.

Do not flag zero-byte optional files as errors. The shipped install has zero-byte `data\lostdoors.dat` and `data\script\mirespit.s` (`docs/setup/game-installation.md`).

### 5.3 Install flavor detection

Flavor is informational. It never changes validation or launch behavior. Record evidence so the UI can explain an ambiguous result.

| Flavor | Markers |
|---|---|
| GOG | `goggame-*.info`, `goggame-*.hashdb`, or GOG icons; also record `patch.dll` + `SoulbringeVCnoeax.exe` as "GOG-patched" evidence. |
| Steam | `steam_api.dll`, `steam_api64.dll`, `steam_appid.txt`, or a path under `steamapps\common\`. |
| Retail/other | Data layout passes, no GOG or Steam markers. |
| Unknown | No markers, or conflicting markers; show evidence list. |

File markers outrank path markers. On this machine the install sits under `steamapps\common\Soulbringer` but has the GOG 2012 patch (`docs/setup/windowed-soundless.md`, `docs/setup/launch.md`). Do not label an install "Steam" from path alone when GOG files exist.

### 5.4 Recent roots

- Most recent first. Maximum 8 entries.
- Normalize before insert. Deduplicate case-insensitively on Windows.
- Adding an invalid root is allowed only if the user explicitly picks it? No: saving a root requires a passing required check. Keep explicitly chosen but invalid roots out of `recent`. Existing entries that later fail validation stay visible with an error badge and a Remove button.
- Recent list lives in base config, not per profile.

## 6. Engine CLI and launch integration

### 6.1 Engine command line

```text
opensoulbringer [OPTIONS]
opensoulbringer inspect [OPTIONS]      # unchanged
```

Launch options added for issue #37:

| Flag | Effect |
|---|---|
| `--config <PATH>` | Use this config file. Must exist. |
| `--portable` | Use `<exe_dir>\config.toml`. Mutually exclusive with `--config`. |
| `--data-root <DIR>` | Override `data.root`. Accepts game root or data folder. |
| `--profile <NAME>` | Select active profile. |
| `--set <key>=<value>` | Repeatable schema override in the CLI tier. |
| `--backend <auto\|d3d12\|vulkan>`, `--headless`, `--windowed`, `--width <N>`, `--height <N>` | Typed render aliases. Win over `--set`. |
| `--save-dir <DIR>`, `--language <auto\|english\|...>` | Typed aliases for those keys. |
| `--parity` | Require no enabled parity-affecting options. Fails before GPU or data load if any are on. |
| `--replay`, `--capture`, `--seed`, `--tick-limit`, `--checkpoint` | Phase 5 modes. They use the same resolved settings and snapshot. Capture mode is always headless and ignores present-pass options. |

`inspect` keeps its current behavior and `SOULBRINGER_GAME_DIR` fallback (`src/inspect.rs`, `tests/inspect_cli.rs`). It does not read the launcher config in this issue.

Exit codes: 0 success; 2 usage, config, or pre-launch validation error; 1 engine runtime error. This matches existing CLI tests in `tests/cli.rs` (unknown argument returns 2).

### 6.2 Reading settings

The engine loads the config once at startup into a resolved settings value, then adapts it to existing types:

- `SessionConfig::new(game_root).with_seed(seed)` (`src/session/config.rs`, Phase 5 work in progress). `ScriptToggles` stay at engine defaults and are not launcher settings in v1.
- `RenderConfig { backend, output, width, height }` in `src/renderer/config.rs`, validated with `RenderConfig::validate` and backed by `MAX_DIMENSION`.
- `WindowedOptions` and window mode in `src/renderer/windowed.rs` (new field for window mode; `resizable`, `max_frames`, title unchanged).
- `AudioEngineConfig` in `src/audio/engine.rs`: `AudioVolumes` from `[audio]`; `sfx_enabled`/`music_enabled` from `FlagsFile`; `voice_language` from `[language]` when not `auto`.
- `TextUiAssets`/`Localizer` in `src/text` for language selection.
- Save location: `[save] dir` empty keeps current `src/save/paths.rs` behavior. Non-empty points to a data-like folder: `<dir>\save.dat` and `<dir>\save\save<slot>\...`. Recommended API: add `SaveLocation::resolve(data_root, Option<&Path>)`; keep existing `resolve_data_dir`, `SavePaths::new`, and slot helpers as wrappers so current tests and callers do not change. Moving or copying saves is explicit only.

Clear errors:

- Invalid TOML or schema: path, line/column when available, offending key, exit 2.
- Missing data root: "pass --data-root, set SOULBRINGER_GAME_DIR, or set [data] root in <config>", exit 2.
- Failed required checks: list each missing or invalid item, exit 2.
- Unsupported schema version or unknown profile: exit 2.
- `--parity` with active parity-affecting option: name each key and its current value, exit 2.

### 6.3 Launcher launch command

`launcher::build_engine_command` returns:

```text
program: <engine_exe>
args:    --config <absolute config path>
         --data-root <game root>
         --profile <active profile>
cwd:     <game root>
```

- `engine_exe` defaults to `opensoulbringer.exe` beside `opensoulbringer-launcher.exe`. Add `--engine <PATH>` or `OPENSOULBRINGER_ENGINE` for tests and packaging.
- Always pass `--config` and `--profile` explicitly. The engine resolves the exact file the launcher showed.
- Do not pass one flag per setting. The config file is the source of truth, and the snapshot records the resolved values.
- Use `std::process::Command` with an argument array. No shell, no quoted command string.
- Portable config: pass `--config <exe_dir>\config.toml`; do not also pass `--portable`.
- Before spawn, write launch metadata from the resolved snapshot. After spawn, hide the launcher and wait for the child, then show it again with the exit status (or stay open with a "Game running" state). Spawn failure shows the OS error and keeps the launcher open.

Headless launcher modes:

- `opensoulbringer-launcher --print-command [--config ...] [--data-root ...] [--profile ...] [--portable]` prints a JSON object `{program, args, cwd}` and exits 0. No window.
- `opensoulbringer-launcher --validate-root <DIR>` prints the validation report and exits 0 when valid or 1 when blocking.
- Without headless flags, the binary starts the UI if the `launcher` feature is on. Otherwise it prints the feature build hint and exits 2.

### 6.4 First-run flow

Open the wizard when the config is absent, `data.root` is empty, or the saved root fails validation.

Wizard steps:

1. Welcome text: what OpenSoulbringer is, and that original files stay read-only.
2. Select game folder: path field, Browse (`rfd`), recent list, Next.
3. Validation view: normalized root, required checks, optional checks, flavor. Rescan on folder change. Next is enabled only when required checks pass.
4. Finish: save `data.root`, add to `recent`, set profile to `default`, open the Play page.

Cancel before Finish writes nothing. Closing the launcher is always safe. If the engine is started directly without a data root, it prints the setup hint from 6.2; it does not start the launcher.

## 7. Launcher pages and behavior

Use a left tab bar or top tabs. The pages follow OpenMW's task split without unused plugin features.

| Page | Contents | Widgets |
|---|---|---|
| Play | Active profile, data root summary, flavor badge, validation status, Launch / Cancel, Quit | Profile combo, status card, validation link, Launch and Cancel buttons |
| Data Files | Game root field, Browse, recent roots with Remove, validation table, optional files, flavor evidence, Rescan | Path field, Browse, list with badges, check table, Rescan |
| Graphics | Backend, output mode, resolution presets and custom width/height, window mode, display-related `[qol]` options (scale, aspect, filter, vsync, uncapped present, window persistence) | Combos, presets, numeric fields with bounds, checkboxes with parity badge, reset section |
| Audio | Master, music, SFX, voice sliders (shown 0-100%, stored 0.0-1.0), mute on focus loss, read-only `flags.dat` gates and `soul.opt` reference, Import from soul.opt button | Sliders with percent labels, checkbox, read-only text, Import button |
| QoL | All `[qol]` options grouped by area, each with default value, description, and parity badge; Reset QoL to defaults | Checkboxes, combos, reset button, parity legend |
| Advanced | Config path and mode, profile create/duplicate/delete/reselect, save directory, language, CLI/env hint, open config folder, Reset all settings | Path display, profile list, text field + Browse, combo, buttons with confirm |
| About | Engine version (`opensoulbringer::VERSION`), schema version, data policy, parity policy, project link | Read-only text |

Behavior rules:

- **One owner per key.** A key is stored once. Graphics and Audio may edit display/audio-related `[qol]` keys directly, and the QoL page shows the same values. UI changes are saved once.
- **Save on change.** Dropdown, checkbox, slider release, and committed text field write the config atomically. Show "Saved" or the save error. No Apply button.
- **Invalid field values.** Do not save an invalid value. Keep the text with an inline error until valid. Disable Launch while any field or the data root is invalid.
- **Reset.** Per-section reset and full reset require confirmation. Full reset restores schema defaults and keeps `recent` unless the user checks "Clear recents".
- **Parity visibility.** Show a badge on options and profiles that enable parity-affecting options. Launch stays allowed for normal play. Capture/parity CLI runs enforce the guard.
- **Read-only install.** Browse, validation, flavor detection, and optional reads only. The launcher never creates, edits, or deletes files under the data root. `flags.dat`, `soul.opt`, `lang.dat`, and saves stay untouched. Any future compatibility write needs its own explicit opt-in issue.

## 8. Testing strategy

Headless tests live in the library and use temp directories patterned after `tests/inspect_cli.rs` and `tests/session.rs`. Do not write under the real `%APPDATA%` or original game folder.

| Area | Tests |
|---|---|
| Schema | Defaults snapshot; TOML round-trip; each key's default; enum/range validation; unknown key error; `schema_version` 0/1/future behavior; migration backup and rewrite; atomic save keeps `.bak` |
| Precedence | Matrix: defaults < base < profile < env < CLI; typed flag beats `--set`; config path precedence; `--config` + `--portable` conflict; unknown profile error |
| Data root | Synthetic trees for game root, data folder, case-variant names, missing each required item, empty `levels`, zero-byte `.s` allowed; flavor fixtures for GOG/Steam/retail/conflict; root not modified (hash and mtime check) |
| Recent / profiles | Add, dedupe (case-insensitive), cap 8, reorder; failed root not added; delete active profile falls back to `default`; profile partial override does not reset other fields |
| Command build | Exact program, args, and cwd for default and portable; paths with spaces; profile selection; no engine spawn in the unit test |
| Headless launcher binary | `opensoulbringer-launcher --print-command` with temp config and `--profile` prints expected JSON and exits 0; `--validate-root` exit codes; UI start without feature gives hint and exit 2 |
| Parity guard | Default snapshot has empty parity list; each first-batch key toggles list correctly; `--parity` fails with key names; headless capture ignores present options |
| Engine CLI | `--config` with invalid TOML exits 2 with path; missing data root exits 2 with hint; missing required file exits 2 with list; `--data-root` and `SOULBRINGER_GAME_DIR` precedence; `inspect` tests unchanged |
| Manual UI smoke | `cargo run --features launcher --bin opensoulbringer-launcher`: first-run wizard with a copy of the real install, save, reopen, switch profile, launch engine (when Phase 5 play mode exists), confirm windowed 640x480 and unchanged original file hashes |

Recorded original file hashes from `docs/setup/windowed-soundless.md` can serve as a manual read-only check. Parity captures use the snapshot sidecar described below.

### 8.1 Parity capture metadata

Both launch metadata and capture metadata use one `SettingsSnapshot` type:

```json
{
  "schema_version": 1,
  "profile": "default",
  "config_path": "<path>",
  "config_sha256": "<hex>",
  "effective": { "...": "full resolved settings, including [qol]" },
  "parity_affecting": ["qol.present_filter=sharp_bilinear"]
}
```

- Launcher writes the snapshot to launch metadata before spawn.
- Engine capture mode writes `<capture>.metadata.json` (or `--capture-meta <PATH>`) with the snapshot, CLI overrides, seed, and tick/checkpoint parameters.
- A parity capture or `--parity` run fails before loading data if `parity_affecting` is non-empty. It names every active option.
- Default config must produce an empty list and pass the existing frame-diff gate (`tools/frame_diff.py --threshold 2 --tolerance 2`). Headless capture bypasses present-pass options, and `Renderer::end_frame` stays unchanged (`docs/notes/qol-research.md`).

## 9. Phased plan, effort, and risks

Effort: S = under 1 engineer-day, M = 1-3 days, L = 3-5 days. Estimates assume Phase 5 play/audio hooks are available.

| Phase | Work | Effort | Main risks |
|---|---|---|---|
| A. Config core (`src/config`) | Schema types, defaults, TOML parse/save, atomic write, migration, config path/portable resolution, precedence, `--set`, snapshot and parity list, option registry; unit tests | M | Schema churn; comment loss on rewrite; unknown-key policy |
| B. Data root and profiles | Normalization, validation report, flavor detection, recent roots, profile merge and management; tests | S-M | Case-insensitive paths; ambiguous GOG/Steam markers; parsing cost for deep checks |
| C. Engine CLI and adaptation | `--config`, `--data-root`, `--profile`, `--portable`, `--set`, typed flags, `--parity`; wire resolved settings into `SessionConfig`, `RenderConfig`, `WindowedOptions`, audio, `save::paths`, language; tests | M | Depends on Phase 5 game loop and audio work; save-root API ripple; exit code expectations |
| D. Headless launcher core | `opensoulbringer-launcher` binary shell, `--print-command`, `--validate-root`, `EngineCommand`, launch metadata; tests | S-M | JSON format stability; Windows path quoting in display output |
| E. Launcher UI (`--features launcher`) | `eframe` shell, seven pages, wizard, widgets, save-on-change, validation display, launch/watch loop, `rfd` picker | M-L | UI state vs config sync; compile time; `eframe`/`wgpu` version mismatch; dialog behavior |
| F. Verification and docs | Update `README.md`, `docs/ARCHITECTURE.md`, help text; manual window smoke test; capture metadata hookup; `docs/notes/launcher-implementation.md` | S | Manual test needs a valid install; keep parity defaults clean |

Recommended order: A, B, then C + D in parallel, then E, then F. Do not start E until A-D tests pass.

Top risks and mitigations:

1. **Two settings parsers drift.** Put schema and validation in one library module. Both binaries call it.
2. **UI dependencies slow builds or conflict with `wgpu`.** Gate UI behind the `launcher` feature. Use `eframe` default backend until `wgpu` versions match.
3. **Parity guard misses an option.** Derive the flag from the option registry, compare effective values to defaults, and test each key.
4. **Launcher writes into the original install.** Default config lives in `%APPDATA%`. Portable mode needs an explicit flag. Tests assert the data root is unchanged.
5. **Phase 5 timing.** The engine launch loop and audio settings are still in progress (`docs/notes/audio-implementation.md` pending, `src/lib.rs` has no play mode yet). Keep the settings module independent. Wire adapters when the loop lands.
6. **Save-directory change breaks existing callers.** Add a new resolved type and keep current `src/save/paths.rs` functions as default wrappers.
7. **Windows path quirks.** Store absolute paths, compare case-insensitively, handle spaces and non-ASCII through `PathBuf` and argument arrays, never build a shell string.

## 10. Decisions needing confirmation

1. UI stack: `eframe`/`egui` with `glow`, feature-gated in the same package, vs a separate workspace launcher crate.
2. `render.output` default is `windowed` in config but `RenderConfig::default()` stays `Headless`. Confirm this split.
3. Display QoL keys live in `[qol]` while core window mode lives in `[display]`. Confirm no separate `[display]` duplicates for scaling/filter.
4. Include generic `--set key=value` overrides, or only typed flags.
5. Audio defaults: unity gain vs reading/importing `data\soul.opt` values. Confirm the engine never overrides `flags.dat` gates from config in v1.
6. `[save] dir` layout (`<dir>\save.dat` + `<dir>\save`) and the `SaveLocation` API addition.
7. Unknown-key policy: reject with typo help vs preserve/ignore for forward compatibility.
8. Install flavor markers, especially GOG-patched files in a Steam library path.
9. Launcher after Launch: hide and wait, stay open with status, or exit.
10. Profile storage shape: partial tables in one config vs separate profile files.

## 11. References

Local:

- `src/renderer/config.rs`, `src/renderer/windowed.rs` (`RenderConfig`, `BackendPreference`, `OutputMode`, `MAX_DIMENSION`, `WindowedOptions`, `run_windowed`)
- `src/session/config.rs`, `src/session/mod.rs` (`GameSession`, `SessionConfig`, `ScriptToggles`)
- `src/save/paths.rs` (`resolve_data_dir`, `SavePaths`, `find_child_ci`)
- `src/audio/events.rs`, `src/audio/engine.rs`, `src/audio/flags.rs` (`AudioVolumes`, `AudioEngineConfig`, `FlagsFile`, `load_flags`)
- `src/world/maps.rs`, `src/data/nwobj.rs`, `src/data/lang.rs`, `src/text/localize.rs`, `src/text/render.rs`
- `src/lib.rs`, `src/inspect.rs`, `tests/cli.rs`, `tests/inspect_cli.rs`, `tests/renderer_windowed.rs`
- `docs/notes/qol-research.md`, `docs/notes/text-implementation.md`, `docs/setup/windowed-soundless.md`, `docs/setup/launch.md`, `docs/setup/game-installation.md`, `docs/notes/lang.md`, `docs/notes/renderer-implementation.md`

External (accessed 2026-12-17):

- OpenMW paths and custom config directories: `https://openmw.readthedocs.io/en/stable/reference/modding/paths.html`
- OpenMW launcher dialog and settings: `https://github.com/OpenMW/openmw/blob/master/apps/launcher/maindialog.cpp`, `https://github.com/OpenMW/openmw/blob/master/components/config/launchersettings.hpp`, `https://github.com/OpenMW/openmw/blob/master/apps/launcher/ui/settingspage.ui`
- OpenMW launcher vs original comparison: `https://openmw.readthedocs.io/en/stable/reference/modding/differences.html`
- OpenMW portable install notes: `https://modding-openmw.com/tips/portable-install`
