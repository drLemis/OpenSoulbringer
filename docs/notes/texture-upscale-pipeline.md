# Live texture upscaling pipeline research

Date: 2026-12-18. Read-only research note for `E:\Code\OpenSoulbringer`. No Rust source, game file, or configuration file was edited. The original game was not launched for this note. Local measurements come from repository notes, source code, and file counts under `E:\SteamLibrary\steamapps\common\Soulbringer`.

Scope: evaluate live, content-aware upscaling of Soulbringer texture pages (256x256 A1R5G5B5, 1-bit alpha) and `.ty7` character sprites. The note covers a lazy per-texture cache, per-frame screen-space upscaling, filtering companions, verification, emulator practice, and a phased wgpu 31 plan.

Confidence labels:

- **Confirmed**: local source, local doc, or direct file check.
- **Estimate**: arithmetic or engineering estimate. Not measured on this machine.
- **Open**: needs a spike or measurement.

## 1. Recommendation summary

1. **Use a lazy, per-texture, cached upscale at first use.** Do not use a per-frame whole-screen upscaler as the main quality path. Texture pages are atlases with perspective minification, 1-bit alpha cutouts, and separate UI pages that must stay crisp. A screen-space filter cannot separate those cases and cannot recover detail before a texel is sampled in 3D.
2. **Start with two low-risk stages before any content-aware model:**
   - Generate a full mip chain for every uploaded page and use trilinear plus anisotropic filtering for world terrain and objects (bucket 0 and bucket 2). This removes most perspective shimmer and crispness loss at distance.
   - Keep a display-only style stage in the existing present pass: sharp-bilinear, integer scale, or optional CAS/RCAS. This costs one fullscreen pass and changes no texture.
3. **Then add a 2x (512x512) lazy cache per page.** A GPU compute shader produces the 512 page from the 256 source once, generates mips, and stores it in an LRU VRAM cache keyed by page identity, scale, and algorithm version. A 1024 tier is optional for 1080p and above. Keep the 256 page as fallback.
4. **Keep the cache bounded.** The full catalog is 1,483 pages (515 raw + 968 container pages). A 1024 RGBA8 tier with mips for the whole catalog needs about 7.9 GiB. A per-level working set is about 40 to 70 pages, which needs about 190 to 340 MiB at 1024 RGBA8 with mips, or about 55 to 95 MiB at 512. Use LRU eviction and an optional disk cache.
5. **Treat content-aware model upscaling as a later tier behind the same cache interface.** Run it offline or asynchronously on first use, write results to a versioned disk cache, and make it opt-in. Keep the deterministic shader tier as the default.
6. **Keep parity mode byte-exact by default.** New behavior sits behind explicit config keys, defaults to off, is listed in `parity_affecting`, and never changes the existing parity profile output.

## 1.1 Primary architecture evaluation: cached per-texture upscale with a UV scale factor

The proposed design is: read the original 256x256 page, upscale it once to a larger size (for example 2048x2048), cache the result, and tell the UV wrapper and renderer that the texture is scaled by factor Y so geometry samples it at the correct size. This section evaluates that design directly against local code and data.

### 1.1.1 Verdict

**Feasible and recommended as the core architecture, with three corrections.**

1. **The UV-scale step is unnecessary for the current renderer.** All GPU draw paths already use page-normalized UVs in `0..1`. A 256x256 page replaced by a 2048x2048 page that covers the same full page is sampled at the same UVs with no change. The "UV wrapper" reduces to swapping the texture handle to the scaled cache entry. A factor Y is needed only for CPU code that converts UVs to source texels, for rect-aware processing, or for an atlas repack.
2. **Do not default to 8x (2048x2048).** 2048 RGBA8 is 16 MiB per page, 23.7 GiB for all 1,483 pages, and 31.6 GiB with mips. Most of that space is wasted unless the kernel synthesizes real detail. Use a lazy 2x (512) default, a 4x (1024) tier for 1080p and above, and 8x only as an optional tier or an offline/model output for close-up pages.
3. **Pair the cache with the right kernel.** Plain bilinear, Lanczos, or unsharp mask at 8x still looks soft or blurry because those filters do not preserve pixel-art shapes. Use a shape-preserving, edge-directed kernel for shader tiers and a trained model only as an opt-in tier. Mips and anisotropic filtering do as much for the 3D world as the base-level upscale.

### 1.1.2 How UVs are handled today, and what breaks under scaling

| Asset path | Current UV representation | Where it is built | Does a full-page N x N upscale need a scale factor? |
|---|---|---|---|
| Terrain normal cells | Page-normalized `0..1`. Map `.us/.vs` fixed point `0x1000000` = full page. `normalized_uv` takes the high 16 bits divided by 256, giving `0..256` texel units divided by 256 = `0..1` | `src/render3d/terrain.rs` lines 875-885, 241-255; `docs/notes/render-parity.md` line 171 | **No.** A cell at `u = 0.25..0.5` still samples the same quarter of the page |
| Terrain special cells (`.spt`/`.spg`) | Page-normalized `0..1` from `.spg` fixed-point UVs | `src/render3d/terrain.rs` line 828, 875-885 | **No** |
| `.ob` models | `pixel / 256`, normalized `0..1` | `src/render3d/objects.rs` lines 368-371; `docs/notes/render-parity.md` line 310 | **No** |
| `.ty7` character sprites | Atlas subrects in page pixels `0..256`. The record stores four UV corners. `uv_rect` takes the bbox and clamps to `0..256`, then divides by 256 to give normalized `0..1` | `src/render3d/sprites.rs` lines 44-75, 762-782 | **No.** The record is a subrect of the full page. Scaling the full page keeps the same normalized subrect |
| HUD and font quads | Normalized `0..1` subrects into pages | `src/render3d/hud.rs` line 416, `src/render3d/terrain.rs` lines 970-977 | **No**, but keep them on the source tier or nearest sampling for crisp text |
| GPU scene shader | Samples `textureSample(scene_texture, scene_sampler, input.uv)` with `input.uv` unchanged from vertex data | `src/renderer/gpu.rs` lines 36-81 | **No.** wgpu normalizes texture size out of the UV. `0.5` is the page center at any resolution |

Sprite records are atlas subrects into a page. `BODY.ty7` has 66 pose records that point into `tpage` 34, 35, and 40 (`docs/notes/render-parity.md` line 387). The destination on screen is a separate screen-pixel rectangle (`src/render3d/sprites.rs` lines 857-867), so changing texture resolution does not move or resize the sprite. `original_corners` and `ratio` are parsed metadata and do not affect sampling (`src/render3d/sprites.rs` lines 44-57). `source_aspect` multiplies normalized UVs by 256 only to recover pixel aspect and does not depend on texture size (`src/render3d/sprites.rs` lines 77-83).

What actually needs scaling or attention when a page goes from 256 to N:

1. **Texel-space CPU helpers.** `src/render3d/pages.rs` line 137 samples decoded pages in 256-pixel coordinates with nearest filtering and wrap. Any CPU sampler, palette lookup, or test helper that maps UV to source texels stays in 256 space or takes a scale argument. Example: the 1,483-page hash and content checks.
2. **Rect-aware upscaling and masks.** If an upscale kernel treats terrain cell rects or `.ty7` rects as borders, or masks unused page regions, the kernel needs a `uv * 256` -> source-texel conversion and a `* Y` output conversion. With a full-page kernel, none is needed.
3. **Atlas repacking.** If the renderer later crops a page to used texels or packs multiple pages into an atlas, UVs must be remapped per rect: `new_uv = rect_origin + old_uv * (rect_size / new_page_size)`. The current per-page cache does not need this.
4. **Mip and LOD behavior.** A 1024 page with the same normalized UV spans 4x more texels, so the GPU picks a higher-resolution mip at the same screen footprint. That is the intended effect. A negative LOD bias is still useful to pick a sharper mip.
5. **No UV wrap or clamp change is needed.** Current samplers clamp. Authored UVs stay inside `0..1` (`docs/notes/render3d-implementation.md` lines 118-121).

Conclusion: the renderer does not need a UV wrapper that multiplies UVs by Y. It needs one resolver that returns the cached `TextureId` for `(page, tier)`, and the existing vertex data stays untouched. This also keeps terrain, object, sprite, and HUD geometry unchanged and lowers integration risk.

### 1.1.3 Memory math, tier choice, and 8x usefulness

Catalog is 515 raw pages plus 968 container pages = 1,483 pages. The whole catalog at 2048 RGBA8 is 1,483 x 16 MiB = 23.7 GiB. With mips it is 31.6 GiB. This cannot be cached. Even a 60-page working set at 2048 is 960 MiB base and 1.28 GiB with mips.

| Tier | Size | RGBA8 per page | All 1,483 pages | 60-page working set | 17-page `ER1` character set | Notes |
|---|---:|---:|---:|---:|---:|---|
| 1x | 256 | 256 KiB | 371 MiB | 15 MiB | 4.3 MiB | Source tier. Keep loaded |
| 2x | 512 | 1 MiB | 1,483 MiB | 60 MiB | 17 MiB | Good default. Covers 640x480 and light 3D |
| 4x | 1024 | 4 MiB | 5,932 MiB | 240 MiB | 68 MiB | Good for 1080p and 1440p world pages |
| 8x | 2048 | 16 MiB | 23,728 MiB | 960 MiB | 272 MiB | Optional close-up tier or model output |
| 4x plus mips | 1024 | 5.3 MiB | 7,909 MiB | 320 MiB | 91 MiB | Recommended 1080p VRAM working set |
| 8x plus mips | 2048 | 21.3 MiB | 31,637 MiB | 1,280 MiB | 363 MiB | Only for a small pinned set |
| 4x BC7 plus mips | 1024 | 1.3 MiB | 1,977 MiB | 80 MiB | 23 MiB | Needs `TEXTURE_COMPRESSION_BC` |
| 4x BC1 plus mips | 1024 | 683 KiB | 989 MiB | 40 MiB | 11 MiB | 1-bit alpha fits cutouts. Hurts text and gradients |
| 8x BC7 plus mips | 2048 | 5.3 MiB | 7,909 MiB | 320 MiB | 91 MiB | Needs BC feature and authored or generated mips |
| 8x BC1 plus mips | 2048 | 2.7 MiB | 3,955 MiB | 160 MiB | 45 MiB | Banding on 5-bit art and fine walls |

Memory rules:

- **Lazy on demand is mandatory.** Load the 256 source page, resolve the cache entry for the active tier, and generate only pages that enter a draw call or the visible tile radius. A 33x33 terrain cell view uses at most 29 material slots plus a few object, sprite, and HUD pages (`docs/notes/render3d-implementation.md` lines 128-136, `docs/notes/render-parity.md` line 265).
- **LRU by budget.** Default cap around 512 MiB. Track `last_used_frame` and evict oldest ready entries that are not used in the current frame. A 1024 cache holds about 95 pages in 512 MiB with mips. That is enough for one level plus HUD and one character set.
- **BC tradeoffs.** BC1 is 4 bpp with 1-bit alpha. It suits 1-bit cutout sprites at low cost, but block compression smears 1-pixel font strokes and 5-bit gradients. BC7 is 8 bpp and much cleaner, but still needs a BC feature check and mips must be generated before compression or authored. Both formats need `Features::TEXTURE_COMPRESSION_BC`, which the current device does not request (`src/renderer/gpu.rs` line 622). Start with RGBA8 LRU. Add BC7 later only if VRAM is tight.
- **Why 8x is mostly wasted at 1080p and 1440p.** One terrain cell uses a 64-texel tile of the page (`docs/notes/map-format.md` lines 80-97). At 640x480, a near road tile covers roughly 64 to 130 screen pixels, so 64 source texels are close to 1:1 and a 256 page is nearly enough. At 1080p the same tile covers roughly 200 to 390 pixels, which needs about 4x to 6x texel density, so 4x covers it and 8x exceeds it. At 1440p a near tile covers roughly 260 to 520 pixels, so 4x is still near 1:1 for most tiles and 8x only helps the few closest wall panels. `.ty7` character parts are about 64 to 128 texels tall on a 640x480 canvas and roughly 190 to 380 pixels at 1080p, which is again a 3x to 6x span. These are **estimates** from tile size and projection. Measure actual texel-to-pixel ratios with UV derivatives or a screen-footprint probe before fixing defaults.
- **Where 8x pays off.** Close-up wall panels during dialogue cutscenes, UI portraits, and 4K output. If a neural model synthesizes detail, 8x output can look better at 4K. For a shader kernel, 8x on a 5-bit source produces smoother edges but 4x already reaches display resolution.
- **Per-map working set.** Level containers hold 2 to 27 pages (`docs/notes/b16.md`), and character containers hold 2 to 27 pages (`ER1` has 17, `ER2` has 19, `docs/notes/render-parity.md` line 261). Add about 29 global terrain and object slots plus about 10 HUD pages. Total live pages are about 40 to 70.

### 1.1.4 Kernel pairing: what makes the cached tier look good

| Page class | Examples | Recommended kernel | Sampling after upscale |
|---|---|---|---|
| Terrain and `.ob` painted pages | Road, snow, cobble, house wall, roof | 4x (1024) shape-preserving kernel first. A lightweight neural model is the quality tier. Avoid plain bicubic or Lanczos alone | Linear magnification, trilinear mips, 8x anisotropic, LOD bias about -0.5 |
| Character and sprite cutout pages | `ER1` `b16s.b16` pages for `HEAD/BODY/...` | 2x to 4x edge-directed kernel with binary alpha and alpha-weighted color. `pixel_aa`-style anti-aliasing at edges is optional | Linear with mips when upscaled, point when on the source tier |
| HUD tiles | Right column, bottom bar, orbs | Source 256 or 2x shape-preserving only when the user asks. No model | Nearest. Linear made parity worse (`docs/notes/render3d-wave3.md` lines 45-46) |
| Font and cursor pages | `tpage78..81`, cursor `tpage82`, fonts | Source 256 only | Nearest. 5 px glyphs must stay exact |

Why not plain bilinear or Lanczos: both treat the 256 page as a smooth photograph. On pixel art with hard 1-texel lines and 5-bit steps, bilinear at 8x produces soft ramps across each texel. Lanczos rings near high-contrast edges and invents halo values next to cutouts. The result still reads as blurry or as a blurry copy of sharp pixels.

What shape-preserving kernels do: xBR, xBRZ, ScaleFX, SABR, and `pixel_aa` detect edges from local pixel patterns and blend or shift only along the edge, so interior flat areas stay flat and diagonal stair steps smooth out (`https://deepwiki.com/libretro/slang-shaders/5.1-pixel-art-edge-smoothing-algorithms`, `https://github.com/libretro/glsl-shaders/blob/master/pixel-art-scaling/shaders/pixel_aa/pixel_aa.glsl`). For Soulbringer this is a good shader-tier family for sprites and low-color tiles. Limit it to 2x or 4x, because rule-based scalers assume a fixed integer block size and degrade at 8x on 5-bit noisy textures.

What neural models do: an ESRGAN-class model reconstructs plausible detail and smooths 5-bit noise, which can look best on painted walls and portraits. It can also alter palette, hallucinate texture patterns, and treat tile seams as real structure. Use it only after rect masking and human review.

Recommended pairing for the user's pipeline:

- **World pages:** 4x edge-directed kernel by default, model tier optional, plus mips, anisotropic filtering, and a small negative LOD bias.
- **Sprite pages:** 4x alpha-aware edge-directed kernel with hard alpha.
- **HUD and fonts:** source tier with nearest.
- **Present pass:** optional CAS, default 0, only after the upscaled tier.

### 1.1.5 Exact WGSL compute and render-to-texture design

Pass pipeline per page (all steps are one-time per cache entry):

1. **Input upload.** Decode the `A1R5G5B5` page on CPU as today (`src/render3d/pages.rs` decode) into RGBA8 with alpha 0 or 255. Create a 256x256 `Rgba8Unorm` texture with `TEXTURE_BINDING | COPY_DST`. Keep it as the source fallback. No sampler is needed for the upscale pass if the shader uses `textureLoad`.
2. **Upscale pass (compute recommended).**
   - Output texture: `N x N`, `Rgba8Unorm`, `mip_level_count = 1 + log2(N)`, usage `STORAGE_BINDING | TEXTURE_BINDING | COPY_SRC`.
   - Bind group 0: source sampled texture, output storage texture (`texture_storage_2d<rgba8unorm, write>`), optional uniform with `scale` and `source_size` for multi-tier shader reuse.
   - Dispatch: workgroup size 8x8; `ceil(N / 8)` groups in X and Y. wgpu 31 bind groups carry these two textures, and no vertex buffer or render pass is needed.
   - Coordinate mapping for full-page scaling: for output pixel `p = (x, y)`, source coordinate is `s = (vec2<f32>(p) + 0.5) / f32(Y) - 0.5` in source-texel units. `Y = N / 256` is 2, 4, or 8. If an atlas rect mask is passed, it is in the same source-texel units and multiplied by `Y` for output.
   - Kernel core (shader tier): load the center source texel and 8 neighbors with `textureLoad(src, clamp_coord, 0)`. Map the fractional offset inside the source texel to an edge blend weight, using neighbor color difference as the edge mask. Keep flat interiors exactly at the center color. Alpha: either use the center texel alpha as binary 0 or 255, or compute coverage from the four nearest source texels and threshold at 0.5. Never let a transparent texel contribute RGB. Pre-multiply color by alpha inside the kernel, then un-premultiply the final opaque color.
   - Kernel core (model tier): a small CNN or super-resolution network in one or more compute or fragment passes. Use tiled pages (for example 64x64 tiles with an 8-pixel overlap) to bound register and shared-memory use. Store feature maps in `Rgba16Float` or `Rgba32Float` if precision needs it.
3. **Mip generation.** For each level `k = 1..log2(N)`, dispatch a 2x2 box reduction from level `k-1` into level `k` with alpha-weighted color. `texture_storage_2d` cannot be created for a single mip level through the default view, so create one view per mip with `base_mip_level = k, mip_level_count = 1`. As an alternative, run a fragment pass sampling the previous level linearly into a color attachment for each mip.
4. **Bind groups and sampler.** Create one shared sampler per draw class:
   - world: `mag_filter: Linear`, `min_filter: Linear`, `mipmap_filter: Linear`, `anisotropy` 4 or 8, `lod_min_clamp: 0.0`, `lod_max_clamp: log2(N)`, `address_mode: ClampToEdge`;
   - sprites: linear (or nearest) with linear mips;
   - HUD, fonts, cursor: nearest with one mip level;
   - bind group per `(texture generation, sampler class)` cached alongside the texture.
   The scene shader stays `textureSample(scene_texture, scene_sampler, input.uv)` with no UV transform (`src/renderer/gpu.rs` lines 70-80). A bind group layout change is optional because the existing filtering sampler binding already accepts all of these samplers.
5. **Fragment alternative.** If an adapter lacks storage texture support for `Rgba8Unorm`, render one full-screen triangle into an `N x N` color attachment with `TEXTURE_BINDING` as the target usage. Use `textureLoad` in the fragment shader for integer taps. The math is identical. The rest of the design does not change.

What the UV wrapper does in this design: nothing per vertex. A resolver returns the `TextureId` of the ready tier (or the source tier while a job is pending). If a CPU-side kernel mask is needed, it takes `uv * 256.0` as source texels and `* Y` as output pixels, all in one small helper.

### 1.1.6 Cache key, invalidation, disk cache, and loading latency

- **Key.** `PageKey { source_id, source_hash, scale, kernel_id, kernel_version, alpha_mode, mips }`. `source_id` is the resolved source: global file path, level `bins.bin` path plus page index, or container `b16s.b16` path plus page index. Never key by material slot. Level containers override global slots and slots are reused between screens (`docs/notes/render3d-wave2.md` lines 8-33, `docs/reference/soulbringer-modern.md` lines 217-220).
- **Invalidation.** Any change to decoder, kernel, scale, alpha mode, or mip rule bumps `kernel_version` or `decoder_version`. The cache then ignores or deletes old entries. Source hash catches edited or replaced game files. Per-level working sets are resolved at level load, so no cross-level invalidation is needed beyond the hash.
- **VRAM only versus disk.** VRAM-only is simplest and works for shader tiers that take under about 1 ms per page (Estimate). It pays generation cost again every session and on every eviction. Disk cache is worth it for 1024/2048 tiers and mandatory for model tiers. Use one file per page, for example `cache/textures/v<version>/<kernel>/<scale>/<hash[0..2]>/<hash>.png` or a custom header plus raw RGBA8. Write to a temp file and rename for atomicity. Treat corrupt or wrong-size files as cache misses. No game data is stored, only derived output.
- **Startup and streaming latency.** Generate menu, HUD, cursor, and first-level pages synchronously during load. For world pages, enqueue visible tiles at level load and newly visible tiles during play; draw the 256 source tier until the upscaled tier is ready. Cap the queue (for example one page per frame or a time budget of 1 to 2 ms) so generation never causes a dropped frame. Prefer generating a page the frame before first use when the level camera bounds are known: the visible terrain bounds are deterministic from the camera target (`src/render3d/terrain.rs` visible bounds, `docs/notes/render3d-implementation.md` lines 128-136).
- **Config and fallback.** Add `texture.upscale.enabled`, `tier` (`source`, `2x`, `4x`, `8x`), `kernel`, `mipmaps`, `anisotropy`, `lod_bias`, `budget_mib`, and `disk_cache`. Default `enabled=false`. Requested tier -> smaller tier -> 256 source. If the compute pipeline cannot be created, log and keep 256. If the budget is exceeded, evict LRU pages that are not drawn in the current frame. Recreate on demand at the lower tier for one frame rather than failing.
- **Verification against `captures/original/`.** Original captures are 640x480 RGB565-style references of the D3D7 path. With the upscale tier on they are a visual art-direction reference, not a tolerance-2 equality gate. Keep the "off" mode equal to the current parity baseline. Build a separate upscale checkpoint set with captures at 1920x1080 and 2560x1440 for the hut view, road, dialogue, and inventory. For each crop, compare source tier, 2x, 4x, and 8x side by side against the original-capture crop scaled with nearest. Check palette drift, seam artifacts, alpha halos, and text sharpness. Keep HUD and font regions pixel-exact to the off mode by asserting a zero diff on those rectangles.

### 1.1.7 Pitfalls for this architecture

1. **8x is mostly wasted VRAM unless detail is synthesized.** At 1080p, 4x reaches about 1 texel per screen pixel on near tiles. 8x costs 4x more memory for a small visible gain with a shader kernel. Use 8x only for model output, 4K, or a few pinned close-up pages.
2. **No UV scaling is needed, so do not add one.** Multiplying UVs by Y would sample outside the page. The right hook is the texture resolver, not the vertex data.
3. **Atlas seams.** Terrain tiles are 64-texel quadrants with mirrored and shifted UVs (`docs/notes/map-format.md` lines 80-97). `.ty7` sprites are rects inside shared pages. A full-page kernel and mip reduction blend across those borders. An edge-directed kernel can create a visible line at a rect border. Keep kernels local (3x3 taps) and consider clamping taps inside a known rect when available.
4. **Alpha edges.** 1-bit alpha plus linear filtering or mips creates halos and turns any alpha above zero into opaque pixels under `AlphaTest::GREATER_ZERO`. Keep base-level alpha binary and use alpha-weighted color for mips and kernels.
5. **Filtering behavior and mips.** Raising the base level without mips still aliases at distance. Raising resolution without anisotropy still blurs or shimmers at grazing angles. Add mips in the same phase as the cache.
6. **Determinism and replay.** Shader kernels are deterministic. Model kernels may vary across drivers or backends. Cache model output on disk and test with the disk cache pinned.
7. **HUD and text.** Upscaling or filtering fonts and HUD tiles hurts parity and readability. Keep them on the source tier and nearest sampler.
8. **Generation hitches.** Synchronous generation of a 1024 or 2048 page inside a frame can stall. Pre-generate at level load or run an async budgeted queue with source-tier fallback.

### 1.1.8 Phased plan starting from the per-texture cache

1. **Phase A: source-tier infrastructure.** Resolver and cache keys, content hash, LRU budget, config keys, diagnostics. No pixels change.
2. **Phase B: mips and samplers.** Add mip chains to the source pages used by world draws and add trilinear, anisotropic, and LOD bias. Keep HUD and fonts point sampled. This fixes perspective minification before any upscale exists.
3. **Phase C: 2x compute cache.** Implement the compute upscale pass for 512x512 with a shape-preserving edge-directed kernel, alpha-weighted color, binary alpha, mip generation, and LRU. Verify determinism and 1080p visual gains. Ship as default when enabled.
4. **Phase D: 4x tier and disk cache.** Add 1024x1024 for 1080p and 1440p, plus optional disk cache and synchronous pre-generation at level load. Measure frame time and generation hitch.
5. **Phase E: optional 8x and model tier.** Add a model kernel behind the same cache with rect masking, offline pack generation, 8x output for 4K or close-ups, BC7 compression if VRAM is tight, and human review against original captures.

## 2. Soulbringer assets and constraints

### 2.1 Page inventory and sizes

| Fact | Value | Source |
|---|---:|---|
| `.b16` files | 580 | `docs/notes/b16.md` section "File inventory" |
| Raw `.b16` files (one 256x256 page) | 515 | `docs/notes/b16.md` |
| Container `.b16` files (`b16s.b16`, 129-byte header + N pages) | 65 | `docs/notes/b16.md` |
| Container pages | 968 (2 to 27 per container, all hashes distinct) | `docs/notes/b16.md` |
| Total `.b16` pages | 1,483 (515 + 968) | arithmetic from `docs/notes/b16.md` |
| Total `.b16` bytes | 194,388,161 | direct file check in this session (`515*131072 + 65*129 + 968*131072`) |
| `data/tpage*.bin` palette pages (8-bit 256x256) | 130 in `data/` | direct file check in this session |
| `data/tpage*.b16` pages | 18 in `data/` | direct file check in this session |
| `.ty7` files under install tree | 3,871 | direct recursive file count in this session |
| Each `.b16` page | 131,072 bytes = 256x256, 16 bpp | `docs/notes/b16.md` |

The `.ty7` files are text frame records, not images. Each record holds a `tpage` slot and UV corners into a texture page (`docs/notes/render-parity.md` section 3.4, `src/render3d/sprites.rs` lines 1-22). Image content lives in the `.b16` containers and `tpage*.b16` or `.bin` pages.

### 2.2 Pixel format and 1-bit alpha

- Format is `A1R5G5B5` little-endian. Bits are `V = (a << 15) | (r << 10) | (g << 5) | b` (`docs/notes/b16.md` section "Raw page layout").
- Over 515 raw pages, 70.21% of pixels have alpha bit set. 29.14% of words are exactly `0x0000`. 137 files are fully opaque. No file is fully transparent (`docs/notes/b16.md` line 58).
- The current decoder expands 5 bits to 8 with bit replication `(c << 3) | (c >> 2)` (`docs/notes/b16.md` line 60, `src/render3d/pages.rs`). The exact original formula is still an open question (`docs/notes/b16.md` open question 4).
- Each 5-bit channel has only 32 levels. Any filter produces intermediate 8-bit values that do not exist in the source palette. That is expected for upscaling, but it means upscaled output cannot be bit-exact with the source under tolerance 2.
- Alpha is binary. Linear filtering or a model that invents partial alpha creates soft halos around cutouts. The current shader tests alpha as `sampled.a * 255 > reference`, with `AlphaTest::GREATER_ZERO` for terrain, objects, sprites, and HUD (`src/renderer/gpu.rs` lines 57-79, `src/render3d/terrain.rs` lines 970-977, `src/render3d/sprites.rs` lines 861-866). With linear filtering, a border texel with alpha 0.5 passes the `> 0` test and blends. Upscaling must treat alpha explicitly:
  - keep alpha binary (threshold at 0.5) before mip and texture filtering,
  - filter color only from opaque texels (alpha-weighted or premultiplied), or
  - use premultiplied alpha in the upscale shader and unpremultiply at output.
- The HUD and terrain pages are mostly opaque. Sprite and character pages have transparent backgrounds (`docs/notes/b16.md` lines 59 and 78).
- Output can be quantized to RGB565 after rendering (`docs/notes/render3d-wave2.md` lines 35-40). Upscaling must stay in the same color pipeline and must not change the source decode.

### 2.3 Page layout: atlases, UV ranges, and tile structure

- Terrain cells store UV fixed point with `0x400000 = 1.0`, range `[0, 4)`. Page UV is `us / 0x1000000`. One cell is one world tile and samples a 64-texel quadrant of a 256x256 page when `us` spans 1 unit (`docs/notes/map-format.md` sections "Fixed-point UV encoding" and "Concrete decoded samples", `docs/notes/render-parity.md` line 171).
- Flat cells deliberately use shifted and mirrored UVs such as `us = [1, 2, 2, 1]` and `us = [3, 2, 2, 3]` (`docs/notes/map-format.md` lines 95-97). A single 256x256 page therefore holds several tiles, often mirrored copies. A whole-page upscaler sees tile borders, mirror seams, and mixed content as real edges.
- Special cells draw clipped polygons with `.spg` UVs and the `.spg` `tpage` (`docs/notes/render-parity.md` section 2.3, `docs/notes/render3d-implementation.md` lines 165-207).
- `.ob` models store UVs as pixel coordinates 0..255 and use `pixel / 256` (`docs/notes/render-parity.md` line 310, `docs/notes/render3d-wave2.md` lines 66-67). Model pages come from the level container when present (`docs/notes/render3d-wave2.md` lines 26-32).
- `.ty7` sprite records store four UV corners per pose frame into slots such as `ER1` pages `34..50` (`docs/notes/render-parity.md` lines 371-387, `src/render3d/sprites.rs` lines 374-485). `BODY.ty7` has 66 render blocks across `tpage` 34, 35, and 40 (`docs/notes/render-parity.md` line 387). Each page holds many small sprite rects side by side.
- Level containers override global pages. `levels/eriv/bins.bin` maps terrain slots 0..33 to a permuted page set, and slot 15 maps to level page 7 for the roof (`docs/notes/render3d-wave2.md` lines 8-33). Page identity must therefore include the container source, not only the slot number.
- Global terrain pages and level-local pages are both live in one frame. For `eriv`, terrain slots 0..28 resolve through the level `bins.bin`, while HUD pages come from `data/tpage73..89` and character pages come from `levels/eriv/ER1/b16s.b16` (`docs/notes/render-parity.md` section 2.4).

Consequence: upscaling operates on atlas pages. A content-aware model must not invent detail across rect borders or mirror seams. Either run the model on the whole page and accept that seams are treated as edges, or pass declared rects and mask borders.

### 2.4 Sampling, mipmaps, and wrap state today

| Area | Original game (D3D7) | Current OpenSoulbringer | Source |
|---|---|---|---|
| Terrain (bucket 0) | Point sampling | `FilterMode::Nearest` | `docs/notes/render-parity.md` line 271, `docs/notes/render3d-implementation.md` line 118, `src/render3d/terrain.rs` line 335 |
| Objects and sprites (bucket 2) | Linear state seed | Nearest in current code | `docs/notes/d3d7-adapter.md` line 174, `src/render3d/objects.rs` line 605, `docs/notes/render3d-wave3.md` lines 60-63 |
| HUD | Point for bucket 0, linear for bucket 2 sprites | Nearest for HUD quads | `docs/notes/d3d7-adapter.md` lines 170-176, `src/render3d/hud.rs` line 416 |
| Mip levels | Adapter stores mip count but ignores it | `mip_level_count: 1` | `docs/notes/d3d7-adapter.md` line 207, `src/renderer/gpu.rs` lines 335-349 |
| Address mode | D3D7 default is wrap. Authored terrain UVs stay inside the page | Clamp-to-edge for all samplers | `docs/notes/render3d-implementation.md` lines 118-121, `src/renderer/gpu.rs` lines 206-223 |
| LOD bias, anisotropy | Stage state 114 and 115 accepted and stored only | Not implemented | `docs/notes/d3d7-adapter.md` lines 186 and 235 |

Measured evidence from parity work:

- Objects sampled nearest improved the tolerance-2 diff (`68.17% -> 68.04%`) and matched the sharp reference texels better than linear (`docs/notes/render3d-wave3.md` lines 60-63).
- Linear filtering for all HUD quads made the right column diff worse (`51.71% -> 57.89%`) and the bottom bar worse (`67.64% -> 69.69%`). Nearest was better (`docs/notes/render3d-wave3.md` lines 45-46).
- HUD gold borders and gauge fills contain ±1 RGB565-step variants that direct nearest or bilinear sampling does not produce. The cause is likely filter or modulation state not yet identified (`docs/notes/render3d-wave3.md` lines 40-44 and 113-119).

Implication: the current 256 pages have no mips, so perspective minification of terrain and `.ob` walls aliases or shimmers. At higher output resolutions the same page is magnified further by nearest sampling, so texels look blocky. The "too pixelated or too blurry" complaint comes from these two opposite regimes in the same frame. A per-texture mip chain plus an upscaled base level addresses both regimes at once.

### 2.5 Constraints that change the design

1. **Perspective world geometry.** Terrain and `.ob` models are projected on the CPU and rasterized as screen-space triangles with depth (`docs/notes/render-parity.md` sections 1.3 and 2.5). A screen-space filter sees the already rasterized result. It cannot know the local texel density of each surface.
2. **UI and text must stay sharp.** The UI maps the 640x480 canvas to the output with `x * W / 640`, `y * H / 480`. Font pages are 5 px and 16 px glyph atlases (`docs/reference/soulbringer-modern.md` lines 282-289 and 361-366, `src/renderer/mod.rs` lines 17-21). A global blur or sharpen pass changes glyph pixels and breaks parity intent. Keep HUD, font, and cursor on a pixel-exact path unless the user enables an upscale tier for them.
3. **1-bit alpha cutouts.** Filtering needs alpha-aware handling, as described in section 2.2.
4. **Atlas borders.** Bilinear or mip sampling at a tile rect edge reads the neighboring tile in the same page. This applies to mips even when the base tier is exact. A safe mip build should not average across alpha edges without color weights, and authors must keep rect UVs inside tile interiors. Verify with edge pixels before shipping mips on sprite pages.
5. **Slot reuse and level overrides.** The engine reuses slots across screens and overrides level slots from containers (`docs/reference/soulbringer-modern.md` lines 217-220, `docs/notes/render3d-wave2.md` lines 8-33). Cache keys must use the resolved page source (file or container, page index or slot) and not the raw material slot.
6. **Determinism.** Replay frames must be byte-identical on repeat runs (`docs/notes/parity-harness.md` lines 123-125 and 171-173). An upscale cache must be deterministic for a given input hash, algorithm version, and tier. Avoid nondeterministic model kernels if the cache is part of a reproducible path.
7. **No compression feature today.** `device_descriptor()` requests `Features::empty()` with `Limits::default()` (`src/renderer/gpu.rs` lines 619-626). BC1, BC7, and other compressed formats need an explicit feature request and adapter support check.

## 3. Pipeline options and memory budget

### 3.1 Options

| Approach | When work runs | Cost model | Quality on 256x256 atlases and 1-bit alpha | Integration risk | Determinism and parity | Verdict |
|---|---|---|---|---|---|---|
| A. Whole-frame screen-space filter (sharp-bilinear, CAS, xBR style) in present pass | Every frame | One pass over output pixels. About 2.07 Mpx at 1080p per tap set | No new source detail. Acts on text, HUD, and world alike. Warps or sharpens font pixels. Cannot vary by page | Low. Present shader already exists (`src/renderer/windowed.rs` lines 23-83) | Deterministic, but changes every pixel and breaks tolerance-2 parity | Good as optional presentation style. Not the quality path |
| B. Per-texture mips plus trilinear and anisotropic filtering, no upscale | Once per uploaded page | Mip chain build per page. Per-pixel filtering at draw time | Removes distance shimmer and blur at grazing angles. Base level stays 256 and still looks blocky when magnified | Low. Needs sampler, bind group, and mip generation changes | Deterministic. Changes minified pixels only, but text and HUD can keep point sampling | Required foundation |
| C. Lazy per-texture 2x or 4x shader upscale cache | Once per page on first use | One compute pass per page (262 Kpx for 512, 1.05 Mpx for 1024), plus mip build. Memory in section 3.2 | Adds real texel resolution. A good shader can sharpen edges and smooth jaggies while keeping alpha binary. No semantic invention | Medium. New compute pipeline, cache keyed by page, eviction, config toggle | Deterministic per algorithm version | **Recommended default** |
| D. Lazy per-texture model upscale (super-resolution network) | Once per page on first use, async, or offline | Model inference per page. GPU time from tens to hundreds of ms per page is typical for ESRGAN-class models (Estimate, not measured). Async load or preprocessed pack avoids hitches | Best perceptual result on painted art. Can hallucinate detail, alter palette, or misread tile seams. Needs per-rect training or tiling for atlases | High. Model runtime or offline pack pipeline, versioned disk cache, memory budget | Deterministic only with a fixed model and fixed kernels or offline cache | Phase 4 tier behind the same cache |
| E. Pre-upscaled HD texture pack keyed by hash (Dolphin and PCSX2 style) | Offline authoring, load at startup or demand | Disk size, PNG decode, upload. Async load needed for large packs | Highest possible quality with hand or AI art. Requires assets per game version. Store size and licensing work | Medium to high. Needs pack format, hashing, async loader, memory cap | Deterministic once loaded | Good later delivery channel for C and D output |

### 3.2 VRAM and memory budget

Per-page size assumes RGBA8 base plus a full mip chain (`4/3` of base). "All" is 1,483 `.b16` pages. "Working set" is 60 live pages, about the size of one level (global terrain pages, HUD pages, one level container of 2 to 27 pages, and one character container of 2 to 27 pages). Estimates:

| Tier | Bytes per page | All 1,483 pages | 60-page working set |
|---|---:|---:|---:|
| 256 RGBA8, no mips | 256 KiB | 371 MiB | 15 MiB |
| 256 RGBA8 plus mips | 341 KiB | 494 MiB | 20 MiB |
| 512 RGBA8, no mips | 1 MiB | 1,483 MiB | 60 MiB |
| 512 RGBA8 plus mips | 1.3 MiB | 1,977 MiB | 80 MiB |
| 1024 RGBA8, no mips | 4 MiB | 5,932 MiB | 240 MiB |
| 1024 RGBA8 plus mips | 5.3 MiB | 7,909 MiB | 320 MiB |
| 2048 RGBA8 plus mips | 21.3 MiB | 31,637 MiB | 1,280 MiB |
| 512 A1R5G5B5 (16 bpp) plus mips | 683 KiB | 989 MiB | 40 MiB |
| 1024 A1R5G5B5 plus mips | 2.7 MiB | 3,955 MiB | 160 MiB |
| 512 BC1 plus mips | 171 KiB | 247 MiB | 10 MiB |
| 1024 BC1 plus mips | 683 KiB | 989 MiB | 40 MiB |
| 1024 BC7 plus mips | 1.3 MiB | 1,977 MiB | 80 MiB |

Notes:

- The full catalog at 1024 RGBA8 with mips (about 7.9 GiB) does not fit a normal VRAM budget with other game data. A 60-page LRU cache at 1024 needs about 320 MiB, which is reasonable for a modern GPU. At 512 it needs about 80 MiB.
- BC1 and BC7 require `Features::TEXTURE_COMPRESSION_BC`. The current device requests no features (`src/renderer/gpu.rs` line 622). BC1 has 1-bit alpha and fits cutout pages, but it can damage text and fine gradients. Use uncompressed RGBA8 for the live cache first.
- Texture dimension limit is 8,192 (`MAX_DIMENSION`, `src/renderer/config.rs` line 10, `src/renderer/gpu.rs` line 623). The intended tiers (512, 1024, 2048) are within the limit.
- Disk cache estimate: a 1024 RGBA8 PNG per page is usually smaller than the 4 MiB raw size for pixel art (Estimate). A zstd or lossless WebP container, or a custom header plus BC7 payload, is a later option. Version the cache with algorithm id, source hash, scale, alpha mode, and decoder revision.
- Startup pre-warm of the whole catalog at 512 costs about 371 MiB of stored data, or about 1.5 GiB compressed in memory if decoded. Lazy generation on first use is preferable.

### 3.3 What a per-page resolve must store

For each page, the cache entry needs: resolved source key (container path or file path, page index), source content hash, tier size, algorithm id and version, alpha mode, mip count, texture view, sampler bind group, last-use tick, and state (pending, ready, failed). Store the 256 source page only while a pending job needs it or as fallback. Evict least-recently-used ready entries when the budget is exceeded. Never evict the source page while a frame can still draw it.

## 4. Filtering and sharpening companions

### 4.1 Mipmaps, LOD bias, and anisotropic filtering

- Trilinear filtering picks between mip levels and blends them. Without mips the GPU still chooses a LOD, so a page with one level aliases when minified. Adding mips is the single highest-value change for the 3D world.
- A negative LOD bias (sharper, uses a larger level) can be exposed as a style slider in the range -1.0 to 0.0. The source pages are 256x256, so a bias toward level 0 increases aliasing.
- Anisotropic filtering (4x or 8x, 16x optional) keeps ground tiles and oblique house walls sharp at grazing angles. D3D7 stage states 114 and 115 already exist as stored fields (`docs/notes/d3d7-adapter.md` line 186), so this fits the adapter model. In wgpu the sampler needs `anisotropy: AnisotropicFiltering::From(4)` and `max_anisotropy`, with `mag_filter`, `min_filter`, and `mipmap_filter` set to `Linear`. Check the adapter's `max_anisotropy` limit.
- Keep point sampling for fonts, cursor, and HUD text unless a separate HUD upscale option is on. The parity notes show nearest beats linear for HUD (`docs/notes/render3d-wave3.md` lines 45-46).
- For 1-bit alpha pages, build mips from the upscaled color with alpha-aware averaging. A plain box filter blends transparent black or transparent bright colors into edges. The current shader also treats any alpha above zero as opaque after alpha test, which turns soft mip alpha into halos. Options: alpha-weighted color, premultiplied alpha, or discard when alpha is below 0.5 in upscale mode.

### 4.2 CAS and RCAS

AMD FidelityFX Contrast Adaptive Sharpening (CAS) combines optional scaling with adaptive sharpening in one pass (`https://gpuopen.com/fidelityfx-cas`, `https://learn.microsoft.com/en-us/samples/microsoft/xbox-gdk-samples/amdfidelityfxcas`). It analyzes local contrast and sharpens low-contrast areas less, which limits halo amplification. RCAS is the sharpening stage used with FidelityFX Super Resolution (`https://gpuopen.com/fidelityfx-cas`).

Use for Soulbringer:

- CAS or RCAS is a good optional **present-pass** sharpener after the renderer output is scaled to the window. It is one pass, deterministic, and easy to disable.
- CAS-style sharpening at 640x480 or 1024x768 output can over-sharpen single-pixel font strokes and 1-bit sprite edges. Apply it only to the world region, or gate it behind a strength value with a default of 0 for parity output.
- CAS does not add detail. It cannot replace a per-texture upscale that raises the base level above 256.

### 4.3 Sharp-bilinear present pass

`PresentOptions` already has `keep_aspect`, `integer_scale`, and `sharp_bilinear` (`src/renderer/windowed.rs` lines 85-105, `src/config/mod.rs` lines 367-372). The sharp-bilinear shader keeps texels flat inside their footprint and blends only near texel borders (WGSL at `src/renderer/windowed.rs` lines 67-82). This is the same approach as the RetroArch sharp-bilinear shader family (`https://github.com/rsn8887/Sharp-Bilinear-Shaders`).

Limits:

- It fights "pixel wobble" and uneven pixel size for a fixed low-resolution canvas scaled to a larger window. It does not change what the game renders.
- Soulbringer already renders at the requested output size (`src/renderer/mod.rs` lines 17-20). Screen geometry and UI are scaled from the 640x480 canvas before rasterization. A present-pass shader therefore sees already-scaled output, not a 480p image. Sharp-bilinear helps only when the output is set to 640x480 or another low canvas and then scaled to the window.
- Recommendation: keep sharp-bilinear and integer scale as presentation options. Do not count them as texture upscaling.

### 4.4 Frame-time budget at 60 fps

Frame budget is 16.67 ms. Estimates for a modern discrete GPU or recent integrated GPU (Estimate, not measured on this machine):

| Output | Pixels | Present-pass linear or sharp-bilinear copy | CAS or RCAS pass | Per-frame texture-cache work if fully async |
|---|---:|---|---|---|
| 640x480 | 0.31 M | Well below 0.2 ms | Below 0.2 ms | None in steady state |
| 1024x768 | 0.79 M | Below 0.3 ms | About 0.2 to 0.4 ms | None |
| 1920x1080 | 2.07 M | About 0.2 to 0.5 ms | About 0.3 to 0.8 ms | None |

The real frame cost is in the 3D scene (terrain triangles, objects, sprites, HUD) and in readback. The current headless `end_frame` reads the full frame to CPU and polls the device on every frame (`src/renderer/mod.rs` lines 506-512, `src/renderer/gpu.rs` lines 467-532). For live windowed play this readback is far more expensive than any upscale pass. Confirm that the window path does not read back every frame before optimizing shaders.

One-time upscale cost:

- A 256->512 compute upscale writes 262,144 pixels. A 256->1024 pass writes 1,048,576 pixels. A 16-tap compute shader is trivial per page (Estimate: well under 1 ms per page on a discrete GPU). An ESRGAN-class model is much heavier (Estimate: tens to hundreds of ms per page). Generate shader tiers synchronously on first demand if the measured hitch is under one frame, or in a worker queue with the 256 fallback displayed until ready.
- Budget one page in flight per few frames to avoid hitches. Pre-generate HUD and menu pages at level load, and lazily generate world pages as they enter the visible tile radius.

## 5. Retro and emulator ecosystem practice

| Source | Practice | Lesson for OpenSoulbringer |
|---|---|---|
| RetroArch and libretro slang shaders: xBR, xBRZ, ScaleFX, SABR, MMPX, pixel_aa, sharp-bilinear (`https://deepwiki.com/libretro/slang-shaders/5.1-pixel-art-edge-smoothing-algorithms`, `https://github.com/libretro/slang-shaders`, `https://github.com/libretro/glsl-shaders/blob/master/pixel-art-scaling/shaders/pixel_aa/pixel_aa.glsl`) | Rule-based pattern scalers and anti-aliased point scalers run as multi-pass fragment shaders over the whole emulator framebuffer. xBR family detects edges and blends along them. pixel_aa keeps texels sharp and blends only near edges | Good for 2D pixel art at fixed scale. On Soulbringer they would run on the final frame, mix 3D terrain with UI text, and break parity. Useful as the algorithm kernel for a per-texture 2x tier on sprite pages, not as a global pass |
| Sharp-bilinear presets (`https://github.com/rsn8887/Sharp-Bilinear-Shaders`) | Integer prescale plus bilinear prescale removes pixel wobble and keeps pixels mostly sharp. Trivial cost, 60 fps on weak hardware | Already implemented in the present pass. Keep as a display option |
| libretro sampling guidance (`https://github.com/libretro/slang-shaders`) | Nearest sampling with non-integer scale gives unstable texel picks. Integer scale to an offscreen framebuffer, then smooth upscale, is more stable | Confirms the value of a fixed 2x or 4x texture tier followed by linear or anisotropic sampling, instead of sampling 256 pages at fractional scales |
| ScummVM scalers (`https://docs.scummvm.org/en/latest/advanced_topics/understand_graphics.html`, `https://github.com/scummvm/scummvm/blob/master/doc/docportal/advanced_topics/understand_graphics.rst`) | Software scalers include Normal 2x/3x/4x, HQ2x/3x (table-based anti-aliasing), Edge2x (edge-directed). Software scalers carry a speed penalty. OpenGL mode can let the GPU stretch with bilinear or nearest | Table and rule scalers are CPU-era solutions. For a 2000-era game with 1,483 pages, GPU per-page upscale beats per-frame software scaling. Keep normal nearest as the zero-cost fallback |
| OpenTTD zoom sprites (`https://github.com/OpenTTD/OpenTTD/blob/master/src/spritecache.cpp`, `https://github.com/OpenTTD/OpenTTD/blob/master/src/zoom_func.h`) | The game pre-stores or derives multiple zoom levels of each sprite in its sprite cache, so each sprite has a tier for the zoom it draws at | Validates the multi-tier, per-sprite cache concept. A tier per page (256, 512, 1024) is the same idea with one generate step per page |
| Dolphin custom textures and resource packs (`https://github.com/dolphin-emu/dolphin/blob/master/docs/ResourcePacks.md`, `https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoCommon/Assets/TextureAssetUtils.cpp`, `https://deepwiki.com/dolphin-emu/dolphin/7.2-resource-packs-and-graphics-mods`) | Textures are replaced by game id and texture identity. PNG and DDS are supported. Custom mip levels load from `_mipN` files for DDS and PNG. Custom textures also carry wrapping and filtering metadata. Prefetch loads a whole pack at startup | Adopt hash-based identity and optional custom mip files from the start. Make prefetch optional because VRAM and load time grow with pack size |
| PCSX2 texture replacement (`https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacements.cpp`, `https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacements.h`, `https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacementLoaders.cpp`) | Replacements are keyed by texture hash and palette hash. DDS mips are loaded when present, and autogenerated mipmaps on compressed replacements are disabled with a warning. Asynchronous loading avoids stalls. The loader counts dumped, loaded, and pending textures | Use the same patterns: content hash key, explicit mip data, async loading with pending state, and counters for diagnostics. PCSX2 warns that compressed replacements need authored mips because the emulator cannot generate them for BC formats. wgpu can compute mips into BC7 only with extra work, so generate mips before compression |
| HD texture pack ecosystem notes (`https://gamingpcguru.com/hd-texture-packs-emulators-guide`, `https://pcs2bios.com/pcsx2-hd-texture-packs`) | Packs are version-specific because hashes change between releases. Large packs load gigabytes into RAM. Per-game settings are recommended | A generated cache is tied to decoder and algorithm versions. Version the cache directory and invalidate on change. Provide a size cap and a clear stats line |

Overall lesson: the emulator field splits into two families. Whole-frame pixel-art scalers are cheap and deterministic but operate after rendering. HD texture replacement is per-texture, cache-driven, hash-keyed, and mip-aware. Soulbringer needs the second family for the 3D world, with the first family kept only as a presentation style.

## 6. Verification methodology

### 6.1 Why the usual metrics mislead on pixel art

- PSNR and SSIM compare against a reference. For upscaling, no ground-truth high-resolution image exists. If the reference is a nearest-upscaled 256 page, PSNR and SSIM reward a blurry or identical-to-nearest copy and punish any edge-aware sharpening that adds plausible detail. Reviews also note that PSNR and SSIM favor smooth averages over perceptually sharp reconstructions (`https://openaccess.thecvf.com/content/CVPR2026/papers/Su_Bridging_the_Perception_Gap_in_Image_Super-Resolution_Evaluation_CVPR_2026_paper.pdf`, `https://openaccess.thecvf.com/content_ECCVW_2018/papers/11133/Blau_2018_PIRM_Challenge_on_Perceptual_Image_Super-resolution_ECCVW_2018_paper.pdf`).
- LPIPS measures distance in deep feature space and matches human preference better than PSNR on natural photos (`https://arxiv.org/abs/1803.05937`). It is not reliable as a sole gate for 5-bit color pixel art, sprites, and 1-bit cutouts. It can be sensitive to features and color ranges outside its training distribution, and reviews note adversarial sensitivity (`https://acta.imeko.org/index.php/acta-imeko/article/view/1679/2939`).
- SSE and PSNR also do not measure the defects players notice here: shimmer under motion, halo around cutouts, altered palette, and blurred text.

### 6.2 Practical gates for OpenSoulbringer

Use three layers instead of one score.

1. **Hard invariants (automated, must pass):**
   - The source 256 tier stays byte-identical to today when upscaling is off. Run the existing parity checkpoints unchanged.
   - Toggling upscaling on and then off returns the exact baseline frame hash. Check object lifetime and cache eviction with a stress test.
   - Determinism: generate the same page twice from a clean cache and compare bytes. Run two replay passes with upscaling on and compare frame hashes.
   - Alpha invariant on cutout pages: every output alpha is 0 or 255 in the upscaled base level. No opaque output pixel comes from a transparent source texel in flat regions.
   - Coverage invariant: every page has a cache entry after first use, and the cache never exceeds its byte budget.
2. **Per-page quality metrics against a held-out reference (for algorithm selection only):**
   - Build a small benchmark set from real pages: 10 terrain pages, 10 object pages, 10 character pages with cutouts, 5 HUD pages, 3 font pages.
   - For each page, produce a 2x or 4x target by downscaling a carefully chosen reference, or use hand-picked crops where the intended art is obvious. Compute PSNR, SSIM, and LPIPS as relative rankings between candidate kernels, not as absolute pass gates.
   - Add pixel-art-specific checks: palette drift (number of source colors changed beyond a tolerance), edge sharpness (mean gradient at edges), halo check (ringing near high-contrast edges), and seam check (difference across known tile and UV rect borders).
3. **Human visual comparison (the tie breaker):**
   - Compare side by side crops at 1:1 pixels against the original 640x480 capture and against nearest, sharp-bilinear, and each kernel.
   - Use the existing original captures under `captures/original/` (`map-eriv.png`, `hud-static.png`, `dialogue-ferryman.png`, `main-menu.png`, `load-game.png`) as the reference look for the art direction.
   - Add in-game captures at 1920x1080 for the Alis hut view, road view, a dialogue screen, and the inventory screen. Check text, sprite cutouts, roof tiles, and ground tiles separately.

### 6.3 Deterministic screenshots

The parity harness already pins determinism: it compares against original captures with a tolerance, requires a fixed seed and tick, hashes replay output, and requires two replays to be byte-identical (`docs/notes/parity-harness.md` lines 22-61 and 116-173, `tools/frame_diff.py`). The renderer itself produces byte-identical frames from the same draw stream on the same backend (`src/renderer/mod.rs` lines 28-30 and 344-349).

To keep screenshots deterministic with upscaling:

- Pin the cache in the test: start from a clean cache, generate all pages synchronously, then render. Do not allow async-ready timing to decide which tier draws.
- Record in the replay snapshot: upscale mode, scale tier, kernel id and version, mip and sample settings, alpha mode, anisotropy, LOD bias, and presentation options. Add these to the config registry and `parity_affecting` list when they change pixels (`src/config/registry.rs` lines 128-152, `src/config/snapshot.rs` lines 72-74).
- Use a separate profile, for example `upscale`, with its own golden captures under a new directory. Do not weaken or replace the original parity captures (`docs/notes/parity-harness.md` lines 123-125).
- For model tiers, record the model file hash and backend. A GPU model may differ across backends or drivers, so only the cache-file mode can promise byte-identical frames across machines.
- Use `--verify-determinism` on the new checkpoints and a CPU-side page hash test for every kernel.

## 7. wgpu 31 integration architecture

### 7.1 Current wgpu surface

- `wgpu = "31.0.1"` with features `std`, `dx12`, `vulkan`, `wgsl` (`Cargo.toml`).
- `TARGET_FORMAT = Rgba8Unorm`, `DEPTH_FORMAT = Depth32Float`, alpha uniform stride 256 (`src/renderer/gpu.rs` lines 16-20).
- Shader samples `texture_2d<f32>` with one filtering sampler per texture. Each texture owns two bind groups, nearest and linear (`src/renderer/gpu.rs` lines 94-135 and 322-397).
- wgpu 31 API shapes already in use: `TextureDescriptor` with `view_formats` and `texture_binding_view_dimension`, `PipelineLayoutDescriptor` with `immediate_size`, `RenderPassDescriptor` with `multiview_mask`, `depth_write_enabled: Option<bool>`, `depth_compare: Option<CompareFunction>`, `texel_copy` types, `device.poll(wgpu::PollType::wait_indefinitely())` (`src/renderer/gpu.rs` lines 277-311, 335-349, 472-506).
- Renderer textures live in `Vec<TextureSlot>` with generation handles and a free list (`src/renderer/mod.rs` lines 106-109 and 718-777).
- The window path has two present pipelines, linear and sharp-bilinear, with a source-size uniform (`src/renderer/windowed.rs` lines 23-83 and 266-280).

### 7.2 Upscale pass: compute or fragment

| Aspect | Compute shader | Fragment pass to render target |
|---|---|---|
| Output flexibility | Any size, writes directly to a storage texture | Needs a render attachment and a fullscreen triangle |
| Mip generation | Separate pass per mip level, or a helper compute pass that writes storage views. wgpu has no automatic mip generator | Separate pass per mip level with a linear sampler |
| Bind layout | Storage texture write plus sampled texture or textureLoad. Use `textureLoad` with integer coordinates for deterministic taps | Filtering sampler plus fragment shader |
| Alpha and atlas work | Easy per-pixel neighborhood logic and rect masking | Same logic in a fragment shader |
| wgpu 31 details | Storage textures require `TextureUsages::STORAGE_BINDING` and a write-only storage format such as `Rgba8Unorm`. Check `max_storage_textures_per_shader_stage` and format support | Simpler. Works with the existing `TEXTURE_BINDING` usage |
| Recommendation | Use compute for the upscale kernel, because it maps directly to a page texture and keeps the main scene pipeline unchanged. Use a small fragment or compute pass for mip reduction | Acceptable fallback if storage texture support or format checks fail on an adapter |

Design points:

- Add `TextureUsages::STORAGE_BINDING` and `RENDER_ATTACHMENT` where needed to upscaled textures, or create them with `STORAGE_BINDING | TEXTURE_BINDING | COPY_SRC | COPY_DST`. `COPY_SRC` enables mip generation by render passes and PNG export for visual tests.
- Create a dedicated `mip_level_count` of `1 + floor(log2(size))` for upscaled pages and for 256 pages that opt into mips.
- Add samplers as shared resources, not per-texture: nearest clamp, linear clamp, linear mip clamp, linear mip repeat for terrain if parity requires wrap, and a trilinear anisotropic sampler. Bind group layout needs a sampler type that accepts filtering. Split layout if anisotropic or address mode varies per draw, or create one bind group per sampler mode per texture.
- Sampler cache: bind groups can be keyed by `(texture generation, sampler id)` to avoid recreating them each draw.
- Keep the vertex, depth, blend, and alpha-test pipeline unchanged. The scene shader only needs a mip-aware sampler and, if alpha mode changes, an alpha-test threshold parameter in the existing alpha uniform (currently `compare`, `reference`, `enabled`, padding at `src/renderer/gpu.rs` lines 48-80).

### 7.3 Cache and keying

- Key type: `PageKey { source: PageSource, page: u32, tier: Tier, kernel: KernelId, kernel_version: u32, alpha_mode: AlphaMode }`. `PageSource` is an enum for a global file path, a level `bins.bin` slot, or a `b16s.b16` container page. Hash resolved page bytes with SHA-256 or a fast 128-bit hash to detect content changes and slot reuse.
- The current upload paths are `TextureCache::upload_page` in `src/render3d/pages.rs` (line 308) and `SpriteCache::upload_slot` in `src/render3d/sprites.rs` (line 815), plus HUD and cursor uploads in `src/render3d/hud.rs`. Route all of them through one resolver function that returns the texture handle for the active tier. HUD and font call sites can pass `Tier::Source` to stay exact.
- Keep the `Renderer` API backward compatible: add a `create_texture_rgba_with_mips` or an upscale module method that takes RGBA8 source data and returns a `TextureId` at the chosen tier. Existing tests and callers do not change.
- Eviction: track `last_used_frame` per entry. On insert past the budget, evict the oldest entry that is not used in the current frame. If a page is drawn after eviction, regenerate from source and accept one frame at the lower tier. Avoid invalidating `TextureId` values that are still in recorded draw commands.

### 7.4 Config toggle and fallback

- Add keys under a new section or under `display`, for example `texture.upscale.enabled`, `texture.upscale.tier` (`off`, `2x`, `4x`), `texture.upscale.kernel` (`shader_sharp`, `model`), `texture.upscale.mipmaps`, `texture.upscale.anisotropy`, `texture.upscale.lod_bias`, `texture.upscale.budget_mib`, and `present.cas_strength`. Follow the existing registry pattern (`src/config/registry.rs` lines 128-152) and snapshot mapping (`src/config/snapshot.rs` lines 72-74).
- Default all new keys to off or to source behavior so parity profiles keep their hashes.
- Fallback chain: requested tier -> lower tier -> 256 source. If the compute pipeline cannot be created on an adapter, log a warning and keep the source tier. If a disk cache file is corrupt or has an old version, delete or ignore it and regenerate.
- Expose cache stats (entries, bytes, hit rate, generation time) for diagnostics and tests.

### 7.5 TAA and temporal concerns

Do not add temporal anti-aliasing or temporal upscaling. The original renderer is deterministic, uses CPU screen-space projection, and draws sorted screen-space sprites with alpha test (order table, `docs/notes/d3d7-adapter.md` lines 164-186). Replays must produce byte-identical frames. Temporal accumulation would depend on history across frames, smear moving sprites and snow particles, and break the replay hash. Upscaling is per texture and stateless per frame, so it has no temporal component.

## 8. Phased plan

### Phase 0: Baseline and instrumentation

- Record baseline frame hashes for the existing checkpoints and add a small benchmark page set under a temp or fixture directory. Do not commit game data.
- Add a page registry or resolver that prints, for one frame, each drawn material's resolved source: container file, page index or global file, and slot. This exposes slot reuse and overrides.
- Add config keys and snapshot fields for upscale settings with defaults off. Keep parity checkpoints on the old profile.

Acceptance: existing tests pass. The resolved-source log matches the known `eriv` override map. Off mode draws the same frame hash as today.

### Phase 1: Mip chain, sampler modes, and world filtering

- Upload base pages with a full mip chain built by alpha-aware reduction (a small compute or render pass). Keep fonts, cursor, and HUD on point sampling with one mip level.
- Add sampler variants: nearest clamp, linear clamp, linear mip clamp, trilinear clamp, and anisotropic variants. Use the existing per-draw `FilterMode` and a new sampler selector for world terrain and objects only.
- Add an in-game or CLI switch to pick sampler mode. Compare against the original captures: world diff at 640x480 must not get worse at tolerance 2 in the default profile. In upscale profiles, verify reduced temporal shimmer with a two-frame camera move capture.

Acceptance: default profile is byte-identical. The mip-enabled profile removes visible shimmer on the road and roof at 1080p, and page border artifacts on sprite pages stay below the agreed threshold.

### Phase 2: Lazy 2x shader cache (recommended default upscale)

- Implement one compute upscaler for 256->512 with deterministic taps. Start with a sharp-bilinear or edge-directed kernel, preserve binary alpha, and work in expanded 8-bit color without palette requantization. Add a variant that handles `A1R5G5B5` cutouts with alpha-weighted color.
- Generate mips for the 512 result. Wire the cache with content hash, LRU budget, and first-use synchronous generation. Keep `Tier::Source` for font, cursor, and HUD pages.
- Add the 1024 tier behind the same kernel when the output height is 1080 or larger.
- Add a disk cache (lossless PNG or a simple custom container) keyed by content hash and algorithm version.

Acceptance: cache determinism test passes. Memory stays within budget. Two replay runs with upscale on are byte-identical. Side-by-side crops at 1080p on terrain, roof, and character pages show clear improvement over nearest. Font and HUD text stay pixel-identical to the source tier.

### Phase 3: Presentation and companion filters

- Add optional CAS or RCAS strength to the present pass after the upscale tier is active. Default strength 0. Keep sharp-bilinear and integer scale as they are.
- Expose anisotropy, LOD bias, and mip bias in config with conservative defaults.
- Verify frame time at 640x480, 1024x768, and 1920x1080 with the window path. Remove any per-frame readback from the live path if present.

Acceptance: measured frame time stays within the 60 fps budget on the target machine. Turning CAS to 0 restores the exact Phase 2 image.

### Phase 4: Content-aware model tier and HD pack support

- Define the cache entry file format first (header with source hash, tier, kernel id, version, alpha, mip count, then PNG or DDS or BC payload). Both an offline tool and a model runtime write the same format.
- Evaluate one lightweight super-resolution or pixel-art model on the benchmark page set. Run it per page or per declared rect with border tiling. Compare against Phase 2 with the metrics and human checks in section 6.
- Generate offline packs for the full catalog if VRAM and disk permit, and load pages asynchronously on first use with the Phase 2 tier as fallback.
- Keep the model tier opt-in and compatibility-check its output with the existing art direction.

Acceptance: model tier beats Phase 2 on the human crop review without palette drift, border artifacts, or non-binary alpha. Async load causes no dropped frames above the budget. Cache version changes invalidate cleanly.

## 9. Risks and open questions

1. **Original filter state is unresolved.** Terrain is point per the notes, while bucket 2 is nominally linear and objects and HUD measured better with nearest (`docs/notes/render3d-wave3.md` lines 45-63, `docs/notes/render-parity.md` line 522). Any sampler change can move the parity numbers. Keep parity mode on the current nearest path.
2. **Exact 5-bit expansion is open** (`docs/notes/b16.md` open question 4). Upscale kernels should accept decoder pixels as input and not change the decode.
3. **Atlas seams.** Terrain cells use mirrored and shifted 64-texel tiles. Page-level content-aware models will see artificial seams. Phase 2 must be tested on mirrored terrain tiles and `.ty7` rect borders.
4. **1-bit alpha with mips and linear sampling.** Any alpha above zero currently passes `AlphaTest::GREATER_ZERO`. Decide the alpha policy before enabling linear filtering on cutout pages.
5. **Texture identity.** Container slot overrides and slot reuse mean slot numbers are not stable keys (`docs/notes/render3d-wave2.md` lines 8-33, `docs/reference/soulbringer-modern.md` lines 217-220). Content hash plus source path is safer.
6. **Readback cost in the live path.** Headless `end_frame` reads back and polls every frame (`src/renderer/mod.rs` lines 506-512). Confirm what the windowed loop does before benchmarking upscale cost.
7. **No measurements yet for kernel time or model time.** All timings in section 4 are estimates. Measure them in Phase 2 on the actual D3D12 and Vulkan backends.

## 10. References

Local files:

- `docs/notes/b16.md`
- `docs/notes/map-format.md`
- `docs/notes/render-parity.md`
- `docs/notes/render3d-implementation.md`
- `docs/notes/render3d-wave2.md`
- `docs/notes/render3d-wave3.md`
- `docs/notes/d3d7-adapter.md`
- `docs/notes/renderer-implementation.md`
- `docs/notes/parity-harness.md`
- `docs/reference/soulbringer-modern.md`
- `src/renderer/mod.rs`, `src/renderer/gpu.rs`, `src/renderer/windowed.rs`, `src/renderer/config.rs`
- `src/render3d/terrain.rs`, `src/render3d/sprites.rs`, `src/render3d/objects.rs`, `src/render3d/hud.rs`, `src/render3d/pages.rs`
- `src/config/registry.rs`, `src/config/snapshot.rs`, `src/config/mod.rs`
- `Cargo.toml`, `tools/frame_diff.py`, `captures/original/`

External URLs:

- RetroArch slang pixel-art shaders: https://deepwiki.com/libretro/slang-shaders/5.1-pixel-art-edge-smoothing-algorithms
- libretro slang-shaders sampling guidance: https://github.com/libretro/slang-shaders
- pixel_aa shader: https://github.com/libretro/glsl-shaders/blob/master/pixel-art-scaling/shaders/pixel_aa/pixel_aa.glsl
- Sharp-bilinear shaders: https://github.com/rsn8887/Sharp-Bilinear-Shaders
- ScummVM graphics settings: https://docs.scummvm.org/en/latest/advanced_topics/understand_graphics.html
- ScummVM graphics source doc: https://github.com/scummvm/scummvm/blob/master/doc/docportal/advanced_topics/understand_graphics.rst
- OpenTTD sprite cache: https://github.com/OpenTTD/OpenTTD/blob/master/src/spritecache.cpp
- OpenTTD zoom helpers: https://github.com/OpenTTD/OpenTTD/blob/master/src/zoom_func.h
- AMD FidelityFX CAS: https://gpuopen.com/fidelityfx-cas
- CAS sample integration notes: https://learn.microsoft.com/en-us/samples/microsoft/xbox-gdk-samples/amdfidelityfxcas
- Dolphin Resource Packs: https://github.com/dolphin-emu/dolphin/blob/master/docs/ResourcePacks.md
- Dolphin texture asset utils: https://github.com/dolphin-emu/dolphin/blob/master/Source/Core/VideoCommon/Assets/TextureAssetUtils.cpp
- Dolphin resource pack overview: https://deepwiki.com/dolphin-emu/dolphin/7.2-resource-packs-and-graphics-mods
- PCSX2 texture replacements: https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacements.cpp
- PCSX2 replacement header: https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacements.h
- PCSX2 replacement loaders: https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacementLoaders.cpp
- HD texture pack overview: https://gamingpcguru.com/hd-texture-packs-emulators-guide
- PCSX2 pack guide: https://pcs2bios.com/pcsx2-hd-texture-packs
- LPIPS paper: https://arxiv.org/abs/1803.05937
- Super-resolution metric review: https://acta.imeko.org/index.php/acta-imeko/article/view/1679/2939
- Perceptual super-resolution evaluation: https://openaccess.thecvf.com/content/CVPR2026/papers/Su_Bridging_the_Perception_Gap_in_Image_Super-Resolution_Evaluation_CVPR_2026_paper.pdf
- PIRM 2018 perceptual SR challenge: https://openaccess.thecvf.com/content_ECCVW_2018/papers/11133/Blau_2018_PIRM_Challenge_on_Perceptual_Image_Super-resolution_ECCVW_2018_paper.pdf
