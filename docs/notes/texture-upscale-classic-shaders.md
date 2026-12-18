# Classic and spatial upscalers for live texture upscaling

Date: 2026-12-18. Research note for OpenSoulbringer. Scope: classic,
algorithm-based, real-time pixel-art and spatial edge-directed upscalers.
This note covers live per-texture filtering in WGSL, screen-space shader
chains, and the proposed per-texture cached 8x upscale.

## Context in OpenSoulbringer

- Level and character pages are 256x256. `.b16` pages decode from A1R5G5B5 to
  `Rgba8Unorm` with alpha 0 or 255. `FORMAT_PALETTE8` sources decode to RGBA8
  too. See `src/d3d7/texture.rs:118-237` and `src/render3d/pages.rs:19-50`.
- The renderer stores one mip level of `Rgba8Unorm`. It binds nearest and
  linear samplers with clamp-to-edge addressing. See `src/renderer/gpu.rs:16`,
  `src/renderer/gpu.rs:206-222`, and `src/renderer/gpu.rs:332-347`.
- Terrain, objects, `.ty7` character sprite parts, and HUD quads currently use
  `FilterMode::Nearest`. See `src/render3d/terrain.rs:335`,
  `src/render3d/objects.rs:605`, `src/render3d/sprites.rs:858-864`, and
  `src/render3d/hud.rs:397-417`.
- Page UVs are normalized fractions of the whole 256x256 page
  (`pixel / 256`). See `src/render3d/terrain.rs:876-882`,
  `src/render3d/objects.rs:369-371`, `src/render3d/sprites.rs:61-83`, and
  `src/render3d/hud.rs:397-404`.
- Alpha cutout uses `AlphaTest::GREATER_ZERO` with straight-alpha blending.
  The scene shader samples the texture, multiplies by vertex color, and
  discards failing alpha texels. See `src/renderer/gpu.rs:71-80`,
  `src/render3d/terrain.rs:970-976`, and `src/render3d/sprites.rs:836-869`.
- The window present path supports letterboxing, integer scaling, and one
  sharp-bilinear fragment shader. These options affect only the surface blit.
  See `src/renderer/windowed.rs:62-98` and `src/renderer/windowed.rs:197-229`.

## Algorithm families

### Scale2x, EPX, AdvMAME

Scale2x reads a 3x3 neighborhood pattern `(A..I)` around center `E`. The rules
use only five texels: `B`, `D`, `E`, `F`, and `H`. The center expands to 2x2
outputs `E0..E3`. A corner takes a neighbor color only when the two relevant
neighbors match and the opposite neighbors differ. Otherwise the output stays
`E`. Border texels clamp to the nearest in-bounds pixel. Scale4x applies
Scale2x twice. [Scale2x algorithm](https://scale2x.it/algorithm)
[Scale2x source and Scale4x note](https://github.com/amadvance/scale2x)

EPX (Eric Johnston, LucasArts, 1992) produces the exact same result as Scale2x.
AdvMAME2x is the same effect, developed for AdvanceMAME in 2001.
[Scale2x and EPX](https://scale2x.it/scale2xandepx)

- **Output properties:** The rules copy existing pixels. The output uses only
  source colors. This preserves an exact palette and binary alpha when the
  equality test includes alpha. The official rules use a 3x3 pattern but read
  only the 5-texel cross `(B,D,E,F,H)`. The libretro slang shader also reads
  those five texels. [Scale2x slang shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/scalenx/shaders/scale2x.slang)
- **License:** The reference Scale2x package is GPL-2.0. The slang shader
  header also states GNU-GPL. A clean WGSL implementation from the published
  rules needs a license review because the reference code is not permissive.
  [Scale2x COPYING](https://raw.githubusercontent.com/amadvance/scale2x/master/COPYING)
  [Scale2x slang shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/scalenx/shaders/scale2x.slang)
- **WGSL:** Easy to port. It needs 5 `textureLoad` reads and a 2-bit quadrant
  selection from the fractional UV. It works in arbitrary 3D perspective
  because decisions live in texture space. It also works as a screen-space 2x
  pass.
- **Artifacts:** It rounds diagonals with 2:1 steps. It changes single-pixel
  details, checkerboards, and thin lines when neighbors form accidental
  matches. Repeated application compounds the rounding and never adds real
  detail. It does little on continuous-tone or shaded content because exact
  color equality rarely holds.
- **Alpha warning:** Transparent texels can keep different hidden RGB values.
  Compare alpha separately, or map all alpha-zero texels to one class before
  equality tests. Then copy the chosen full RGBA texel.

### MMPX (Morgan McGuire and Mara Gagiu)

MMPX is a 2x pixel-art magnification filter. It uses equality tests, luma, and
rules for 1:1 slopes, intersections, and 2:1 slopes. Border sampling clamps to
the edge. It produces a 2x2 block `(J,K,L,M)` per source pixel. The reference C
code reads up to 25 texels: the 3x3 center, offsets of ±2 and ±3 on the axes,
and offset pairs near the corners. [MMPX paper](http://jcgt.org/published/0010/02/04/paper.pdf)
[MMPX C source](https://raw.githubusercontent.com/ITotalJustice/mmpx/master/mmpx.c)

- **Claims from the paper:** MMPX preserves the exact palette, transparency,
  and single-pixel features at 2x. It reconstructs curves, diagonal lines, and
  sharp corners. The authors report under 0.5 ms for a typical 64k-pixel full
  screen on a GPU or CPU for the 2x case. The paper also recommends EPX and
  base XBR for content with only rounded corners. It recommends HQX and
  antialiased XBR for content with large palettes, gradients, and antialiasing.
  [MMPX paper](http://jcgt.org/published/0010/02/04/paper.pdf)
- **License:** MIT. [MMPX C header](https://raw.githubusercontent.com/ITotalJustice/mmpx/master/mmpx.h)
  [MMPX slang shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/scalenx/shaders/mmpx.slang)
- **WGSL:** Medium effort. It needs up to 25 `textureLoad` reads and a long
  rule tree. The slang port uses RGB only and ignores alpha in equality and
  luma. A WGSL port must keep full RGBA equality and write alpha from the
  chosen source texel. [MMPX slang shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/scalenx/shaders/mmpx.slang)
- **Artifacts:** At 2x it is strong on crisp sprite pixel art. It is still a
  rule filter for hard-edged art. On shaded, quantized 5-bit textures, the
  equality rules fire less often. When they fire on dithering or compression
  noise, they can turn patterns into false lines. The paper defines only 2x.
  A 4x or 8x result needs chained 2x passes with intermediate textures.

### HQx (hqx: hq2x, hq3x, hq4x)

HQx analyzes the 3x3 neighborhood. It computes color differences from the
center in YUV with thresholds (Y=48, U=7, V=6 in the slang shader) and forms an
8-bit close/distant pattern. A 256-entry lookup table gives the output mix for
2x, 3x, or 4x. The libretro slang version uses two passes: pass1 computes the
pattern and cross index, and pass2 reads a LUT texture plus four reference
pixels and blends them. [hqx README](https://github.com/grom358/hqx)
[hqx pass1](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/hqx/shaders/pass1.slang)
[hqx pass2](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/hqx/shaders/pass2.inc)

- **Intended content:** The README says hqx "was not designed for photographs,
  but for images with clear sharp edges, like line graphics or cartoon
  sprites." It also says the filter was designed to process 256x256 images in
  real time. This is a poor match for pre-rendered 5-bit shaded textures.
  [hqx README](https://github.com/grom358/hqx)
- **License:** LGPL-2.1-or-later. The slang shader headers also state LGPL-2.1.
  [hqx COPYING](https://raw.githubusercontent.com/grom358/hqx/master/COPYING)
  [hq2x slang shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/hqx/shaders/hq2x.slang)
- **WGSL:** Possible, but it needs a LUT texture or a large rule table. It
  reads 9 source texels in pass1, then 1 index texel, 1 LUT texel, and 4
  reference texels in pass2. Native scales are 2x, 3x, and 4x. There is no
  native 8x mode. The slang pass ignores alpha and writes alpha 1.0.
- **Artifacts:** Blending creates new colors. It can blur fine detail, smear
  text, and create halos. It does not preserve an exact palette or binary
  alpha. Single-pixel features can vanish or turn into blobs.

### xBR family: xBR, xBR-lv2, Super-xBR, xBRZ

**xBR-lv2 (Hyllian).** The single-pass shader detects edge directions with
weighted color distances. It then mixes along edge directions using line
inequations and a sub-texel position `fp = fract(texCoord * TextureSize)`. The
standalone slang version reads 21 texels in a 5-row layout and supports
arbitrary output scale through its `XBR_BLENDING` path. The standard libretro
preset instead runs a 3x edge pass, then a b-spline stretch to the viewport.
[xBR-lv2 GLSL](https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/xbr-lv2.glsl)
[xBR-lv2 standalone](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/xbr/shaders/xbr-lv2-standalone.slang)
[xBR-lv2 preset](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/xbr/xbr-lv2.slangp)

**Super-xBR (Hyllian).** Super-xBR uses edge detection in a 4x4 (16-texel)
window and directional filters. It runs as multiple passes. The libretro preset
has six passes, including luma, pass0, a 2x pass1, pass2, jinc2, and deblur.
[Super-xBR pass0](https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/super-xbr/super-xbr-pass0.glsl)
[Super-xBR pass1](https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/super-xbr/super-xbr-pass1.glsl)
[Super-xBR preset](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/xbr/super-xbr.slangp)

**xBRZ (Zenju).** xBRZ is a CPU algorithm. It evaluates a 4x4 kernel per source
pixel and blends corners with a 3x3 kernel. It supports scale factors 2 to 6
and ARGB color with alpha. It mixes colors along edges and can create alpha
gradients. [xBRZ README](https://github.com/janisozaur/xbrz)
[xBRZ header](https://raw.githubusercontent.com/janisozaur/xbrz/master/xbrz.h)
[xBRZ source](https://raw.githubusercontent.com/janisozaur/xbrz/master/xbrz.cpp)

- **License:** xBRZ is GPL-3.0 with a limited linking exception for MAME.
  This is not compatible with copying into an MIT-licensed project. The
  shader port `2xbrz.slang` mixes Hyllian MIT code with GPL-3.0 xBRZ code and
  reads 21 texels for a 2x result. [xBRZ license](https://raw.githubusercontent.com/janisozaur/xbrz/master/License.txt)
  [xBRZ header](https://raw.githubusercontent.com/janisozaur/xbrz/master/xbrz.h)
  [2xbrz shader](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/xbrz/shaders/2xbrz.slang)
- **License for xBR-lv2 and Super-xBR:** MIT-style permission text in the
  shader headers. [xBR-lv2 GLSL](https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/xbr-lv2.glsl)
  [Super-xBR pass0](https://raw.githubusercontent.com/libretro/glsl-shaders/master/xbr/shaders/super-xbr/super-xbr-pass0.glsl)
- **WGSL:** xBR-lv2 is the most practical live option. A WGSL port needs 21
  taps and the line-weight math. It can evaluate sub-texel edges at arbitrary
  output resolution in texture space. Super-xBR needs multiple target
  textures and passes, so it suits cached or screen-space use. xBRZ is not a
  single-pass shader algorithm. Its shader port is fixed at 2x.
- **Alpha:** The libretro xBR-lv2, Super-xBR, and 2xbrz shaders read RGB only
  and write alpha 1.0. They drop binary alpha. Blending also creates new colors
  and semi-transparent values in algorithms that support alpha. A 1-bit alpha
  cutout must quantize alpha or use alpha-aware edge rules.
- **Artifacts:** Blended edges can halo and shimmer. Small details can be
  smeared or erased if thresholds treat nearby colors as equal. Text and thin
  lines can soften. Gradients in quantized textures can be treated as edges.
  The 21-tap cost is high for a live per-pixel sampler but acceptable for a
  one-time cached pass.

### Edge-directed interpolation: NEDI and related methods

NEDI (Li and Orchard, 2001) estimates local covariance coefficients from a
low-resolution window and applies geometric duality to a higher-resolution
grid. The paper reports about 1300 multiplications per pixel for an 8x8 local
window. Its hybrid mode limits covariance work to edge pixels and still runs
5 to 10 seconds versus under 1 second for linear interpolation in their
experiment. It is a 2x method for natural images, not a real-time pixel-art
scaler. [NEDI paper](https://www.ece.lsu.edu/gunturk/EE7700/NEDI.pdf)
[IEEE record](https://ieeexplore.ieee.org/document/951537)

The libretro NEDI slang port is a 2x multi-pass port. It solves a 2x2
correlation system from many luma taps across four windows in each pass, then
upscales horizontally and vertically and finishes with jinc. It is LGPL-3.0.
It ignores alpha and writes alpha 1.0. [NEDI shader pass0](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/nedi/shaders/nedi-pass0.slang)
[NEDI preset](https://raw.githubusercontent.com/libretro/slang-shaders/master/edge-smoothing/nedi/nedi.slangp)

Related spatial edge-directed methods include directional cubic convolution
interpolation (DCCI, Zhou, Shen, and Dong, 2012) and FSR1 EASU (12-tap
edge-adaptive spatial upsampling followed by RCAS). These target video or
natural images. They add no pixel-art shape rules and cost more than CAS.
[DCCI paper](https://digital-library.theiet.org/doi/10.1049/iet-ipr.2011.0534)
[FSR1 header](https://raw.githubusercontent.com/godotengine/godot/master/thirdparty/amd-fsr2/shaders/ffx_fsr1.h)

### Sharpening: CAS and RCAS

**CAS (AMD FidelityFX Contrast Adaptive Sharpening).** CAS is a spatial
sharpener with optional upsampling. The sharpen-only path uses the minimal 3x3
source window. The scaling path loads a 4x4 window and interpolates four
sharpen results. The negative lobe weight adapts to local contrast by channel.
It needs linear RGB input and does not process alpha. The scaling path supports
up to 4x area (for example 1080p to 4K), and the source calls this the quality
limit for its 3x3 taps. [CAS header](https://raw.githubusercontent.com/GPUOpen-Effects/FidelityFX-CAS/master/ffx-cas/ffx_cas.h)
[CAS repository and MIT license](https://github.com/GPUOpen-Effects/FidelityFX-CAS)
[CAS documentation](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/contrast-adaptive-sharpening)

**RCAS (Robust Contrast Adaptive Sharpening).** RCAS is the FSR1 sharpening
pass. It uses a 5-tap cross (`b,d,e,f,h`) inside a 3x3 neighborhood. It solves
for the largest negative lobe that does not clip the output. It does not
scale. It supports optional alpha passthrough. Input must be linear.
[FSR1 header](https://raw.githubusercontent.com/godotengine/godot/master/thirdparty/amd-fsr2/shaders/ffx_fsr1.h)

- **License:** MIT. [CAS header](https://raw.githubusercontent.com/GPUOpen-Effects/FidelityFX-CAS/master/ffx-cas/ffx_cas.h)
  [FSR1 header](https://raw.githubusercontent.com/godotengine/godot/master/thirdparty/amd-fsr2/shaders/ffx_fsr1.h)
- **WGSL:** Easy to port as a per-texture or screen-space pass. It needs 3x3
  or 4x4 taps and linear color math.
- **Effect on textures:** CAS and RCAS do not reconstruct curves or corners.
  On linearly filtered textures they reduce blur. On nearest textures they
  sharpen the block edges and can add halos or amplify dithering and noise.
  They cannot turn a 256x256 texture into a clean 4x or 8x shape upscale.

### Sharp-bilinear, pixel-footprint filters, and pixel-perfect scaling

**Sharp-bilinear.** The public-domain sharp-bilinear shader combines an
integer nearest prescale with hardware bilinear stretching. It keeps pixels
crisp without pixel wobble at non-integer window scales. [sharp-bilinear slang](https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/sharp-bilinear.slang)
[sharp-bilinear-simple GLSL](https://raw.githubusercontent.com/libretro/glsl-shaders/master/interpolation/shaders/sharp-bilinear-simple.glsl)
[rsn8887 shaders](https://github.com/rsn8887/Sharp-Bilinear-Shaders)

OpenSoulbringer's present shader is a single-tap analytic sharp-bilinear remap.
It computes `scale = dest_size / source_size`, keeps a hard region in each
texel, and ramps near texel boundaries. See `src/renderer/windowed.rs:68-82`.
It is a screen-space sampler for uniform axis-aligned scaling. In a 3D
perspective texture, the scale varies per fragment and the axes can be
anisotropic. A per-texture version would need derivatives or a fixed
virtual-scale rule. It preserves block structure and has no shape awareness.

**Pixel-footprint shaders.** These integrate an analytic pixel footprint at
arbitrary output scale. Their core limitation is screen-space orientation and
uniform pixel size, although the coverage math also works per texture if fed
the footprint Jacobian.

- `sharp-shimmerless` (public domain): treats source pixels as rectangles and
  computes the area overlap with the output pixel. [sharp-shimmerless](https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/sharp-shimmerless.slang)
- `pixel_aa` (CC0): computes anti-aliased texel transitions with one bilinear
  tap and analytic slopes. It reports integer scales as pixel-perfect.
  [pixel_aa](https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/pixel_aa/pixel_aa.slang)
- `bandlimit-pixel` (MIT): band-limited pixel footprint filter using up to
  4x4 taps. [bandlimit-pixel](https://raw.githubusercontent.com/libretro/slang-shaders/master/pixel-art-scaling/shaders/bandlimit-pixel.slang)

These shaders reduce block-edge aliasing and shimmer. They do not round
corners or redraw diagonal shapes. On 5-bit shaded textures they may be a
better fit than rule-based pixel-art scalers because they preserve continuous
tone. At 4x or 8x they still show large flat blocks.

**Integer scaling.** RetroArch's integer scaling enlarges the whole frame by
whole-number steps. [RetroArch configuration](https://github.com/libretro/RetroArch/blob/master/retroarch.cfg)
OpenSoulbringer's `integer_scale`, `keep_aspect`, and `sharp_bilinear` options
apply only to the window surface blit (`src/renderer/windowed.rs:85-105`).
They do not change texture sampling in the 3D scene.

**Screen-space shader chains.** Libretro/RetroArch shader chains stack
full-screen passes. Each pass renders a quad to a texture, and scale factors
accumulate. The last pass stretches to the window. [Libretro shader guide](https://docs.libretro.com/guides/shaders/)
mpv's `--glsl-shaders` hooks are frame-level fragment hooks over intermediate
textures. [mpv manual](https://mpv.io/manual/master/) Both operate on the
rendered frame, not on a texture page referenced by 3D UVs. To use them for
texture pixelation, the engine would first render at a fixed low resolution.
That conflicts with arbitrary-resolution rendering and can damage HUD, text,
and 3D geometry.

### Palette and indexed-color considerations

- Palette-preserving algorithms (Scale2x, EPX, MMPX) emit only source pixels.
  They can keep the exact A1R5G5B5 palette and binary alpha at 2x. HQx, xBR,
  xBR-lv2, Super-xBR, and xBRZ blend colors. Their blends add new colors and
  can create fractional alpha in alpha-aware ports.
- The renderer decodes palette8 and A1R5G5B5 sources to RGBA8 at upload time.
  See `src/d3d7/texture.rs:152-181`. The original index is gone. A WGSL shader
  can compare exact decoded RGBA values. Palette index comparison would need a
  companion index texture. For `.b16` pages there is no palette index to keep.
- Terrain and object pages treat palette index 0 as transparent. Font pages
  treat every nonzero index as opaque. See `src/render3d/pages.rs:48-50`.
  With straight alpha and hidden RGB in transparent texels, blended filters
  can pull hidden color into silhouette edges. Alpha-aware comparisons and
  alpha dilation or premultiplication are needed for clean cutouts.
- Offline vectorization such as Kopf and Lischinski's depixelizing algorithm
  is not a real-time texture filter and is out of scope for immediate
  integration. [Depixelizing Pixel Art](https://johanneskopf.de/publications/pixelart/index.html)

## Comparison

| Option | Native scale | Neighborhood / taps | Per-texture WGSL? | New colors / alpha | License | 4x / 8x quality | Main artifacts |
|---|---|---|---|---|---|---|---|
| Scale2x / EPX | 2x, Scale3x 3x, Scale4x is 2x twice | 3x3 pattern, 5 reads | Yes, trivial | No new colors. Preserves binary alpha if RGBA-aware | GPL-2.0 reference, GPL slang | 4x via twice. 8x via three passes. Rounds 2:1 steps, adds no detail | Single-pixel loss, checkerboard changes, over-rounding on repeated passes |
| MMPX | 2x only | Up to 25 reads | Yes, medium effort | No new colors. Alpha-aware in C port | MIT | 4x/8x only by chaining 2x. Recursive artifacts | False lines on dithering or shaded 5-bit content. Slang port drops alpha |
| HQx / hqx | 2x, 3x, 4x | 3x3 + LUT (2 passes) | Harder, needs LUT/table | Blends, new colors. Slang drops alpha | LGPL-2.1 | 4x native max. 8x by chaining, soft | Blur, halos, text smear, lost single-pixel detail. Not for photos |
| xBR-lv2 | Arbitrary (standalone), 3x preset | 21 reads, 1 pass | Yes, medium-high effort | Blends. Slang drops alpha | MIT | Direct 4x/8x evaluation possible, edges only. Interiors blocky | Halos, smeared details, gradient false edges, high tap cost |
| Super-xBR | 2x per pass, multi-pass | 4x4 taps + jinc | Multi-pass, not single shader | Blends. Slang drops alpha | MIT | 4x by two 2x stages. 8x by more stages, costly | Similar to xBR plus multi-pass cost |
| xBRZ | 2x to 6x CPU | 4x4 kernel + blend | No single pass. 2x shader port | Blends. CPU ARGB supports alpha gradients | GPL-3.0 with MAME exception, shader port mixed MIT/GPL | Up to 6x only. 8x unsupported. CPU only | Blended edges, alpha gradients, license conflict with MIT project |
| NEDI | 2x | 8x8 covariance window, ~1300 mult/pixel in paper | Not practical live | Blends, no alpha | LGPL-3.0 shader port | 4x/8x by chaining 2x, not real-time | Ringing, overshoot, blur. Natural-image target |
| CAS | Sharpen 1x, scale up to 4x area | 3x3 sharpen, 4x4 scaled | Yes, easy | RGB only, no alpha | MIT | Scaling unsupported beyond 4x area. Sharpen does not add shape detail | Halos, noise/dither amplification. Needs linear RGB |
| RCAS | Sharpen only, after upscale | 5-tap cross in 3x3 | Yes, easy | Optional alpha passthrough | MIT | No scaling. Sharpen only | Halos if overdriven. Does not reconstruct shapes |
| Sharp-bilinear | Arbitrary window scale | 1 bilinear tap | Possible with per-fragment scale | No new colors | Public domain | No shape change. Blocks stay blocks | Shimmer in perspective. Needs footprint-aware scale per texture |
| Pixel-footprint shaders | Arbitrary | 1 to 4x4 taps | Possible with Jacobian | Anti-aliased edges, new blend colors | CC0 / public domain / MIT | No shape change. Smooths block edges | Still blocky at 4x/8x. Screen-space orientation assumptions |
| Integer / screen-space chains | Whole frame 2x/3x etc. | Varies | No, frame-level only | Varies | Varies | Cannot fix 3D texture UVs without fixed low-res render | Wrong fit for arbitrary-resolution 3D and HUD |

## Recommendation for OpenSoulbringer

Texture upscaling will be an optional modular QoL feature, not a core
renderer requirement. It must default to off, keep an isolated module and
config surface, and leave the default and parity paths byte-for-byte
unchanged. When the option is off, the renderer must use the current
`Rgba8Unorm` textures with one mip level, the current nearest or linear
samplers, and no extra GPU passes or cache allocations.

1. Treat the window present path and the texture sampling path as separate
   problems. Keep the existing present `sharp_bilinear` and `integer_scale`
   options. They handle window scaling only.
2. Put the feature in an isolated QoL module with its own config keys (for
   example `texture_upscale = "off" | "sharp" | "pixel_2x" | ...`, plus a
   tier or method field). Default to `off`. The core renderer keeps its
   current API and behavior when the feature is disabled.
3. Do not default to a blanket 8x cached upscale for every page. The memory
   and write cost is 64x the source page, and rule-based pixel-art filters add
   no real detail. They reshape existing texel boundaries.
4. Split content paths and expose method/tier choice to the user:
   - `.ty7` character sprites, UI glyphs, and other true pixel-art pages can
     use a 2x or 4x cached scale, or a live alpha-aware Scale2x/MMPX-style
     shader. Prefer source-color-only rules to keep the exact palette and
     binary alpha.
   - Terrain, walls, and other pre-rendered 5-bit shaded textures should not
     use HQx or xBR shape resampling by default. Use a low-cost crisp
     reconstruction such as sharp-bilinear, pixel-footprint filtering, or
     mild RCAS/CAS in linear light, with alpha handled separately. Compare
     captures against nearest and linear before choosing.
5. If caching is added, start with 2x or 4x for visible or close pages only.
   Use LRU eviction and a hard VRAM budget. The cache must lazy-load and
   evict back to the original 256x256 texture when over budget. Generate the
   cache in a compute pass that writes an NxN block per source texel.
   Invalidate on `update_texture_rgba`, `upload_b16_page`, and
   `release_texture`. See `src/renderer/mod.rs:632-734`.
6. Generate mip levels or use a footprint-aware LOD rule. A 2048x2048 virtual
   texture will be minified on screen at normal camera distances. Sampling it
   with one mip level causes aliasing and shimmer that can look worse than the
   256x256 nearest texture.
7. Keep per-page metadata in the optional module: logical size (256), scale
   factor, algorithm, source generation, and dirty flag. Feed the logical 256
   size, not the physical size, into any live filtering shader. Do not change
   global `TextureGpu` fields in a way that alters the disabled path.

### Integration shape

- **Off path:** No cache, no extra pipeline, no extra texture binding path, no
  extra sampler state. Existing scene shader and present shader run as today.
  Default captures and parity tests must produce identical output.
- **Config surface:** A single isolated config module or subsection with
  method and tier fields. Keep values parsed and validated in that module.
  The core config can carry the optional settings without depending on the
  upscale implementation.
- **Runtime module:** Separate cache map keyed by texture handle, generation,
  and method. Separate compute or fragment pipeline created lazily only when
  the feature is enabled. Separate bind group only for enabled draws.
- **Fallback:** On budget exhaustion, unsupported format, GPU error, or
  disabled feature, release cached textures and draw with the original
  texture and current sampler. No parity gate or default frame changes.
- **Future user choice:** Keep method and tier as runtime-selected values.
  This permits adding a 2x/4x cached mode, a live shader mode, or a
  sharpening mode later without changing the engine default path.

## Assessment of per-texture 8x cached upscale proposal

**Feasibility.** The design is technically feasible in wgpu 31 as an optional
module, with default off. A 256x256 page can be upscaled once to 2048x2048
with a compute pass or an offscreen fragment pass, then cached. Because page
UVs in OpenSoulbringer are already normalized fractions (`pixel / 256`),
uniform scaling of the whole page leaves 0..1 UVs unchanged. Most geometry
needs no UV rewrite. Subrect UVs from `UvRect`, `.ty7` bounds, terrain
high-word UVs, and HUD inclusive endpoints also stay correct because they are
fractions of the whole page. Only code that treats UVs as physical texel
coordinates or reads texture dimensions needs the scale factor. Examples are
`UvRect::from_pixels` when given physical sizes (`src/renderer/types.rs:175-194`),
`Renderer::texture_size`, `src/d3d7/texture.rs` CPU sampling helpers, any new
shader that converts UV to texel indices, and mip LOD selection. When the
feature is disabled, none of these paths run and rendering stays exact.

**Quality limit.** The algorithm choice limits the result more than the
upscale factor. Scale2x/EPX, HQx, xBR/xBRZ, and MMPX rebuild hard pixel-art
edges from flat colors. They do not invent texture detail. At 4x or 8x they
produce large flat areas with smooth or stepped silhouettes at 1/4 or 1/8
source-texel granularity. On 1999 pre-rendered 5-bit textures with shading,
dithering, and many nearby colors, equality and threshold rules fire
inconsistently. They can create false edges or leave most of the texture
unchanged. The MMPX paper itself points large palettes, gradients, and
antialiasing toward HQX or antialiased XBR, and the HQx README excludes
photographic content. xBR-lv2 can be evaluated directly at 4x or 8x, but it
only blends detected edges, needs 21 taps per output pixel, and is still not a
detail synthesizer. CAS, RCAS, sharp-bilinear, and pixel-footprint filters do
not change shape at all. They sharpen or anti-alias the existing blocks.

**Cost and memory.** A 2048x2048 RGBA8 page is 16 MiB, which is 64x the 256
KiB source page. A full mip chain adds 33 percent, or about 21.3 MiB. At 4x,
the page is 4 MiB and about 5.3 MiB with mips. One hundred cached 8x pages use
1.6 GiB. Five hundred use 8 GiB. One hundred 4x pages use 400 MiB, and five
hundred use 2 GiB. BC1 or BC7 could reduce 8x memory to 2 or 4 MiB per page,
but that needs format support, block-compression quality checks, and care
with 1-bit alpha. For a one-time pass, the cheapest design has one invocation
per source texel (65,536 invocations) that computes a rule result and writes
an 8x8 block (64 texels). The 16 MiB write dominates. At an effective 50 GB/s
this is a 0.34 ms theoretical floor, and at 10 GB/s it is 1.68 ms. Dispatch
overhead, reads, and cache misses add to this. A naive fragment pass over
4,194,304 output pixels with 5 to 21 taps does 21M to 88M reads and wastes
work. The MMPX paper measured under 0.5 ms for a 64k-pixel 2x output on a GPU
or CPU, which is 16x fewer output pixels than 8x. Lazy first-use generation can
therefore stall a frame for each new page. Generating several visible pages in
one frame can cause a visible hitch.

**Pitfalls.**

- **Mipmaps and minification.** A 2048x2048 texture is often minified on a
  1080p or 1440p window. With one mip level and nearest or linear sampling,
  the fine upscaled pattern aliases and shimmers. Add mips or footprint-aware
  filtering, or the result can look worse than the 256x256 nearest texture.
  The current renderer has one mip level (`src/renderer/gpu.rs:342`).
- **Alpha and palette.** HQx, xBR, and the libretro shader ports blend colors
  and drop or alter alpha. The engine uses `AlphaTest::GREATER_ZERO` with
  straight-alpha blending (`src/renderer/gpu.rs:71-80`). Fractional alpha or
  hidden transparent RGB can create halos and break cutouts. Prefer source-
  color-only rules with RGBA-aware comparisons, or quantize alpha back to 0
  or 255 and dilate edge colors.
- **Cache invalidation.** The renderer supports in-place overwrite through
  `update_texture_rgba` and `upload_b16_page` (`src/renderer/mod.rs:659-700`).
  A cache keyed only by `TextureId` will serve stale data. Key by handle
  generation, dimensions, algorithm, and dirty state. Release cached textures
  in `release_texture`.
- **Load and memory spikes.** `create_textures_b16` uploads every page in a
  container at once (`src/renderer/mod.rs:702-720`). Eager 8x generation would
  multiply load time and VRAM. Thousands of pages at 8x are not viable without
  eviction and on-demand generation.
- **Diminishing returns.** 8x helps only when one source texel covers more
  than 8 screen pixels. If a texel covers 2 to 4 screen pixels, 2x or 4x is
  enough. Most 3D world and HUD views fall in that range.

**What must be true for it to beat nearest and linear.**

1. The feature must stay optional and default off. The disabled path must use
   the original 256x256 textures and current samplers with no cache.
2. The page content must be hard-edged pixel art, not continuous-tone
   pre-rendered texture, or the chosen filter must be a non-shape sharpening
   or footprint filter.
3. The algorithm must be alpha-aware and palette-safe, or alpha must be
   re-binarized without color bleed.
4. The cache must use an appropriate scale (usually 2x or 4x). Use 8x only for
   pages that cover large screen areas.
5. The cache must have a hard VRAM budget, lazy generation, and LRU eviction
   back to the original 256x256 texture.
6. The sampling path must handle minification with mips or a LOD rule.
7. The cache must invalidate on texture overwrite.
8. The engine must compare captures against nearest, linear, and sharp-
   bilinear on representative terrain, sprite, and HUD pages before enabling
   it by default.

Under those conditions, a selective 2x or 4x cached upscale or a live
alpha-aware shader can improve sprite and UI edges. Without them, a blanket
8x cache mostly increases memory and cost while adding pixel-art rounding to
textures that were never drawn as pixel art.
