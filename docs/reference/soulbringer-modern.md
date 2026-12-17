# Soulbringer Modern reference notes

> **Claim label:** Every technical claim in this report is a **reference claim** from the `soulbringer-modern` repository. This session did not check those claims against our game binaries or our files. Label all addresses, offsets, formats, and behavior here as "needs checking against our binaries".

## Source

| Item | Value |
|---|---|
| Repository | `https://github.com/Exo-MDR-CD2000/soulbringer-modern` |
| Branch and revision | `main`, commit `0193f2bceaa624f5d0caf24908d4270488ab1ac0` |
| Commit date and subject | 2026-12-11T22:45:26-07:00, `Release check: the About tab and release files follow SBM_VERSION` |
| Access date | 2026-12-17 |
| Method | Shallow `git clone --depth 1` into a temp folder (`C:\Users\Lemis\AppData\Local\Temp\opencode\soulbringer-modern`), not into this repository |
| Primary files read | `docs/RENDERER_API.md` (179 lines), `docs/DEVLOG.md` (2,836 lines, about 605 KB), `README.md`, `CLAUDE.md`, `src/exports.txt`, `src/gen_stubs.py`, `tools/renderlog/README.md` |
| Supplementary files checked | `docs/DX6_PLAN.md`, `docs/KNOWN_CRASHES.md`, headings of other plan docs |

The repository is a renderer proxy mod, not a clean-room engine reimplementation. Its docs focus on the renderer plug-in API, the game exe patches, UI/text layout hacks, texture uploads, display modes, audio, and test tooling. They are not a full engine reference.

Target binary in the docs, unless stated otherwise:

- Game exe: `SoulbringeVCnoeax.exe` from the GOG/Steam release (European Infogrames build dated 2000-04-20), SHA-256 `4816ee96...c304`, image base `0x400000`.
- EAX exe: `SoulbringeVC.exe`, SHA-256 `57c2d217...75e9`, same code addresses for the discussed functions.
- Renderer: `D3d7Lib.dll`, preferred image base `0x10000000` (relocated at run time). Original copy is kept as `D3d7Lib_orig.dll`.
- A separate North American retail build dated 2000-04-27 exists. It is a separate compile with shifted addresses. **Check which build our installation uses before trusting any address in this report.**

---

## 1. Renderer function inventory and signature count

### 1.1 Count against the plan expectation

The plan (`START_HERE.md`) expects "all 76 renderer function signatures" from `RENDERER_API.md`.

What the source actually documents:

| Measure | Count |
|---|---|
| Renderer exports named in `RENDERER_API.md` and confirmed in `src/exports.txt` | **76** |
| Rows in the offset table (`0x14` through `0x11c`) | **67** |
| Exports named in prose or the ordinal list but absent from the offset table | **9** |
| Complete C prototypes with argument types and return types | **0** |
| Functions the offset table marks as used by the game | **27** (plus `StealthExtension` in prose) |
| Calling convention stated for all exports | **cdecl** |

So the 76 count matches the plan at the **name** level. `RENDERER_API.md` does **not** contain 76 typed signatures. It gives 76 export names, 67 offset slots, a few partial argument descriptions, and two full call shapes (`AddTri`, `CommitTri`). Our Phase 3 work must recover the real prototypes from `D3d7Lib.dll`, the call sites, and `renderlog` data. Do not treat this file as an IDL.

`src/gen_stubs.py` asserts that `src/exports.txt` has 76 entries. It defines post-call vertex counts for `Add*` calls:

- `AddTri`: `3*a2` vertices
- `AddTriStrip`: `a2+2` vertices
- `AddLine`: `2*a2` vertices
- `AddDot`: `a2` vertices
- Order-table and buffer calls: 0 returned vertex count at this layer

### 1.2 Documented call shapes (only where the source gives them)

All functions are cdecl. All offsets are byte offsets into the renderer object at `[0x35767D4]`. Calls look like `mov eax, [0x35767D4]` followed by `call [eax + offset]`.

| Function | Documented shape and behavior | Reference location |
|---|---|---|
| `AddTri` | `AddTri(bucket, material, nTris, ptr)` returns a pointer to `3*nTris` vertices. The game fills the vertices, then calls `CommitTri`. Proxy source uses a four-argument cdecl function and passes `(bucket, mat, nTris, arg3)`. | `RENDERER_API.md` drawing model, `src/soulbringer_modern.c` |
| `CommitTri` | `CommitTri(bucket, material, nTris)` with three cdecl arguments. It only adds to the bucket vertex count. Drawing happens later. | `RENDERER_API.md`, proxy source |
| `AddTriStrip` | Returns `nTris+2` vertices. Third argument is a tri count. | `RENDERER_API.md`, `src/gen_stubs.py` |
| `AddLine` | Returns `2*n` vertices. Third argument is a line count. | `RENDERER_API.md`, `src/gen_stubs.py` |
| `AddDot` | Returns `n` vertices. Third argument is a count. | `src/gen_stubs.py` |
| `AddTriToOrderTable` | First arguments are `(bucket, material, nTris, ...)`. Used for the depth-sorted 3D list. Proxy logs its material as second argument. | `src/texture_log.inc` comment |
| `AddTriStripToOrderTable`, `AddLineToOrderTable`, `AddDotToOrderTable` | Present in export list. Argument shapes are not documented beyond the shared `bucket, material, count` pattern inferred by `gen_stubs.py`. | `RENDERER_API.md`, `src/gen_stubs.py` |
| `CreateTexture` | `CreateTexture(slot, desc)`, two cdecl arguments. Descriptor fields observed: `+0x04` width, `+0x08` height, `+0x0C` source format code, `+0x10` surface format code, `+0x14` flags (`0x40` for font pages), `+0x2C` = 2, `+0x30` size flags, `+0x34` palette pointer. `CreateTexture` copies `desc+0..+0x38` into the slot record at `+0x14`. | `RENDERER_API.md` textures section |
| `OverWriteTexture` | `OverWriteTexture(slot, 0, pixels)`, three cdecl arguments, called with second argument 0 in observed sites. Returns a result, but the game ignores it at all five observed call sites (`0x492906`, `0x4929A2`, `0x4C426D`, `0x4C42DE`, `0x4C452E`). | `RENDERER_API.md` textures section |
| `SetGlobalPalette` | `SetGlobalPalette(0, 256, rgb)`, three cdecl arguments. Palette is 256 RGB entries at `0x1FFDBCC`. DX7 returns 0, DX6 returns 1, game ignores the result. | `RENDERER_API.md`, DEVLOG 2026-12-02 |
| `BeginTextureCreation` | Called with no documented arguments from exe `0x6788C1`. Game creates about 113 slots here at startup. | `RENDERER_API.md` |
| `EndTextureCreation` | Called from exe `0x678BB4`. Assigns cached video copies to slots. | `RENDERER_API.md` |
| `DestroyAllTextures` | Called at shutdown. No arguments documented. | `RENDERER_API.md` |
| `Initialise` | Receives a struct pointer. Field `+0x28` is the vertex buffer size per bucket/material per pass. Renderer default is 1500. Game passes 2000 (`0x7D0`) through exe `0x5975D8`, call `0x597602`. Struct is at least `0x2C` bytes in observed use. | `RENDERER_API.md`, DEVLOG 2026-12-07 |
| `StealthExtension` | Called by the exe after `OpenMode` with arguments 1 and 4. Prose says its offset is `0x140`. | `RENDERER_API.md` |
| `FlipScene` | One argument observed in renderlog. Argument 1 selects `DDFLIP_WAIT`. Other values select `DDFLIP_WAIT | DDFLIP_NOVSYNC`. The game does not actually call it in logged sessions, despite the "Used" column. | DEVLOG 2026-12-02 |
| `RenderAllBuffers` | Called with no arguments (`call [eax+0x48]` with nothing pushed). Draws all active buckets. | DEVLOG 2026-12-09 |
| `StartScene`, `StartFrame`, `EndFrame`, `EndScene` | Frame boundary and draw-flush calls. No typed argument lists are documented. `EndFrame` and `EndScene` both run the active-bucket draw loop in observed behavior. | `RENDERER_API.md`, DEVLOG 2026-12-02 and 2026-12-09 |
| `GetDllDescription` | Takes a buffer pointer and length in observed renderlog tests. Renderer writes a description string such as `Stealth II: Type: Direct 3D 6 Render Dll ... Version: 1.0 (Final) ... Date: Apr 13 2000`. Exact argument signature is not given in `RENDERER_API.md`. | `tools/renderlog/README.md`, DEVLOG 2026-12-02 |
| `Detect`, `SelectDevice`, `OpenMode`, `CloseMode`, `GetStatusData` | Called by launcher/exe. Argument lists are not documented in `RENDERER_API.md`. Renderlog logs six raw DWORD arguments and up to four 64-byte pointer dumps before and after setup calls. | `RENDERER_API.md`, `tools/renderlog/README.md` |
| `RenderStateSet`, `RenderStateValidate` | Marked used by the game. Argument lists not documented in `RENDERER_API.md`. | `RENDERER_API.md` |
| All remaining exports | Names only, unless listed in the offset table below. Lights, transforms, material, fog, primitives, vertex/index buffer calls, and debug helpers have no documented argument shapes. | `RENDERER_API.md` |

### 1.3 Offset table (67 entries)

`Used` is the source table's column. See the conflict note for `FlipScene` below.

| Offset | Function | Used |
|---|---|---|
| `0x14` | `Detect` | yes |
| `0x18` | `Initialise` | yes |
| `0x1c` | `SelectDevice` | yes |
| `0x20` | `OpenMode` | yes |
| `0x24` | `CloseMode` | yes |
| `0x28` | `SetBufferClear` |  |
| `0x2c` | `StartScene` | yes |
| `0x30` | `StartFrame` | yes |
| `0x34` | `EndFrame` | yes |
| `0x38` | `EndScene` | yes |
| `0x3c` | `FlipScene` | yes (contradicted later, see 1.5) |
| `0x40` | `BufferLock` |  |
| `0x44` | `BufferUnLock` |  |
| `0x48` | `RenderAllBuffers` | yes |
| `0x4c` | `GetStatusData` |  |
| `0x50` | `SetRenderTarget` |  |
| `0x54` | `BeginTextureCreation` | yes |
| `0x58` | `CreateTexture` | yes |
| `0x5c` | `EndTextureCreation` | yes |
| `0x60` | `OverWriteTexture` | yes |
| `0x64` | `DestroyAllTextures` | yes |
| `0x68` | `SetGlobalPalette` | yes |
| `0x6c` | `SetUpFog` |  |
| `0x70` | `SetFog` |  |
| `0x74` | `RenderStateSetStage` |  |
| `0x78` | `RenderStateSet` | yes |
| `0x7c` | `RenderStateValidate` | yes |
| `0x80` | `SetLocalToWorldTransform` |  |
| `0x84` | `SetWorldToViewTransform` |  |
| `0x88` | `SetViewToScreenTransform` |  |
| `0x8c` | `CreateLightSlot` |  |
| `0x90` | `AddLight` |  |
| `0x94` | `SetLightState` |  |
| `0x98` | `SetLightPosition` |  |
| `0x9c` | `SetLightDirection` |  |
| `0xa0` | `SetLightColour` |  |
| `0xa4` | `DestroyLight` |  |
| `0xa8` | `DestroyLightSlot` |  |
| `0xac` | `SetCurrentLights` |  |
| `0xb0` | `SetMaterial` |  |
| `0xb4` | `AddDot` |  |
| `0xb8` | `AddLine` | yes |
| `0xbc` | `AddTri` | yes |
| `0xc0` | `AddTriStrip` | yes |
| `0xc4` | `AddDotToOrderTable` |  |
| `0xc8` | `AddLineToOrderTable` |  |
| `0xcc` | `AddTriToOrderTable` | yes |
| `0xd0` | `AddTriStripToOrderTable` |  |
| `0xd4` | `CommitDot` |  |
| `0xd8` | `CommitLine` | yes |
| `0xdc` | `CommitTri` | yes |
| `0xe0` | `CommitTriStrip` | yes |
| `0xe4` | `CommitDotToOrderTable` |  |
| `0xe8` | `CommitLineToOrderTable` |  |
| `0xec` | `CommitTriToOrderTable` | yes |
| `0xf0` | `CommitTriStripToOrderTable` |  |
| `0xf4` | `AddPrim` |  |
| `0xf8` | `CommitPrim` |  |
| `0xfc` | `AddIndexedPrim` |  |
| `0x100` | `CommitIndexedPrim` |  |
| `0x104` | `GetVertexBuffer` |  |
| `0x108` | `ReturnVertexBuffer` |  |
| `0x10c` | `LockVertexBuffer` |  |
| `0x110` | `UnLockVertexBuffer` |  |
| `0x114` | `GetIndexBuffer` |  |
| `0x118` | `ReturnIndexBuffer` |  |
| `0x11c` | `DirectCommitPrim` |  |

### 1.4 Exports outside the offset table (9)

These names appear in the 76-export list but do not have an offset row in the table:

`DirectIndexedCommitPrim`, `DumpScene`, `GetDllDescription`, `OsSetWindowHandle`, `OsTaskSwitch`, `RenderLogo`, `RenderTest`, `StealthExtension`, `ViewTexture`.

The prose gives offset `0x140` for `StealthExtension` and says offsets above `0x11c` follow in export order. It does not assign offsets to the other eight. `SetLightingModel` is mentioned in that sentence, but it is not in `src/exports.txt` or the ordinal export list.

### 1.5 Contradictions and gaps to check

- `FlipScene` is marked "yes" in the offset table. DEVLOG entries from 2026-11-20 and 2026-12-02 say the game never calls it. Renderlog sessions of both renderers recorded frames presented inside `EndScene` and zero `FlipScene` calls. Treat `FlipScene` as unused unless our binaries prove otherwise.
- The doc has 76 names but no full prototypes. `AddTri` and `CommitTri` are the only shapes stated almost completely.
- The table marks `RenderAllBuffers` as used. DEVLOG 2026-12-09 also says `EndFrame` runs the same loop over active buckets.
- `SetGlobalPalette` table marks "yes", and DEVLOG confirms it is called but its result is ignored.
- Bucket numbers in the early doc are 0, 2, 3. Later DEVLOG entries (2026-12-09) mention bucket 4 for UI models and cursor. Check all bucket IDs in our capture data.
- The "Used" column is probably incomplete for the primitive path (`AddPrim`/`CommitPrim` and indexed calls) if only DX7 play sessions were inspected. Check imports/call sites in our binaries.

---

## 2. Renderer drawing model and D3D7 call patterns

### 2.1 CPU transform and screen-space vertices

- The game transforms and projects everything on the CPU. It never calls `SetLocalToWorldTransform`, `SetWorldToViewTransform`, or `SetViewToScreenTransform`. The renderer receives screen-space vertices only. Widescreen cannot be fixed through renderer transforms.
- Vertex layout is 32 bytes: `float x, y, z, rhw; DWORD diffuse, specular; float u, v`. FVF is `D3DFVF_XYZRHW | DIFFUSE | SPECULAR | TEX1`.
- Screen y in the engine is written as `screenH - y` in the documented pipeline.
- 2D flat elements use `rhw ≈ 1` and a tiny but nonzero `z`. UI 3D models (inventory items, weapon icon, right-column icons) have `rhw ≈ 0.333`. World geometry has `rhw < 0.002`. The proxy classifies world as `rhw < 0.1` and never tests `z == 0`.
- The proxy API consumer (the game) asks for vertex memory through `Add*`, fills it, then calls `Commit*`.

### 2.2 Frame structure and presentation

- Normal frame flow: `StartScene`, `StartFrame`, scene building and several `RenderAllBuffers` calls, then `EndFrame`, `EndScene`.
- The game does not call `FlipScene`. Presentation and v-sync waiting occur inside `EndScene`. Renderlog measured about 15.5 ms per frame inside `EndScene`.
- Frame boundary for logging and layout is `StartScene`/`StartFrame` through `EndFrame`/`EndScene`.
- `RenderAllBuffers` draws every active bucket. `EndFrame` runs the same active-bucket loop in the later notes.
- The renderer reloads during a session: first for device detection, then for real use. Hooks and one-time state must tolerate unload and reload. The root `D3d7Lib.dll` is the loaded copy because `LoadLibrary` searches the exe folder before `data\Stealth\Render`.

### 2.3 Buckets, draw order, and sampling

- First argument of `Add*` is the bucket. Observed meanings: bucket 0 = full-screen art and large HUD/menu tiles, bucket 2 = sprites, bucket 3 = text. A later note places UI models/cursor in bucket 4. Verify bucket IDs in our captures.
- Draw order within a pass: bucket 0 is drawn before bucket 2. Moving a sprite into bucket 0 places it under every sprite in that pass.
- Sampling: screenshots measured bucket 0 as point sampled and bucket 2 as bilinear/smoothed. The share of 1-2 px colour runs was about 0.0 for bucket 0 and about 0.9 for bucket 2. The exact code that sets filter state per bucket or material was still unknown in the source.
- Some elements get their own pass. In gameplay, the compass sprite (slot 59) is drawn in its own pass after the HUD pass together with the world. Quit/load dialog boxes are drawn in their own pass in menus, but in the same pass as options-screen sprites when opened from in-game options.
- `AddTriToOrderTable` is a depth-sorted 3D path. Texture log found roughly 1 in 90 draw calls uses it. A renderer reimplementation must handle both immediate `AddTri`/`CommitTri` and the order-table path.

### 2.4 Deferred drawing and vertex buffers

- `CommitTri` only increments the bucket vertex count at `[slot + 0xE8] + 0x48`. Vertices remain in the renderer buffer until `RenderAllBuffers` or `EndFrame`. A proxy can modify vertices in place before those calls.
- `Initialise` struct `+0x28` is the vertex buffer size per `(bucket, material)` per pass. Renderer default is 1500 vertices. The game passes 2000 (`0x7D0`) at exe `0x5975D8`, call `0x597602`.
- Early draw behavior in `D3d7Lib_orig` (preferred base `0x10000000`):
  - `AddTri` at `0x10004A50` asks `0x1000B6D0` for space in the `(bucket, material)` chain.
  - When the current buffer has no room, `0x1000A5A0` draws that buffer immediately and restarts at index 0.
  - Otherwise `0x100078B0` creates a new buffer with size `max(need, manager[0])`.
  - Buffer manager is at load base + `0x786A4` (`[0]` = size, `+0x408 + 4*kind` = buffers made, `+0x608`/`+0x60C` = handles/in use).
  - Taking addresses from the renderer load base matters because the DLL relocates, for example to `0x0C950000` or `0x0C8D0000`.
- Measured overflow case: the Andrus letter at 4K needs 2124 text vertices in one pass, 1506 vertices at 1080p. At 2000 vertices per buffer the game used about 18 buffers, 64 KB each.
- A built-in DX7 validation path exists: `CommitTri` checks "Vertex Buffer OverFlow!" against bucket count and buffer size at `0x100058AC`. Handler at `0x100134C0` appends to `STAssert.Txt`, shows a message box, and returns. DX7 otherwise indexes its per-material table unchecked (`0x140(%esi,%edi,4)`). DX6 performs stricter argument checks.
- `RenderAllBuffers` and `EndFrame` each use per-bucket state blocks at `0x1000C5A0`, bucket offset `+0x94C`. Active buckets use pointer at `[0x10078688]` and count at `[0x10078690]`.

### 2.5 Texture slots, creation, formats, and uploads

- Slots are texture handles and material IDs. Handles are reused between screens. Observed slot numbers: `0x4E`-`0x51` = font pages/materials, `0x52` = mouse cursor, `0x59` = compass, `0x6E` = conversation portrait, `0xF0` = proxy EAX/settings texture, `0xF1`/`0xF2` = DXT test slots, `0xF3` = wide HUD texture.
- The game creates about 113 slots once at startup between `BeginTextureCreation` (`0x6788C1`) and `EndTextureCreation` (`0x678BB4`). Calls to `CreateTexture` occur around `0x678A5C` and `0x678ACC`. It destroys all textures at shutdown and does not create animated or late slots in normal play.
- Slot record inside `D3d7Lib_orig` (preferred base `0x10000000`): renderer object at `[0x100786CC]`, record at `[obj + 0x1B54 + 4*slot]`. Fields:
  - `+0x00`: source width
  - `+0x04`: source height
  - `+0x08`: surface size
  - `+0x0C`: bytes per source pixel
  - `+0x14`: copy of create descriptor (`desc+0..+0x38`)
  - `+0x20`: source format code
  - `+0x24`: requested surface format code
  - `+0x34`: mip levels
  - `+0x50`: selected device pixel-format entry
  - `+0x54`: `IDirectDrawSurface7` system-memory surface
  - `+0x60`: video-cache index (`-1` after create, assigned at `EndTextureCreation`)
- Texture cache: entry `[obj + 0x1F54 + 4*i]`, device texture at entry `+0x3C`, bound through device vtable `+0x8C` (`SetTexture`). `OverWriteTexture` refreshes the cache after unlock through `0x1000E7F0(slot, index)`. Refresh calls `IDirect3DDevice7::Load(cache texture, NULL, surface, NULL, 0)` from `0x1000E8B5`. Device object is `[0x10021FC8]`, vtable `+0xAC`. Writing the surface without this `Load` does not reach the screen.
- Function entry points: `CreateTexture` `0x1000E930`, `OverWriteTexture` `0x1000F380`, surface-size helper `0x1000F800`, format bit index `0x1000F7D0`, source conversion `0x1000F9D0`, resample path `0x1000F880`. By default `CreateTexture` copies `desc+0..+0x38` into the record at `+0x14`.
- Format table: device `[0x100785E4]` has a texture-format list at `+0x3D0C` with count `+0x44DC`, entries `0x28` bytes, code at `+0x24`, DDPIXELFORMAT at `+0`. A second list is at `+0x3538` with count `+0x3D08`.
- Conversion uses two tables: decoders `[obj + 0x102C + 4*bit(source code)]`, encoders `[obj + 0x10AC + 4*bit(surface code)]`. The bit is the highest set bit plus one, returned by `0x1000F7D0`. Bytes per source pixel table is at `orig + 0x2060C`.
- Format codes are bit flags:

| Code | Bit | Format | Converter |
|---|---|---|---|
| `0x1` | 1 | 8-bit palette indices | decoder only, source only |
| `0x2` | 2 | A4R4G4B4 | both |
| `0x4` | 3 | A1R5G5B5 (all game textures today) | both |
| `0x8` | 4 | X1R5G5B5 | both |
| `0x10` | 5 | R5G6B5 | both |
| `0x40` | 7 | X8R8G8B8 | both |
| `0x80` | 8 | A8R8G8B8 | both |
| `0x200` / `0x400` | 10 / 11 | L8 / A8L8 | both |
| `0x2000` / `0x4000` | 14 / 15 | bump-map formats | both |
| `0x10000`-`0x100000` | 17-21 | DXT1-DXT5 | none |

- Size flags: `desc+0x30` bit `0x20` doubles sizes, `0x80` clamps sizes `>= 512` to `256`. A square power-of-two texture is returned unchanged by `0x1000F800`, so every 256² slot stays 256² regardless of `0x20`. A requested 512² or 1024² surface did work when the descriptor asked for it directly. The `0x10` bit on font pages sets mip count to 1.
- Measured on the mod author's PC (DDrawCompat): all 113 slots got A1R5G5B5 surfaces with 1-bit alpha (`R 7C00`, `G 03E0`, `B 001F`, `A 8000`), 256×256, pitch 512, one level, caps `00401808` (texture, system memory, mipmap, complex), no colour key. Font page conversion: index 0 becomes `0x0000`, other indices become `0x8000 | (r>>3)<<10 | (g>>3)<<5 | b>>3`.
- `OverWriteTexture` with an A8R8G8B8 **source** reads bytes as A, R, G, B and keeps 1-bit alpha. The mod author saw wrong colours and rejected that path. Correct route used for HD font pages: upload 8-bit indices and let the renderer convert normally, then write the redrawn pixels into the locked system-memory surface and call `IDirect3DDevice7::Load` manually.
- DXT1 slots: request surface code `0x10000` in `desc+0x10`. Record codes become `4 -> 10000`, surface is 1024² with `DDPF_FOURCC` and FourCC `DXT1`, linear size 524,288 bytes. The renderer cannot upload into it. Write blocks into the locked surface and call `Load`. DXT1 slot memory cost was about 516 KB at creation and no extra upload cost in-process, versus about 2 MB per A1R5G5B5 slot plus 2 MB video copy.
- `CreateTexture` slot 0x4E-0x51 font descriptor observed: width/height 256, `+0xC` 1, `+0x10` 4, `+0x14` `0x40`, `+0x2C` 2, `+0x30` `0x10`, `+0x34` palette pointer `0x1FFDBCC`. One upload per page from a shared source buffer at `0x678A00`-ish range (docs say shared buffer pointer `0x1AF084E8`), never repeated.
- Surface-loss behavior: font surfaces were system-memory surfaces and never reported lost across alt-tab. A graphics-card-only design was considered but not built.

### 2.6 Render states, blending, depth, and colour

- Default state block sets `ALPHATESTENABLE = TRUE` with `ALPHAREF = 0`, so any nonzero alpha passes. `ALPHABLENDENABLE = TRUE`.
- Source and destination blend factors come from per-material tables at `0x1000BE80...` and `0x1000C680...`.
- Vertex colours are modulated by the renderer by about 2×. Measured example: vertex colour `0x101010` appears as `0x202020`, and `0x404858` appears as `(132,146,180)`. The mod halves its own colours to compensate.
- Depth state: flat text, UI models, and panel quads draw at `z = 0`. A proxy panel drawn at `z = 0.0001` failed the depth test where game UI had already drawn. The later settings menu draws its panel at `z = 0` after an explicit `RenderAllBuffers`.
- The renderer draws each active bucket with its own state block. Settings menu notes say bucket 3 text/materials and bucket 4 UI models/cursor are drawn in defined order, which is why the menu draws after a manual `RenderAllBuffers`.
- Copy vertex data as 32-bit words in the DLL, not as `float` values. A colour word such as `FF808080` is a signalling NaN as a float, and x87 copies can change it to `FFC08080` on the 32-bit build. The x64 test harness does not reproduce this.

### 2.7 Who calls the renderer (return addresses in `SoulbringeVCnoeax.exe`)

| Caller | Content |
|---|---|
| `0x004B686A` | Full-screen art and large HUD/menu tiles. Menu backgrounds in 6 tiles of 213.33×240 canvas units. HUD column and bottom bar tiles. |
| `0x004A9195` | Sprites: HUD ornaments, sliders, bulbs, portraits, cursor sprite (material `0x52`, 32×32 px, not scaled with resolution). Sprite routine starts `0x4A9120`, `AddTri` at `0x4A918F`. |
| `0x0042B0BC` | Text batches of at most 10 glyphs per font material (`0x4E`-`0x51`), inside `0x42B020`. |
| `0x00456ABD` | Hover highlights and small helper quads. |
| `0x0048EA4B` | 3D meshes: world objects and UI item models (z=0, rhw≈0.333). |
| `0x0050E8F1`, `0x0050ED97`, `0x0050EFE6`, `0x0042C76B`, `0x0043B4F1`, `0x00506CBE` | World geometry: terrain, buildings, characters. |
| `0x0048ECAB`, `0x0048EEEB`, `0x0041E4F5`, `0x0055950E`, `0x0053E5BB` | Effects, particles, sky, small 3D UI. |
| `0x0048F2D8` | 3D world draw routine listed in the 2026-11-20 notes. |
| `0x0041D42C` | `AddTri` site seen only in a DX6 session. |

Layout conventions on the 640×480 virtual canvas:

- 2D canvas coordinates map to screen as `x * W/640`, `y * H/480`.
- Main menu background: 6 tiles of 213.33×240, materials `0x66`-`0x6B`, buttons baked into the art.
- Gameplay HUD: right column material `0x49` at canvas x 536.67-640, y 0-420 (2 tiles) plus material `0x4B` weapon box. Bottom bar material `0x4A` at canvas x 0-640, y 420-480 (3 tiles), health/mana bars material `0x4D` at y 431-471, bar ornaments and bulbs via `0x4A9195` material `0x4A` and `0x59`.
- Inventory and other menus reuse the same 6 full-screen tiles and sprites.
- Conversation screen: HUD hidden, full-screen overlay `0x4B686A` material `0x4D` at 0-640×0-480, portrait panel `0x4A9195` material `0x6E` at x 470-614, y 19-163, wrapped text. Player portrait appears on the left at mirror geometry when the player speaks.
- Text is drawn at 1:1 font pixels. At 4K the glyphs are 6-14 px tall, so text gets smaller relative to the screen as resolution rises unless scaled.

### 2.8 Projection and screen globals

All addresses in the GOG exe, image base `0x400000`:

| Item | Address or formula |
|---|---|
| Renderer object pointer | `[0x35767D4]` |
| Screen width / height | `[0x367370C]` / `[0x3673708]` |
| Selected mode index | `0x6B86D4`. `OpenMode` call at `0x5972D9`. Screen globals set at `0x597481` / `0x597494` from the renderer mode table (`renderer->+0xC->+0xAC`, entries `0x3C` bytes, `+0` width, `+4` height). |
| Projection compute function | `0x4DC540`. Screenshot patch site at `0x4DC5CD`. |
| Projection scales | x `[0x2A98708]`, y `[0x2A98710]`, zoom `[0x6B83FC]` |
| Original formula (reference claim) | `cx = W/2` (one mode uses `W/2 - W/12`), `A = (1/3)/(W*0.25) = 4/(3W)`, `xscale = 0.8 * zoom`, `yscale = H * A * 0.8 * zoomY * -1 = -0.8 * 4H/(3W)`, `cy = H/2 - H/16`. Constants at `0x3686688`, `0x3686690`, `0x36866A8`. |
| Camera matrix | `0x2092EE4`. Matrix builder `0x67C920`. Row 0 is multiplied by xscale and row 1 by yscale at `0x67CBE8`. World projection uses rows at `0x2092EE4..0x2092F0C`, cx `[0x2A98704]`, cy `[0x2A9870C]`. Transform code is around `0x50F7xx` and `0x50FA80`. Projected record stride `0x18` (x, y, depth) is read from `0x50EF70`. |
| Widescreen fix | Patch 12 bytes at `0x4DC5CD`: `D9 05 A8 66 68 03` (`fld [0x036866A8]`) and `D8 0D FC 83 6B 00` (`fmul [0x006B83FC]`) to `call ws_xscale` plus 7 NOPs. Replacement computes `H * (0.8 * 4/3) / W * zoom`, leaving one value on the x87 stack. |
| Alternative scale path | `0x4DC640`: when `[0x357DBA4]` is set, both scales multiply by `0.9375`. Mode unknown. |
| Matrix readers | Only matrix builder `0x67CBEE...` and inverse projection `0x5842A4` read the scales. |

Reference caveats: the Allis wrong-path issue and some crashes were first blamed on DX7, DDrawCompat, and the widescreen patch. Later DEVLOG entries attribute the Allis path to GOG `patch.dll` hooks in `ai.dll` and attribute the `ai.dll` crash to DDrawCompat plus GOG's incomplete hooks. Do not treat the early causal notes as settled.

---

## 3. Text and font pipeline (useful for renderer and data work)

The reference repo contains detailed static analysis of the game text system. This is not script VM documentation, but it is useful for data and renderer fidelity.

### 3.1 `.fnt` files

- Files in `data\*.fnt`, 16 fonts used: `5pxb`, `5pxr`, `5pxx`, `5pxy`, `16xb`, `16xx`, `16xy`, `16xB` (case-distinct in places), `phil`, `hbut`, `magc`, `mgrn`, `mred`, `cred`, `numg`, `numr`, `debug.fnt` name appears in the source notes.
- Layout: `u16 count`, then 32-byte records per character: `u16 code`, `u16` junk `0xBFF7`, `i32 texture material`, `i32 u`, `i32 v`, `i32 width`, `i32 height`, `i32 0`, `u16 y offset`, `u16 0x65`.
- Example: `16xB` 'ß' has material `0x4E`, u 0, v 39, 13×9 px, offset 4. `5PxB` has 202 characters, space width 4 with no texture.
- 16× fonts have 202 records, line heights: 5px* 10, 16x* 15, phil/hbut/mgrn/mred 17, magc 19, cred 35, numg/numr 13.
- Font pages are slots `0x4E`-`0x51`. The four pages mix all 16 fonts. 2,700 distinct glyph rectangles exist. No rectangle is shared by two fonts or codes, and no two rectangles touch. Index 0 in the page is transparent.
- The game already switches to `16xy`/`16xb`/`16xx` at screen width `>= 1000` (`0x67FB79` compares `[0x367370C]` with 1000). Below 1000 px it loads `5pxy`/`5pxb`/`5pxx`.

### 3.2 Font object layout (`0x30` bytes, constructor `0x4D9160`, load `0x681ED0`)

| Offset | Meaning |
|---|---|
| `+0x00` | file name |
| `+0x04` | records (32 bytes each), sorted by code, binary searched |
| `+0x08` | direct table present flag |
| `+0x0C` | direct table, 256 × 32 bytes, indexed by `code << 5` |
| `+0x14` | record count |
| `+0x18` | line height = max(y offset + height) |
| `+0x1C` | loaded flag |
| `+0x20` | line gap, default 1 |
| `+0x24`, `+0x28` | kerning table pointer and count (12-byte entries `{code, pairs pointer, pair count}`, pairs 8 bytes `{code, adjust}`) |
| `+0x2C` | letter spacing, default 0, setter `0x691F50` |

### 3.3 Text call chain (exe addresses)

| Function | Address | Notes |
|---|---|---|
| Draw paragraph | `0x432094` | thiscall(text), ret 8, line by line |
| Line start | `0x434284` | alignment from text `+0x1C0` (0 left, 1 right, 2 center) |
| Measure word | `0x4345A4` | width of word at index i |
| Draw word | `0x432820` | thiscall(text, i, x, y, clip rect), ret `0x1C` |
| Draw glyph | `0x433714` | thiscall(font, code, x, y, clip, layer, colour, two doubles), ret `0x34` |
| Add glyph | `0x626480` | only callers are 12 sites inside `0x433714` |
| Glyph batch helpers | `0x626720` → `0x626960` → `0x626AE4` | copies 96 bytes of corners/texels into batch record |
| Glyph flush entry | `0x42B024` | called from `0x635462`. List at `[[0x1E4CFBC]+4]+8`, next at `+0x510` |
| String layout | `0x4345A4` via `0x432300` | UTF-16, reads `[[ecx]+i*2]` |
| Auto-fit box | `0x411634` | called from `0x432094`/`0x549FC4` when box is empty |
| Layout at width | `0x413A64` | returns height for given width |
| Load font | `0x681ED0` | thiscall(font, name, flag), ret 8. File read `0x628394` is called from `0x681F5E` |
| Word wrap | `0x432742` line step = `font+0x18 + font+0x20 + text+0x1DC` | |
| Text object font pointer | `+0x208` | layout, measure, draw word, box sizing all read this |
| Text object fields | `+0x00` UTF-16 string, `+0x0C..+0x18` clip rect, `+0x1C..+0x28` box rect, `+0x2C..+0x38` screen text rect, `+0x58` sizing mode, `+0x5C` target width, `+0x60/+0x64` position, `+0x68/+0x6C` offset, `+0x1B8` kerning on, `+0x1C0` alignment, `+0x1C8` trial widths, `+0x1CC`/`+0x1D0` cached layout size, `+0x1D8` keep-inside flag, `+0x1DC` extra leading, `+0x204` remap table, `+0x208` font | |
| Glyph batch layout | `+0x04` glyph count, `+0x08` font material, glyph k at `batch + k*0x80`. Corners `+0x14/+0x18`, `+0x2C/+0x30`, `+0x44/+0x48` are floats. Texels `+0x20/+0x24`, `+0x38/+0x3C`, `+0x50/+0x54` are ints. Diffuse colour is `+0x78`. New batch size is `0x518`, next batch `+0x510`. |

Texel behavior worth checking for Phase 3:

- In `0x433714`, texel coordinates are `u = rec.u + (clipped x - x0)`, `v = rec.v + (clipped y - y0)`, one texel per screen pixel. The glyph flush multiplies texel coordinates by `1/256` from `0x3678458...`, so a page drawn larger with the same layout works without game changes.
- Rotated glyph path at `0x433A2B` swaps u and v. Shipped fonts have rotated flag 0.
- Space glyphs are still added to wrapped text with material 0 (no texture) and zero height. The flush adds `-1/32` and `+1/32` px offsets at corners, producing a quad 1/16 px tall. Direct3D 7 samples pixel centers at integer coordinates, so the quad can draw as a 1 px line. The mod collapses material-0 text quads to zero area (`[FontFixes] HideSpaceQuads=1`).
- Font metrics are shared between measurement and drawing. Scaling only the texture rectangle or only the drawn quads breaks wrapping. The mod's text scaling scales font records and rewrites texels at `0x626480`, with hooks at `0x626480`, `0x691F50`, and the call at `0x681F5E`.
- Random useful fact for game UI text: `lang\english\*.uni` files hold UTF-16 strings. `0x4345A4` reads UTF-16 text and the text object stores a UTF-16 string at `+0x00`.

---

## 4. Other DEVLOG findings and addresses

### 4.1 Builds, launcher, and renderer plug-ins

- Build IDs in the docs: GOG/Steam `SoulbringeVCnoeax.exe` 3,293,184 bytes, PE date 2000-04-20 13:20:30, SHA-256 `4816ee96...c304`. `SoulbringeVC.exe` SHA-256 `57c2d217...75e9`. North American retail `SoulbringeVCnoeax.exe` 3,088,384 bytes, PE date 2000-04-27 11:20:52, SHA-256 `bdf48f7c...`. Retail exe has different addresses and a `.text2` section added by a fan patch.
- Launcher: `Soulbringer.exe` (about 200 KB, 2000 build). Reads `data\devopt.ini` and GOG's `LauncherConfig.ini`, calls each renderer's `Detect`, then starts `SoulbringeVC.exe` or `SoulbringeVCnoeax.exe`.
- `data\devopt.ini` is a 20-byte binary file, example bytes/values `1, 27, 0, 1, 1`. `GOG\SoulBringer\LauncherConfig.ini` holds `Device`, `GraphicsMode`, `EAX`, `TexelCenter`.
- Stealth II renderer names known to the launcher and exe (14): `D3d5Lib.dll`, `D3d6Lib.dll`, `D3d7Lib.dll`, `D3d8Lib.dll`, `Ext1Lib.dll`, `Ext2Lib.dll`, `Ext3Lib.dll`, `FrmLib.dll`, `Fx2Lib.dll`, `Fx3Lib.dll`, `OGLLib.dll`, `OglLib.dll`, `Pvr1Lib.dll`, `Sft8Lib.dll` (case variants as documented), `Sft16Lib.dll`. Only `D3d6Lib.dll`, `D3d7Lib.dll`, and `sft8lib.dll` ship. The launcher reports a missing renderer as `Stealth II Api Violation: <name> Dll Not Found!`.
- `D3d7Lib.dll` is version 0.9 beta, built from `E:\Projects\StealthII\Render\D3d7Lib\Source\D3d7Lib.cpp`. `D3d6Lib.dll` is version 1.0 Final.
- Device selection: `Device=` in the launcher config is a position in the combined device list filled by every renderer's `Detect` call. It is passed 0-based to `SelectDevice`. In one session DX6 added 4 devices and DX7 added 8. `Device=6` is not automatically "DX6".
- GOG's `patch.dll` is a 2012 compatibility layer, 113,664 bytes, SHA-1 `9fcfd9fd...`. It wraps DirectDraw, pins one CPU, has its own frame timing (`FrameLength`, default 16 ms = 62.5 FPS cap), and installs six hooks in `data\ai.dll` and an AI exception catcher. Its exports include `DirectDrawCreate`, `DirectDrawCreateEx`, `DirectDrawCreat6`, `DirectDrawEnumerateA`, `DirectDrawEnumerateExA`, `SetupDefaultOptions`. GOG's patch is the cause of the Allis wrong-path issue according to later tests. `[Fixes] PathfindingFix` restores the original bytes when the game initially loads the DLL.
- Renderer reload: the game loads the renderer, detects hardware, unloads, then loads it again for real. Patches made to exe or DLL code must restore on unload and accept their own patch bytes on reload.

### 4.2 DirectInput, cursor, and mouse

- Cursor block at `0x3559114`: `int x, y` in screen pixels, `z`, then `buttons[4]` at `0x3559120`.
- DirectInput object `[0x3673628]`, wrappers `[0x367361C]` and `[0x3673620]`, device at `wrapper + 8`. `DirectInputCreateA`, version `0x700`.
- Flag `[0x213CB3C]` selects DirectInput cursor updates. Update path: `0x69DBD0` → `0x69DEF4` calls mouse `GetDeviceState(16, 0x3559114)` via vtable `+0x24`, adds movement to previous x/y and clamps. Windows path `0x69DB20` reads `GetCursorPos` minus window origin `[0x36736C0]`, `[0x36736C4]`.
- Mouse movement is accumulated in `0x3575F34` and `0x3575F38`. Right button plus `[0x6B840C]` drags the camera.
- Every screen loop reads cursor directly. Over-HUD coarse test is `0x5171E8(eax=x, edx=y)`: true when `x > 5/6 * W` (with `[0x2A98754]` zero) or `y > 7/8 * H`.
- Interface table at `0x6B8A50` holds helpers such as `0x52F690`/`0x52F6B0` for cursor x/W and y/H. `data\ai.dll` receives `&[0x35767C8]` through `exchangeinterfaces` (game side call `0x44D5DC`).
- The mod hooks the DirectInput device vtable (`GetDeviceState` at `+0x24`, `GetDeviceData` at `+0x28`) for HUD mouse mapping, click logging, scroll drag, mouse speed, and settings menu input. It restores original vtable entries on unload.
- Polling check on an 8000 Hz mouse: game never sets `DIPROP_BUFFERSIZE` and uses only `GetDeviceState`, about 60 reads per second. No event-buffer overflow observed. Up to 17,218 counts/s in 60 reads.

### 4.3 AI (`data\ai.dll`) and the crash path

- `ai.dll`: 581,632 bytes, image base `0x10000000`, SHA-256 `39ca26b8...` (truncated in DEVLOG), one export `exchangeinterfaces`. The exe loads it around `0x44D4xx`, calls `exchangeinterfaces` with block `0x35767C8`, stores returned interface pointer at `0x357E1B4`.
- Affected function `0x10032A40` is a pathfinding link test, thiscall, 5 arguments, `ret 0x14`. Crash at `ai.dll + 0x32B54` was `mov al, [edi+0x18]` reading a node pointer. Node table object holds count at `+0x74`, positions at `+0x50` (8 bytes each), table pointers at `+0x4C`. Constructor `0x10032FA0`, append `0x100333B0`, drop-last `0x100333E0`, search start `0x10033680`, restore `0x100330D0`.
- Watchpoint tracing corrected the early guess: the bad value was a node-table entry that pointed inside the table itself or held a small garbage value, not always a freed pointer. This is an AI/engine bug tangled with GOG's hooks and the DirectDraw wrapper. It is not a renderer interface issue.
- GOG `patch.dll` `[Misc] SkipAiFix` controls six `ai.dll` hooks (default on, `>= 2` turns them off). `SkipAiFix2` controls a structured-exception catcher around the exe's per-frame AI update at exe `0x589FEF` (default 2 = off). `SkipAiFix2=1` stopped the crash with a beep per catch.
- `data\ai.dll` file timestamp and hash should be checked in our installation. The DEVLOG also references `data\ai.dll` size 581,632 bytes.

### 4.4 Audio and EAX

- No-EAX exe (`SoulbringeVCnoeax.exe`) still contains full EAX code. The only difference from the EAX exe is which DirectSound create function is called at `0x698001`.
- Sound flags: `[0x3671FC0]` bit `0x1000` = no EAX. State flags: `[0x3671FC4]` bit 0 = EAX on. EAX version: `[0x3672740]`. Region: `[0x34FA158]`. Region table: `0x34FA15C`, stride `0x3C`. EAX start path: `0x698AF0`, shutdown `0x698AA0`.
- DSOAL provides `IKsPropertySet` EAX 2.0 support. The no-EAX exe turns EAX on by itself when DSOAL is loaded. Region 0 and region 2 applied EAX 2.0 listener properties at offsets `+0`, `+4`, `+0x10`, `+0x1C` of the region entry.
- These facts are probably outside Phase 2 script VM and Phase 3 renderer, recorded for completeness.

### 4.5 Save files and data files mentioned

- Save files `data\s_ai.sav`, `data\s_main.sav`, `data\s_script.sav` appear during a save, then get moved into a slot folder. `save.dat` entries are 136 bytes each. Slot folders under `data\save\` include `save-2`, `save-1`, `save0` through `save6`. The game needs those folders to exist or saves do not move into slots.
- Script VM state likely lives in `s_script.sav` (inference from the file name, not stated by the reference). **No `.s` script format, parser, opcode, or VM address is documented in `RENDERER_API.md` or `DEVLOG.md`.** A search of the repository docs finds no `.s` script grammar or VM dispatch notes. The only `data\script\*.s` mention is in the high-level repo description, if at all.
- Textures use `data\*.b16` files, 256×256 A1R5G5B5, and 8-bit `.bin` copies. `data\tpage73`-`77.b16` are HUD pages. A `data\*.b16` file has a 131,072-byte raw payload for the 256×256 16-bit pages.
- GOG's launcher config and `devopt.ini` are outside our repo target, but Phase 2/3 harnesses may need them to select the DX7 renderer and a mode.

---

## 5. Debug log and frame-capture format

The mod writes debug logs only with `[Debug] Log=1` (shipped 0). Logs are opened once per session and appended across both renderer loads. The path since 2026-12-03 is `SoulbringerModern\logs\<yyyy-mm-dd>_<hh-mm-ss>_<exe>_<pid>.log`. Older builds used a single `SoulbringerModern_<exe>_<pid>.log`. The DLL closes the file on `DLL_PROCESS_DETACH`.

Line forms seen in DEVLOG examples:

- Setup and calls: `call <function> from <caller> args ...` in renderlog. Mod log captures include caller address and first arguments on new calls.
- Screen and click events: `event: screen XXXXXXXX stable`, `event: click L/R`, `event: click result`, `event: mode menu -> game`.
- Layout captures: per-buffer layout decision letters `M`, `B`, `R`, `-`, `S`, `G`, `C`, `D` with bounds before and after.
- Text and hover: `text: "<words>" font m=.. first glyph at (x,y) h .. via A < B < C`, `text: "~UTF16" ...`, `place: ...`, `textobj ...`, `text: ... font ... at (x,y) size w x h`, `autofit: ...`, `place: CUT ...`, `place: MIXED ...`.
- Tooltip and cursor: `hud mouse: real (x,y), game cursor (x,y)`, `aim: ...`, `hover ...`.
- Font work: `font pages: ...`, `font redraw: ...`, `own metrics: ...`, `text hook: ...`, `text baseline: ...`, `text spacing: ...`, `text font spacing: ...`.
- Textures and memory: `texture: new <hash> slot ..`, `texture class:`, `memory:`, `upload time:`, `hd textures:`, `texture cache:`.
- System and live settings: `system:` lines with OS, CPU, memory, every GPU, desktop mode, and ddraw/dsound source. User and computer names are masked to `<user>`/`<pc>`. `settings:` lines record live ini reloads. `eax:` lines record EAX state.
- Frame capture boundaries: `FRAME CAPTURE <marker>`, then calls with caller, function, material, vertices, bounds. A capture records up to 6,000 calls and truncates large world draw runs. Captures include `uv <u min>..<u max>, <v min>..<v max> col <ARGB>` for each draw call and `chars "..." font X` before `glyphs:` for decoded text.
- `event: screenshot <n> (capture <marker>) saved ...` pairs F11 screenshots with frame captures. Screenshots are 24-bit BMPs in `<game folder>\Screenshots\SBM_<pid>_<n>.bmp`. F11 is `ScreenshotKey` with `Log=1`.
- `[Debug] FrameCapture` and `AutoCapture` both ship 0. `TextureLog`, `TextureDump`, `FontDump`, `DisplayLog`, `FontPlaces` also ship 0. Check the shipped ini before assuming a log feature is active.
- Captures from recorded sessions are the basis for the offline replay tests. They contain coordinates, callers, IDs, text glyph data, and now UV ranges and vertex colours. They do not contain raw screen pixels or raw texture pixels.

Renderlog (`tools/renderlog/renderlog.c`) writes a separate format for DX6 and DX7 sessions:

- File name `RenderLog_<renderer>_<exe>_<pid>.log` in the game folder.
- Lines: `call`, `new caller`, `state`, `frames` every 10 s with frame timing histogram, `CHECK` for argument violations, `AI TABLE`, `WATCH: new writer`, `WATCH: BAD VALUE`, `ACCESS VIOLATION` with registers and memory state, totals and callers at unload.
- Any access violation outside Windows is caught by a vectored handler, including faults that GOG's catcher would later swallow. The handler records faulting module and offset, registers, memory state, and the last 48 renderer calls.
- Hardware watchpoints on `ai.dll` node-table slots use debug registers armed from an `int3` handler. This is specialized to the `ai.dll` crash and not needed for a clean renderer reimplementation.

---

## 6. Tests and build conventions in the reference repo

| Item | Detail |
|---|---|
| Main test suite | `tests/replay/replay.py` drives a native C harness over recorded sessions in `tests/data/` and checks UI layout, text placement, tooltip placement, clicks, HUD layout, aspect cap, and stock mode. Must print `ALL PASSED`. |
| Replay data | `tests/data/session-2026-11-21-*.log`, `captures-2026-11-21.log`, `hud_buttons.txt`. Sessions cover about 24-40 captures each. |
| Text/font tests | `tests/fonts/test_font_pages.c` modes `selftest`, `layout`, `ui`. Tools: `tools/font_preview.py`, `tools/font_surface.py`, `tools/ui_font_preview.py`, `tools/menu_font_preview.py`, `tools/number_font_preview.py`, `tools/credits_font_preview.py`. Some need Python `fontTools`, FreeType, `cc`, or `fc-match`. |
| Texture tests | `tests/textures/test_texture_log.c` covers hashing, pack index, nearest enlargement, DXT1 encoding, memory accounting, cache. |
| Display module tests | `tests/display/test_display_core.c` in the replay suite, plus `tests/display/smoke.sh` after native build. |
| Other tests | `tests/ai/test_ai_fix.c`, `tests/eax/test_eax_notice.c`, `tests/log/test_sysinfo.c`, `tests/live/test_live_settings.c`, `tests/menu/test_settings_menu.c`, `tests/mouse/test_mouse_speed.c`, `tools/renderlog/test_checks.c`, `tools/renderlog/test_watch.c`, `tools/renderlog/test_renderlog.c`. |
| Build | `build.sh` or `build.cmd`. clang target `i686-pc-windows-msvc`, `lld-link`, no C runtime, imports kernel32 and user32 only, stack probes disabled with `-mno-stack-arg-probe`. |
| Replay run | `CC=clang python tests/replay/replay.py`, needs a native C compiler and game fonts/exe only for some tests. |
| Release | `make_release.sh` makes the zip. GitHub Actions runs replay on push/PR and on tags matching `v<SBM_VERSION>`. `lld-link` embeds build time, so the same source produces a different DLL hash on each build. |

Test lessons worth carrying over:

- The replay test failed to catch a gameplay/menu state bug until it replayed captures in session order through one stateful harness run. Single-frame replay hides state carried between frames.
- Tests include mutation checks: remove a rule and confirm the test fails. This caught several fixes that never fired or rules that were misread.
- Logged stack searches for strings initially produced garbage. Decoding glyph rectangles from the `.fnt` files gave deterministic text recovery.
- Frame captures and screenshots must be paired because a capture is a call stream, not a picture.
- Avoid asserting `z == 0` for UI identification. Use `rhw` thresholds and account for relocated renderer bases.

---

## 7. What is useful for our phases

### 7.1 Phase 2: script VM

- **Gap:** The reference docs do not describe the `.s` script language, tokenizer, parser, command dispatch, opcodes, or script VM addresses. Do not expect `RENDERER_API.md` or `DEVLOG.md` to answer Phase 2 questions directly.
- Useful adjacent facts:
  - Save state includes `data\s_script.sav`, `s_ai.sav`, and `s_main.sav`. This is a reference claim from DEVLOG, and the filename semantics are an inference.
  - `data\ai.dll` is a separate module loaded by the exe through `LoadLibrary` around `0x44D4xx` and talks to the exe through `exchangeinterfaces` with block `0x35767C8`. This may matter if Phase 2 concerns script-driven AI.
  - Text strings come from `lang\english\*.uni` in UTF-16. `.fnt` files and the font object layout are documented in section 3 if Phase 2 touches displayed strings.
  - `data\save\` layout and `save.dat` entry size (136 bytes) are noted in section 4.5.
- Next step for Phase 2 is independent analysis of our `SoulbringeVC*.exe` and `data\script\*.s`. Check whether the game's script VM is in the exe or in `ai.dll`, and verify file hashes first.

### 7.2 Phase 3: renderer

The reference is strongest here. High-value items:

- 76 export names, 67 offset values, cdecl convention, and the loader call pattern.
- Frame and pass structure, including the fact that the game uses `EndScene` for presentation and does not call `FlipScene`.
- Vertex format (32 bytes), FVF flags, and `rhw` bands for world, UI models, and flat UI.
- Buckets, draw order, sampling behavior, and the order-table depth-sorted path.
- Deferred draw semantics and early buffer flush behavior. A reimplementation that replays captured draw calls must reproduce both the immediate and deferred paths.
- Texture slot model, system-memory surface plus video cache, format codes, conversion tables, 1-bit alpha surface reality, and `IDirect3DDevice7::Load` refresh requirement.
- Engine projection formula and original widescreen issue, plus the addresses for screen globals and matrix data.
- Call-site return addresses so a capture or trace can be attributed to menus, HUD, text, world, models, effects, or cursor.
- Frame capture log format, useful as a golden draw stream for our renderer tests and `frame_diff.py`.

### 7.3 Verification checklist against our binaries

Before using this report in code, check:

1. SHA-256 of our `SoulbringeVCnoeax.exe`, `SoulbringeVC.exe`, `data\ai.dll`, `D3d7Lib.dll` in the root, and `data\Stealth\Render\D3d7Lib.dll`. Match the GOG/Steam 2000-04-20 build or the retail 2000-04-27 build.
2. Whether our install's loaded renderer comes from the game root or `data\Stealth\Render`.
3. The export table of our `D3d7Lib.dll`: 76 names, ordinals, and actual function prototypes by disassembly.
4. Whether our game calls `FlipScene`, `RenderAllBuffers`, `EndFrame`, `EndScene`, `AddTriToOrderTable`, and bucket numbers in the same way.
5. The vertex `z`, `rhw`, and diffuse/specular values in our own captures. Do not trust `z == 0` rules.
6. Texture format and surface behavior on our target Windows/driver/wrapper setup. The observed A1R5G5B5, pitch, caps, and system-memory results come from the mod author's machine.
7. Current `RENDERER_API.md` contradictions: `FlipScene` usage, missing 9 offsets, `SetLightingModel` mention, and bucket 4.
8. Any address used in a patch: verify bytes at the address, handle relocation, and restore on DLL unload because the game loads the renderer twice.

---

## 8. Quick facts card

| Fact | Reference value |
|---|---|
| Renderer exports | 76 cdecl functions |
| Offset table entries | 67 (`0x14`-`0x11c`) |
| Exports without offset row | 9, including `StealthExtension` at `0x140` per prose |
| Renderer object pointer global | `[0x35767D4]` |
| Loader | exe `0x694D50` |
| Vertex size and format | 32 bytes, `XYZRHW | DIFFUSE | SPECULAR | TEX1` |
| Flat UI / UI model / world `rhw` | ≈1 / ≈0.333 / <0.002 |
| Buffer size passed by game | 2000 vertices per bucket/material/pass at `0x5975D8` |
| Font page materials | `0x4E`-`0x51` |
| Screen size globals | `[0x367370C]`, `[0x3673708]` |
| Gamma/format default | all 113 startup slots observed as A1R5G5B5, 256×256, 1-bit alpha |
| Log path | `SoulbringerModern\logs\<date>_<time>_<exe>_<pid>.log` with `Log=1` |
| Log/capture defaults shipped | off (`Log=0`, `FrameCapture=0`, `AutoCapture=0`) |
| Script VM documentation | absent from these two docs |
