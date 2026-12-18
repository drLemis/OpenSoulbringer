# Live texture upscaling: consolidated decision note

Date: 2026-12-18. Decision note for `E:\Code\OpenSoulbringer`. It consolidates three research notes:

- `docs/notes/texture-upscale-pipeline.md` (pipeline, memory, verification, wgpu 31 plan)
- `docs/notes/texture-upscale-classic-shaders.md` (classic and spatial kernels, integration shape)
- `docs/notes/texture-upscale-neural-modern.md` (neural, ML, and temporal options)

No source code, game file, or configuration file was changed. All numbers and claims come from those three notes. No measurements were taken on this machine. Estimates keep their source labels.

## 1. Problem and proposed architecture

Soulbringer texture pages are 256x256 `A1R5G5B5` images with 1-bit alpha. The `.b16` catalog has 1,483 pages (515 raw pages and 968 container pages). `.ty7` sprites are not images. They are records with atlas subrects that point into shared pages. The current renderer uploads each page as `Rgba8Unorm` with one mip level and samples with nearest or linear filtering. At high output resolutions, world terrain and `.ob` textures look blocky up close and shimmer or alias at distance.

The user proposed this architecture:

- Read the original 256x256 page.
- Upscale it once to a larger page (for example 2048x2048, 8x).
- Cache the upscaled result per texture.
- Tell the UV wrapper and renderer that the texture is scaled by factor Y so geometry samples it correctly.

The problem has two opposite regimes in one frame. Magnified surfaces need more texels. Minified surfaces need mipmaps and anisotropic filtering. A per-frame screen-space filter cannot separate terrain, sprites, and HUD text.

### Scope boundary

This feature is **texture upscaling only**. It operates on individual source texture pages (256x256 `.b16` pages and the pages referenced by `.ty7` sprites) and produces larger cached page textures resolved by per-page identity. It does not change the present blit, output-frame resolution, or fullscreen post-processing.

Explicitly **out of scope** and not part of this feature:

- Whole-frame/present-pass upscalers (FSR, NIS, Anime4K frame modes, DLSS, XeSS, temporal reconstruction).
- Whole-frame sharpeners or presentation filters (CAS, RCAS, sharp-bilinear, integer-scale blit changes).
- Screen-space shader chains applied after rendering.

The source notes record those frame-level options for completeness only. They are rejected here and must not be added under the texture upscaling feature.

## 2. Verdict on the proposal

**Feasible and recommended as the core architecture, with three corrections.** Sources: `texture-upscale-pipeline.md` section 1.1.1, `texture-upscale-classic-shaders.md` "Assessment of per-texture 8x cached upscale proposal", `texture-upscale-neural-modern.md` "Assessment of per-texture 8x cached upscale proposal".

1. **The UV scale factor is not needed for normalized 0..1 UVs.** Every GPU draw path already uses page-normalized UVs in `0..1`. Terrain high-word UVs, `.ob` `pixel / 256` UVs, `.ty7` atlas subrects, and HUD subrects all divide by 256. Replacing a 256 page with a 2048 page that covers the same page keeps the same UVs. The hook is a texture resolver that returns the cached texture handle. Multiplying normalized UVs by Y samples outside the page. The scale factor is needed only in texel-space helpers: half-texel offsets, subrect insets, mip LOD, derivative thresholds in texel units, texel-space wrap, rect-aware kernel masks, atlas repacking, and CPU helpers that map UV to source pixels. Store both `logical_size = 256` and `storage_size = 256 * factor`.
2. **Do not default to 8x (2048x2048).** One 2048 RGBA8 page is 16 MiB and 21.3 MiB with mips. All 1,483 pages need about 23.7 GiB, or 31.6 GiB with mips. A 60-page working set needs about 1.28 GiB with mips. A 4x (1024) page is 4 MiB, or 5.3 MiB with mips. A 60-page working set at 4x with mips needs about 320 MiB. Lazy generation with an LRU budget is mandatory. Most of the 8x space is wasted unless the kernel synthesizes real detail.
3. **The kernel matters more than the scale factor.** Bilinear, Lanczos, and unsharp mask at 8x still look soft or ring. Rule-based pixel-art kernels reshape edges but add no detail. mips and anisotropic filtering do as much for the 3D world as the base-level upscale. At 1080p, a near terrain tile covers roughly 200 to 390 pixels and a `.ty7` part covers roughly 190 to 380 pixels (Estimate). That is a 3x to 6x span, so 4x reaches display resolution and 8x mostly exceeds it.

## 3. Comparison matrix

### 3.1 Algorithm kernels

Sources: `texture-upscale-classic-shaders.md`, `texture-upscale-pipeline.md` sections 1.1.4 and 4.

| Kernel | Native scale | Palette / alpha | Fit for Soulbringer 5-bit shaded pages | License | WGSL / wgpu risk | Optional? |
|---|---|---|---|---|---|---|
| Scale2x / EPX (AdvMAME2x) | 2x, 4x by chaining | Copies source colors. Preserves palette and binary alpha if RGBA-aware | Good on hard-edged sprites and glyphs. Rules fire rarely on shaded 5-bit content. Rounds 2:1 steps and adds no detail | GPL-2.0 reference. Clean WGSL port needs license review | Easy. 5 `textureLoad` reads. Handle alpha separately from hidden RGB | Yes, sprite-page candidate |
| MMPX | 2x only | Copies source colors. Alpha-aware in C port | Strong on crisp pixel art. Rule filter only. Chaining compounds artifacts. False lines on dithering or shaded content | MIT | Medium. Up to 25 reads and a long rule tree. Slang port drops alpha | Yes, 2x sprite tier |
| HQx (hq2x/3x/4x) | 2x, 3x, 4x | Blends, creates new colors. Slang port drops alpha | Poor for 5-bit shaded textures. README excludes photographic content. Blurs detail and smears text | LGPL-2.1-or-later | Harder. LUT texture or rule table, two passes, no native 8x | No by default |
| xBR-lv2 | Arbitrary (standalone), 3x preset | Blends. Slang port writes alpha 1.0 | Edge-only blending at 4x/8x. Interiors stay blocky. Halos and false edges on gradients. High tap cost | MIT | Medium-high. 21 taps and line-weight math | Experimental only |
| Super-xBR | 2x per pass, multi-pass | Blends. Slang port drops alpha | Multi-pass cost, 4x/8x by chaining. Similar to xBR | MIT | Multi-pass, not single shader | Experimental only |
| xBRZ | 2x to 6x CPU | Blends, alpha gradients | CPU only. No 8x. No single-pass shader | GPL-3.0 with MAME exception, shader port mixed MIT/GPL | Not practical in WGSL | No. License conflict |
| CAS | Sharpen 1x, scale up to 4x area | RGB only, no alpha, linear RGB | Present-pass sharpener after scaling. Does not add detail or shapes. Halos and noise amplification | MIT | Easy. 3x3 or 4x4 taps | No — frame/present-pass sharpening is out of scope |
| RCAS | Sharpen only | Optional alpha passthrough, linear RGB | Post-upscale sharpener. Does not scale or reconstruct shapes | MIT | Easy. 5-tap cross | No — frame/present-pass sharpening is out of scope |
| Sharp-bilinear / pixel-footprint filters | Arbitrary window scale | Pixel-footprint shaders create blend colors. pixel_aa is CC0, sharp-shimmerless is public domain, bandlimit-pixel is MIT | Keeps blocks sharp without shape rules. Fits continuous-tone 5-bit pages better than HQx/xBR. Still blocky at 4x/8x | Public domain / CC0 / MIT | Possible per texture with derivatives or a fixed virtual scale | No for frame use (out of scope); only a possible texture-page kernel |
| NEDI | 2x | Blends, no alpha | Natural-image target. Not real-time. Out of scope | LGPL-3.0 shader port | Not practical live | No |

### 3.2 Modern and neural options

Sources: `texture-upscale-neural-modern.md`, `texture-upscale-pipeline.md` sections 4.2 and 4.3.

| Option | Native output | Fit for Soulbringer pages | License | Cost / integration risk | Optional? |
|---|---|---|---|---|---|
| Anime4K (modes A/B/C, 3D US/AA shaders) | 2x per Upscale pass | Anime modes target line art and compression artifacts. 3D US shader targets 3D-rendered images and is the better page experiment. Can smooth dither or invent edges | MIT | `Anime4K-wgpu` pins wgpu 25 and needs `float32-filterable`. Extract shaders or upgrade for wgpu 31. Multiple compute passes | Yes, experiment |
| FSR 1 (EASU + RCAS) | Spatial, no native 8x | Frame scaler. Can run on a page because it is spatial. Expects anti-aliased input, so may ring or change dither. No native 8x | MIT | Hand-written WGSL. Low risk as present filter | No — frame scaler, out of scope; per-page use rejected |
| NIS | Spatial, 6-tap plus sharpen | Frame scaler. Repurposable on pages. Sharpening resampler only. Can halo on 5-bit edges | MIT | Hand-written WGSL. Low risk as present filter | No — frame scaler, out of scope; per-page use rejected |
| FSR 2 / FSR 3 / FSR 4, XeSS, DLSS | Temporal frame reconstruction | **Not applicable.** They need frame history, depth, jitter, and motion vectors. They reconstruct a frame, not a texture page. DLSS requires RTX, XeSS is closed binary, FSR 4 is AMD-specific | MIT (FSR), NVIDIA RTX license (DLSS), Intel Simplified Software License (XeSS) | Wrong layer and high cost | No |
| waifu2x | 2x core, 4x CLI | Weak to moderate. Trained on anime with JPEG noise. Denoise erases dither. MIT covers code, weights, and ONNX | MIT | ONNX weights available. Reports show about 0.8 to 2.5 s per image on a GTX 1070 CLI benchmark | Opt-in neural experiment only |
| Real-ESRGAN / Real-CUGAN | 2x or 4x | Poor. Heavy models with natural-image or anime priors. Over-smoothing, invented detail, palette drift | BSD-3-Clause / MIT | About 71 ms to 1.36 s per 256->1024 page on third-party benchmark. High scratch VRAM | No |
| 4x-PixelNDS | 4x | **Best domain match found.** Trained on NDS and retro 3D textures with RGB555 and dither. Immature: RGB only, single maintainer, safetensors only | WTFPL model card, base models WTFPL and CC0 | No ONNX file or runtime benchmark. Needs export and separate alpha path | Offline experiment only |
| SwinIR | 2x to 8x | Poor. Transformer trained on classical and natural SR. x8 checkpoint is about 65 MB | Apache-2.0 | Far too slow live | No |
| PixelForge | 4x | Not usable. Trained on CC0 photo textures, not pixel art | PolyForm Noncommercial 1.0.0 | Noncommercial license blocks MIT project use | No |
| FSRCNNX / ACNet / CuNNy | Usually 2x | Small real-time shader CNNs trained for line art or visual novels | GPL-3.0 / MIT / LGPL-3.0 | License varies. Needs review | No by default |

Runtime paths for a Windows Rust/wgpu engine (`texture-upscale-neural-modern.md` section 5):

- **Hand-written WGSL compute**: best fit and same device. No new dependency.
- **ONNX Runtime + DirectML via `ort`**: shortest path to any DX12 GPU for an arbitrary ONNX model. `ort` is `2.0.0-rc.15`, MIT or Apache-2.0. DirectML is in maintenance mode. Needs staging copies or unsafe interop because a wgpu texture is not shared through safe APIs. Native DLLs are about 12 MB, plus model files.
- **Anime4K-wgpu**: wgpu 25, version 0.1.0. Good shader source, not a drop-in dependency.
- **Burn `wgpu` + `burn-onnx` and `tract-wgpu`**: pure-Rust candidates that need a spike.
- **ncnn Vulkan FFI**: heavy C++ runtime and a separate Vulkan device.
- **CUDA / TensorRT and libplacebo**: rejected (vendor lock-in and no wgpu integration).

### 3.3 Pipeline approaches

Sources: `texture-upscale-pipeline.md` section 3.1, `texture-upscale-classic-shaders.md` "Recommendation for OpenSoulbringer", `texture-upscale-neural-modern.md` section 8.1.

| Approach | When work runs | Fit / quality | VRAM and perf | WGSL / wgpu risk | Optional? |
|---|---|---|---|---|---|
| Whole-frame present filter (sharp-bilinear, CAS, FSR 1, NIS) | Every frame | No new source detail. Affects text and HUD. Useful presentation style only. Present sharp-bilinear and integer scale already exist | One fullscreen pass. About 0.2 to 0.8 ms at 1080p (Estimate) | Low. Present shader exists | **Rejected — frame upscaling is out of scope** |
| Mips plus trilinear and anisotropic filtering | Once per uploaded page, then per draw | Removes distance shimmer and blur at grazing angles. Base level stays 256 and still looks blocky magnified | Small mip overhead. 4/3 of base size | Low. Sampler, bind group, and mip generation changes. Default path must keep one mip and nearest | Required foundation, can stay default-off in parity mode |
| Lazy per-texture 2x/4x shader cache (compute pass) | Once per page on first use | **Recommended default upscale.** Adds texel resolution and keeps alpha binary. Deterministic per algorithm version | 512 with mips: 80 MiB per 60-page set. 1024 with mips: 320 MiB per 60-page set. LRU budget and source fallback required | Medium. Compute pipeline, cache key by resolved source hash, eviction, invalidation on overwrite. Fragment pass is fallback if storage textures fail | Yes, QoL module, default off |
| Lazy per-texture neural cache | Once per page, async or offline, with versioned disk cache | Best perceptual result on painted art, but can hallucinate, drift palette, and misread tile seams. No model is trained for Soulbringer 5-bit pages at 8x | 70 ms to 1+ s first-use miss per page. One native 4x tenable with small model and offline pre-generation | High. ONNX DirectML via `ort`, staging copies, optional model pack, non-default Cargo feature, fixed tile geometry for determinism | Yes, later opt-in research tier |
| Offline HD texture pack keyed by content hash (Dolphin and PCSX2 style) | Offline authoring, load at startup or on demand | Highest possible quality with review. Delivery channel for shader or model output. Tied to decoder and algorithm versions | Disk size, PNG decode, async load, memory cap | Medium-high. Pack format, hashing, async loader | Yes, later delivery channel |

Memory reference for a 60-page working set (`texture-upscale-pipeline.md` section 1.1.3): 256 source 15 MiB, 512 with mips 80 MiB, 1024 with mips 320 MiB, 2048 with mips 1,280 MiB. BC7 needs `Features::TEXTURE_COMPRESSION_BC` and mips must be built before compression. The current device requests no features. Start with uncompressed RGBA8.

## 4. Recommendation and phased plan

**Recommendation: build live texture upscaling as an optional modular QoL feature, default off, with a lazy cached 2x/4x deterministic shader tier as the first upscale path and a later opt-in neural tier.** Keep nearest sampling and the exact current renderer path as the default. Sources agree on this shape: `texture-upscale-classic-shaders.md` "Recommendation", `texture-upscale-neural-modern.md` sections 8.1 and 8.2, `texture-upscale-pipeline.md` sections 1 and 8.

### Architecture contract

- **Isolation.** Put the feature in its own module (for example `qol::texture_upscale`). It owns config, cache, tier selection, alpha policy, budget, and any optional runtime. The core renderer exposes only small seams: a page resolver that returns the tier texture handle, storage metadata beside `TextureId`, and sampler or mip selection per page.
- **Exact off path.** When disabled, unavailable, or rejected, use the current `create_texture_*` functions, nearest sampling, clamp-to-edge, one mip level, and the current present blit. Allocate no cache textures and create no extra pipelines or bind groups. Omit disabled QoL settings from config snapshots so default hashes stay stable.
- **Fallback chain.** Requested tier -> smaller tier -> source 256 with nearest filtering. A failed pipeline, unsupported format, missing model, or over-budget page falls back to the source page and never fails startup.
- **Metadata.** Keep `logical_size = 256` for UV construction and `storage_size = 256 * factor` for storage work. Never multiply normalized UVs. Never pass storage width to a helper that expects 256-texel coordinates.
- **Scope.** Default scope is world and character `.b16` pages. `.ty7` sprites share pages and use the same cache key. Font pages, glyph atlases, cursor art, and small UI icons stay on source tier and nearest sampling.
- **Cache key.** Key by resolved source (file path, level container page, or `b16s.b16` page), source content hash, scale, kernel id and version, alpha mode, and mip count. Never key by material slot. Invalidate on `update_texture_rgba`, `upload_b16_page`, and `release_texture`.
- **Alpha.** Keep base-level alpha binary (threshold at 0.5). Use alpha-weighted or premultiplied color in kernels and mips. Do not let transparent RGB bleed into cutouts.

### Phased plan

1. **Phase A: foundation (source tier, mips, samplers).**
   - Add the resolver, config keys defaulting off, cache stats, and diagnostics. Add a resolved-source log.
   - Upload source pages with alpha-aware mip chains and add trilinear and anisotropic samplers for world terrain and objects. Keep HUD, fonts, and cursor nearest with one mip level.
   - Gate: default profile frame hash and `captures/original/` parity checkpoints are byte-identical. The mip profile reduces shimmer on road and roof at 1080p.

2. **Phase B: lazy cached 2x shader tier (recommended default when enabled).**
   - One compute upscaler for 256->512 with deterministic taps and a shape-preserving kernel for sprites and a low-cost crisp kernel for 5-bit shaded pages. Generate mips, preserve binary alpha, and add an LRU VRAM budget (for example 512 MiB default).
   - Resolve `Tier::Source` for font, cursor, and HUD. Add a content-hash key and one-page-per-frame or budgeted enqueue. Draw the source tier until a page is ready.
   - Gate: clean-cache byte determinism, two identical replay runs with upscale on, cache within budget, zero diff on HUD and font rectangles versus off. Side-by-side 1080p crops show clear improvement over nearest.

3. **Phase C: 4x tier and disk cache.**
   - Add 1024x1024 for outputs at 1080p and above, with pre-generation at level load and a versioned lossless disk cache (one file per page, atomic rename, ignore corrupt entries).
   - Gate: measured generation hitch and frame time at 640x480, 1024x768, and 1920x1080 within the 60 fps budget. Evict-and-regenerate returns the exact baseline.

4. **Phase D: later opt-in neural tier and HD pack.**
   - Define one cache entry file format first (header with source hash, tier, kernel id, version, alpha, mip count, then payload) so an offline tool and a runtime write the same format.
   - Evaluate one small 4x model on a benchmark page set: waifu2x with ONNX weights (MIT confirmed) or 4x-PixelNDS exported to ONNX (best domain match, unproven). Use ONNX Runtime with DirectML through `ort` behind a non-default Cargo feature and an optional model pack. Pre-generate offline and load asynchronously.
   - Mask or pad rect borders, handle 1-bit alpha separately, and keep the shader tier as fallback. 8x only for a small pinned set or 4K, with a strict cap and optional BC7.
   - Gate: neural tier beats the shader tier on human crop review without palette drift, border artifacts, or non-binary alpha. No dropped frames. Cache version invalidates cleanly.

### Verification gates against original captures

- **Hard invariants (automated):** off mode matches the pre-feature baseline byte for byte. On then off restores the exact frame hash. Same page generated twice is byte-identical. Replay runs with upscale on are byte-identical. Cutout base level has only alpha 0 or 255. Cache stays within its byte budget.
- **Per-page metrics (algorithm selection only):** PSNR and SSIM reward blur against nearest-upscaled references, and LPIPS is not reliable as a sole gate for 5-bit art. Use them for relative kernel ranking, plus palette drift, edge sharpness, halo, and seam checks on a small page benchmark set.
- **Human review (tie breaker):** side-by-side crops against `captures/original/` (`map-eriv.png`, `hud-static.png`, `dialogue-ferryman.png`, `main-menu.png`, `load-game.png`) and nearest- and linear-scaled source-page baselines. Add 1080p and 1440p captures for the hut, road, dialogue, and inventory views. Assert zero diff on HUD and font rectangles.
- **Separate profile:** use an `upscale` profile with its own golden captures. Do not weaken or replace the original parity captures. Record mode, tier, kernel version, mip and sample settings, alpha mode, anisotropy, and LOD bias in replay snapshots. For neural tiers, record model hash and backend.

## 5. Open questions and decisions needed

1. **Target tier:** 2x (512), 4x (1024), or both. 8x only for pinned close-up pages and 4K, or drop 8x from the plan. Default VRAM budget: 256, 512, or another value in MiB.
2. **Kernel policy for 5-bit shaded pages:** accept edge-directed shape rules on all pages, or use shape-preserving rules only on sprites and glyphs and a crisp non-shape texture kernel on terrain and objects. Which single kernel is the default shader tier.
3. **HUD, font, and cursor handling:** confirm they always stay on source tier with nearest sampling, or allow a separate opt-in HUD upscale tier. This affects text readability and parity gates.
4. **Neural tier wanted?** Decide whether to fund a research branch at 4x with ONNX DirectML and a model pack. If yes, pick waifu2x (clear license, ONNX, imperfect domain) or 4x-PixelNDS (best domain, unproven, needs export and alpha work). Decide whether an offline pre-generated pack is acceptable only.
5. **Atlas seam policy:** full-page kernels with local 3x3 taps and accepted seam risk, or rect masks and padded atlas cells at extra VRAM and layout work.
6. **Alpha policy under filtering and mips:** keep binary alpha with alpha-weighted color, or change blend policy. This choice interacts with `AlphaTest::GREATER_ZERO`.
7. **Config naming and location:** for example `texture.upscale.enabled`, `tier`, `kernel`, `mipmaps`, `anisotropy`, `lod_bias`, `budget_mib`, `disk_cache`, or a single `texture_upscale = "off" | ...` field. Confirm the keys and whether they are listed in `parity_affecting`.
8. **Open technical facts to measure:** actual texel-to-pixel ratios via UV derivatives at 1080p and 1440p, kernel time on D3D12 and Vulkan, and whether the windowed render loop reads back every frame.

## 6. Primary references

These URLs come from the three source notes.

- Scale2x rules and EPX equality: https://scale2x.it/algorithm , https://scale2x.it/scale2xandepx , https://github.com/amadvance/scale2x
- MMPX paper and source: http://jcgt.org/published/0010/02/04/paper.pdf , https://raw.githubusercontent.com/ITotalJustice/mmpx/master/mmpx.c
- HQx README: https://github.com/grom358/hqx
- xBR-lv2, Super-xBR, xBRZ: https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/xbr-lv2.glsl , https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/super-xbr/super-xbr-pass0.glsl , https://github.com/janisozaur/xbrz
- CAS and RCAS: https://github.com/GPUOpen-Effects/FidelityFX-CAS , https://gpuopen.com/fidelityfx-cas , https://raw.githubusercontent.com/godotengine/godot/master/thirdparty/amd-fsr2/shaders/ffx_fsr1.h
- Sharp-bilinear and pixel-footprint shaders: https://github.com/rsn8887/Sharp-Bilinear-Shaders , https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/pixel_aa/pixel_aa.slang , https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/sharp-shimmerless.slang
- libretro pixel-art shaders: https://deepwiki.com/libretro/slang-shaders/5.1-pixel-art-edge-smoothing-algorithms , https://github.com/libretro/slang-shaders
- FSR 1 manual and source: https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/ , https://github.com/GPUOpen-Effects/FidelityFX-FSR
- FSR 2 and FSR 3 temporal inputs: https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-temporal/ , https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-upscaler
- FSR 4: https://www.amd.com/en/products/graphics/technologies/fidelityfx/super-resolution.html , https://gpuopen.com/manuals/fsr_sdk/techniques/super-resolution-ml/
- NIS: https://github.com/NVIDIAGameWorks/NVIDIAImageScaling , https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideNIS.md
- DLSS: https://github.com/NVIDIA/DLSS/blob/main/doc/DLSS_Programming_Guide_Release.pdf , https://developer.nvidia.com/downloads/nvidia-rtx-sdks-license-23jan2023pdf
- XeSS: https://www.intel.com/content/www/us/en/developer/articles/guide/xe-super-sampling-developer-guide.html , https://github.com/intel/xess/blob/main/LICENSE.txt
- Anime4K and Anime4K-wgpu: https://github.com/bloc97/Anime4K , https://github.com/bloc97/Anime4K/blob/master/glsl/Upscale/Anime4K_3DGraphics_Upscale_x2_US.glsl , https://github.com/SegaraRai/anime4k-wgpu
- waifu2x: https://github.com/nagadomi/waifu2x , https://github.com/nagadomi/nunif/blob/master/waifu2x/docs/cli.md , https://github.com/nihui/waifu2x-ncnn-vulkan
- Real-ESRGAN and Real-CUGAN: https://github.com/xinntao/Real-ESRGAN , https://github.com/ZHCSOFT/Real-CUGAN
- 4x-PixelNDS: https://huggingface.co/ritpop/4x-PixelNDS
- SwinIR: https://github.com/JingyunLiang/SwinIR
- PixelForge: https://github.com/Priyanshu-Singh-git/pixelforge
- ONNX Runtime DirectML and `ort`: https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider , https://docs.rs/ort/latest/ort/ep/directml/struct.DirectML.html , https://github.com/microsoft/DirectML
- Emulator texture replacement practice: https://github.com/dolphin-emu/dolphin/blob/master/docs/ResourcePacks.md , https://github.com/PCSX2/pcsx2/blob/master/pcsx2/GS/Renderers/HW/GSTextureReplacements.cpp
- Super-resolution evaluation: https://arxiv.org/abs/1803.05937
