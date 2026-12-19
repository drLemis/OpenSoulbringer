# Renderer Implementation (Phase 3.2)

Status: Phase 3.2 implements the engine-level renderer contract on `wgpu` 31.0.1 with Direct3D 12 as the default backend on Windows and Vulkan selectable or used as fallback. Headless D3D12 rendering, PNG capture, `.b16` texture upload, the 640x480 virtual UI canvas, clipping, alpha blending, depth, and a windowed winit output path work on the target machine. Phase 3.1 export mapping and Phase 3.3 replay/parity work are not part of this change. See "Phase 3.1 reconciliation" below.

## Modules

| File | Responsibility |
|---|---|
| `src/renderer/mod.rs` | Public `Renderer` contract, frame lifecycle, rendering, clipping, texture API, draw recording, module docs |
| `src/renderer/config.rs` | `RenderConfig`, `BackendPreference`, `BackendKind`, `OutputMode`, UI canvas constants, `MAX_DIMENSION`, `RendererError` |
| `src/renderer/types.rs` | `Color`, `Rect`, `UvRect`, `TextureId`, `FilterMode`, `Quad`, `Vertex`, `TriangleBatch`, `WorldDraw`, coordinate and scissor helpers |
| `src/renderer/frame.rs` | `RgbaFrame`, pixel access, PNG save (`save_png`) |
| `src/renderer/texture.rs` | RGBA8 validation and `.b16` decoding through `crate::data::b16` only |
| `src/renderer/gpu.rs` | wgpu backend selection, pipeline layout, pipelines, samplers, texture bind groups, offscreen target, readback, minimal `block_on` |
| `src/renderer/windowed.rs` | `WindowedOptions`, `WindowFrame`, `WindowPresenter`, `run_windowed` (winit + surface blit) |
| `tests/renderer.rs` | Headless integration tests and ignored sample-PNG test |
| `tests/renderer_windowed.rs` | Ignored windowed smoke test |

`src/lib.rs`, `src/data/**`, and other modules were not edited. `pub mod renderer;` was already present in `src/lib.rs`.

## Dependencies

Added to `Cargo.toml`:

| Crate | Version / features | Justification |
|---|---|---|
| `wgpu` | `31.0.1`, `default-features = false`, features `std`, `dx12`, `vulkan`, `wgsl` | GPU abstraction for D3D12 and Vulkan; only the two target backends and WGSL are enabled. |
| `winit` | `0.30.13`, `default-features = false`, features `rwh_06` | Window creation and event loop for the windowed output path. Headless code never calls it. |
| `png` | `0.18.1` | PNG encoding for `RgbaFrame::save_png`. |
| `bytemuck` | `1.25.2`, features `derive` | Safe vertex byte conversion for GPU vertex buffers. |

`Cargo.lock` was updated by Cargo. The dev profile remains `debug = 0`, `codegen-units = 16`, and `.cargo/config.toml` keeps `lld-link`. `block_on` is a small local executor, so no async runtime crate is used.

## Public API summary

All items are re-exported from `opensoulbringer::renderer`.

### Configuration and errors

- `UI_CANVAS_WIDTH = 640`, `UI_CANVAS_HEIGHT = 480`, `MAX_DIMENSION = 8192`.
- `BackendPreference::{Auto, D3D12, Vulkan}`. `Default` is `Auto`.
- `BackendKind::{D3D12, Vulkan}`. Reported by `Renderer::resolved_backend()`.
- `OutputMode::{Headless, Windowed}`. `Default` is `Headless`.
- `RenderConfig { backend, output, width, height }` with `Default` (640x480 headless), `headless(width, height)`, `windowed(width, height)`, `with_backend(backend)`, and `validate()`.
- `RendererError::{InvalidConfig, InvalidTexture, InvalidDraw, FrameState, NoAdapter { requested, reason }, UnsupportedBackend, Device, Surface, InvalidFrame, NoFrameAvailable, Io { path, message }}`. It implements `Display` and `std::error::Error`. Messages include the failing dimension, byte count, texture handle, backend, reason, or path.

### Values and draw stream types

- `Color { r, g, b, a }` (straight-alpha RGBA8) with `rgb`, `rgba`, `from_rgba`, `to_rgba`, `with_alpha`, and constants `BLACK`, `WHITE`, `TRANSPARENT`, `RED`, `GREEN`, `BLUE`.
- `Rect { x, y, width, height }` with `new`, `from_min_max`, `right`, `bottom`, `is_empty`, `contains`, `intersect`. Drawing and clipping require finite positions and finite, non-negative sizes.
- `UvRect { u0, v0, u1, v1 }` with `FULL`, `new`, and `from_pixels(x, y, width, height, texture_width, texture_height)`. `(0, 0)` is the top-left texel.
- `FilterMode::{Nearest, Linear}`. `Default` is `Nearest`.
- `TextureId`: opaque handle with generation tracking.
- `Quad { texture: Option<TextureId>, dest, uv, color, z, filter }` with `solid(dest, color)`, `textured(texture, dest)`, and `with_uv`, `with_color`, `with_z`, `with_filter`. `texture: None` samples an internal 1x1 white texture, so the result is the vertex color.
- `Vertex { x, y, z, u, v, color }` with `new`: output-frame pixel coordinates, depth in `0.0..=1.0`, UV, color.
- `TriangleBatch { texture, vertices, filter }` with `new` and `with_filter`. Vertex count must be a multiple of 3.
- `WorldDraw::{Quad(Quad), Triangles(TriangleBatch)}`.

### `Renderer`

Initialization and metadata:

- `Renderer::new(&RenderConfig) -> Result<Renderer, RendererError>` validates the config before touching the GPU and initializes a headless-capable renderer on the selected backend.
- `config()`, `resolved_backend()`, `adapter_name()`, `output_size()`, `ui_canvas_size()`, `ui_to_output_rect(Rect)`.
- `resize(width, height) -> Result<(), RendererError>` recreates the offscreen target between frames and clears the cached frame. Existing textures remain valid.
- `Renderer` implements `Debug`.

Frame lifecycle and readback:

- `begin_frame() -> Result<(), RendererError>` resets the draw list, clip stack, and clear color (opaque black).
- `clear(Color) -> Result<(), RendererError>` sets the frame clear color.
- `end_frame() -> Result<RgbaFrame, RendererError>` executes one render pass, clears depth to `1.0`, copies the color target to a readback buffer, and returns the packed RGBA8 frame. Draws execute in recorded order.
- `is_in_frame()`, `last_frame() -> Option<&RgbaFrame>`, `capture_frame() -> Result<RgbaFrame, RendererError>`.

Textures:

- `create_texture_rgba(width, height, &[u8]) -> Result<TextureId, RendererError>` accepts tightly packed RGBA8 data (`width * height * 4` bytes, top row first). Dimensions must be non-zero and at most `MAX_DIMENSION`.
- `create_texture_b16_page(&[u8]) -> Result<TextureId, RendererError>` decodes one headerless 131,072-byte raw `.b16` page through `crate::data::b16::RawPage::from_bytes` and uploads it as 256x256.
- `upload_b16_page(&b16::RawPage) -> Result<TextureId, RendererError>` converts an already-decoded `RawPage` with `RawPage::rgba8_bytes()` and uploads it. A page whose pixel count does not match its dimensions is rejected.
- `create_textures_b16(&[u8]) -> Result<Vec<TextureId>, RendererError>` accepts a raw page (one texture) or a container (one texture per payload page in page-index order, decoded through `b16::parse_container`, `ContainerView::decode_page`, and `RawPage::rgba8_bytes()`). On failure it releases textures created by that call.
- `release_texture(TextureId) -> Result<(), RendererError>` invalidates the handle. The slot is reused later with a new generation; old handles stay invalid and return `InvalidTexture`.
- `texture_size(TextureId)`, `texture_count()`.

The renderer does not parse `.b16` bytes itself. All `.b16` parsing and pixel decoding uses the Phase 1 public API in `src/data/b16.rs`.

Drawing and clipping:

- World (depth-tested, output pixels): `draw_world_quad(&Quad)`, `draw_world_triangles(&TriangleBatch)`, `draw_world(&[WorldDraw])`.
- UI (640x480 virtual canvas units, flat): `draw_ui_quad(&Quad)`, `draw_ui(&[Quad])`, `draw_ui_rect(Rect, Color)`.
- Canvas-authored screen quads with explicit state: `draw_ui_quad_with_state(&Quad, DrawState)`.
- Inverse canvas mapping: `output_to_ui_point(x, y, width, height)`.
- Flat screen (output pixels, depth ignored): `draw_screen_quad(&Quad)`, `draw_screen_rect(Rect, Color)`.
- Clipping in output pixels: `set_clip_rect(Option<Rect>)`, `push_clip_rect(Rect)`, `pop_clip_rect()`, `current_clip_rect()`.
- Clipping in canvas units: `set_ui_clip_rect(Option<Rect>)`, `push_ui_clip_rect(Rect)`. `pop_clip_rect()` pops entries from either push method. The base clip cannot be popped.

### `RgbaFrame`

- `RgbaFrame::new(width, height, pixels)`, `width()`, `height()`, `pixels()`, `into_pixels()`, `pixel(x, y) -> Option<[u8; 4]>`.
- `save_png(path) -> Result<(), RendererError>` writes an 8-bit RGBA PNG and creates missing parent directories. File and encoder failures return `RendererError::Io`.

### Windowed API

- `WindowedOptions { title, resizable, max_frames }` with `Default`.
- `WindowFrame { index, width, height }` passed to the draw callback.
- `WindowPresenter` owns the wgpu surface and blit pipeline; `format()`, `resize(&Renderer, width, height)`, `present(&Renderer)`.
- `run_windowed(&RenderConfig, WindowedOptions, callback) -> Result<(), RendererError>` creates the window on the first `resumed` event, renders with `begin_frame`/callback/`end_frame`, presents the offscreen frame, and exits when the window closes or after `max_frames` frames. The callback signature is `FnMut(&mut Renderer, WindowFrame) -> Result<(), RendererError> + 'static`.

## Backend behavior

- `BackendPreference::Auto` tries Direct3D 12 first on Windows, then Vulkan. On macOS it uses Metal, and on Linux it uses Vulkan. A failure to find an adapter or create a device for one backend falls through to the next candidate.
- `BackendPreference::D3D12` and `BackendPreference::Vulkan` try only that backend. If it cannot be used, `Renderer::new` returns `RendererError::NoAdapter { requested, reason }` with each per-backend failure in `reason`.
- Only the `dx12` and `vulkan` wgpu backend features are compiled. An adapter reporting any other backend produces `RendererError::UnsupportedBackend`.
- `Auto` resolved to D3D12 on the target machine (Windows 10, GTX 1660 SUPER). An explicit Vulkan headless test also initialized and rendered on the same machine.
- Headless mode uses no surface and creates no window. The wgpu instance is dropped after device and queue creation; the adapter is kept for windowed surface capability queries and diagnostics.
- The windowed path loops over the same backend order, creates a window surface for each candidate instance, and requests an adapter with `compatible_surface: Some(&surface)`. This keeps D3D12 preference and Vulkan fallback consistent between headless and windowed modes.

## Rendering behavior

- **Target:** one offscreen `Rgba8Unorm` color texture plus a `Depth32Float` depth buffer. `Rgba8Unorm` is deliberately non-sRGB so frame bytes match 8-bit color values without gamma conversion. The texture also has `TEXTURE_BINDING` usage for windowed presentation.
- **Draw execution:** draw calls are validated and recorded during the frame, then executed in one render pass in call order. Vertex data is converted to normalized device coordinates on the CPU and uploaded in one frame vertex buffer. This gives deterministic frames for the same draw stream.
- **Clear:** `begin_frame` resets the clear color to opaque black. `clear` changes it for the current frame. The pass clears color to that value and depth to `1.0` even with no draws.
- **Alpha blending:** always enabled on both pipelines with straight-alpha source-over blending: color `SrcAlpha` / `OneMinusSrcAlpha` (`Add`), alpha `One` / `OneMinusSrcAlpha` (`Add`). Sampled texels are multiplied by the vertex color. A `.b16` texel with the alpha bit clear decodes to `(r, g, b, 0)`, contributes zero color, and leaves the destination unchanged over an opaque target.
- **Depth:** world draws (`draw_world_quad`, `draw_world_triangles`, `draw_world`) use depth compare `LessEqual`, write depth, and require `z` in `0.0..=1.0` (0 is nearest). Flat UI and screen draws use depth compare `Always` and do not write depth, so they draw over earlier world draws regardless of `z`.
- **UI canvas mapping:** canvas coordinates map to the output frame as `x * W / 640`, `y * H / 480`. This matches the layout convention in `docs/reference/soulbringer-modern.md` and stretches the full canvas to the output frame for both 4:3 and 16:9 sizes. `ui_to_output_rect` exposes the same mapping.
- **Clipping:** the clip stack stores rectangles in output pixels. `set_clip_rect` replaces the base clip; `push_clip_rect` intersects with the current clip; `pop_clip_rect` restores the parent. Each draw converts the effective clip to an integer scissor by flooring the top-left, ceiling the bottom-right, clamping to the frame, and skipping draws with an empty scissor. UI clip methods convert canvas rectangles to output pixels before applying the same stack.
- **Sampling:** each texture has a nearest and a linear sampler bind group, both clamp-to-edge. `FilterMode::Nearest` is the default. `Quad::filter` and `TriangleBatch::filter` select the sampler per draw.
- **Geometry:** quads expand to two triangles in top-left, top-right, bottom-right, bottom-left order with the given UV rectangle. Triangle batches are rasterized as a triangle list with culling disabled. Quads with zero width or height and empty triangle batches record nothing.
- **Validation:** draws outside a frame, `end_frame` without `begin_frame`, duplicate `begin_frame`, `resize` inside a frame, and popping the base clip return `FrameState`. Non-finite positions or UVs, negative sizes, world depth outside `0.0..=1.0`, triangle counts not divisible by 3, and released or unknown textures are rejected with `InvalidDraw` or `InvalidTexture` before GPU submission.

## Texture handling

- Raw RGBA8 uploads use `Rgba8Unorm` with `TEXTURE_BINDING | COPY_DST`, one mip level, and `queue.write_texture` with `bytes_per_row = width * 4`.
- `.b16` raw pages are fixed 256x256 `A1R5G5B5`. The Phase 1 decoder expands 5-bit channels with bit replication and maps the 1-bit alpha to `0` or `255`. The decoded layout is row-major with row 0 at the top, so UV `(0, 0)` is the file's first pixel.
- `.b16` containers are validated by `b16::parse_container`. The renderer ignores the slot table for upload order and returns textures in payload page-index order (`0..page_count`). Slot-table placement is Phase 3.1/3.3 mapping work.
- Texture handles encode an index and generation. Release clears the slot GPU reference, increments the generation, and pushes the index onto a free list. New textures reuse free slots with the new generation. In-flight recorded draws hold an `Arc` to the GPU texture, so releasing a texture before `end_frame` does not invalidate already recorded draws; later draws with the old handle fail with `InvalidTexture`.
- `texture_count()` excludes the internal 1x1 white texture used for untextured draws.

## Windowed output path

The windowed path is implemented, not a stub:

1. `run_windowed` creates a winit event loop and application handler. No window is created until `resumed`.
2. On `resumed`, the handler creates a window sized from the config, tries backends in preference order with a surface compatible with the window, creates the device, builds a `Renderer` from the selected parts, and creates a `WindowPresenter` that configures the swap chain.
3. For each `RedrawRequested`, the handler runs `begin_frame`, the caller's draw callback, `end_frame`, and `WindowPresenter::present`. The presenter renders a fullscreen triangle that samples the renderer's offscreen color view with a linear clamp sampler and presents the swap-chain texture with `Queue::present`.
4. The presenter prefers a non-sRGB surface format (`Bgra8Unorm` or `Rgba8Unorm`) when the surface supports one, uses `PresentMode::Fifo`, and falls back to the first supported format otherwise. Transient states (`Timeout`, `Occluded`, `Outdated`, `Lost`) skip the frame and reconfigure when needed; `Validation` returns `RendererError::Surface`.
5. `WindowEvent::Resized` resizes the renderer target and reconfigures the swap chain. `CloseRequested` exits. `max_frames` exits after that many presented frames.
6. `WindowPresenter` creates the blit bind group each frame because it references the current output view. This is simple and correct for Phase 3.2; caching it until resize is a later optimization.

Notes and limits:

- On Windows the event loop builder sets `with_any_thread(true)` so the ignored smoke test can run from cargo's test thread. On platforms where winit requires the main thread, event-loop creation is wrapped in `catch_unwind` and returns `RendererError::Surface` instead of panicking.
- winit allows one event loop per process. `run_windowed` can be called once per process; tests do not create windows unless explicitly run with `--ignored`.
- The callback has no direct stop handle. Use `max_frames` for automated runs or close the window for interactive runs. Input handling, multiple windows, and audio belong to Phase 5.
- Windowed rendering still returns an `RgbaFrame` internally from `end_frame`; the windowed loop discards it after presentation.

## Error handling summary

| Condition | Error |
|---|---|
| Zero or oversized output width/height in config or resize | `InvalidConfig` |
| RGBA dimensions zero/oversized or byte length mismatch | `InvalidTexture` |
| Truncated, malformed, or bad-header raw/container `.b16` | `InvalidTexture` (message wraps the `data::b16` error) |
| Decoded `RawPage` whose pixel count does not match its dimensions | `InvalidTexture` |
| Unknown, released, or wrong-generation `TextureId` | `InvalidTexture` |
| Draw outside a frame, unmatched frame calls, pop at base clip, resize inside a frame | `FrameState` |
| Non-finite coordinate/UV, negative rectangle, world `z` outside `0.0..=1.0`, bad triangle count | `InvalidDraw` |
| No adapter/device for the requested backend | `NoAdapter { requested, reason }` |
| Adapter reports a backend other than D3D12/Vulkan | `UnsupportedBackend` |
| GPU poll/map/readback failure | `Device` |
| Window, event loop, or surface failure | `Surface` |
| Bad frame buffer size/length | `InvalidFrame` |
| `capture_frame` before the first rendered frame | `NoFrameAvailable` |
| PNG file creation or encoding failure | `Io` |

All renderer-side validation happens before GPU calls, and error paths return `Result` values. Tested invalid configs, textures, draws, and frame states return errors without panicking.

## Implemented vs deferred

### Implemented in Phase 3.2

- `Renderer` contract: config, backend selection, frame lifecycle, clear, readback, PNG save.
- D3D12 default backend and selectable Vulkan backend in wgpu 31.0.1.
- Headless offscreen frame target with deterministic RGBA output and temp/ignored PNG capture.
- Raw RGBA8 textures and `.b16` upload via the Phase 1 public API for raw pages and containers.
- Textured/solid quads and triangle lists; world depth-tested path, flat UI path, flat screen path.
- Straight-alpha source-over blending, nearest/linear sampling, scissor clipping stack, UI clip mapping.
- 640x480 virtual canvas mapping to 4:3 and 16:9 output frames.
- Windowed winit output path with offscreen-to-surface blit, resize handling, and a passing ignored smoke test.
- Inline unit tests and integration tests for all listed Phase 3.2 behaviors.
- Clear error values for invalid config, texture data, draw parameters, frame state, missing adapter, and unsupported backend.

### Deferred to Phase 3.3 (DLL export mapping, replay, parity)

- **Export mapping:** the 76 cdecl `D3d7Lib.dll` exports are not yet bound to `Renderer` methods. `docs/RENDERER_API.md` was still a Phase 0 placeholder during this work. Phase 3.1 analysis may still be running.
- **Order-table path:** `AddTriToOrderTable` / `CommitTriToOrderTable` depth-sorted 3D lists need a deferred sorted draw node. Phase 3.2 has immediate ordered recording only.
- **Bucket and material state:** bucket IDs (0 full-screen art, 2 sprites, 3 text, 4 UI models/cursor in the reference; needs checking against our binaries), per-bucket order, per-bucket sampling (reference measured point sampling for bucket 0 and bilinear for bucket 2), per-bucket state blocks, and per-material blend factors are not emulated. Phase 3.2 provides one ordered stream and per-draw filter selection.
- **D3D7 vertex pipeline details:** vertex color scaling by about 2x, exact `rhw` classification, flat `z = 0` depth behavior, `EndFrame`/`EndScene`/`RenderAllBuffers` flush timing, buffer size 2000 overflow/restart behavior, and `FlipScene` semantics need verification against our binaries and captures. `EndScene` presentation and the unused `FlipScene` claim come from the reference and are not yet implemented.
- **Vertex buffer API:** `GetVertexBuffer`, `ReturnVertexBuffer`, `LockVertexBuffer`, `UnLockVertexBuffer`, index buffer calls, `AddPrim`/`CommitPrim`, indexed primitives, and order-table commit variants are not mapped. The `Add*`/`Commit*` split (return vertex memory, fill, then increment counts) needs a replay-layer adapter over `draw_world_triangles`/quad recording.
- **Texture slot model:** integer material slots, `BeginTextureCreation`/`CreateTexture`/`OverWriteTexture`/`EndTextureCreation`/`DestroyAllTextures`, descriptor fields, 8-bit palette source conversion (`SetGlobalPalette`), A4R4G4B4/X1R5G5B5/R5G6B5/X8R8G8B8/A8R8G8B8/L8/A8L8/bump/DXT formats, size flags, mip levels, and font-page conversion rules are not implemented. `TextureId` is an opaque handle, not the game's slot number.
- **D3D7 format and sampling parity:** the reference notes that the original converter's 5-to-8 expansion may differ from the Phase 1 bit replication, and that texel-center offsets and alpha-test versus alpha-blend behavior need comparison. Phase 3.2 uses blending for 1-bit alpha and bit replication from `data::b16`.
- **State and utility exports:** `RenderStateSet`, `RenderStateValidate`, `RenderStateSetStage`, lights, transforms, material, fog, `SetBufferClear`, `SetRenderTarget`, `DumpScene`, `ViewTexture`, `RenderLogo`, `RenderTest`, and launcher/exe glue (`Detect`, `SelectDevice`, `OpenMode`, `CloseMode`, `Initialise`, `GetStatusData`, `GetDllDescription`, `OsSetWindowHandle`, `OsTaskSwitch`, `StealthExtension`) are not mapped.
- **Text and font pipeline:** `.fnt` parsing, font objects, glyph batches, texel scaling by `1/256`, glyph clipping, rotated glyphs, space-quad collapse, and kerning are deferred. UI drawing primitives (quads with UV sub-rectangles) are ready for that layer.
- **Replay and parity tooling:** recorded draw-stream replay, order-table sorting, `frame_diff.py` integration, and screenshot comparison against the original game are deferred.
- **Performance:** Phase 3.2 allocates per-command vertex vectors, flattens them per frame, and uses a single render pass and one vertex buffer upload per frame. This is intended for correctness and tests, not full game draw volume.

### Deferred to Phase 4/5

- Phase 4 world/entity/renderer integration: game systems build draw streams over the `Renderer` contract, assign texture handles to game materials, and render HUD/text/world state from `GameSession` snapshots.
- Phase 5 full game loop: windowed main loop with input and audio, original `data/` texture loading in the game path, checkpoint visual parity, and performance tuning.

## Phase 3.1 reconciliation (resolved)

The engine-level contract above was derived from the plan and `docs/reference/soulbringer-modern.md` before the DLL analysis completed. `docs/RENDERER_API.md`, `ghidra/notes/renderer-dll.md`, and `ghidra/notes/renderer-exports.tsv` now hold the authoritative DLL findings. The contract above still stands for Phase 3.2 scope. Confirmed corrections and open adapter items:

- All 76 exports have loader offsets `0x14..0x140`; the reference's "67 offset rows" is wrong.
- The game uses 5 bucket state blocks. Buckets 0 and 3 select POINT sampling; buckets 1, 2, 4 default to LINEAR. Bucket 1 seeds ONE/ONE blending; buckets 1 and 4 disable Z write. `Renderer` exposes per-draw filter selection, not bucket state blocks.
- `SetGlobalPalette` and `SetMaterial` are no-op aliases at the same VA. `DumpScene`, `RenderLogo`, `BufferLock`, `BufferUnLock`, `GetStatusData`, and `SetRenderTarget` are assert stubs. `FlipScene` has 17 guarded static call sites, all skipped when `[0x35767dc] == 0`.
- The DLL supports 256 texture slots (`0..255`); the ~113 count is runtime game data. `Renderer` texture slots are opaque handles and are not the game's material slot numbers.
- `OverWriteTexture` refreshes the GPU texture through `IDirect3DDevice7::Load`; `Renderer` has no in-place slot update yet.
- Descriptor flag `0x40` forces DXT1 when the device exposes format `0x10000`; it is not only a font-page tag. A1R5G5B5 is chosen by the game from device caps.
- The reported 2x vertex-color scaling is not present in the DLL; default stage state is plain `MODULATE` (texture x diffuse).
- `StartScene`/`StartFrame` begin, `RenderAllBuffers`/`EndFrame` flush deferred draws, and `EndScene` ends the D3D scene and presents. The game never calls `SetBufferClear`, so the original skips the D3D clear by default; the Phase 3.2 renderer clears to opaque black unless `clear` is called with another color.

The original items kept below for history:

1. **Prototype shapes and offsets:** the reference lists 76 export names, 67 offset rows (`0x14`..`0x11c`), all cdecl, and 9 names without offset rows (`DirectIndexedCommitPrim`, `DumpScene`, `GetDllDescription`, `OsSetWindowHandle`, `OsTaskSwitch`, `RenderLogo`, `RenderTest`, `StealthExtension`, `ViewTexture`). Only `AddTri`/`CommitTri` call shapes and partial argument descriptions are known. Check our `D3d7Lib.dll` export table, ordinals, prototypes, and build (GOG/Steam vs retail) before binding exports to `Renderer` methods.
2. **`Initialise` and buffer sizing:** reference says `desc+0x28` is the per-(bucket, material) vertex buffer size, game passes 2000, renderer default is 1500, and overflow flushes or allocates buffers. Phase 3.2 has no fixed vertex limit; the replay adapter should reproduce flush/order semantics if captures depend on them.
3. **Frame boundaries and presentation:** reference says normal flow is `StartScene`, `StartFrame`, scene draws, `RenderAllBuffers` calls, `EndFrame`, `EndScene`; presentation happens inside `EndScene`; `FlipScene` is never called in logged sessions despite the export table mark. Phase 3.2 maps `StartScene`/`StartFrame`/`EndFrame`/`EndScene` only conceptually to `begin_frame`/`end_frame`; exact flush and present points need confirmation.
4. **Depth and bucket behavior:** reference says flat UI, UI models, panel quads draw at `z = 0` and a proxy panel at `z = 0.0001` failed depth tests; texture log found ~1 in 90 draws use `AddTriToOrderTable`. Phase 3.2 world draws use `LessEqual` with write enabled, and flat UI ignores depth. Replay tests must verify bucket-by-bucket depth state and whether order-table entries sort by depth or submission order.
5. **Vertex color scaling:** reference measured vertex colors multiplied by about 2x (e.g. `0x101010` appears as `0x202020`). Phase 3.2 uses vertex colors as given. Confirm and add a render-state or replay-layer scale if needed.
6. **Blend factors and alpha test:** reference says default state has `ALPHATESTENABLE = TRUE` with `ALPHAREF = 0` and `ALPHABLENDENABLE = TRUE`, with source/destination factors from per-material tables. Phase 3.2 fixes straight-alpha source-over blending. Confirm whether any shipped material uses other blend factors or alpha test semantics that differ from 1-bit alpha blending.
7. **Texture formats and conversion:** reference lists descriptor fields, format code flags, size flags, 1-bit alpha surfaces for all 113 observed startup slots, font-page palette conversion, and `OverWriteTexture` upload requirements. Phase 3.2 only uploads decoded RGBA8 and A1R5G5B5 `.b16` pages. Palette source and other source formats need either Phase 1/3 extension or a converter in the export adapter.
8. **Slot semantics and container page order:** reference says startup slots are created between `BeginTextureCreation` and `EndTextureCreation`, handles are reused between screens, and several slot numbers have known roles (font pages `0x4E`-`0x51`, cursor `0x52`, compass `0x59`, portrait `0x6E`; verify with our data). Phase 3.2 returns container pages in page-index order and treats handles as opaque; Phase 3.3 must map slot numbers and container slot-table offsets if the game uses them.
9. **Screen-space inputs and projection:** reference says the game transforms and projects on the CPU, passes 32-byte `XYZRHW | DIFFUSE | SPECULAR | TEX1` screen-space vertices, and uses `screenH - y` in the documented pipeline. Phase 3.2 expects pre-projected output-pixel or canvas coordinates; Phase 4/5 projection and widescreen handling stay game-side.
10. **Draw primitive parity:** Phase 3.2 covers quads and triangle lists. `AddLine`, `AddDot`, strips, and primitives need adapter expansion (strip triangulation, line/dot rendering) in Phase 3.3, with comparison against original rasterization.

## Test results

Environment: Windows 10, GTX 1660 SUPER, Rust 1.100.0, wgpu 31.0.1, dev profile (`debug = 0`, `codegen-units = 16`, `lld-link`). Tests use small headless sizes and synthetic `.b16` pages; they do not launch the original game.

Commands and observed results:

- `cargo test renderer`
  - `src/lib.rs` unit tests: **23 passed, 0 failed** (renderer inline tests; full library has 129 passed, 1 ignored).
  - `tests/renderer.rs`: **13 passed, 0 failed, 1 ignored** (the ignored test writes a sample PNG).
  - `tests/renderer_windowed.rs`: **1 ignored** (opens a real window; not run by default).
  - Total renderer tests executed by the default `cargo test renderer`: **36 passed, 0 failed, 2 ignored**.
- `cargo test`: full suite **129 passed, 1 ignored** in the library, plus `tests/cli.rs` 4 passed, `tests/inspect_cli.rs` 9 passed, `tests/script_commands.rs` 3 passed, renderer results above; existing real-data/validation tests remain ignored as before.
- `cargo test --test renderer renderer_sample_png_ignored -- --ignored --nocapture`: **1 passed**. Writes `sample_<pid>.png` under `%TEMP%\opensoulbringer_renderer_tests\` and prints the path.
- `cargo test --test renderer_windowed -- --ignored --nocapture`: **1 passed**. Opened a 320x240 window on D3D12, rendered and presented 3 frames, and exited via `max_frames`.

Integration coverage in `tests/renderer.rs`:

| Test | What it verifies |
|---|---|
| `renderer_headless_clear_color_readback` | Headless init, D3D12 resolution for `Auto` on Windows, clear color readback for all pixels, default black clear on the next frame, capture helpers |
| `renderer_vulkan_backend_is_selectable_headless` | Explicit Vulkan backend initializes and renders a clear frame |
| `renderer_textured_quad_raw_rgba` | Raw RGBA texture upload, nearest-sampled full-texture quad, UV sub-rectangle |
| `renderer_textured_quad_b16_page_and_container` | Synthetic raw `.b16` quadrant page, agreement with `data::b16` decoding, decoded-page upload, raw and 2-page container `create_textures_b16`, texture release and count |
| `renderer_alpha_blending` | Solid and textured half-transparent red over blue (within +/-2), transparent texel leaves target unchanged, opaque replacement |
| `renderer_clipping` | Base scissor clip, nested push/pop intersection and restoration, reset to full frame |
| `renderer_ui_canvas_mapping_4x3_and_16x9` | 640x480 canvas to 320x240 and 320x180 output, resize to 16:9, UI clip mapping |
| `renderer_world_depth_and_ui_order` | Near quad survives later far quad with depth test, unobstructed far quad renders, UI overlays world regardless of depth |
| `renderer_world_triangles_render` | Untextured world triangle list rasterization |
| `renderer_deterministic_identical_frames_for_same_draw_stream` | Byte-identical frames for replay on one renderer and on a fresh renderer with the same draw stream |
| `renderer_texture_release_invalidates_handle_and_reuses_slot` | Old handle invalid after release and reuse, double release errors, new handle works |
| `renderer_invalid_config_texture_draw_and_frame_errors` | Invalid config, RGBA and `.b16` data, frame-state errors, invalid draw parameters, recovery after errors, invalid resize between frames |
| `renderer_png_capture_to_temp` | PNG signature, decoder round trip equal to frame pixels, directory save returns `Io` error |
| `renderer_sample_png_ignored` (ignored) | Writes a sample `.b16` + UI PNG to the temp directory |

Inline tests cover config defaults/validation, color/rect/UV/quad helpers, NDC and scissor math, UI coordinate mapping, RGBA validation, `.b16` decoding and error paths (including malformed decoded pages), frame validation and PNG round trip, vertex layout, and backend order.

## Producing a sample PNG

Programmatic use:

```rust
use opensoulbringer::renderer::{Color, Quad, Rect, RenderConfig, Renderer};

let mut renderer = Renderer::new(&RenderConfig::headless(320, 240))?;
renderer.begin_frame()?;
renderer.clear(Color::rgb(16, 20, 28))?;
renderer.draw_screen_rect(Rect::new(16.0, 16.0, 128.0, 128.0), Color::rgb(200, 60, 60))?;
renderer.draw_ui_rect(Rect::new(0.0, 420.0, 640.0, 60.0), Color::rgba(40, 80, 160, 200))?;
let frame = renderer.end_frame()?;
frame.save_png("renderer_sample.png")?;
```

From the test suite (writes only to the temp directory):

```powershell
cargo test --test renderer renderer_sample_png_ignored -- --ignored --nocapture
```

The test prints a path like `C:\Users\<user>\AppData\Local\Temp\opensoulbringer_renderer_tests\sample_<pid>.png`. The sample draws a synthetic `.b16` quadrant texture, a translucent UI bar, and a UI button at 320x240 to show canvas scaling.

## Limitations and notes for later phases

- UI mapping stretches the 640x480 canvas to the output frame in both axes to match the original `x * W/640`, `y * H/480` convention. Aspect-ratio letterboxing or widescreen-specific UI rules are not implemented.
- Depth behavior is a clean two-pipeline model (world depth-tested, flat draws ignore depth), not per-bucket D3D7 state emulation. Original `z = 0` UI quirks may need a replay-layer state mapping.
- Alpha blending is fixed straight-alpha source-over. Original per-material blend factors, alpha test, and vertex color 2x scaling are not emulated.
- Textures are `Rgba8Unorm` with one mip level and no palette, DXT, or other D3D7 source-format conversion beyond the Phase 1 `.b16` decoder.
- The renderer allocates per-command vertex vectors and performs one readback per `end_frame` because it is always the headless capture target. Phase 5 windowed use may want to skip readback and batch draw commands for performance.
- `OutputMode::Windowed` on a renderer created with `Renderer::new` still renders offscreen; only `run_windowed` opens and presents a window.
- `run_windowed` can create one winit event loop per process, and the windowed callback cannot request exit except through `max_frames` or window close.
- `WindowPresenter` recreates its blit bind group every frame; this is intentional for simplicity in Phase 3.2.
- `docs/RENDERER_API.md` and the Phase 3.1 export analysis were not edited here. The export mapping list above is the handoff to Phase 3.3.
