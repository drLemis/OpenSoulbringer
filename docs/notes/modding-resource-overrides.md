# Modding and resource overrides: design note

Date: 2026-12-18. Read-only research note for `E:\Code\OpenSoulbringer`; no source or configuration files were edited. This note proposes a layered resource stack and texture override scheme. Phase 1 covers images only; the same scheme later carries data, scripts, and Lua files.

## 1. Prior art: OpenMW

Primary sources: OpenMW modding docs and master-branch source.

- Mod install guide: <https://openmw.readthedocs.io/en/latest/reference/modding/mod-install.html>
- Option definitions: <https://github.com/OpenMW/openmw/blob/master/apps/openmw/options.cpp>
- Startup wiring: <https://github.com/OpenMW/openmw/blob/master/apps/openmw/main.cpp>
- VFS manager: <https://github.com/OpenMW/openmw/blob/master/components/vfs/manager.hpp> and `manager.cpp`
- Archive registration: <https://github.com/OpenMW/openmw/blob/master/components/vfs/registerarchives.cpp>
- Loose directory archive: <https://github.com/OpenMW/openmw/blob/master/components/vfs/filesystemarchive.cpp>
- Resources and image loader: <https://github.com/OpenMW/openmw/blob/master/components/resource/resourcesystem.hpp>, `resourcesystem.cpp`, and <https://github.com/OpenMW/openmw/blob/master/components/resource/imagemanager.cpp>
- Launcher content list: <https://github.com/OpenMW/openmw/blob/master/components/contentselector/model/contentmodel.cpp>
- Texture modding guide: <https://openmw.readthedocs.io/en/latest/reference/modding/texture-modding/texture-basics.html>

### 1.1 Configuration: directories, archives, and content files

- `openmw.cfg` uses repeatable `data="<dir>"` lines for data directories, repeatable `fallback-archive=<file>.bsa` lines for archives, and repeatable `content=<file>` lines for plugins. The install guide tells users to unpack a mod into its own folder, add that folder through the launcher's **Data Files -> Data Directories -> Append**, and then move it with **Move Up/Move Down**. It states: "Files in directories lower in the list override matching files in directories above them." Simple replacer mods load "in the order of their `data=*` entry" and "overwrite previous ones as you go down the list." `content=` files are enabled separately as checkboxes in the **Content List** and reorder by drag-and-drop; plugins load top-down.
- `options.cpp` makes the precedence explicit: `data` is "set data directories (later directories have higher priority)", `fallback-archive` is "set fallback BSA archives (later archives have higher priority)", and `data-local` is "set local data directory (highest priority)". `main.cpp` appends `data-local` after the `data` directories, drops non-existing directories (`filterOutNonExistingPaths`), adds the archives in order, rejects duplicate `content` entries, and then passes all content files to the engine.
- `registerarchives.cpp` adds all BSA archives first, then loose-file data directories when loose files are enabled. Its comments say "Last BSA has the highest priority" and "Last data dir has the highest priority". Duplicate data directories are skipped, then `vfs->buildIndex()` builds one merged file tree.

### 1.2 VFS lookup and override precedence

- `VFS::Manager` merges every registered archive into one file tree. `manager.hpp`: "If the same filename is contained in multiple archives, the last added archive will have priority." `find`/`get`/`exists` take a normalized path and look it up in that single index; `getArchive(name)` scans archives in reverse to report the winning layer.
- `FileSystemArchive` recursively indexes loose files under normalized relative paths. `listResources(FileMap& out)` writes `out[k] = &v` for each file, so a later archive overwrites the pointer for the same key. Duplicate names differing only in case are reported as warnings. `Manager` also provides recursive directory iteration over the merged index, so callers can list files added by mods.

### 1.3 Typed resource managers and image loading

- `ResourceSystem` owns one VFS pointer and several typed managers (`ImageManager`, `SceneManager`, `NifFileManager`, `KeyframeManager`, and others). Callers ask a typed manager for a resource by its VFS path.
- `ImageManager::getImage(path)` checks its cache keyed by the normalized VFS path, then reads bytes through `mVFS->get(path)`. It picks a decoder by file extension through OSG's reader-writer registry (built-in plugins include PNG, TGA, DDS, JPEG, and BMP), normalizes image origin to top-left, and returns a warning image on failure. This is the OpenMW precedent for format-agnostic image decoding behind one resource manager.
- OpenMW texture replacers are loose files placed in a data directory; `texture-basics.html` documents filename-pattern companion maps such as `_n` and `_spec` and notes that textures can be authored as loose image files.

### 1.4 What to copy and what to change

Copy:

- One merged virtual index over ordered layers; last enabled layer wins.
- A config key that is human-editable and repeatable in order.
- Separate directory list (resources) and content/plugin list (enabled items with checkboxes and reordering).
- Typed resource managers over a shared VFS, cached by resolved resource identity, with decoder selection per resource type.
- Directory iteration over the merged index so mods can add files, not only replace them.

Change for OpenSoulbringer:

- Base assets are not all plain files. Terrain and object pages come from `levels/<level>/bins.bin` slots, character pages from `b16s.b16` slots, and pages are reused across levels. A raw file-path VFS alone cannot name these pages, so override keys must include role, level/code, and slot/page identity (section 3).
- Mods must be able to replace a `.b16` or `.bin` page with a PNG. Lookup therefore matches key stems plus accepted image extensions and selects the decoder from content, not from the original encoding.
- Emulator-style hash-keyed texture packs are a separate mechanism for offline upscaled caches (`docs/notes/texture-upscale-pipeline.md`); they do not replace the ordered mod stack.

## 2. Proposed architecture

### 2.1 Layered resource stack

- A `ResourceStack` holds an immutable ordered list of layers: the base game root first, then enabled mod roots in config order. The last enabled mod has the highest priority.
- Lookup for a resource key walks layers from highest to lowest. Within one layer, candidate paths are tried in specificity order (for example level-specific before container-page alias). The first layer with a matching file that decodes successfully wins. If a matching file is unreadable or corrupt, the resolver records a warning and continues to the next candidate, then lower layers, then the base loader. Base loaders are the existing code paths and keep their current errors and decode results.
- With no enabled mods, the layer list is empty and every request goes straight to its existing base loader. No `mods/` directory is required. Discovery and warnings must not change output or warnings in this case.
- Layer identity is fixed at startup (engine restart, not live toggle). An empty or missing enabled mod is skipped with a warning. The stack is immutable per run, so caches are keyed by `(stack_fingerprint, resource_key)` where the fingerprint is the ordered `(mod id, canonical root, manifest hash)` list plus base root.

### 2.2 Virtual resource paths and keys

Keys are lowercase forward-slash strings. Numeric fields parse decimal integers (no leading-zero requirement). `ResourceStack` resolves a key to bytes or a decoded image; loaders never open files directly once ported.

Three key families:

1. **Role keys** for non-file resources and for images that have several encodings in the base install: `textures/...` (section 3). These are canonical and unambiguous.
2. **Mirror keys** for plain file resources: the game-relative virtual path under the base root, for example `data/script/ash.s`, `data/ports/Ash.b16`, `levels/eriv/EAST.map`, and later `scripts/foo.lua`. For an image request, mirror lookup matches the path stem, so a mod file `data/ports/Ash.png` overrides base `data/ports/Ash.b16`. If two base files share one stem with different images (`data/tpage73.b16` and `data/tpage73.bin` both exist), the mirror stem is ambiguous and only the role key is accepted; the launcher/resolver warns and tells the author to use `textures/hud/tpage73.png` or the relevant role.
3. **Container-page aliases** (`.../container-page<K>`) for physical payload page `K` inside a container. They are optional aliases for tools and legacy sequential loaders; primary keys use the lookup slot used by game data (`.map`/`.spg`/`.ob` `tpage`, `.ty7` `tpage=`).

Within one layer and key, accepted image extensions are matched case-insensitively (`.png`; later `.dds`, `.ktx2`; legacy `.b16`, `.bin`), with fixed priority `.png` > `.dds` > `.ktx2` > `.b16` > `.bin` and a warning when several match. Paths containing `..`, absolute paths, or symlinks that leave the mod root are rejected.

Lookup order for one request:

```text
for layer in enabled_layers.reversed():     # last enabled mod first
    for candidate in layer_candidates(key): # most specific alias first
        if layer has candidate:
            decoded = decode_image(layer, candidate)
            if decoded is Ok: return decoded
            warn(layer.id, candidate, error); continue
return base_loader(key)                     # existing code path
```

Because layers are the outer loop, a later-enabled mod wins even when an earlier mod used a more specific alias: if mod A overrides `world/eriv/page14` and later mod B overrides `world/eriv/container-page6` (the same eriv page), B wins; if B does not touch the page, A's override still applies. Within one layer, specificity only breaks ties between aliases of the same resource. For a world page NN whose level has no `bins.bin` slot NN, the candidates in each layer are `world/<level>/page<NN>` then `global/tpage<NN>`, so a level-specific override beats a global file override in the same mod while both base on the same global source.

### 2.3 Format-agnostic image resources

`ResourceStack::image(ImageKey)` returns a decoded `Image { width, height, rgba8, source }`. The decoder is selected by magic bytes first, then by extension/base-hint:

- **PNG** (magic `89 50 4E 47 0D 0A 1A 0A`): decode with the existing `png` crate (0.18.1). Use its expand and strip-16 transforms to normalize palette, grayscale, `tRNS`, sub-byte and 16-bit inputs, then convert the frame to tightly packed RGBA8. Reject zero dimensions, dimensions above `renderer::MAX_DIMENSION` (8192), and implausible pixel counts before allocating. Take the default/first frame; APNG animation is out of scope.
- **DDS / KTX2** (later): recognize the `DDS ` header and KTX2 identifier now and return an explicit "unsupported image format" warning so lookup falls back. Later, `DDS` (BC1/BC7, mips) and `KTX2` decoders produce either RGBA8 or compressed GPU blocks. BC7 needs `Features::TEXTURE_COMPRESSION_BC`, which the device currently does not request (`src/renderer/gpu.rs`). Start with PNG/RGBA8.
- **Base raw `b16`** (256x256 A1R5G5B5, 131,072 bytes): use the existing decode function for the call site (`pages::decode_b16_page_rgba` or `data::b16` + renderer conversion). **Base 8-bit palette page** (65,536 bytes): decode through the call site's `RPG.PAL` palette path. A mod may also supply `.b16`/`.bin`; those use the same legacy decoders with the resolved palette, though PNG is the supported mod format.
- **Unknown data** with no magic and no known fallback extension is a corrupt/unrecognized override: warn and fall through.
- Mod PNG pixels are passed through as authored: no RGB565/5-bit expansion, no palette lookup, no re-quantization on load. Base decoding stays exactly as today. The existing full-frame RGB565 output emulation still quantizes the final frame where configuration enables it.

### 2.4 Dimensions, UVs, and alpha

- All GPU UVs are page-normalized `0..1`: terrain fixed-point UVs (`normalized_uv`), `.spg` UVs, `.ob` `pixel/256` UVs, `.ty7` atlas subrects (`uv_rect` clamps to 0..256 then divides by 256), and HUD `inclusive_uv`/font biased UVs. Replacing a 256x256 page with 512x512, 1024x1024, 300x200, or any other size changes no vertex data and needs no UV wrapper. The CPU-side logical page grid stays 256x256 for all UV math.
- `Renderer::create_texture_rgba` already accepts arbitrary dimensions up to 8192 and uploads one mip level. `TextureCache` must store actual page dimensions; `CharacterPages` currently stores only RGBA bytes and `SpriteCache::upload_slot` hardcodes `256, 256`, so it must keep `(width, height, rgba)` per slot. `GlyphPages`/`FontAtlas` also hardcode 256 and must upload actual override dimensions.
- Non-square override images are stretched across the full page rectangle by normalized UVs. Recommend a warning for aspect ratios far from 1:1; do not reject. Oversized images fail validation, warn, and fall back.
- Alpha is straight (not premultiplied) and preserved as authored. Base `.b16` pages are binary 0/255; palette pages make index 0 transparent. A PNG may have arbitrary 0..255 alpha. World/sprite draws use `STRAIGHT_ALPHA` plus `AlphaTest::GREATER_ZERO`; HUD uses `FLAT` (blend, alpha test disabled). Hard-edged cutouts should keep alpha 0/255; anti-aliased edges blend. Do not apply gamma conversion by default; treat PNG channels as display-space values.
- Mips are not generated today. Large overrides can shimmer under minification until the mip/trilinear work in the texture-upscale plan lands. VRAM cost at RGBA8, single mip: 512² = 1 MiB, 1024² = 4 MiB, 2048² = 16 MiB, 4096² = 64 MiB, 8192² = 256 MiB. Resolve lazily per page and let the existing GPU caches own handle lifetime; avoid a second unbounded CPU pixel cache.

### 2.5 Future resource types

- The stack exposes generic `bytes(ResourceKey)` and `text(ResourceKey)` operations. `Image` is the first typed decoder; `Text`, `Lua`, and `Audio` plug into the same layer walk.
- Lua uses mirror keys under `scripts/` (for example `scripts/combat/formula.lua`) or a future `data/lua/...` tree. A mod can replace a base script or add a new one because lookup falls through layers; the script loader compiles the returned text. Manifest-declared entrypoints and permissions are a later decision.

## 3. Current texture/page/sprite load paths and canonical override keys

The table covers every texture/page/sprite source in the current render path. `<level>` is the lowercase level folder (`eriv`, `altomb4`), `<code>` is the character page code folder (`ER1`, `ER2`), `<dir>` is a `PCStageN` folder, and `<NN>`/`<K>` are decimal indices.

| Loader / call site | Base source | Canonical override path | Notes |
|---|---|---|---|
| `Palette::load` (`src/render3d/pages.rs`), `text::page::Palette` | `data/RPG.PAL` | Generic mirror `data/RPG.PAL` (later) | Not an image. Changing it changes every base `.bin` palette page; keep the two existing palette decoders separate for parity. |
| Global palette page: `TexturePage::load`, `TextureCache::page_bytes` fallback (`pages.rs`) | `data/tpage<NN>.bin` + `RPG.PAL` | `textures/global/tpage<NN>.png` | Used when the level has no `bins.bin` slot NN. Applies to any level using that global file. |
| Effective world page: `TextureCache::for_level` / `page_bytes` / `upload_page`; terrain via `build_terrain`/`draw_terrain_mesh` (`src/render3d/terrain.rs`), objects via `load_models`/`draw_object_mesh` (`objects.rs`) | `levels/<level>/bins.bin` slot NN if present, else `data/tpage<NN>.bin` | `textures/world/<level>/page<NN>.png` | Primary key for terrain, `.spg` special polygons, and `.ob` faces in that level. `eriv` has slots 0..33 and 86; slot 14 maps to container page 6. |
| World container physical page alias | `levels/<level>/bins.bin` payload page K | `textures/world/<level>/container-page<K>.png` | Optional alias; slot key wins if both exist in one layer. Useful for tools. |
| Level character container: `CharacterPages::parse_container`/`load_from_level` (`src/render3d/sprites.rs`), `SpriteCache::upload_slot`, static character in `src/app/terrain.rs`, `render_full_frame` (`compose.rs`) | `levels/<level>/<code>/b16s.b16` slot NN | `textures/characters/levels/<level>/<code>/slot<NN>.png` | `.ty7` `tpage=` values are these slots (ER1: 34..50). Sprite frames are UV subrects of the page. |
| Level container physical page alias | `levels/<level>/<code>/b16s.b16` payload page K | `textures/characters/levels/<level>/<code>/container-page<K>.png` | Optional alias; needed for legacy sequential loader below. |
| Global model raw pages: `CharacterPages::load_for_profile` when no sibling `b16s.b16`; follow characters in `app/terrain.rs` (`ensure_follow_pages`) | `data/<dir>/tpage<NN>.b16` (for example `data/PCStage1/tpage34.b16`) | `textures/characters/global/<dir>/slot<NN>.png` | The `<dir>` profile's `.ty7` files use NN as the page slot. |
| Legacy tile pages: `WorldTilePages::load_level_dir` / `WorldRenderResources::upload` (`src/world/render.rs`), used by replay/window world preview | every `levels/<level>/b16s.b16` and `levels/<level>/<code>/b16s.b16`, pages in container order | `textures/characters/levels/<level>/_root/container-page<K>.png` for level root, `.../<code>/container-page<K>.png` for subfolders | Sequential loader has no slots; use container-page aliases or port it to the slot-aware `CharacterPages`. |
| HUD pages: `HudAssets::load` (`src/render3d/hud.rs`), `TextUiAssets` `HUD_PAGES` (`src/text/render.rs`) | `data/tpage73.b16`, `tpage74.b16`, `tpage75.b16`, `tpage76.b16` (text UI only), `tpage77.b16`, `tpage89.b16` | `textures/hud/tpage73.png`, `tpage74`, `tpage75`, `tpage76`, `tpage77`, `tpage89` | Base uses `pages::decode_b16_page_rgba` in `HudAssets`; `TextUiAssets` uses `renderer.create_texture_b16_page` (`data::b16`). Preserve both base decoders. |
| HUD cursor: `HudAssets::load` | `data/tpage82.bin` + `RPG.PAL`, index 0 clear | `textures/hud/tpage82.png` | Palette page, not `.b16`. |
| Main-menu tiles: `TextUiAssets::load`, `compose_main_menu_background` (`text/render.rs`) | `data/fetlu.b16`, `fetmu.b16`, `fetru.b16`, `feblu.b16`, `febmu.b16`, `febru.b16` | `textures/menu/fetlu.png`, `fetmu`, `fetru`, `feblu`, `febmu`, `febru` | `compose_main_menu_background` currently indexes 256x256 pixels and emulates b16/RGB565 math; it must sample overrides by normalized coordinates and use actual dimensions while keeping the no-override path byte-identical. |
| Font glyph pages: `GlyphPages::load` (`src/text/page.rs`) via `HudAssets` and `TextUiAssets`; `FontAtlas::upload` | `data/tpage78.bin`..`tpage81.bin` + `RPG.PAL` | `textures/font/tpage78.png`..`tpage81.png` | Glyph UVs remain logical 0..256; high-res pages should preserve glyph layout. |
| Dialogue portraits: `TextUiAssets::portrait_texture` / `load_portrait_texture` (`text/render.rs`) | `data/ports/<requested file>.b16` or `.bin` | `textures/portraits/<stem>.png` (for example `textures/portraits/Ash.png`) | Match the requested file's lowercased stem case-insensitively; script names can differ in case and some reference missing files (`docs/notes/content-audit.md`). |
| `.ty7` profiles, `.ob` models, data tables, fonts, localization, audio, world files, scripts | `levels/...`, `data/...` | Mirror keys (later phases) | Not images. `CharacterProfile::load` reads `.ty7` text plus `proportions.dat`/`scaling.dat`; `FontSet::load_dir` lists `.fnt`; `AudioAssets` resolves WAV/voice/music paths; `WorldMap::load` reads `.map/.rom/.dat/.spg/.spt`; `GameSession` reads `data/script/*.s`, `maps.dat`, `nwobj.dat`, `obj.dat`, `iobjs.dat`. |

### 3.1 How a mod drops in an override

A mod root mirrors the virtual tree; `textures/` is the role-key tree.

```text
mods/hd-eriv/
  mod.toml
  textures/
    world/eriv/page14.png                     # eriv terrain/object page 14 (bins slot 14 -> page 6)
    world/eriv/page10.png
    characters/levels/eriv/ER1/slot34.png     # ER1 sprite page slot 34 (first page of ER1/b16s.b16)
    characters/global/PCStage1/slot34.png     # data/PCStage1/tpage34.b16
    global/tpage31.png                        # global data/tpage31.bin fallback, where a level has no slot 31
    hud/tpage73.png                           # data/tpage73.b16
    menu/fetlu.png                            # data/fetlu.b16
    font/tpage78.png                          # data/tpage78.bin glyph page
    portraits/Ash.png                         # data/ports/Ash.b16 (or Ash.bin) portrait
```

- An upscaled PNG at the same logical size works with no UV changes: a 4x `world/eriv/page14.png` covers the same page, so every 64-texel terrain quadrant and every `.ob` UV selects the same region. Sprite pages work the same way for `.ty7` subrects.
- To change one sprite on a shared page, edit that sprite's rectangle inside the page image (or override the `.ty7` profile later). A page override replaces the whole page; there is no per-sprite key in Phase 1.
- A world page override affects terrain and objects in that level together because they share `TextureCache` and the page slot. If a level has no `bins.bin` or no slot NN, `textures/world/<level>/page<NN>` still works and bases on `data/tpage<NN>.bin`; alternatively `textures/global/tpage<NN>` replaces the global source for all such levels.
- Do not use a level-agnostic `world/page<NN>` key: page numbers are reused across levels and `bins.bin` maps them to different art. A pack covering all levels should emit `world/<level>/page<NN>` for each level (a tool can enumerate them from `levels/*/bins.bin` and the level maps).

## 4. Mod format, discovery, config, and launcher

### 4.1 Directory layout and manifest

```text
<game_root>/mods/<folder>/mod.toml
<game_root>/mods/<folder>/textures/...     # Phase 1 role keys
<game_root>/mods/<folder>/data/...         # later mirror keys and plain files
<game_root>/mods/<folder>/levels/...       # later mirror keys
<game_root>/mods/<folder>/scripts/...      # later Lua and scripts
```

`mod.toml`, minimal useful fields:

```toml
schema_version = 1
id = "hd-eriv"                  # required, stable, unique: [a-z0-9][a-z0-9._-]*
name = "HD Eriv Textures"       # required, display name
version = "0.1.0"               # required, non-empty; semver recommended, not enforced
description = "Upscaled terrain, object, and ER1 pages."  # optional
```

- No `type` field: content is discovered by path, and one mod may mix images, data, and later Lua. Unknown fields are ignored (or preserved for forward compatibility). `id` is the identity used in config; the folder name need not match, but recommending `folder == id` avoids confusion. Duplicate `id`s keep the first folder in sorted order and warn.
- A folder with a missing or invalid `mod.toml` is not a mod; the launcher shows a malformed manifest as an invalid entry with the parse error. Invalid/missing mods are skipped by the engine with a warning.
- The mods root defaults to `<game_root>/mods`, with optional `[mods] dir` override (relative paths resolve against the game root). An absent mods root means zero mods and no warning.

### 4.2 Config storage

Add a `[mods]` section to `Config`, `EffectiveSettings`, and `Profile` (same pattern as the existing sections):

```toml
[mods]
dir = ""                                  # optional; empty = <game_root>/mods
enabled = ["hd-eriv", "hud-clean"]        # load order; last entry wins

# Optional per-profile override:
[profiles.myprofile.mods]
enabled = ["hd-eriv"]
```

- `enabled` stores only enabled ids in load order. Disabled mods are absent; checking a disabled mod appends it to the end. Empty `enabled` (default) is the no-mods baseline. A missing `[mods]` section defaults cleanly, so `schema_version` can stay 1.
- `ModsSection { dir, enabled, extra }`; `ModsOverride { enabled: Option<Vec<String>>, extra }`. Validation checks id syntax and rejects duplicate ids in `enabled`; the resolver checks discovered existence separately and warns for stale ids instead of failing startup.
- Add `mods.enabled` to `option_registry` (`parity_affecting = true`, default `""`, value = comma-joined ids) and to `effective_option_value`. Then `active_parity_affecting`, `SettingsSnapshot::parity_affecting`, `--parity`, and the launcher parity badge treat any enabled mod as parity-affecting automatically. `SettingsSnapshot` already serializes the full effective settings, so launch/replay metadata records the enabled stack.
- Optional CLI convenience later: repeatable `--mod <id>` (in load order) and/or `--no-mods`; Phase 1 can rely on the config file alone because the launcher passes `--config` to the engine.

### 4.3 Discovery and resolution rules

- Discovery scans immediate subdirectories of the mods root, parses `mod.toml`, and returns sorted `ModInfo { id, name, version, description, root, manifest_valid, error }`. It lives in a non-GUI module used by both engine and launcher.
- At engine startup, resolve `enabled` against discovered mods in order. Missing ids warn and are skipped. Each valid enabled root becomes a layer; the root's file tree is indexed lazily or once on first use, mapping lowercase key stems to actual files and decoding formats.
- Corrupt override files, unsupported formats, unreadable files, or invalid dimensions warn with the layer id and path and fall through to lower layers and then base. Repeated warnings for the same path are deduplicated.
- Saves, config, caches, and launcher state are never resolved through the mod stack. Only game resources under the base root are overridable.

### 4.4 Launcher (`--features launcher`, eframe)

- Add `Tab::Mods` to `src/launcher/args.rs` (`ALL`, `slug`, `title`, `parse`), placed after Data Files. `LauncherApp` gets a `DiscoveredMod` list, mods status message, and a rescan action dispatched from `ui_pages.rs` (`ui_mods`).
- The Mods page shows the effective mods root (plus optional change/reset for `[mods] dir`), a **Rescan** button, and a list of discovered mods. Enabled mods appear first in load order with a checked checkbox and **Up**/**Down** order buttons; disabled mods follow with unchecked boxes. Each row shows name, id, version, optional description, and status/warning text (invalid manifest, stale enabled id, missing folder).
- Toggling or reordering mutates the effective mods list and persists immediately through the existing `commit_effective_changes` / `save_config` path (add `mods` to `apply_profile`, `commit_sections_base`, and `commit_sections_profile`). If profile overrides are enabled for mods, the profile's list is edited; otherwise base `[mods]` is edited.
- The Play page/status can show `Mods: N enabled (parity blocked)`. Engine spawn stays unchanged: launcher saves config, then spawns with `--config <path> --data-root <root> --profile <name>`; the engine reads `[mods]` itself. Toggling takes effect on the next launch (no live reload into a running game).

## 5. Integration seams, phased plan, tests, and risks

### 5.1 Where the resolver threads

- New `src/resources/` module (or `src/mods/` + `src/resources/`): `ModsSection` helpers/manifest discovery, `ModLayer` indexing, `ResourceStack`, `ResourceKey`/`ImageKey`, `ImageDecoder`, `DecodedImage`, warning sink. Exported from `lib.rs`.
- `AppContext` (`src/app/common.rs`) builds `Arc<ResourceStack>` from `game_root` and `resolved.effective.mods`; store it in `AppContext` and add it to `SessionConfig` via a builder (`SessionConfig::new(data_root)` keeps a base-only stack so existing tests stay valid). `TerrainView` keeps the stack and passes it to `TextureCache`, `CharacterPages`, `HudAssets`, `CharacterProfile`/`load_models` later.
- `src/render3d/pages.rs`: `TextureCache` holds palette, level table, level id, and stack. Replace `data_root: &Path` parameters in `for_level`, `page_bytes`, `decode_page`, `upload_page` with stack lookups. `TexturePage` must represent arbitrary dimensions and optional empty `indices` for overrides; `TexturePage::sample_rgba` currently checks `rgba.len() == PAGE_BYTES * 4` and must use actual dimensions. Base branch keeps `LevelPageTable` then `data/tpageNN.bin` + `Palette` exactly.
- `src/render3d/sprites.rs`: `CharacterPages` entries need per-slot dimensions; `CharacterPages::load_from_level` and `load_for_profile` consult the stack (`textures/characters/...`) before base containers/raw files; `SpriteCache::upload_slot` uploads actual dimensions. `CharacterProfile::load`/`Ty7Part::load` stay file-based in Phase 1 and gain stack-backed reads in Phase 2. `app/terrain.rs` (`ensure_follow_pages`, static `default_character_setup` path) and `render3d/compose.rs` (`render_full_frame`) must pass the stack through.
- `src/render3d/hud.rs`: `HudAssets::load(renderer, stack)` resolves `textures/hud/*`; cursor uses palette decode for base and PNG for overrides; `GlyphPages::load`/`font`/localizer take stack (images first, other files later). `src/text/render.rs`: `TextUiAssets::load(renderer, stack)` resolves menu/HUD/font/portrait keys, keeps `Arc<ResourceStack>` for lazy portraits; `compose_main_menu_background` samples resolved pages by normalized coordinates and keeps its exact base b16 formula when no override is present. `src/text/page.rs`: `GlyphPages`/`GlyphPage`/`FontAtlas` store actual dimensions; base palette decode remains.
- `src/world/render.rs`: `WorldTilePages::load_level_dir`/`load_for_world` accept the stack so container-page overrides apply to the legacy preview path too.
- Later generic phase: route `WorldMap::load` (`src/world/map.rs`, `hed.rs`, `maps.rs`, `objects.rs`), `AudioAssets` (`src/audio/assets.rs`, `wav.rs`, `tables.rs`), `load_ui_assets` (`src/app/common.rs`), dialogue/voice loaders, and `GameSession` (`src/session/mod.rs`: `data/script/*.s` listing/read, language files, `maps.dat`, `nwobj.dat`, `obj.dat`, `iobjs.dat`, `cinfo.dat`) through `ResourceStack` with merged directory listings. Lua then calls the same `text()` resolver.

### 5.2 Phased plan

1. **Phase 1: texture overrides only.** Add `resources` module (manifest discovery, `[mods]` config section + validation + parity registry, stack, image sniffing/PNG decode, warnings). Thread stack through all image load paths in section 3. Add launcher Mods tab and config persistence. Keep base-only fast path and exact existing decoders. Add tests and a sample synthetic mod fixture.
2. **Phase 2: generic resource loading.** Add byte/text/file-listing APIs over the same layers; mirror keys for `data/` and `levels/`; migrate world, data tables, `.ob`/`.ty7`, localization, fonts, audio, scripts. Add DDS/KTX2 decoding, mip generation/sampling policy, and optional content-hash cache for offline upscaled packs.
3. **Phase 3: Lua and data-driven logic.** Add `Lua`/script resource type under `scripts/` (and/or `data/lua/`), manifest entrypoints/capabilities, loading through the stack, and VM integration so mods can override or add scripts, math, and tables without touching Rust loaders.

### 5.3 Tests

- **Discovery/config:** missing mods dir, valid manifests, missing/invalid `mod.toml`, duplicate ids, unknown fields, optional `dir`, id syntax, duplicate/stale enabled ids, profile override merge, TOML save/load round-trip preserving enabled order.
- **Precedence:** synthetic base + mod A + mod B with the same key -> B wins; disable B -> A wins; reorder -> new last wins; level-specific `world/eriv/page14` vs `global/tpage14`; corrupt high-priority override -> warning and lower-layer/base fallback; missing enabled id -> warning and skip.
- **No-mods byte-exactness:** base-only stack vs stack with empty `enabled` and absent/empty mods dir produce identical images/handles; existing render/replay frame tests remain byte-identical; no new warnings on the default path.
- **Format decoding/dimensions:** PNG RGB/RGBA/indexed/grayscale/16-bit variants, 512x512 and non-square pages, alpha passthrough, wrong extension with PNG magic, corrupt PNG, unsupported DDS/KTX2 falls back with warning, oversized dimensions rejected; `SpriteCache`/`TextureCache`/font/menu/HUD paths upload actual dimensions and render differing pixels.
- **Cache/invalidation:** repeated page upload reuses the GPU handle; stack fingerprint changes with enabled order/manifest; GPU caches are rebuilt on new `TerrainView`/level load; portrait cache keys on resolved stack; base-only regression tests for both `b16` decoders and palette decoders.
- **Launcher persistence:** checkbox and Up/Down mutate `[mods] enabled` in order, save writes TOML, reload shows the same state, invalid/stale mods are displayed, `mods.enabled` appears in `parity_affecting`, and `--parity` fails with an enabled mod and passes with none.

### 5.4 Risks and pitfalls

- **Slot reuse and level overrides:** the same number means different images in `levels/<level>/bins.bin`, `levels/<level>/<code>/b16s.b16`, `data/tpageNN.b16`, `data/tpageNN.bin`, `data/PCStageN/tpageNN.b16`, HUD, and fonts. Never key images by slot alone; always include role, level/code, and slot. `bins.bin` slot != container page index (eriv is permuted). Parent `levels/<level>/bins.bin` is loaded; child `levels/<level>/<code>/bins.bin` exists in retail data but is not loaded yet and must stay unmapped until wired.
- **Shared pages:** terrain and objects in one level share a page slot/cache; a page override affects both. `.ty7` sprite parts share pages and are positioned by 256-space UV rects; non-upscale redraws must preserve layout or override the `.ty7` file too.
- **Two base decoders:** `pages::decode_b16_page_rgba` uses RGB565 green expansion and is used by pages/sprites/HUD; `data::b16` uses 5-bit bit replication and is used by `TextUiAssets`/portraits/world preview. Palette decoders also differ slightly (`pages::Palette` vs `text::page::Palette`). Do not unify them inside Phase 1; keep each call site's base path unchanged for parity.
- **Palette and quantization:** base `.bin` pages use `RPG.PAL` with index 0 transparent; PNG overrides bypass palette lookup and 5-bit expansion entirely. The full-frame composer still applies final RGB565 output quantization when enabled, and `compose_main_menu_background` has its own b16/RGB565 math that must only run on base pages. Decide/document PNG channel handling (recommended: straight display-space RGBA, no gamma conversion).
- **Alpha/filtering/mips:** base art is cutout (0/255); PNG may be semi-transparent and will blend under straight-alpha state. Current renderer has one mip level and mostly nearest sampling, so large overrides can alias at distance; mips, trilinear/anisotropic filtering, BC7, and VRAM budgets belong to the later texture pipeline. `MAX_DIMENSION` is 8192, so cap decode size and pixel count to avoid memory blowups.
- **Mod order and identity:** last enabled wins across layers; within a layer resolve aliases in specificity order; duplicate ids/extension collisions/case-only duplicates need deterministic warnings. Reject path traversal and symlink escapes. Disabled/missing/corrupt overrides must never crash startup or hide lower layers silently.
- **Config/parity/hot toggle:** default empty `[mods]` must keep old configs valid and frame output unchanged; any enabled mod should block `--parity` and appear in snapshots. Enabled list and mod files are read at startup; launcher toggles apply on next launch, and a future hot-reload feature would need to flush `TextureCache`, `SpriteCache`, `HudAssets`, `TextUiAssets`, resolver caches, and portrait caches together.

## 6. Open decisions

1. **Mods directory:** default `<game_root>/mods` plus `[mods] dir`, or a directory beside the config/exe? What if the game root is read-only?
2. **Config shape:** ordered `enabled = [...]` list (recommended) vs separate order list and disabled flags; should mods be per-profile configurable now; should disabled mods remember their old position?
3. **Key surface:** accept the `textures/...` role keys and the proposed names (`world`, `characters/levels`, `characters/global`, `hud`, `menu`, `font`, `portraits`); should mirror paths such as `data/ports/Ash.png` also work in Phase 1, or only canonical role keys? Are `pageNN`/`slotNN` decimal names acceptable, and should numeric IDs be zero-padded in docs/examples?
4. **Global vs level scope:** should `textures/global/tpageNN` apply only where the base source is the global file (recommended, because eriv slot NN is different art), or also act as a lower-priority alias over `bins.bin`-backed slots?
5. **Container aliases:** expose `container-page<K>` aliases and `_root` level containers publicly, or keep them internal/tool-only? Should code-dir raw `b16s.b16` or child `bins.bin` get keys now?
6. **Per-sprite identity:** confirm whole-page keys are enough for Phase 1; is a future per-sprite/per-rect manifest alias (or `.ty7` override) required for art packs?
7. **Color/alpha policy:** pass PNG RGBA through with no gamma conversion (recommended) and preserve arbitrary alpha; or enforce binary alpha for world cutouts? Warn or reject non-square/non-power-of-two pages?
8. **Parity policy:** confirm any enabled mod blocks `--parity`/appears in `parity_affecting`, or allow mods marked cosmetic/data-only to pass parity.
9. **CLI:** config-only mods in Phase 1, or add repeatable `--mod <id>` and `--no-mods` for testing and scripts?
10. **Manifest:** required fields `id`, `name`, `version`; is `description` enough, or should `requires`/`load_after`/capabilities/entrypoints be reserved now? Must `id` match the folder name?
11. **Scope of Phase 1 image keys:** include HUD, menu, font, portrait, and legacy world-preview pages now, or only world/character `.b16` pages first?
12. **Lua plan:** where Lua files live (`scripts/` vs `data/script/`), how mods declare entrypoints, load/override order for scripts, and what sandbox/permissions Lua has for file access.
