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

### Quality target

The goal is **reconstruction of the original artwork at higher fidelity**: smooth painted surfaces, clean edges, de-quantized 5-bit gradients, and plausible fine detail that looks like a higher-resolution re-creation of the source texture.

Rule-based pixel-art magnifiers (Scale2x/EPX, MMPX, HQx, xBR/xBRZ) are **not** the target output. They preserve or exaggerate the source block structure (a 256 blocky page becomes a 512/1024 blocky page with rounded steps) and add no detail. They are rejected as the primary result and can only serve as a cheap no-model fallback or preview.

The candidate paths for the actual target are:

1. **Neural super-resolution** per page (detail synthesis models such as Real-ESRGAN, waifu2x, 4x-PixelNDS, or a small custom/retrained model), producing a 4x/8x re-creation.
2. **Generative repaint** per page (img2img/tile-guided diffusion or a dedicated texture model) that reconstructs the art at high resolution while preserving layout and palette.
3. **Authored/human-reviewed HD texture pack** as the delivery channel for either model output, keyed per page by content hash.

Classic spatial shaders and mips remain useful only as supporting infrastructure: mips/anisotropic sampling on the resulting high-resolution pages, and alpha-safe filtering.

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
| Classic pixel-art shader tiers (Scale2x, MMPX, xBR, HQx) | Once per page on first use | Keeps or rounds block structure. **Rejected as target output** (not a fidelity reimplementation) | Cheap; VRAM 512: 80 MiB per 60-page set, 1024: 320 MiB | Low-medium. Compute pipeline, cache key, eviction | Only as optional preview/fallback |
| Lazy per-texture neural cache (super-resolution/generative) | Once per page, async or offline, with versioned disk cache | **Primary candidate for artwork reconstruction.** Reconstructs edges/detail and smooths 5-bit noise, but can hallucinate, drift palette, and misread tile seams. No model is proven for Soulbringer's art at 4x/8x | 70 ms to 1+ s first-use miss per page depending on model. One native 4x tenable with offline pre-generation or async queue | High. ONNX DirectML via `ort` or external generation, tiled inference, alpha handling, optional model pack, non-default Cargo feature | Primary path, opt-in QoL, default off |
| Offline HD texture pack keyed by content hash (Dolphin and PCSX2 style) | Offline authoring (model or artist), load at startup or on demand | **Primary practical delivery channel.** Highest possible quality with human review. Tied to decoder and model/algorithm versions | Disk size, PNG decode, async load, memory cap | Medium. Pack format, hashing, async loader, 1024/2048 pages with mips | Yes, opt-in QoL, default off |

Memory reference for a 60-page working set (`texture-upscale-pipeline.md` section 1.1.3): 256 source 15 MiB, 512 with mips 80 MiB, 1024 with mips 320 MiB, 2048 with mips 1,280 MiB. BC7 needs `Features::TEXTURE_COMPRESSION_BC` and mips must be built before compression. The current device requests no features. Start with uncompressed RGBA8.

## 4. Recommendation and phased plan

**Recommendation: build artwork-reconstruction texture upscaling as an optional modular QoL feature, default off. The output must be a higher-fidelity re-creation of the source art (neural super-resolution, generative repaint, or an authored HD pack), not block-preserving pixel-art scaling.** Keep nearest sampling and the exact current renderer path as the default. The practical path starts with an offline quality spike on representative real pages; if a model meets the visual bar, deliver it either as an offline pre-generated HD pack or as a lazy per-page cached neural tier behind a feature-gated runtime, with the source 256 page always as fallback.

### Architecture contract

- **Isolation.** Put the feature in its own module (for example `qol::texture_upscale`). It owns config, cache, tier selection, alpha policy, budget, and any optional runtime. The core renderer exposes only small seams: a page resolver that returns the tier texture handle, storage metadata beside `TextureId`, and sampler or mip selection per page.
- **Exact off path.** When disabled, unavailable, or rejected, use the current `create_texture_*` functions, nearest sampling, clamp-to-edge, one mip level, and the current present blit. Allocate no cache textures and create no extra pipelines or bind groups. Omit disabled QoL settings from config snapshots so default hashes stay stable.
- **Fallback chain.** Requested tier -> smaller tier -> source 256 with nearest filtering. A failed pipeline, unsupported format, missing model, or over-budget page falls back to the source page and never fails startup.
- **Metadata.** Keep `logical_size = 256` for UV construction and `storage_size = 256 * factor` for storage work. Never multiply normalized UVs. Never pass storage width to a helper that expects 256-texel coordinates.
- **Scope.** Default scope is world and character `.b16` pages. `.ty7` sprites share pages and use the same cache key. Font pages, glyph atlases, cursor art, and small UI icons stay on source tier and nearest sampling.
- **Cache key.** Key by resolved source (file path, level container page, or `b16s.b16` page), source content hash, scale, kernel id and version, alpha mode, and mip count. Never key by material slot. Invalidate on `update_texture_rgba`, `upload_b16_page`, and `release_texture`.
- **Alpha.** Keep base-level alpha binary (threshold at 0.5). Use alpha-weighted or premultiplied color in kernels and mips. Do not let transparent RGB bleed into cutouts.

### Phased plan

1. **Phase A: offline quality spike (no engine work).**
   - Decode a benchmark set of representative pages to PNG: terrain/road, roof, object, character cutout sprites, and a few portraits/HUD items (HUD stays excluded from shipping upscale, used only to judge the model).
   - Run candidate reconstruction models on the set: Real-ESRGAN x4plus, waifu2x, 4x-PixelNDS (export if needed), and a tile-guided diffusion img2img experiment if a model tier is not enough. Compare 4x outputs side by side with the source, nearest, and linear baselines.
   - Gate: model output clearly reads as a higher-fidelity re-creation (smooth surfaces, clean edges, preserved palette/layout, no invented text or broken cutouts). If no model meets the bar, stop or move to an authored pack; do not ship block-preserving scalers as the result.

2. **Phase B: runtime seam, cache, and fallback plumbing.**
   - Add the resolver, config keys defaulting off, cache stats, and diagnostics. Add a resolved-source log.
   - Define one cache/pack entry format (header with source hash, tier, kernel/model id and version, alpha, mip count, then payload) so an offline tool and a runtime write the same format.
   - Key by resolved source (file path, level container page, or `b16s.b16` page), content hash, tier, model/kernel version, alpha mode, and mip count. Never key by material slot. Fallback: requested tier -> smaller tier -> source 256 nearest.
   - Upload reconstructed pages with alpha-aware mip chains and trilinear/anisotropic samplers for world terrain, objects, and sprites. Keep HUD, fonts, and cursor on source tier and nearest.
   - Gate: default profile frame hash and `captures/original/` parity checkpoints are byte-identical; off mode allocates nothing and changes nothing.

3. **Phase C: delivery via HD pack or live on-demand neural tier.**
   - **Pack path (lowest runtime risk):** pre-generate 4x pages offline (or with human cleanup), store in a versioned lossless pack/disk cache, load asynchronously at level load with an optional memory cap. Runtime work is mostly a hash-keyed pack loader + texture resolver.
   - **Live path:** ONNX Runtime with DirectML through `ort` behind a non-default Cargo feature and optional model pack; tiled inference (64x64 tiles with overlap), RGB reconstructed from premultiplied/alpha-weighted input, binary alpha derived separately, async budgeted queue with source-tier fallback, versioned disk cache. Prefer pre-generation at level load so gameplay never stalls.
   - Gate: clean-cache determinism for the fixed pack/model; two identical replay runs with upscale on; cache within budget; zero diff on HUD and font rectangles versus off; side-by-side 1080p crops pass visual review; measured first-use hitch and frame time within 60 fps budget.

4. **Phase D: optional 8x/4K tier and compression.**
   - Only for close-up pages, 4K, or model output that genuinely adds detail. Strict cap, optional BC7 (requires `Features::TEXTURE_COMPRESSION_BC`), human review. No 8x cache for all pages.

### Verification gates against original captures

- **Hard invariants (automated):** off mode matches the pre-feature baseline byte for byte. On then off restores the exact frame hash. Same page generated twice is byte-identical. Replay runs with upscale on are byte-identical. Cutout base level has only alpha 0 or 255. Cache stays within its byte budget.
- **Per-page metrics (algorithm selection only):** PSNR and SSIM reward blur against nearest-upscaled references, and LPIPS is not reliable as a sole gate for 5-bit art. Use them for relative kernel ranking, plus palette drift, edge sharpness, halo, and seam checks on a small page benchmark set.
- **Human review (tie breaker):** side-by-side crops against `captures/original/` (`map-eriv.png`, `hud-static.png`, `dialogue-ferryman.png`, `main-menu.png`, `load-game.png`) and nearest- and linear-scaled source-page baselines. Add 1080p and 1440p captures for the hut, road, dialogue, and inventory views. Assert zero diff on HUD and font rectangles.
- **Separate profile:** use an `upscale` profile with its own golden captures. Do not weaken or replace the original parity captures. Record mode, tier, kernel version, mip and sample settings, alpha mode, anisotropy, and LOD bias in replay snapshots. For neural tiers, record model hash and backend.

## 5. Open questions and decisions needed

1. **Target tier:** 2x (512), 4x (1024), or both. 8x only for pinned close-up pages and 4K, or drop 8x from the plan. Default VRAM budget: 256, 512, or another value in MiB.
2. **Model family:** neural super-resolution (Real-ESRGAN, waifu2x, 4x-PixelNDS, a custom/retrained model), generative repaint (tile-guided diffusion), or an artist-assisted HD pack. Which path should the Phase A spike test first?
3. **HUD, font, and cursor handling:** confirm they always stay on source tier with nearest sampling, or allow a separate opt-in HUD/texture reconstruction. This affects text readability and parity gates.
4. **Delivery mode:** offline pre-generated HD pack (lower runtime risk, not live inference) versus live on-demand in-engine neural inference (feature-gated ONNX/DirectML runtime with disk cache). Is live in-engine inference required, or is a model-generated pack acceptable?
5. **Model choice and licensing:** Real-ESRGAN (BSD-3-Clause), waifu2x (MIT), 4x-PixelNDS (WTFPL/CC0 base, unproven, needs ONNX export), or a diffusion model. Confirm weight license acceptability and model-pack size limits.
6. **Atlas seam policy:** full-page kernels with local 3x3 taps and accepted seam risk, or rect masks and padded atlas cells at extra VRAM and layout work.
7. **Alpha policy under filtering and mips:** keep binary alpha with alpha-weighted color, or change blend policy. This choice interacts with `AlphaTest::GREATER_ZERO`.
8. **Config naming and location:** for example `texture.upscale.enabled`, `tier`, `kernel`, `mipmaps`, `anisotropy`, `lod_bias`, `budget_mib`, `disk_cache`, or a single `texture_upscale = "off" | ...` field. Confirm the keys and whether they are listed in `parity_affecting`.
9. **Open technical facts to measure:** actual texel-to-pixel ratios via UV derivatives at 1080p and 1440p, inference time per page on this machine, and whether the windowed render loop reads back every frame.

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
