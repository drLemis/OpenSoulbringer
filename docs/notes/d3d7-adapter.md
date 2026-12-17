# D3d7Lib adapter (Phase 5 renderer parity)

The adapter lives in `src/d3d7/` and exposes `opensoulbringer::d3d7::D3d7Renderer`. It mirrors the engine-level contract of `D3d7Lib.dll` over the wgpu `Renderer` in `src/renderer/`. The adapter has no C ABI layer. Export names use snake_case, for example `RenderStateSet` maps to `render_state_set`.

`src/d3d7/` files:

| File | Responsibility |
|---|---|
| `mod.rs` | `D3d7Renderer`, frame lifecycle, bucket flush order, deferred primitives, order table, diagnostics, buffer pools |
| `state.rs` | `BucketState`, `StageState`, state IDs, seeds, blend/filter mapping |
| `texture.rs` | Descriptor sizing, source decode, nearest resize, surface quantization |
| `types.rs` | `D3d7Vertex`, descriptors, palette, stats, gamma ramp, primitives, format constants |
| `error.rs` | `D3d7Error` and display messages |

Renderer extensions live in `src/renderer/`:

- `DrawState` combines `BlendState`, `CompareFunction`, depth write, and `AlphaTest`.
- `Renderer::draw_world_quad_with_state`, `draw_world_triangles_with_state`, `draw_ui_quad_with_state`, and `draw_screen_quad_with_state` record draws with explicit state. Existing draw methods keep `DrawState::WORLD` or `DrawState::FLAT`.
- `Renderer::update_texture_rgba` replaces texture contents in place and keeps the handle valid.
- `Renderer::skip_clear` loads the previous target contents for the next frame. The first frame on a new target still initializes to black and depth 1.0.
- Blend and depth state use a cached pipeline per `(blend, depth_compare, depth_write)` key. Alpha test uses one dynamic uniform buffer with per-draw compare, reference, and enable values. Existing renderer API signatures and tests remain unchanged.

## Public API summary

### Construction and lifecycle

- `D3d7Renderer::new(&RenderConfig)` uses `D3d7InitDesc::default()`: 5 buckets, 2000 vertices, 65536 order z slots, 65536 order entries.
- `D3d7Renderer::new_with_desc(&RenderConfig, D3d7InitDesc)` and `D3d7Renderer::from_renderer(Renderer, D3d7InitDesc)` accept an existing renderer or explicit descriptor.
- `initialise(D3d7InitDesc)` validates bucket count (1..=256), order-table sizes (non-zero), and vertex capacity (0 selects the DLL default 1500). It resets bucket state and order entries.
- `open_mode(D3d7OpenDesc)` is a headless no-op that stores present-suppression, antialias, and windowed flags. `close_mode()` releases textures and resets scene state.
- `start_scene()` begins a wrapped `Renderer` frame and sets the scene flag. `start_frame()` sets the frame flag and requires an open scene.
- `set_buffer_clear(flags, color)` stores `D3DCOLOR` clear flags and color. Flags default to 0. `D3DCLEAR_TARGET` clears to the stored color. Flags 0 skips the color clear and preserves the previous target contents across frames. Depth is cleared only when the target is not skipped.
- `render_all_buffers()` and `end_frame()` flush active buckets in first-use order, then flush the order table in ascending z order. `end_frame` clears the frame flag and increments the frame counter.
- `end_scene()` flushes any open frame, finishes the wrapped renderer frame, returns `RgbaFrame`, and increments the present counter unless `suppress_internal_present` is set.
- `flip_scene(mode)` records an explicit present boundary without a display blit. `resize(width, height)` resizes the wrapped renderer between frames.
- `last_frame()`, `capture_frame()`, `diagnostics()`, `renderer()`, and `renderer_mut()` provide capture and replay access.

### State

- `render_state_set(bucket, state_id, value)` implements state IDs 1..=0x1d. State ID 1 selects seed 0 (`SRCALPHA`/`INVSRCALPHA`), seed 1 (`ONE`/`ONE`), or seed 2 (no-op). IDs over 99 route to stage 0.
- `render_state_set_stage(bucket, stage, state_id, value)` implements stage IDs 100..=121 for stages 0..=7. IDs 108 and 113 return `InvalidStageStateId`.
- `render_state_validate(bucket, stage_materials)` validates the bucket and material slots and returns `Ok(())` for a passing `ValidateDevice` result.
- `bucket_state(bucket)`, `stage_state(bucket, stage)`, `bucket_draw_state(bucket)`, and `bucket_filter(bucket)` expose stored and mapped state.
- Invalid IDs and values return `D3d7Error::InvalidStateId`, `InvalidStateValue`, `InvalidStageStateId`, or `InvalidStageStateValue`.

### Textures

- `begin_texture_creation()`, `create_texture(slot, &TextureDesc)`, `create_texture_with_palette(slot, &TextureDesc, Option<&Palette>)`, `end_texture_creation() -> Result<TextureStats, D3d7Error>`, `overwrite_texture(slot, arg2, pixels)`, `overwrite_texture_with_palette(slot, arg2, pixels, &Palette)`, and `destroy_all_textures()`.
- `end_texture_creation` allocates a transparent placeholder RGBA surface at the computed power-of-two surface size. `overwrite_texture` decodes, resizes, quantizes, and updates that surface in place.
- `slot_handle(slot)` / `slot_texture_id(slot)` return the live `TextureId`. `slot_descriptor(slot)` returns the descriptor. `texture_stats()` returns slot status, live/failed counts, overwrite count, destroy count, and transaction count.
- `set_global_palette(...)` and `set_material()` are argument-ignoring no-ops that return `Ok(())`.

### Primitives

- Deferred lists: `add_tri`/`commit_tri`, `add_tri_strip`/`commit_tri_strip`, `add_line`/`commit_line`, `add_dot`/`commit_dot`, `add_prim`/`commit_prim`, and `add_indexed_prim`/`commit_indexed_prim`.
- `add_*` returns a mutable vertex slice (and a mutable index slice for `add_indexed_prim`). Slices start at offset 0, so the DLL out-start pointers are omitted.
- `add_line(bucket, material, -1)` reserves `vertex_capacity` vertices. `commit_line` publishes the used count.
- One pending allocation exists at a time. A second `add_*` before `commit_*` returns `PendingAllocation`. Commit errors clear the pending allocation.
- `add_*` rejects requests larger than the configured vertex capacity with `VertexBufferOverflow`. Indexed requests are capped at `INDEX_CAPACITY = 1500`. Commit counts larger than reserved return `CommitOverflow`. Out-of-range indices return `IndexOutOfRange`.
- Order table: `add_tri_to_order_table(bucket, material, count, z)`, `add_tri_strip_to_order_table`, `add_line_to_order_table`, `add_dot_to_order_table` and their `commit_*_to_order_table` counterparts. The caller supplies the sort z directly instead of through an out pointer. Commits compute `floor((z_slots - 1) * z)` like the DLL, reject non-finite or out-of-range z, and enforce the order entry capacity.
- Direct primitives: `direct_commit_prim(bucket, material, prim_type, vertices)` and `direct_indexed_commit_prim(bucket, material, prim_type, vertices, indices)`. The DLL `DirectCommitPrim` and `DirectIndexedCommitPrim` roles are partially inferred; these methods take filled vertex and index slices directly and omit transform/light descriptors.
- `view_texture(slot_1based, x, y, w, h, z_or_alpha)` uses `draw_ui_quad_with_state` and returns `MissingTexture` for a missing slot. `render_test()` records a fixed-color diagnostic fan.

### Vertex data

`D3d7Vertex` is `#[repr(C)]` with 32 bytes:

| Offset | Field | Meaning |
|---|---|---|
| 0 | `x: f32` | Screen-space x in 640x480 canvas units |
| 4 | `y: f32` | Screen-space y in 640x480 canvas units |
| 8 | `z: f32` | Depth clamped to 0.0..=1.0, lower is nearer |
| 12 | `rhw: f32` | Stored but not used for rasterization |
| 16 | `diffuse: u32` | `D3DCOLOR` `0xAARRGGBB` (little-endian bytes `B,G,R,A`) |
| 20 | `specular: u32` | Stored but not used |
| 24 | `u: f32` | Texture u |
| 28 | `v: f32` | Texture v |

Helpers `d3dcolor_argb`, `d3dcolor_rgb`, `color_from_d3dcolor`, and `d3dcolor_from_color` convert colors. `D3d7Vertex::color()` decodes the diffuse DWORD.

Coordinates are scaled to the output frame with the same mapping as `Renderer::draw_ui_*`: `x * W / 640`, `y * H / 480`. At 640x480 the mapping is one-to-one. All deferred primitives become triangle lists through `draw_world_triangles_with_state` with this mapping. `draw_ui_quad_with_state` is used for `view_texture`. The renderer has no triangle-list UI method, so arbitrary triangle primitives share the canvas mapping rather than routing through `draw_ui_quad`.

## Export-to-method mapping (all 76 exports)

| Ord | Export | Rust method | Behavior |
|---|---|---|---|
| 1 | `AddDot` | `add_dot` | Deferred point-list allocation |
| 2 | `AddDotToOrderTable` | `add_dot_to_order_table` | Deferred z-sorted points |
| 3 | `AddIndexedPrim` | `add_indexed_prim` | Deferred indexed allocation |
| 4 | `AddLight` | `add_light` | Stored no-op |
| 5 | `AddLine` | `add_line` | Deferred line list; `-1` reserves capacity |
| 6 | `AddLineToOrderTable` | `add_line_to_order_table` | Deferred z-sorted lines |
| 7 | `AddPrim` | `add_prim` | Deferred generic primitive |
| 8 | `AddTri` | `add_tri` | Deferred triangle list |
| 9 | `AddTriStrip` | `add_tri_strip` | Deferred triangle strip |
| 10 | `AddTriStripToOrderTable` | `add_tri_strip_to_order_table` | Deferred z-sorted strip |
| 11 | `AddTriToOrderTable` | `add_tri_to_order_table` | Deferred z-sorted triangles |
| 12 | `BeginTextureCreation` | `begin_texture_creation` | Open texture transaction |
| 13 | `BufferLock` | `buffer_lock` | Assert stub error |
| 14 | `BufferUnLock` | `buffer_unlock` | Assert stub error |
| 15 | `CloseMode` | `close_mode` | Release textures and reset state |
| 16 | `CommitDot` | `commit_dot` | Publish point count |
| 17 | `CommitDotToOrderTable` | `commit_dot_to_order_table` | Sort and queue points |
| 18 | `CommitIndexedPrim` | `commit_indexed_prim` | Publish indexed counts |
| 19 | `CommitLine` | `commit_line` | Publish line count |
| 20 | `CommitLineToOrderTable` | `commit_line_to_order_table` | Sort and queue lines |
| 21 | `CommitPrim` | `commit_prim` | Publish generic vertex count |
| 22 | `CommitTri` | `commit_tri` | Publish triangle count |
| 23 | `CommitTriStrip` | `commit_tri_strip` | Publish strip count |
| 24 | `CommitTriStripToOrderTable` | `commit_tri_strip_to_order_table` | Sort and queue strip |
| 25 | `CommitTriToOrderTable` | `commit_tri_to_order_table` | Sort and queue triangles |
| 26 | `CreateLightSlot` | `create_light_slot` | Light slot counter |
| 27 | `CreateTexture` | `create_texture`, `create_texture_with_palette` | Register slot descriptor |
| 28 | `DestroyAllTextures` | `destroy_all_textures` | Release all slot textures |
| 29 | `DestroyLight` | `destroy_light` | No-op |
| 30 | `DestroyLightSlot` | `destroy_light_slot` | No-op |
| 31 | `Detect` | `detect` | One synthetic adapter record |
| 32 | `DirectCommitPrim` | `direct_commit_prim` | Direct non-indexed submission |
| 33 | `DirectIndexedCommitPrim` | `direct_indexed_commit_prim` | Direct indexed submission |
| 34 | `DumpScene` | `dump_scene` | Assert stub error |
| 35 | `EndFrame` | `end_frame` | Flush deferred draws; no capture |
| 36 | `EndScene` | `end_scene` | Finish frame, capture, present counter |
| 37 | `EndTextureCreation` | `end_texture_creation` | Create placeholder surfaces and stats |
| 38 | `FlipScene` | `flip_scene` | Explicit present boundary metadata |
| 39 | `GetDllDescription` | `get_dll_description` | Identity string with time and date |
| 40 | `GetIndexBuffer` | `get_index_buffer` | Pooled index buffer handle |
| 41 | `GetStatusData` | `get_status_data` | Assert stub error |
| 42 | `GetVertexBuffer` | `get_vertex_buffer` | Pooled vertex buffer handle |
| 43 | `Initialise` | `initialise`, `new`, `new_with_desc`, `from_renderer` | Allocate buckets, order table, capacity |
| 44 | `LockVertexBuffer` | `lock_vertex_buffer` | Set pool lock flag |
| 45 | `OpenMode` | `open_mode` | Store headless descriptor flags |
| 46 | `OsSetWindowHandle` | `os_set_window_handle` | Store handle |
| 47 | `OsTaskSwitch` | `os_task_switch` | Record active flag; no device loss |
| 48 | `OverWriteTexture` | `overwrite_texture`, `overwrite_texture_with_palette` | Decode and update texture in place |
| 49 | `RenderAllBuffers` | `render_all_buffers` | Flush buckets then sorted order table |
| 50 | `RenderLogo` | `render_logo` | Assert stub error |
| 51 | `RenderStateSet` | `render_state_set` | Update bucket or stage-0 state |
| 52 | `RenderStateSetStage` | `render_state_set_stage` | Update stage state |
| 53 | `RenderStateValidate` | `render_state_validate` | Validate bucket and material slots |
| 54 | `RenderTest` | `render_test` | Diagnostic triangle fan |
| 55 | `ReturnIndexBuffer` | `return_index_buffer` | Release pool handle |
| 56 | `ReturnVertexBuffer` | `return_vertex_buffer` | Release pool handle |
| 57 | `SelectDevice` | `select_device` | Store selected device index |
| 58 | `SetBufferClear` | `set_buffer_clear` | Store clear flags and color |
| 59 | `SetCurrentLights` | `set_current_lights` | Store light slot ID |
| 60 | `SetFog` | `set_fog` | Store fog enable; no render effect |
| 61 | `SetGlobalPalette` | `set_global_palette` | No-op |
| 62 | `SetLightColour` | `set_light_colour` | Stored no-op |
| 63 | `SetLightDirection` | `set_light_direction` | Stored no-op |
| 64 | `SetLightPosition` | `set_light_position` | Stored no-op |
| 65 | `SetLightState` | `set_light_state` | Stored no-op |
| 66 | `SetLocalToWorldTransform` | `set_local_to_world_transform` | Store matrix |
| 67 | `SetMaterial` | `set_material` | No-op alias |
| 68 | `SetRenderTarget` | `set_render_target` | Assert stub error |
| 69 | `SetUpFog` | `set_up_fog` | Store fog configuration; no render effect |
| 70 | `SetViewToScreenTransform` | `set_view_to_screen_transform` | Store matrix |
| 71 | `SetWorldToViewTransform` | `set_world_to_view_transform` | Store matrix |
| 72 | `StartFrame` | `start_frame` | Set frame flag after scene check |
| 73 | `StartScene` | `start_scene` | Begin wrapped renderer frame |
| 74 | `StealthExtension` | `stealth_extension` | Gamma ramp or legacy draw flags |
| 75 | `UnLockVertexBuffer` | `unlock_vertex_buffer` | Clear pool lock flag |
| 76 | `ViewTexture` | `view_texture` | Textured debug quad |

`GetVertexBuffer`, `ReturnVertexBuffer`, `LockVertexBuffer`, `UnLockVertexBuffer`, `GetIndexBuffer`, and `ReturnIndexBuffer` map to simple Rust pool handles instead of raw buffer pointers. `BufferLock` and `BufferUnLock` remain assert stub errors as documented.

## State behavior

Each bucket starts with `BucketState::straight_alpha_seed` and then receives the game setup from `FUN_00597110`:

| Bucket | Seed | Filter | Z write | Other |
|---|---|---|---|---|
| 0 | straight alpha | point (stage 0 min/mag = 1) | on | alpha ref 0 |
| 1 | additive ONE/ONE | linear (2) | off | active alpha test |
| 2 | straight alpha | linear (2) | on | default |
| 3 | straight alpha | point (min/mag = 1) | on | alpha ref 0 |
| 4 | straight alpha | linear (2) | off | default |

Seed bitfields match the DLL constants `0x4a2c02cc` and `0x488c02cc`. Seed 0 sets `SRCALPHA`/`INVSRCALPHA`, alpha test on with ref 0 and `GREATER`, alpha blend on, z write on, z func `LESSEQUAL`, cull none, fill solid, shade Gouraud, and default stage state. Seed 1 changes blend selectors to 1/1 (`ONE`/`ONE`). Seed 2 changes nothing. A seed resets stage states to default and preserves the reuse flag and stage count.

State mapping:

- State IDs 4/5 select blend factors 0..=12. Factor 11 (`BOTHSRCALPHA`) maps to `SrcAlpha` and 12 (`BOTHINVSRCALPHA`) maps to `OneMinusSrcAlpha` because wgpu has no direct factors.
- State ID 8 disables blending with `BlendState::NONE`. State ID 6 toggles alpha test. State ID 7 sets the 0..=255 reference. State ID 0x1a selects the compare function (0..=7 maps Never through Always). Alpha test runs in the fragment shader against modulated alpha times 255.
- State ID 0x0b controls depth write. State ID 0x0c selects the compare function. These values feed the pipeline cache, so buckets 1 and 4 draw without depth writes as configured.
- State ID 0x0d cull, 0x0f..0x16 stencil, 0x18 fill, and 0x1c/0x1d shade are stored and validated. The renderer has no culling, stencil, wireframe, or flat-shading pipeline, so these fields do not change rasterization.
- Stage IDs 100..=105 (color/alpha ops and args), 106/107 (address modes), 109 (wrap), 112 (mip filter), 114 (LOD bias), 115 (anisotropy), and 116..=121 (bump matrix/scale/offset) are stored and validated. Stage 0 min/mag filter maps to `FilterMode::Nearest` when either is 1 (`POINT`), else `FilterMode::Linear`. The renderer shader always uses modulate texture by vertex color, clamp samplers, and one mip level, so non-default ops, wrap modes, mip filtering, anisotropy, and bump state are approximations.

## Texture slots and conversion

Slots are `0..=255`. `CreateTexture` validates the transaction, slot range, duplicate slot, source format, surface format, source dimensions, and surface size. `EndTextureCreation` creates one transparent `Rgba8Unorm` surface per registered slot. `OverWriteTexture` fills it.

Source formats:

| Code | Name | Decode |
|---|---|---|
| `0x1` | 8-bit palette | Palette entry `[r,g,b,a]`; palette comes from descriptor or overwrite argument |
| `0x2` | A4R4G4B4 | Little-endian `u16`, 4-bit channels replicated |
| `0x4` | A1R5G5B5 | Little-endian `u16`, 5-bit channels replicated, 1-bit alpha to 0/255 |
| `0x8` | X1R5G5B5 | Same as A1R5G5B5 with alpha 255 |
| `0x10` | R5G6B5 | Little-endian `u16`, 5/6/5 replicated, alpha 255 |
| `0x20` | RGB8 | Three bytes `R,G,B`, alpha 255 |
| `0x40` | X8R8G8B8 | Four bytes `R,G,B,X`, alpha 255 |
| `0x80` | A8R8G8B8 | Raw RGBA8 bytes `R,G,B,A` |

Surface formats are `0` or `0x80` (RGBA8 unchanged), `0x40` (alpha 255), `0x4` A1R5G5B5, `0x8` X1R5G5B5, `0x2` A4R4G4B4, and `0x10` R5G6B5. Other codes, including DXT and legacy 8-bit surfaces, return `UnsupportedFormat`. Surface quantization uses 5-bit, 6-bit, or 4-bit truncation and bit replication.

Surface size follows `FUN_1000f800`: power-of-two of the smaller source dimension, the `0x80` clamp to 256, and the `0x20` doubling flag. Non-square source data is resized with nearest-neighbor sampling to the square surface size. Mip counts are stored but ignored because the renderer has one mip level. The palette is held as 256 RGBA entries (`Palette::from_rgb_bytes`, `from_rgba_bytes`, or `from_bgrx_bytes`).

`A8R8G8B8` is read as raw bytes `R,G,B,A` in this adapter. Direct3D little-endian BGRA surface byte order is not reproduced. This is the documented raw-RGBA path used by adapter tests.

## Primitive conversion

- Triangle lists pass through. Triangle strips become triangle lists with alternating winding; culling is off, so winding does not hide triangles. Triangle fans share the first vertex.
- Line lists expand each pair into a one-pixel quad. Line strips expand consecutive pairs. Dots expand into one-pixel quads. Horizontal and vertical lines snap to the pixel row or column containing the coordinate. Diagonal lines use a one-pixel perpendicular offset.
- Indexed primitives resolve indices after validation. Bad indices return `IndexOutOfRange` at commit.
- Bucket flush order is first use: a bucket enters the active list on its first `Add*`/direct commit in the pass. `RenderAllBuffers` and `EndFrame` draw active buckets in that order, then sort order-table entries by `(z_index, commit_sequence)` and draw them. Same-z ties keep commit order.
- Viewport mapping uses the 640x480 canvas rule for all buckets. The adapter has no hardcoded pixel-mode backbuffer size.

## Emulated, approximated, and stubbed

Emulated:

- Lifecycle flags, lazy clear behavior with persistent target when flags are 0, `SetBufferClear`, `StartScene`, `StartFrame`, `RenderAllBuffers`, `EndFrame`, `EndScene`, `FlipScene` counters, and present suppression.
- Bucket state blocks, game seeds, state ID validation, blend factors, alpha blend enable, alpha test enable/reference/func, depth write/compare, stage filter mapping, and first-use bucket flush order.
- Deferred Add/Commit counts, line `-1` sentinel, triangle strip/fan and line/dot/index expansion, vertex/pending overflow errors, order-table z sorting and capacity errors.
- Texture slot registration, surface sizing, raw RGBA/A1R5G5B5 `.b16`/palette/16-bit source conversion, nearest resize, surface quantization, in-place overwrite, and destroy.
- Assert stub exports return `D3d7Error::StubAssert` instead of panicking.

Approximations:

- All output is RGBA8 `Rgba8Unorm`. Sixteen-bit surface formats are quantized in CPU data, not stored as native 16-bit GPU surfaces.
- `A8R8G8B8` source bytes are read as `R,G,B,A`; `X8R8G8B8` ignores the fourth byte and forces alpha 255.
- Alpha test uses shader discard on float-modulated alpha times 255 with a half-step equality tolerance.
- Blend factors 11 and 12 map to `SrcAlpha` and `OneMinusSrcAlpha`.
- Only stage 0 texture is bound. Color/alpha ops always use modulate texture by vertex color. Wrap modes use clamp samplers. Mip filter, LOD bias, anisotropy, and bump states are stored only.
- Culling, fill mode, shade mode, and stencil state are stored only. The renderer has no cull, wireframe, flat-shade, or stencil pipeline.
- `rhw` and specular are stored only. Vertices are CPU-projected screen-space vertices.
- `AddLine` and `AddDot` expansion uses 1-pixel thin quads rather than native D3D7 point/line rasterization.
- A single pending `Add*` allocation is supported. The DLL's multiple buffer chains and reuse-buffer immediate flush path are not reproduced. Requests above capacity return `VertexBufferOverflow`.
- Order-table `mode` is always direct per-primitive allocation. `Add*ToOrderTable` takes z directly instead of an out pointer.
- `RenderTest` uses fixed colors instead of random colors. `ViewTexture` uses a flat UI quad and ignores the `z_or_alpha` value beyond finite clamping.
- `StealthExtension(1)` returns a stored identity `GammaRamp`; real hardware gamma queries are host-side only.
- Fog, transforms, and lights are stored no-ops because the game path projects vertices on the CPU and does not call these exports.
- `Detect` returns one synthetic record for the active adapter and backend. `SelectDevice` stores the device index.
- `OsSetWindowHandle` and `OsTaskSwitch` store metadata only.

Stubbed assert errors: `DumpScene`, `RenderLogo`, `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget`. No-op: `SetGlobalPalette`, `SetMaterial`.

## Tests and results

Test files:

- `tests/d3d7.rs`: 13 integration tests.
- `tests/renderer_extensions.rs`: 4 integration tests for blend state, alpha test, texture update, and skip-clear.
- Existing `tests/renderer.rs` and renderer unit tests remain unchanged and pass.

Commands run on Windows with the D3D12 headless backend:

| Command | Result |
|---|---|
| `cargo test --test d3d7` | 13 passed, 0 failed |
| `cargo test --test renderer_extensions` | 4 passed, 0 failed |
| `cargo test renderer` | 41 passed, 0 failed, 2 ignored (includes 23 renderer unit tests, 13 renderer integration tests, 4 extension tests, and 1 unrelated text test matched by the filter) |

`tests/d3d7.rs` coverage:

| Test | Coverage |
|---|---|
| `d3d7_bucket_defaults_and_state_mapping` | Bucket seeds, game defaults, filters, blend/depth/alpha state mapping, stage state validation, invalid IDs |
| `d3d7_deferred_add_tri_solid_and_textured_quad` | Textured and solid quads, AddTri/CommitTri, canvas scaling, pixel checks |
| `d3d7_tri_strip_line_dot_and_line_sentinel` | Strip expansion, line and dot expansion, `-1` line sentinel, capacity overflow |
| `d3d7_indexed_primitive_and_primitive_errors` | Indexed draw, bad index, bad prim type, bad flags, pending allocation and commit errors |
| `d3d7_order_table_sorted_flush_and_errors` | Near-wins depth case, ascending-z order proof with depth ignored, invalid z, order capacity |
| `d3d7_texture_slots_raw_b16_overwrite_destroy` | Raw RGBA slot, 256x256 A1R5G5B5 `.b16` page, overwrite refresh, destroy all, stats |
| `d3d7_texture_formats_palette_and_conversion_errors` | Palette source, missing palette, format errors, duplicate/invalid slots, R5G6B5/A4R4G4B4/X1R5G5B5/RGB8 conversion |
| `d3d7_alpha_test_reference_and_blend_behavior` | Alpha reference cutout and blend pass |
| `d3d7_active_bucket_first_use_order_and_endframe_boundary` | Additive/straight bucket order outcome, EndFrame capture boundary, present counter |
| `d3d7_frame_lifecycle_clear_persistence_and_flags` | Lifecycle errors, no-clear persistence, clear flags, suppressed present, FlipScene, resize scaling |
| `d3d7_generic_direct_primitives_and_order_variants` | AddPrim fan, direct non-indexed/indexed commit, order line/dot/strip variants |
| `d3d7_determinism_same_stream_identical_frames` | Same stream on fresh adapters produces byte-identical frames |
| `d3d7_stubs_metadata_and_helpers` | Assert stubs, StealthExtension, description, Detect/SelectDevice, fog/transforms/lights, buffer pools, RenderTest, ViewTexture, close/reset |

Shared-tree note: `cargo test` currently fails in `tests/combat.rs` with 3 failures from concurrent work in `src/combat`/`src/script` (`armored_damage_clamps_negative_channels_to_zero`, `armored_damage_modes_select_four_defense_groups`, `scripted_commands_apply_all_element_names`). The library unit tests passed 135 with 1 ignored, and all renderer/adapter tests pass. This change did not edit those modules.
