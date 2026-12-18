# Texture Upscaling Research: Modern, Neural, and ML Options

Date: 2026-12-18. Scope: modern content-aware, neural, and ML-based upscaling for live use in OpenSoulbringer. Sources are official documentation, papers, repositories, and shader code. Numbers from other projects use their stated hardware and are not measurements of OpenSoulbringer. Arithmetic estimates are marked as estimates.

Related local evidence:

- `docs/notes/b16.md`: 515 raw `.b16` files and 968 container pages. Each page is 256x256 `A1R5G5B5` with 1-bit alpha.
- `docs/notes/content-audit.md`: 328 `.ty7` character profiles and 3,796 `.ty7` part files. `docs/notes/render-parity.md` states that `.ty7` parts sample shared page slots, for example the 17 `ER1` pages.
- `src/renderer/gpu.rs`: textures are `Rgba8Unorm` with one mip level. Both samplers use clamp-to-edge. Filtering is nearest or linear per draw.
- `src/renderer/windowed.rs`: the window presenter has integer scale, aspect fit, and sharp-bilinear options. Default present is a linear stretch.
- `Cargo.toml`: `wgpu = "31.0.1"` with `dx12`, `vulkan`, and `wgsl` features.

## Bottom Line

1. **Use a cached page-level path for texture detail, not a per-frame neural pass.** A frame upscaler runs after the low-resolution texel grid became large blocks on screen. It can smooth or sharpen those blocks, but it cannot add sub-texel structure before sampling and minification. NVIDIA makes the same point for DLSS: "DLSS is not designed to enhance texture resolution", and mip bias should keep textures at native rendering resolution ([NVIDIA GTC 2020 slides](https://developer.download.nvidia.com/video/gputechconf/gtc/2020/presentations/s22698-dlss-image-reconstruction-for-real-time-rendering-with-deep-learning.pdf)).
2. **Do not ship an 8x RGBA8 cache for all pages.** A 2048x2048 RGBA8 page costs 16 MiB. All 1,483 `.b16` pages would cost about 23.17 GiB. About 113 resident pages already cost about 1.77 GiB, without mip chains or scratch memory.
3. **No mature off-the-shelf model is trained for Soulbringer's 1999 5-bit textures.** Anime models target line art and flat color. Natural-image models target photos or generic textures. Niche retro-texture models exist, but they are 4x, single-maintainer, and need export and alpha work. No model found here is a safe default for all pages.
4. **Temporal frame upscalers are the wrong tool at the texture layer.** DLSS, XeSS, FSR 2, FSR 3, and FSR 4 need frame history, depth, jitter, and motion vectors. They reconstruct a rendered frame. They do not restore a texture page ([FSR 2 inputs](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-temporal/), [XeSS inputs](https://www.intel.com/content/www/us/en/developer/articles/guide/xe-super-sampling-developer-guide.html), [DLSS programming guide](https://github.com/NVIDIA/DLSS/blob/main/doc/DLSS_Programming_Guide_Release.pdf)).
5. **Make texture upscaling an optional, modular QoL feature, not a core renderer requirement.** The feature must default to off. When it is off or unsupported, the engine must take the exact current code path. Isolate the upscaler, settings, cache, and optional runtime dependencies from the core renderer. Bound memory and load cost with a cache budget. Keep the default and parity frames unchanged.
6. **Start with deterministic, model-free options.** Keep nearest as the default. Treat FSR 1 EASU+RCAS or NIS as an opt-in present filter or as a 2x/4x cached page filter. Both are MIT-licensed, single-frame, and vendor-neutral ([FSR 1](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/), [NIS](https://github.com/NVIDIAGameWorks/NVIDIAImageScaling)). They can sharpen and smooth, but they do not recover true lost detail.
7. **Treat neural cached page upscaling as an opt-in research track.** If tested, start at 4x with a small model, lazy LRU caching, alpha handling, and A/B captures. ONNX Runtime with its DirectML execution provider is the shortest Windows path to any vendor's DX12 GPU. The Rust `ort` crate exposes that path, but it is still at `2.0.0-rc` ([ort DirectML](https://docs.rs/ort/latest/ort/ep/directml/struct.DirectML.html), [crates.io](https://crates.io/crates/ort)).

## 1. Two Different Jobs: Frame Upscaling and Texture Upscaling

| Property | Per-frame full-screen pass | Per-texture cached pass |
|---|---|---|
| Input | Rendered frame, already sampled | Original 256x256 page |
| Output | Display-resolution frame | 512, 1024, or 2048 page |
| Cost repeats | Every frame | Once per page and setting |
| Can add sub-texel detail | No. It sees magnified texels or an already resolved frame | Yes, before minification and filtering |
| Affects text and HUD | Yes, unless UI is composed after the pass | Only pages selected for upscaling |
| Temporal stability | Spatial filters are stable per frame. Neural per-frame filters can flicker | Stable after the cache entry exists |
| Memory | One or more frame-sized targets | Scales with resident page count and factor |

A 256x256 page has 65,536 pixels. A 3840x2160 frame has 8,294,400 pixels, which is about 126 times more. One 2048x2048 page has 4,194,304 pixels, which is about half a 4K frame. A cached page pays that cost once. A per-frame pass pays it every frame.

Per-frame neural upscaling also needs a readback or same-device compute path and enough frame time for the full display. Cached page inference can use a staging copy during loading, where a millisecond-scale pause is less harmful. First-use inference still causes a visible hitch if it runs on the render thread.

## 2. Frame-Level Options

### 2.1 AMD FidelityFX: FSR 1, FSR 2, FSR 3, FSR 4, and CAS

**FSR 1 (EASU + RCAS).** FSR 1 is a single-frame spatial upscaler. EASU is a 12-tap edge-adaptive filter that detects gradient reversals and reconstructs edges. RCAS is a contrast-adaptive sharpening pass ([GPUOpen FSR 1 manual](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/), [FidelityFX-FSR source](https://github.com/GPUOpen-Effects/FidelityFX-FSR)). It is not a neural model.

AMD lists strict input expectations for frame use: a well anti-aliased image, perceptual color space, negative mip bias, and no noise ([FSR 1 manual](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-spatial/)). AMD's GDC 2022 review also states that FSR 1.0 needs a high-quality anti-aliased source. It warns that very low source resolution does not provide enough information for thin detail, and that shimmering and poor edge reconstruction can occur ([GDC 2022 FSR 2 slides](https://gpuopen.com/gdc-presentations/2022/GDC_FidelityFX_Super_Resolution_2_0.pdf)).

Soulbringer pages are not anti-aliased frames. They are hard-edged 5-bit pages with dithering and cutout alpha. FSR 1 can run on a page because it is spatial, but its assumptions do not match that content. Expect edge smoothing, ringing, or changed dither patterns. It also has no native 8x texture mode. Chain it only for experiments at 2x or 4x.

**CAS.** CAS is a low-overhead adaptive sharpening filter with optional upsampling ([GPUOpen CAS manual](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/contrast-adaptive-sharpening/)). It is MIT-licensed ([FidelityFX-CAS](https://github.com/GPUOpen-Effects/FidelityFX-CAS)). It can improve perceived clarity after linear sampling. It cannot invent detail. It is best treated as a present-pass sharpening option, not as a content-aware upscaler.

**FSR 2 and FSR 3.** Both are temporal upscalers. FSR 2 requires current and previous frame data, motion vectors, depth, jitter, exposure, and reactive masks ([FSR 2 inputs](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-temporal/)). FSR 3.1 separates upscaling from frame generation, but the upscaler remains temporal and still needs motion vectors, depth, jitter, and masks ([FSR 3.1 upscaler](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/super-resolution-upscaler)). The FSR SDK is open source under MIT ([GPUOpen getting started](https://gpuopen.com/manuals/fidelityfx_sdk/getting-started/)). FSR 3.1 also has DX12 and Vulkan backends.

These methods belong after scene rendering, before final UI composition if possible. They cannot run on an isolated texture page. OpenSoulbringer would need stable depth and motion vectors for sprites, particles, and terrain, plus jitter and reset handling. That is a frame-reconstruction project, not a texture-detail feature.

**FSR 4 and FSR Redstone.** FSR 4 is ML-based temporal upscaling. AMD limits full Redstone support to Radeon RX 9000 and newer, with upscaling-only support on some RX 6000/7000 and Ryzen parts ([AMD FSR technologies](https://www.amd.com/en/products/graphics/technologies/fidelityfx/super-resolution.html)). It needs AMD-signed runtime DLLs, and it is AMD-specific for practical use ([FSR SDK notes](https://gpuopen.com/fsr), [FSR 4 manual](https://gpuopen.com/manuals/fsr_sdk/techniques/super-resolution-ml/)). It is not a vendor-neutral or texture-level option.

### 2.2 NVIDIA Image Scaling, DLSS, and Intel XeSS

**NIS.** NIS is a single-frame spatial scaler and sharpener. It uses a 6-tap scaling filter plus four directional scaling and adaptive sharpening filters ([Streamline NIS guide](https://github.com/NVIDIA-RTX/Streamline/blob/main/docs/ProgrammingGuideNIS.md)). It is MIT-licensed and works on NVIDIA, AMD, and Intel GPUs with DX11, DX12, or Vulkan ([NVIDIA Image Scaling](https://developer.nvidia.com/rtx/image-scaling), [NIS repo](https://github.com/NVIDIAGameWorks/NVIDIAImageScaling)). NVIDIA expects a high-quality anti-aliased input, negative LOD bias, and display-referred color ([NVIDIA Image Scaling requirements](https://developer.nvidia.com/rtx/image-scaling)). NIS can be repurposed on a texture page because it is spatial. It is still a sharpening resampler, not a content model. It can add halos on 5-bit edges and dither patterns.

**DLSS.** DLSS Super Resolution uses motion vectors, depth, jitter, and previous frames. It requires an NVIDIA RTX GPU ([DLSS programming guide](https://github.com/NVIDIA/DLSS/blob/main/doc/DLSS_Programming_Guide_Release.pdf)). Its license limits DLSS applications to systems with NVIDIA GPUs and requires notice before commercial release ([NVIDIA RTX SDK supplement](https://developer.nvidia.com/downloads/nvidia-rtx-sdks-license-23jan2023pdf)). It is hardware-specific and frame-level. It is not a candidate for texture pages or non-NVIDIA users.

**XeSS.** Intel's public XeSS repository is not open source. The SDK is binary-only under the Intel Simplified Software License, with no modification or reverse engineering ([XeSS LICENSE](https://github.com/intel/xess/blob/main/LICENSE.txt)). The cross-vendor implementation runs on any GPU with Shader Model 6.4 / DP4a support. Intel Arc gets the optimized implementation ([XeSS developer guide](https://www.intel.com/content/www/us/en/developer/articles/guide/xe-super-sampling-developer-guide.html)). XeSS needs jitter, color, and high-resolution motion vectors, or low-resolution motion vectors plus depth. It keeps history and requires history resets ([XeSS inputs](https://www.intel.com/content/www/us/en/developer/articles/guide/xe-super-sampling-developer-guide.html)). It is a temporal frame upscaler. It cannot upscale a texture page and adds a closed binary dependency.

### 2.3 Anime4K, mpv, and libplacebo

**Anime4K modes.** Anime4K is an MIT-licensed set of real-time GLSL shaders ([Anime4K repo](https://github.com/bloc97/Anime4K), [LICENSE](https://github.com/bloc97/Anime4K/blob/master/LICENSE)). Its primary modes are:

| Mode | Shader chain | Intended effect |
|---|---|---|
| A | `Restore -> Upscale -> Upscale` | Line restoration and sharpening |
| B | `Restore_Soft -> Upscale -> Upscale` | Softer restoration for aliased or downsampled sources |
| C | `Upscale_Denoise -> Upscale` | Upscale with denoise and no separate line restore |

Source: [Anime4K advanced instructions](https://github.com/bloc97/Anime4K/blob/master/md/GLSL_Instructions_Advanced.md).

The CNN variants are S, M, L, VL, and UL. Each size step roughly doubles processing time. A shader placed after a 2x upscale processes four times as many pixels ([Anime4K advanced instructions](https://github.com/bloc97/Anime4K/blob/master/md/GLSL_Instructions_Advanced.md)). The project states that it is optimized for native 1080p anime encoded with H.264, H.265, or VC-1 ([Anime4K README](https://github.com/bloc97/Anime4K)). Mode A's Restore step removes compression artifacts, blur, and ringing. That can alter 5-bit dither and intentionally hard edges.

**Anime4K's 3D shaders.** Anime4K also ships `Anime4K_3DGraphics_Upscale_x2_US.glsl` and an AA variant, both 2x CNN shaders under the MIT license ([3D upscale shader](https://github.com/bloc97/Anime4K/blob/master/glsl/Upscale/Anime4K_3DGraphics_Upscale_x2_US.glsl), [3D AA shader](https://github.com/bloc97/Anime4K/blob/master/glsl/Upscale/Anime4K_3DGraphics_AA_Upscale_x2_US.glsl)). These target 3D-rendered game images, not 2D line art. Magpie includes both as 2x effects ([Magpie built-in effects](https://github.com/Blinue/Magpie/blob/dev/docs/Built-in%20effects.md)). They are closer to Soulbringer's pre-rendered 3D textures than the anime modes, but they are still trained on rendered frames and can smooth dither or invent edges. They are a better candidate for a cached page experiment than Mode A.

**Anime4K-wgpu.** A Rust/WGSL port exists under MIT ([Anime4K-wgpu](https://github.com/SegaraRai/anime4k-wgpu)). It supports modes A, B, C, AA, BB, and CA, plus five performance tiers. It converts GLSL CNN layers into 4 to 25 compute passes. It requires the `float32-filterable` feature. Its crate pins `wgpu = "25"` ([Cargo.toml](https://github.com/SegaraRai/anime4k-wgpu/blob/main/crates/anime4k-wgpu/Cargo.toml)). OpenSoulbringer uses wgpu 31, so this port needs an upgrade or shader extraction before use. It is a useful reference and the closest existing Rust implementation of shader-based neural upscaling.

**mpv and libplacebo.** libplacebo provides high-quality resampling such as Jinc, anti-ringing, color management, and a custom shader hook system. It lists Anime4K and FSRCNNX as custom shaders that users can load, not as built-in algorithms ([libplacebo README](https://code.videolan.org/videolan/libplacebo/-/raw/master/README.md)). mpv loads these through `--glsl-shaders` hooks ([mpv manual](https://mpv.io/manual/master/)). libplacebo is LGPL-2.1 ([libplacebo repo](https://github.com/haasn/libplacebo)). It is a C library with its own GPU abstraction. It does not integrate with wgpu and is not a practical dependency for OpenSoulbringer. The GLSL hook shaders themselves are the reusable part.

## 3. Neural and Shader-CNN Models

### 3.1 Domain Fit

| Model family | Training target | Native output | Code and weights | Fit for Soulbringer | Main risk |
|---|---|---|---|---|---|
| waifu2x | Anime-style art with JPEG noise at levels 0 to 3. Photo and scan styles also exist | Core models are 2x. The CLI exposes 2x and 4x methods. ncnn accepts factors from 1 to 32 with tiling | Code and weights are MIT. The author confirmed that MIT covers the weights and that ONNX weights are in nunif ([issue 478](https://github.com/nagadomi/waifu2x/issues/478)) | Weak to moderate. Clean 5-bit pages have no JPEG noise, so denoise levels can erase dither | Smooths texture, changes palette, 2x per pass |
| waifu2x photo models | Photos or GAN-based styles | 2x or 4x methods | MIT, same confirmation | Weak. Photo priors can invent grain or soften hard pixels | Hallucinated microtexture |
| Real-ESRGAN x4plus / x2plus | General real-world images with synthetic high-order degradation | 4x or 2x | Code BSD-3-Clause. Weights ship from the same repo, and model cards mark them BSD-3-Clause ([README](https://github.com/xinntao/Real-ESRGAN), [LICENSE](https://github.com/xinntao/Real-ESRGAN/blob/master/LICENSE)) | Poor. Heavy model, natural-image priors | Slow, over-smoothing or invented detail |
| Real-ESRGAN anime models | Anime illustrations and anime video. `realesr-animevideov3` is the compact XS model | 4x. `--outscale` only resizes the model output with Lanczos | BSD-3-Clause | Poor to moderate. Line-art and animation priors, not 5-bit game pages | Line thinning, painted-in detail, palette drift |
| Real-CUGAN | Anime images, million-scale anime dataset | 2x, 3x, 4x | MIT ([repo](https://github.com/ZHCSOFT/Real-CUGAN), [LICENSE](https://github.com/ZHCSOFT/Real-CUGAN/blob/main/LICENSE)) | Poor. Anime-specific and heavy | Denoise levels erase texture, strong hallucination |
| SwinIR | Classical SR on DIV2K/DF2K, real-world SR, denoise, JPEG restoration | 2x, 3x, 4x, 8x classical models exist | Apache-2.0 ([repo](https://github.com/JingyunLiang/SwinIR), [LICENSE](https://github.com/JingyunLiang/SwinIR/blob/main/LICENSE)) | Poor. Transformer cost and natural-image bias | Far too slow for live page loads. The x8 checkpoint is about 65 MB |
| FSRCNNX / ACNet / CuNNy | FSRCNN-family or anime/GAN shader CNNs | Usually 2x | FSRCNNX is GPL-3.0. ACNetGLSL is MIT. CuNNy is LGPL-3.0 | Varies. These are small real-time shader CNNs, but trained for line art or visual novels | Licensing differs. Style bias can be strong |
| 4x-PixelNDS | Very low-resolution NDS and retro 3D game textures with RGB555 quantization and dithering | 4x | WTFPL model card. Base models are WTFPL and CC0 ([model card](https://huggingface.co/ritpop/4x-PixelNDS)) | Best domain match found, but immature | RGB only, single maintainer, safetensors only, no ONNX or runtime benchmark |
| PixelForge | Poly Haven CC0 photo textures such as brick, wood, and stone | 4x | Code and weights use PolyForm Noncommercial 1.0.0 ([repo](https://github.com/Priyanshu-Singh-git/pixelforge)) | Not usable for an MIT project. Also not pixel art | Noncommercial license, natural material domain |

Sources for waifu2x: [repo](https://github.com/nagadomi/waifu2x), [CLI docs](https://github.com/nagadomi/nunif/blob/master/waifu2x/docs/cli.md), [ncnn-vulkan README](https://github.com/nihui/waifu2x-ncnn-vulkan). Sources for Real-ESRGAN: [README](https://github.com/xinntao/Real-ESRGAN), [anime video models](https://github.com/xinntao/Real-ESRGAN/blob/master/docs/anime_video_model.md). Sources for Real-CUGAN: [repo](https://github.com/ZHCSOFT/Real-CUGAN), [ncnn-vulkan](https://github.com/nihui/realcugan-ncnn-vulkan). Sources for FSRCNNX and shader CNNs: [FSRCNNX release notes](https://github.com/igv/FSRCNN-TensorFlow/releases/tag/1.1), [ACNetGLSL](https://github.com/TianZerL/ACNetGLSL), [CuNNy](https://github.com/funnyplanter/CuNNy).

### 3.2 What the Pixel-Art and Retro-Texture Evidence Says

MMPX is a style-preserving pixel-art magnifier. It preserves the exact palette, transparency, and single-pixel features. It runs fast enough for load-time MIP generation and retro emulators ([MMPX paper](https://jcgt.org/published/0010/02/04/paper.pdf)). The paper also argues that deep neural networks are a poor fit for style-preserving pixel-art scaling. It cites the lack of large paired hand-scaled pixel-art datasets ([MMPX paper](https://jcgt.org/published/0010/02/04/paper.pdf)).

Soulbringer is not clean pixel art. Its pages are pre-rendered 5-bit images with dithering. The conclusion still applies to UI glyphs, hard cutout edges, and deliberate single-texel detail. Generative or GAN SR can change those details. A neural model may make a page look more like a modern painted texture, but that is a remaster choice, not a faithful reconstruction.

The NDS model is notable because its low-resolution degradation includes RGB555 quantization and light dithering, close to A1R5G5B5. Its model card reports 6,118 training pairs for the SPAN variant. It is still 4x, RGB-only, and distributed through a third-party Hugging Face model card. The model card lists no measured speed, no ONNX file, and no in-engine integration. It is a candidate for an offline experiment, not a shipping dependency.

### 3.3 Hallucination, Consistency, and Tiling

SR outputs are guesses, not recovered data. GAN and perceptual losses can trade pixel accuracy for a more plausible texture. PixelForge's author reports that its GAN stage lowered LPIPS from 0.659 to 0.414 while lowering PSNR by 0.97 dB ([PixelForge](https://github.com/Priyanshu-Singh-git/pixelforge)). That is the expected accuracy-versus-realism trade. Warmer or sharper output can be less faithful to the 5-bit source.

Tiled inference can reduce peak memory, but it can create tile seams or border artifacts. waifu2x's CLI documentation notes that smaller tile sizes cause more seam and border artifacts for photo models ([waifu2x CLI docs](https://github.com/nagadomi/nunif/blob/master/waifu2x/docs/cli.md)). At 8x, tiles are larger or more numerous, so seam risk grows. Adjacent atlas tiles can also drift in color or line weight, which is visible when the engine draws them side by side.

Per-page caching guarantees one fixed answer per page and setting. That removes frame-to-frame flicker. It does not remove within-page inconsistency between neighboring parts, and it does not guarantee matching palettes across pages.

### 3.4 Native Scale Factors and the 8x Problem

- waifu2x's core models are 2x. The nunif CLI exposes `scale2x` and `scale4x` methods, and the ncnn tool accepts `-s 1/2/4/8/16/32` with tiled inference ([waifu2x CLI docs](https://github.com/nagadomi/nunif/blob/master/waifu2x/docs/cli.md), [ncnn README](https://github.com/nihui/waifu2x-ncnn-vulkan)).
- Real-ESRGAN models are native 2x or 4x. `--outscale` applies a final resize after the model, so an 8x request does not run an 8x neural model ([Real-ESRGAN README](https://github.com/xinntao/Real-ESRGAN)).
- Real-CUGAN is native 2x, 3x, or 4x ([Real-CUGAN README](https://github.com/ZHCSOFT/Real-CUGAN)).
- SwinIR has a 65 MB native 8x classical checkpoint, but it is a large transformer trained on classical image SR ([SwinIR release assets](https://github.com/JingyunLiang/SwinIR/releases/expanded_assets/v0.0)). It is not a live-load model.
- Anime4K shaders are 2x per Upscale pass. Higher factors come from stacked passes ([Anime4K advanced instructions](https://github.com/bloc97/Anime4K/blob/master/md/GLSL_Instructions_Advanced.md)).
- FSR 1 and NIS are frame scalers. They can be called on a page because they are spatial, but they are not trained texture models and do not provide a native 8x mode.

Chaining changes the cost far more than the cache size suggests. The 8x output has 64 times the pixel count of the 256x256 input. A three-stage 2x chain processes about 21 times the pixels of the first 2x pass. A 4x pass followed by a 2x pass processes about 5 times the pixels of the first 4x pass. Two 4x passes, with a 4096x4096 intermediate, process about 17 times the pixels of the first 4x pass. These are pixel-count ratios from 256 -> 512 -> 1024 -> 2048 and 256 -> 1024 -> 2048 -> 4096. Real cost can differ by layer count and model. Tiling reduces peak VRAM, not total work.

## 4. External Tools

These tools can help users today. They are not libraries to embed in OpenSoulbringer.

| Tool | License | What it does | Fit and limit |
|---|---|---|---|
| Magpie | GPL-3.0 ([repo](https://github.com/Blinue/Magpie)) | Captures a window and redraws it with Anime4K, FSR_EASU/RCAS, NIS, FSRCNNX, ACNet, CuNNy, CAS, and others ([effects](https://github.com/Blinue/Magpie/blob/dev/docs/Built-in%20effects.md)) | Useful for visual A/B of full-frame filters. GPL-3.0 prevents copying its HLSL ports into an MIT engine. Capture adds latency and cannot alter game textures before projection |
| Lossless Scaling | Proprietary, paid Steam app ([site](https://losslessscaling.com/)) | Full-frame scaling with LS1, FSR, NIS, integer, nearest, xBR, Anime4K, sharp bilinear, CAS, and frame generation ([site](https://losslessscaling.com/)) | Good user-side workaround. Not embeddable. LS1 is a proprietary ML model ([LS1 note](https://losslessscaling.com/introducing-a-new-scaling-type-ls1)) |
| Special K | GPL-3.0 ([repo](https://github.com/SpecialKO/SpecialK)) | Game injection and rendering tools, including DLSS controls | External power-user tool. Not a Rust/wgpu integration |
| ReShade | BSD-3-Clause ([repo](https://github.com/crosire/reshade)) | Post-processing injector with ReShade FX shaders | Best for testing post-process filters. It works on the final frame and cannot change per-page texel data |

Magpie's FSR, NIS, and Anime4K 3D HLSL files are careful reference implementations. For MIT code, use AMD's or NVIDIA's upstream shader source, not Magpie's GPL-3.0 ports.

## 5. Runtime Paths for a Rust/wgpu Engine on Windows

| Path | Vendor coverage | Integration with wgpu | Maturity and maintenance | Packaging | Verdict |
|---|---|---|---|---|---|
| Hand-written WGSL / wgpu compute | Any DX12 or Vulkan GPU | Same device and queue | Full control. Must port and validate each algorithm | Shader source only | Best fit for FSR 1, NIS, CAS, or one fixed small CNN |
| Anime4K-wgpu | Any GPU with `float32-filterable` | Separate crate on wgpu 25, not 31 | Version 0.1.0. Small project. MIT | Embedded shaders | Good source to copy or upstream, not a drop-in dependency |
| ONNX Runtime + DirectML via `ort` | Any DX12 GPU: NVIDIA Kepler, AMD GCN, Intel Haswell, Qualcomm Adreno 600 and newer ([ORT DML](https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider)) | Separate runtime and device. Needs staging or D3D12 interop | `ort` is `2.0.0-rc.15`, MIT or Apache-2.0 ([crates.io](https://crates.io/crates/ort)). DirectML is in sustained engineering ([Microsoft DirectML](https://github.com/microsoft/DirectML)) | Native DLLs, about 12 MB compressed for the 1.24.4 NuGet package, plus model files | Most practical path for arbitrary ONNX models |
| DirectML via raw `windows-rs` | Same as ORT DirectML | Needs manual D3D12 and wgpu interop | DirectML is in maintenance mode. No mature high-level Rust wrapper found | DirectML DLL plus custom host code | Higher effort than ORT. Not first choice |
| Burn `wgpu` + `burn-onnx` | DX12, Vulkan, Metal, WebGL | Same wgpu family. It can accept existing wgpu handles ([burn-wgpu](https://github.com/tracel-ai/burn/blob/main/crates/burn-wgpu/README.md)) | Burn 0.22. `burn-onnx` supports opsets 1 to 24, but not every operator configuration ([Burn ONNX import](https://burn.dev/books/burn/onnx-import.html)) | Generated Rust model plus `.bpk` weights | Promising pure-Rust option. Needs prototype and operator checks |
| tract + `tract-wgpu` | Core WebGPU devices on DX12 or Vulkan. No GLES or D3D11 compatibility mode ([tract-wgpu docs](https://docs.rs/tract-wgpu/latest/tract_wgpu)) | Uses wgpu | Active. The wgpu runtime is a separate crate with a narrower support statement than the main README | Static Rust runtime plus NNEF or ONNX-derived model | Worth a spike. Less proven for CNN SR than ORT |
| ncnn Vulkan FFI | Any Vulkan GPU | Separate C++ runtime and Vulkan device | Mature in nihui's tools. BSD-3-Clause source headers ([ncnn](https://github.com/Tencent/ncnn)) | C++ library plus Vulkan runtime. The Windows Real-ESRGAN bundle is about 43 MB | Mature inference, but heavy C++ integration and poor fit with a DX12 wgpu device |
| CUDA / TensorRT | NVIDIA only | Separate runtime | Mature | Large runtime | Rejected. Adds vendor lock-in |
| libplacebo | OpenGL or Vulkan via its own abstraction | Not wgpu | Mature C library. LGPL-2.1 | Shared library | Rejected for embedding. Use shader code only |

Notes:

- `wgpu::Limits::default()` allows 8 storage buffers, 4 storage textures, and a 64 KiB uniform binding per shader stage ([wgpu Limits](https://docs.rs/wgpu/latest/wgpu/struct.Limits.html)). Large CNN layers need multiple passes, storage buffers, or higher requested limits. Requesting higher limits reduces the portable device set. Small fixed-weight shaders such as Anime4K avoid this problem by compiling weights into the shader.
- ONNX Runtime's DirectML EP documentation states support for DirectML 1.15.2 and ONNX opset 20, with some listed exceptions. It notes that higher opsets are unsupported by that provider build ([ORT DirectML](https://onnxruntime.ai/docs/execution-providers/DirectML-ExecutionProvider)). Export models at a supported opset and keep a fixed input shape for the best DirectML result ([ort DirectML](https://docs.rs/ort/latest/ort/ep/directml/struct.DirectML.html)).
- Microsoft marks DirectML as "sustained engineering" and its repository as maintenance mode. New feature work goes to Windows ML for new Windows projects. DirectML still receives security and compliance fixes ([Microsoft DirectML](https://github.com/microsoft/DirectML)). This is a maintenance risk, not an immediate break.
- A `wgpu` texture cannot be handed to ORT DirectML through safe wgpu APIs. Plan for a GPU-to-CPU copy, inference, and upload, or for unsafe D3D12 interop. For cached pages, one 256 KiB input upload and one 4 to 16 MiB output upload per page are acceptable. For per-frame 4K inference, the copy cost and latency are not acceptable.

## 6. Live Cost Estimates for Cached Pages

### 6.1 VRAM

A source RGBA8 page is 256x256x4 = 262,144 bytes, or 256 KiB. The raw A1R5G5B5 file is 128 KiB. An 8x page at 2048x2048 RGBA8 is 16,777,216 bytes, or 16 MiB. That is 64 times the decoded RGBA8 source and 128 times the raw file.

| Factor | Output | RGBA8 per page | 113 pages (reference startup slot count) | All 1,483 `.b16` pages | BC7 estimate per page | All pages as BC7 |
|---|---:|---:|---:|---:|---:|---:|
| 2x | 512x512 | 1 MiB | 113 MiB | 1.45 GiB | 0.25 MiB | 0.36 GiB |
| 4x | 1024x1024 | 4 MiB | 452 MiB | 5.79 GiB | 1 MiB | 1.45 GiB |
| 8x | 2048x2048 | 16 MiB | 1.77 GiB | 23.17 GiB | 4 MiB | 5.79 GiB |

Estimates use 1 MiB = 1,048,576 bytes and GiB = 1,024 MiB. Page counts come from `docs/notes/b16.md`. The 113 figure is the approximate number of startup texture slots observed for the original game, as recorded in `docs/RENDERER_API.md`. It is not a fixed engine limit.

BC7 costs one byte per pixel. A full mip chain adds about one third more memory, so an 8x RGBA8 page with mips is about 21.33 MiB before alignment. BC7 needs the device's `TEXTURE_COMPRESSION_BC` feature and block-aligned copies. BC1 would halve the estimate again, but 1-bit alpha needs a separate mask or a cutoff policy. Compression shifts cost to the loader and can change 5-bit edge quality. It is a way to bound VRAM, not a free reduction.

`.ty7` sprites share pages. Upscaling pages instead of individual `.ty7` parts avoids thousands of copies. It also means one page decision affects every actor and HUD element that samples that page.

### 6.2 Inference Time

| Model and source | Input -> output | Reported time | Reported memory or note |
|---|---|---:|---|
| waifu2x-ncnn-vulkan CUnet, block 400 on GTX 1070, Windows 10 ([official benchmark](https://github.com/nihui/waifu2x-ncnn-vulkan)) | 200x200 -> 400x400 | 0.86 s | 638 MB. The benchmark wraps the CLI in `Measure-Command`, so it includes process and file I/O overhead |
| waifu2x-ncnn-vulkan CUnet, block 100 on GTX 1070 | 200x200 -> 400x400 | 0.82 s | 197 MB |
| waifu2x-ncnn-vulkan CUnet | 400x400 -> 800x800 | 1.02 to 1.17 s | 197 to 2,430 MB depending on block size |
| waifu2x-ncnn-vulkan CUnet | 1000x1000 -> 2000x2000 | 2.26 to 2.46 s | 197 to 2,430 MB |
| Real-ESRGAN `realesr-animevideov3`, MLX fp16 on Apple M5 Max ([third-party benchmark](https://github.com/xocialize/realesrgan-mlx/blob/main/docs/REPORT.md)) | 256x256 -> 1024x1024 | 71 ms | 970 MB peak. No tiling |
| Real-ESRGAN `realesr-general-x4v3`, same benchmark | 256x256 -> 1024x1024 | 118 ms | 1,843 MB peak |
| Real-ESRGAN `RealESRGAN_x4plus_anime_6B`, same benchmark | 256x256 -> 1024x1024 | 415 ms | 4,604 MB peak |
| Real-ESRGAN `RealESRGAN_x4plus`, same benchmark | 256x256 -> 1024x1024 | 1,364 ms | 4,631 MB peak |
| PixelForge 1.1M GAN model, RTX 3050, author report ([PixelForge](https://github.com/Priyanshu-Singh-git/pixelforge)) | 128x128 -> 512x512 | 0.21 s | Browser or batch path. Noncommercial license |

These numbers do not form a controlled comparison. They show orders of magnitude. A compact 4x CNN takes tens to hundreds of milliseconds per 256x256 page on a desktop GPU. A large RRDBNet takes about a second or more. A chain for 8x multiplies the work by about 5 to 21 times, depending on the model sequence. For 1,483 pages at 0.1 s per page, a one-time preload is about 2.5 minutes. At 1 s per page, it is about 25 minutes. At 5 s per page, it is about 2 hours.

For a live first-use cache, the important number is the single-page miss time. A 70 ms miss is about four frames at 60 FPS. A 400 ms miss is a visible pause. A chain of passes can exceed a second. Pre-upscale during load screens or during idle frames, and keep a fallback to the source texture on a cache miss.

## 7. Per-Texture Cached Upscale: Correctness and Metadata

### 7.1 Normalized UVs Do Not Change

Uniformly scaling the whole 256x256 page to 2048x2048 leaves normalized `0..1` UVs unchanged. A full-page quad with `UvRect::FULL` keeps the same coordinates. Terrain, object, sprite, and HUD code that converts original texel or fixed-point coordinates to normalized UVs with `pixel / 256.0` also stays correct, because the ratio cancels:

```text
old UV = logical_pixel / 256
new UV = (logical_pixel * 8) / 2048 = logical_pixel / 256
```

Do not multiply normalized UVs by 8. That samples outside the texture. Do not pass the storage width 2048 to a helper that expects logical texel coordinates in the old 0..256 space. For example, `(u1 + 1) / 2048` is wrong if `u1` is an old logical coordinate. The correct boundary is still `(u1 + 1) / 256`.

The current repo has many explicit `256.0` conversions:

- `src/render3d/sprites.rs`: `Record::uv_rect` clamps UV pixels to `0..256` and divides by `256.0`.
- `src/render3d/terrain.rs`: UVs are `u_high / 256.0` and `v_high / 256.0`.
- `src/render3d/objects.rs`: logical UVs divide by `256.0`.
- `src/render3d/hud.rs`: `inclusive_uv` and the cursor and bar rectangles divide by `256.0`.
- `src/renderer/types.rs`: `UvRect::from_pixels(x, y, w, h, texture_width, texture_height)` produces `x / texture_width` and similar values.

Keep these logical coordinates and divisors. The renderer wrapper should store both `logical_size = 256` and `storage_size = 256 * factor`. Use the logical size for all UV construction. Use the storage size only for storage-level work.

### 7.2 What Does Need the Storage Factor

| Item | Why it needs the factor | Safe rule |
|---|---|---|
| Half-texel offsets and pixel-center sampling | A half texel of the original page is 0.5/256 in UV. A half texel of the 8x page is 0.5/2048 | Convert to storage texels before adding, then divide by storage size. Prefer a helper that takes logical texel units and a factor |
| Subrect edges under linear filtering | At an atlas boundary, bilinear sampling blends the last included texel with the first excluded neighbor | Inset subrect UVs by `0.5 / storage_size`, or pad atlas cells, or keep nearest for that page and draw |
| Mip LOD and mip chain | Mip levels exist only at storage resolution | Generate mips from the upscaled page and sample with a mip-aware sampler |
| Gradient or derivative-based effects | `dpdx` and `dpdy` operate in storage texels | Scale derivative thresholds or compute them in normalized UV |
| Wrapping or modulo in texel space | Wrap periods double or octuple in storage pixels | Keep normalized wrapping, or wrap in storage pixels after multiplying by the factor |
| Pixel snap or debug overlays | They may target source texels | Multiply source texel coordinates by the factor at the point of use |
| Cache key | Output depends on source, factor, settings, and alpha policy | Key by page content hash plus factor plus settings |
| Mip bias on sampling | A larger source needs different LOD | Add `log2(factor)` where mip behavior must match the old source resolution. Verify against filtering tests |

Geometry, clip rectangles, the 640x480 virtual UI canvas, viewport, and scissor are in output pixels. They do not scale with the page factor. The destination quad size is unchanged. Only the texture storage and sampling metadata change.

### 7.3 Mipmaps, Atlas Bleeding, and Filtering

The current texture path creates one mip level. When a 2048x2048 page is drawn small, nearest sampling aliases and linear sampling still shimmers because there are no lower mips. This is a larger issue at 8x than at 2x. Generating mips is the normal fix, but an atlas of sprites, glyphs, or sub-tiles cannot share one naive mip chain without bleeding across cell boundaries at lower levels. Options:

1. Keep nearest sampling and no mips for pages that are mostly pixel-exact or small on screen. This preserves the current look.
2. Upscale to 2x or 4x and generate mips. Use conservative mip LOD, or clamp to a level that avoids cross-cell bleed. Test at the smallest on-screen sizes.
3. Add padding around each atlas cell before upscaling and mip generation. This costs more VRAM and needs a page layout step. It is the cleanest fix for linear filtering.
4. Use per-sprite or per-tile upscaled textures instead of whole pages. This breaks page sharing and increases draw and cache complexity. It is a poor fit for `.ty7` parts that share pages.

The current samplers clamp to edge. That prevents repeat of the whole page but does not prevent sampling a neighbor inside the same atlas page.

### 7.4 Alpha and Color

- Decode works on RGBA8 with binary alpha. Keep the 1-bit cutout policy. Do not let a neural model turn cutout edges into wide semi-transparent halos unless the blend policy changes on purpose.
- For RGB-only models such as 4x-PixelNDS, edge-bleed RGB into transparent texels before inference. Its model card recommends resizing alpha separately, then re-merging ([4x-PixelNDS](https://huggingface.co/ritpop/4x-PixelNDS)). waifu2x-ncnn-vulkan also upscales alpha with a separate interpolation path in its implementation ([ncnn source](https://github.com/nihui/waifu2x-ncnn-vulkan)).
- Threshold the upscaled alpha, or upscale a separate coverage mask and threshold at 0.5. A binary mask at 2048x2048 is 0.5 MiB per page if packed, or 4 MiB as R8.
- Optional RGB555 requantization can limit palette drift. It also removes subtle gradients that the model adds. Make it a quality setting and compare captures.
- Font pages, glyph atlases, and small UI icons should stay nearest or unscaled. The existing text path uses nearest for a reason (`docs/RENDERER_API.md`). Glyph distortion is unacceptable for readability, and a model trained on textures has no reason to preserve letter shapes.
- Keep an unmodified source texture for parity mode, readback tests, and fallback when a cache entry is evicted.

### 7.5 Cache Management and Determinism

A lazy cache with an LRU limit and a VRAM budget is required for 4x, and mandatory for 8x. Preload pages that a level or cutscene needs. On eviction, drop the upscaled texture and bind the source page with nearest filtering. If a model output differs with tile size, fix the tile geometry or force one tile per page for determinism.

A cached output is deterministic for a fixed GPU, driver, backend, model, and settings. It does not flicker because the frame timing changes. Bit-identical output across vendors or backends is not guaranteed for neural inference or floating-point shader paths. Keep the upscaler off in pixel-parity runs and record its settings in any capture metadata.

## 8. Recommendation for OpenSoulbringer

### 8.1 Integration as an Optional Modular QoL Feature

Texture upscaling is a QoL option that a user can enable. It is not part of the renderer contract. The engine must render exactly as it does today when the option is off, unavailable, or rejected.

**Module boundary.**

- Put the feature in a separate QoL module, for example `qol::texture_upscale`. The module owns its config, page cache, tier selection, alpha policy, budget, and optional runtime. Keep model logic, cache policy, and neural runtimes out of the core `Renderer` API.
- The core renderer should expose only small generic seams: optional page-upload decoration or lookup, storage metadata beside `TextureId`, and sampler or mip selection per page. When no decorated page exists, the existing functions and samplers run unchanged.
- Keep the feature out of `RenderConfig` defaults and `WindowPresenter` defaults. If settings are included in config snapshots, omit a disabled or absent QoL section so default snapshot hashes stay the same.
- The default build must not add a model runtime, model weights, new mandatory crates, or new required wgpu features. A neural tier should sit behind a non-default Cargo feature and an optional model pack. If the pack or runtime is missing, disable that tier and keep the game running.

**Default-off contract.**

- Ship with `texture_upscale = off`. The off path must use the current `create_texture_*` functions, nearest sampling, clamp-to-edge, one mip level, and the current present blit. It must allocate no cache textures and create no extra pipelines or bind groups.
- A clean implementation can use an `Option<PageUpscaler>` resource. When it is `None`, the texture upload and bind path must match the current code. Do not send off-mode pages through a different code path with different row order, alpha conversion, or sampler state.
- Parity, replay, and default capture modes must force the feature off. Add a test that captures a frame with the feature off and compares it with the pre-feature baseline. The default and parity frames must not change by even one pixel.
- A failed tier, unsupported GPU feature, missing model, or out-of-budget page must fall back to the original source texture with nearest filtering. It must not fail startup or show a blank or partially drawn texture.

**Bounded cost.**

- Give the cache a hard total byte budget and a per-page byte cap. Start with a small default such as 256 MiB. Refuse entries that exceed the cap and use the source page instead.
- Preload pages during level load or an idle frame only while the budget allows. Do not begin unbounded inference during active gameplay. A synchronous first-use miss is acceptable only if the tier declares that cost and the user opts in.
- When a page is evicted, release its GPU texture. If a draw still references it, sample the original 256x256 page with nearest filtering. Keep the original page data available for fallback.
- Measure the resident bytes and report them in diagnostics. The tier descriptions should state expected bytes per page, maximum page count, and whether mip chains are included.

**User-selectable tiers later.**

A tier is a named method with declared factor, scope, alpha policy, memory cost, and experimental status. A later UI can expose them without changing the core renderer contract.

| Tier sketch | State | Scope and cost |
|---|---|---|
| `off` | Default | Exact current rendering. Zero cache cost |
| `present-spatial` | Separate present option | FSR 1 or NIS as a full-frame blit filter. No page cache. Affects HUD and text |
| `pages-2x-spatial` | First page tier | Deterministic WGSL filter on selected pages. About 1 MiB per RGBA8 page |
| `pages-4x-spatial` | Higher page tier | Same path at 4x. About 4 MiB per RGBA8 page |
| `pages-4x-neural` | Experimental | Optional runtime and model pack. Same cache limits and fallback rules |
| `pages-8x-limited` | Hidden experiment | Only pages seen large, strict per-page cap, optional BC7. Never an all-pages default |

**Scope.**

- Default scope should be world and character `.b16` pages. Font pages, glyph atlases, cursor art, and small UI icons must stay on nearest or be excluded by policy.
- `.ty7` sprites use shared pages. Upscale those pages through the same cache key as terrain and objects. Do not create a second cache for `.ty7`.
- The present filter and the page upscaler are separate options. A user can enable one without the other.

### 8.2 Recommended Path

**Default path.** Keep nearest sampling and no page upscaling as the default. This preserves parity, text clarity, and the original 5-bit look.

**Low-risk optional feature.** Add a present-pass spatial filter behind an explicit setting. FSR 1 EASU+RCAS or NIS are the best candidates. Both are MIT, single-frame, and vendor-neutral. Keep the existing integer-scale and sharp-bilinear options. Warn that a present filter affects the whole frame, including HUD and text. Measure it against sharp-bilinear on real captures. Do not describe it as detail recovery.

**Cached page path, if the goal is real texture detail.** Add the page cache as an optional tier behind the modular boundary above. Start at 2x or 4x. Keep logical size and storage size separate in the renderer metadata. Preserve cutout alpha. Add a cache budget, LRU eviction, and budgeted preloading at level load. Start with a deterministic WGSL spatial pass, not a neural model. If a shader CNN is tested, Anime4K's 3D US shader or a small fixed-weight shader is a better first trial than anime line-art modes. Keep it off by default.

**Neural path, research only.** Use ONNX Runtime with DirectML through `ort` for an experiment behind a non-default Cargo feature and an optional model pack. Test one small 4x model on 4x cached pages. Two reasonable candidates are:

- waifu2x with ONNX weights and confirmed MIT coverage, used with noise level 0 or the photo style. The domain is not ideal, but licensing and ONNX availability are the clearest.
- 4x-PixelNDS, exported from safetensors to ONNX, because its RGB555 and dither training matches the source domain. Treat it as an unproven single-maintainer model and handle RGB-only alpha.

Do not start with Real-ESRGAN x4plus, Real-CUGAN, or SwinIR. They are too heavy or too biased toward anime or natural images. Do not use PixelForge because its weights are noncommercial. Do not use DLSS, XeSS, FSR 2/3/4, or FSR 4 as page upscalers. Do not copy Magpie, FSRCNNX, or CuNNy code without a license review.

**8x.** Do not ship an 8x RGBA8 cache for all pages. If 8x is required, limit it to a small set of pages that are seen large, such as portraits or close-up sprites. Use a strict budget, no mip chain at first, or BC7 with a measured quality check. Otherwise use 4x cache plus linear or mipmapped display sampling. The display is usually the limiting factor at normal viewing size, not the page resolution.

## Assessment of per-texture 8x cached upscale proposal

**Feasibility.** The architecture is sound in one key respect. Upscaling each page once, caching the result, and drawing geometry at the original size is the right layer for texture detail. Normalized UVs stay valid. There is no per-frame neural cost. The main obstacle is not UV mapping. It is the 16 MiB per-page cost and the lack of a suitable 8x model.

**Cost.** At 8x RGBA8, about 113 resident pages need 1.77 GiB. All 1,483 `.b16` pages need 23.17 GiB. A normal mip chain raises those totals by about 33 percent. BC7 cuts raw storage to 4 MiB per page, at the cost of BC support, encoding time, and a quality check. Lazy loading and LRU eviction are required even at 4x, and they are essential at 8x. A synchronous first-use miss can stall for hundreds of milliseconds to several seconds. A large model can stall for longer and needs gigabytes of scratch VRAM.

**Model reality.** A 256x256 page to 2048x2048 output is 64 times more pixels. Native 8x options are rare, heavy, or not texture models. Common neural models are native 2x or 4x. Chaining 2x or 4x passes multiplies compute by about 5 to 21 times and compounds smoothing, palette drift, and hallucination. Tiling reduces peak VRAM but adds seam risk. No model found here is trained for both 5-bit pre-rendered Soulbringer textures and 8x reconstruction. Anime models optimize line art. Natural-image models optimize photos. FSR 1 and NIS can be repurposed for pages, but they are edge-directed resamplers and sharpeners, not content reconstruction. They can round hard edges, ring, or exaggerate dither.

**UV and metadata.** The statement "tell the UV wrapper the texture is scaled by Y" needs precision. Original normalized UVs do not change. Scale only half-texel offsets, inclusive or exclusive texel-edge insets, mip LOD, texel-space wrap, and any helper that mixes old logical pixel coordinates with the new storage size. Keep a `logical_size` and `storage_size` pair in the renderer metadata. Do not feed storage width 2048 into a helper that expects a 256-texel page. Add atlas-aware filtering or padding before enabling linear filtering and mips. Without mips, the 2048 page will shimmer when small. With naive mips, atlas cells can bleed.

**Alpha and text.** Preserve the 1-bit cutout. Edge-bleed RGB before inference. Upscale alpha separately and threshold it. Exclude font pages and small UI glyphs from neural upscaling. Quantize or check palette drift if matching the 1999 look matters.

**Verdict.** Per-texture caching is the right mechanism, and it fits best as an optional QoL module rather than a core renderer feature. Keep it off by default, isolate its config and cache, bound its memory, and fall back to the exact current rendering path when it is disabled or unsupported. An 8x neural cache for the whole game is not the right first implementation. It is too large for typical VRAM, too slow for first-use misses, and too likely to change the art. The best path to "looks good" is an opt-in 2x or 4x cached page tier with deterministic, vendor-neutral WGSL filtering, alpha and mip handling, and a small cache budget. Test a small neural model only as a research branch at 4x behind an optional runtime and model pack. If the goal is faithful pixel art or crisp text, nearest plus integer scaling or a style-preserving pixel-art filter is the correct answer. If the goal is a remaster, frame the neural path as an art change that needs page-by-page review.
