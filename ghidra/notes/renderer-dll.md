# D3d7Lib.dll renderer analysis (Phase 3.1)

Analysis date: 2026-12-17. Ghidra 12.2. Project files were created outside the repository in `C:\Users\Lemis\AppData\Local\Temp\opencode\ghidra_d3d7` and `...\ghidra_game`. No game binary was modified or launched.

## Inputs

| Item | Value |
|---|---|
| Renderer DLL | `E:\SteamLibrary\steamapps\common\Soulbringer\data\Stealth\Render\D3d7Lib.dll` |
| Size / SHA-256 | 151,552 bytes / `a76cdfb79a4a238d117ab599f8b6834e187b19617986192ee660de2b4a87152b` |
| Root copy | `E:\SteamLibrary\steamapps\common\Soulbringer\D3d7Lib.dll`, same size and SHA-256 |
| Preferred image base | `0x10000000` (all VAs below use this base) |
| Timestamp | PE `0x38f5ce85` (2000-04-13); embedded date `Apr 13 2000`, time `14:40:20` |
| Self-description | `Stealth II: Type: Direct3D 7 Render Dll(C) Copyright Infogrames Interactive Ltd 1999. Version:0.9(Beta), Build:0 ` |
| Game EXE checked | `SoulbringeVCnoeax.exe`, 3,293,184 bytes, SHA-256 prefix `4816ee96b7077b5f` (matches the GOG/Steam 2000-04-20 build in the reference notes), image base `0x400000` |
| Launcher checked only by strings | `Soulbringer.exe` contains `Detect`, `SelectDevice`, `OpenMode`, `Initialise`, `GetDllDescription`, `D3d7Lib.dll` |

## Method and helper scripts

Ghidra scripts added under `ghidra/scripts/` (all allowed `renderer_*` names):

- `renderer_Dump.java` — exports, direct calls, string/global references, decompilation of all 76 exports and their direct helpers.
- `renderer_Pick.java` — targeted decompilation of helper functions by VA and function list.
- `renderer_GameScan.java` — reference scans and disassembly windows in the game EXE.
- `renderer_GameCalls.java` — tracked `[0x35767d4]` loads and following indirect calls in the game EXE.
- `renderer_GameVtbl.java` — all indirect call displacements inside functions that reference the renderer object global, used to check for missed call sites.
- Temp generator `gen_renderer_tsv.py` (outside repository) produced `ghidra/notes/renderer-exports.tsv` from the export table plus verified per-export findings.

Additional cross-checks used Capstone 5.0.7 and pefile from Python for raw call-pattern scans, constant/table dumps, and disassembly of specific instructions. The raw scan found `DestroyAllTextures` at EXE `0x5c402a`, which is outside the automatically defined Ghidra function bodies.

## Export table

- Export count: **76**, ordinal base **1**, ordinals **1..76**, one name per ordinal. Confirmed by PE export directory at RVA `0x1d110` and by Ghidra.
- `AddTri` is at `0x10004a50`, matching the reference address. All reference VAs checked this way match.
- All exports end in plain `ret` (no `ret n`); callers clean stack slots. Calling convention is **cdecl** for all 76 exports.
- `SetGlobalPalette` and `SetMaterial` both resolve to VA `0x10004210` (`xor eax,eax; ret`), a no-op. MSVC linker identical-code folding merged the two functions. Both return 0 and ignore arguments.

### Loader and renderer object table

The game loads the DLL through `FUN_00694d50` in the EXE (`0x694d50`). The loader calls `GetProcAddress` for all 76 names and stores each address at `[renderer + offset]`. The table covers **all 76 exports**, at offsets `0x14` through `0x140` inclusive, in export ordinal order. Therefore the reference statement that 9 exports lack offset rows is wrong for the object table:

- `0x120` `DirectIndexedCommitPrim`
- `0x124` `GetDllDescription`
- `0x128` `DumpScene`
- `0x12c` `RenderTest`
- `0x130` `RenderLogo`
- `0x134` `ViewTexture`
- `0x138` `OsSetWindowHandle`
- `0x13c` `OsTaskSwitch`
- `0x140` `StealthExtension`

Renderer object pointer global in the EXE: `[0x35767d4]`. The object layout is a flat table of function pointers; there is no vtable header in the table layout (`+0x14` is the first entry).

### Game usage summary (static scan of `SoulbringeVCnoeax.exe`)

Static call sites found through `[0x35767d4] + offset`:

- Lifecycle/setup: `OpenMode` `0x20`, `Initialise` `0x18`, `CloseMode` `0x24`, `OsSetWindowHandle` `0x138`, `OsTaskSwitch` `0x13c`, `GetDllDescription` `0x124`, `StealthExtension` `0x140`.
- Frame and flush: `StartScene` `0x2c`, `StartFrame` `0x30`, `EndFrame` `0x34`, `EndScene` `0x38`, `FlipScene` `0x3c` (guarded), `RenderAllBuffers` `0x48`, `DumpScene` `0x128` (debug-guarded).
- Textures: `BeginTextureCreation` `0x54`, `CreateTexture` `0x58`, `EndTextureCreation` `0x5c`, `OverWriteTexture` `0x60`, `DestroyAllTextures` `0x64` (raw scan at `0x5c402a`).
- State: `RenderStateSet` `0x78`, `RenderStateValidate` `0x7c`, `SetGlobalPalette` `0x68`.
- Immediate primitives: `AddLine` `0xb8`, `CommitLine` `0xd8`, `AddTri` `0xbc`, `CommitTri` `0xdc`, `AddTriStrip` `0xc0`, `CommitTriStrip` `0xe0`.
- Order table: `AddTriToOrderTable` `0xcc`, `CommitTriToOrderTable` `0xec` (2 sites each).
- Legacy/conditional: `RenderLogo` `0x130` (4 sites guarded by `[0x35767d8]!=0 && [0x35767dc]!=0`).
- Not called by the game EXE in static scan: `Detect` `0x14` and `SelectDevice` `0x1c` (launcher-side strings exist), `SetBufferClear` `0x28`, `BufferLock`/`BufferUnLock` `0x40`/`0x44`, `GetStatusData` `0x4c`, `SetRenderTarget` `0x50`, `SetUpFog`/`SetFog` `0x6c`/`0x70`, `RenderStateSetStage` `0x74`, transforms `0x80`/`0x84`/`0x88`, all light exports `0x8c`-`0xac`, `SetMaterial` `0xb0`, `AddDot` `0xb4`, other order-table add/commit pairs `0xc4`/`0xc8`/`0xd0`/`0xd4`/`0xe4`/`0xe8`/`0xf0`, `AddPrim`/`CommitPrim` `0xf4`/`0xf8`, indexed/vertex/index buffer/direct primitives `0xfc`-`0x11c`, `RenderTest` `0x12c`, `ViewTexture` `0x134`.

`FlipScene` nuance: there are 17 static call sites, each of the form `if ([0x35767dc] != 0) FlipScene(0)` placed after `EndScene` in screen loops. `[0x35767dc]` is set to 1 only on one setup branch in `FUN_00597110` (around `0x597db0`) and changes legacy resource choices (`[0x35767dc]` also disables the D3D7 surface format selection in `FUN_006788a0`, forcing format code 1 and flags 0). In ordinary DX7 sessions the flag can be 0, so the reference observation of zero FlipScene calls in captures is consistent, but the code path exists and is not dead in the EXE.

## Verified renderer internals

### Globals (DLL preferred base `0x10000000`)

| Global | Meaning |
|---|---|
| `0x10078658` | InFrame flag (set by StartFrame, cleared by EndFrame) |
| `0x10078698` | InScene flag (set by StartScene, cleared by EndScene) |
| `0x10078654` | Device BeginScene/Clear done flag |
| `0x1007865c` | Primitive/triangle statistic counter |
| `0x10078690` | Active bucket count |
| `0x10078688` / `0x1007868c` | Active bucket list / active bucket flag array |
| `0x100786c0` | Bucket state array base (stride `0x950`, bucket id at `+0x94c`) |
| `0x100786c8` | Applied render-state object (created in OpenMode, size `0x154`) |
| `0x100786cc` | Texture cache object (allocated `0x2380` bytes) |
| `0x100786bc` | Order-table object (allocated `0x4004c` bytes) |
| `0x1007869c` | Light manager (allocated `0x14` bytes) |
| `0x100786b8` | Transform manager (allocated `0x20` bytes) |
| `0x100786a0` / `0x100786a4` / `0x100786a8` | Index-buffer manager / vertex-buffer manager / index buffer pool |
| `0x100786d4` | Timing diagnostics object |
| `0x10078630` | HWND stored by OsSetWindowHandle |
| `0x10078680`.. | General globals, see decompilation dump if needed |
| `0x10021fc8` | Active `IDirect3DDevice7*` |
| `0x10022004` | `IDirect3D7*` used for `CreateVertexBuffer` (`vtable+0x14`) |
| `0x10022044` | DirectDraw/D3D wrapper object used by present path |
| `0x10022048`, `0x100785e4` | Adapter/device capability and format-table object |
| `0x10022050`, `0x1001e044` | Clear flags/color storage (SetBufferClear); default 0 |
| `0x100786c4` | Two-pass helper flag derived from texture stage state bits |

### Initialise and buffers

`Initialise(desc)` reads only these fields of the game's 0x30-byte struct:

- `desc[0]`: order-table z-bucket count (game passes `0x10000`)
- `desc[1]`: order-table entry count (game passes `[0x6b86dc]`)
- `desc[2]`: bucket count (**game passes 5**; the array holds bucket 0..4; each is `0x950` bytes)
- `desc[10]` (offset `0x28`): vertex buffer capacity in vertices (game passes `0x7d0` = 2000; if 0 defaults to `0x5dc` = 1500)

Other struct fields passed by the game (`desc[3]`=1, `desc[4]`=2000 at +0x10, `desc[5]`=3*[0x6b86dc], `desc[7]`=1500 at +0x1c, `desc[9]`=1) are not read by the DX7 DLL. The index buffer manager size is fixed at `0x5dc` (1500 entries).

When a buffer lacks room, `FUN_1000b6d0` first reuses a chain buffer that fits, then (if bucket state byte `+1` is set, engine state ID 3) flushes a buffer via `FUN_1000a5a0`, otherwise allocates a new buffer via `FUN_100078b0` clamped to at least the configured capacity. Immediate draws stay deferred until `RenderAllBuffers` or `EndFrame`.

### State blocks and RenderStateSet

Each bucket state is `0x950` bytes. Relevant fields:

- `+0x00`: dirty/initialized flag; `+0x01`: buffer reuse/flush flag (state ID 3)
- `+0x02`: number of texture stages (state ID 0x19, game sets 1)
- `+0x03`: active light slot cache or similar
- `+0x24`: render state bitfield (source/dest blend, alpha test, alpha ref, alpha func, specular, dither, Z write, Z func, cull)
- `+0x28`: secondary state bitfield (stencil enable/pass/zfail/fail/func, fill mode, etc.)
- `+0x2c`, `+0x30`, `+0x34`: stencil ref/mask/write mask
- `+0x38`: shade mode bit (state ID 0x1c/0x1d)
- `+0x3c + stage*4`, `+0x5c + stage*4`, up to `+0x11c + stage*4`: 8 per-stage dwords (`+0x3c` color args/op, `+0x5c` addresses/filters/lod/anisotropy, `+0x7c`..`+0x11c` bump matrix/scale/offset)

`RenderStateSet(bucket, stateId, value)` (`0x100042a0` -> `FUN_1000d250`):

- Stores directly into the bucket state block; does not call D3D immediately.
- If `stateId > 99`, calls `FUN_1000cea0(bucket, stage=0, stateId, value)` (stage state path).
- State IDs verified from `FUN_1000d250` switch:
  - `1`: reset seed (`value 0` -> `FUN_1000cda0`, `value 1` -> `FUN_1000ce20`, `value 2` -> nop)
  - `3`: bucket byte `+1` flush/reuse flag
  - `4`: source blend selector bits 23-26 -> applied as `D3DRS_SRCBLEND` (0x13) via table `0x100203f4`
  - `5`: dest blend selector bits 19-22 -> `D3DRS_DESTBLEND` (0x14)
  - `6`: alpha test enable bit 18 -> `D3DRS_ALPHATESTENABLE` (0xf)
  - `7`: alpha ref bits 10-17 -> `D3DRS_ALPHAREF` (0x18)
  - `8`: alpha blend enable bit 9 -> `D3DRS_ALPHABLENDENABLE` (0x1b)
  - `9`: specular enable bit 8 -> `D3DRS_SPECULARENABLE` (0x1d)
  - `0xa`: bit 17 (overlaps alpha ref field; no separate consumer found; likely obsolete)
  - `0xb`: Z write enable bit 6 -> `D3DRS_ZWRITEENABLE` (0xe)
  - `0xc`: Z func bits 2-5 -> `D3DRS_ZFUNC` (0x17), table `0x100204d0`
  - `0xd`: cull mode bits 0-1 -> `D3DRS_CULLMODE` (0x16), table `0x100204c4`
  - `0xe`: bit 27 -> stored, no consumer in `FUN_1000c5a0` (likely ZENABLE in an older state layout; dead bit in this build)
  - `0xf`: stencil enable bit 19 (+0x28) -> `D3DRS_STENCILENABLE` (0x34)
  - `0x10`: stencil fail bits 15-18 -> `D3DRS_STENCILFAIL` (0x35)
  - `0x11`: stencil zfail bits 11-14 -> `D3DRS_STENCILZFAIL` (0x36)
  - `0x12`: stencil pass bits 7-10 -> `D3DRS_STENCILPASS` (0x37)
  - `0x13`: stencil func bits 3-6 -> `D3DRS_STENCILFUNC` (0x38)
  - `0x14` / `0x15` / `0x16`: stencil ref/mask/write mask (+0x2c/+0x30/+0x34 -> states 0x39/0x3a/0x3b)
  - `0x17`: bit 2 (+0x28); no consumer found in `FUN_1000c5a0`
  - `0x18`: fill mode bits 0-1 (+0x28) -> `D3DRS_FILLMODE` (8), table `0x10020518`
  - `0x19`: stage count byte `+2`
  - `0x1a`: alpha func bits 28-30 -> `D3DRS_ALPHAFUNC` (0x19), table `0x100204d0`
  - `0x1b`: bit 20 (+0x28); no consumer found
  - `0x1c`: shade mode bit 0 (+0x38) -> `D3DRS_SHADEMODE` (9), table `0x10020524`
  - `0x1d`: bit 1 (+0x38); no consumer found

`RenderStateSetStage(bucket, stage, stateId, value)` (`FUN_1000cea0`, also called for `RenderStateSet` with >99 on stage 0):

- `100` (0x64) color arg1 bits 25-28 -> TSS 2 `COLORARG1`
- `101` (0x65) color op bits 20-24 -> TSS 1 `COLOROP`
- `102` (0x66) color arg2 bits 16-19 -> TSS 3 `COLORARG2`
- `103` (0x67) alpha arg1 bits 12-15 -> TSS 5 `ALPHAARG1`
- `104` (0x68) alpha op bits 7-11 -> TSS 4 `ALPHAOP`
- `105` (0x69) alpha arg2 bits 3-6 -> TSS 6 `ALPHAARG2`
- `106` (0x6a) bit 2 -> TSS 0x0d `ADDRESSU`
- `107` (0x6b) bit 1 -> TSS 0x0e `ADDRESSV`
- `109` (0x6d) bits 29-30 -> `D3DRS_WRAP0..7` for stage (0x80+stage)
- `110` (0x6e) bits 13-15 -> TSS 0x11 `MINFILTER`
- `111` (0x6f) bits 10-12 -> TSS 0x10 `MAGFILTER`
- `112` (0x70) bits 7-9 -> TSS 0x12 `MIPFILTER`
- `114` (0x72) bits 3-6 -> TSS 0x13 `MIPMAPLODBIAS` (float(value - 7.0))
- `115` (0x73) bits 0-2 -> TSS 0x15 `MAXANISOTROPY`
- `116..121` (0x74..0x79) -> TSS 7,8,9,10,0x16,0x17 (bump matrix 00/01/10/11, luminance scale/offset)
- IDs 108 and 113 have no case (would assert).

`FUN_1000c5a0` (state apply) diffs the currently applied state object against a bucket state block and emits only changed `IDirect3DDevice7::SetRenderState` and `IDirect3DDevice7::SetTextureStageState` calls, then always sets `D3DRS_TEXTUREPERSPECTIVE` (4) to 1.

Default state confirmed from `FUN_1000be60`: `SRCBLEND=SRCALPHA(5)`, `DESTBLEND=INVSRCALPHA(6)`, `ALPHATESTENABLE=1`, `ALPHAREF=0`, `ALPHAFUNC=GREATER(5)`, `ALPHABLENDENABLE=1`, `SPECULARENABLE=0`, `DITHERENABLE=1`, `ZWRITEENABLE=1`, `ZENABLE=1`, `ZFUNC=LESSEQUAL(4)`, `CULLMODE=NONE(1)`, stencil disabled/defaults, fill solid, shade mode 3 (Gouraud).

Default stage state seed (`0x06313188`): `COLOROP=MODULATE(4)`, `COLORARG1=TEXTURE(2)`, `COLORARG2=DIFFUSE(0)`, `ALPHAOP=MODULATE(4)`, `ALPHAARG1=TEXTURE(2)`, `ALPHAARG2=DIFFUSE(0)`, `MINFILTER`/`MAGFILTER` = LINEAR (2), `MIPFILTER=NONE` (1).

Game setup in `FUN_00597110` (around `0x5975b0`-`0x597d30`) confirms:

- `RenderStateSet` initializes buckets **0, 1, 2, 3, 4**.
- Buckets 0, 2, 3, 4 call state ID 1 with value 0 (`FUN_1000cda0` seed: SRCALPHA/INVSRCALPHA); bucket 1 uses value 1 (`FUN_1000ce20` seed: ONE/ONE).
- Buckets 0 and 3 set engine state IDs `0x6e` and `0x6f` to 1 (MINFILTER/MAGFILTER = POINT via table index 1), so bucket 0 art and bucket 3 text are point-sampled; buckets 1, 2, 4 keep default LINEAR. This matches the reference's bucket 0 point / bucket 2 bilinear measurement.
- Buckets 1 and 4 set state ID `0xb` (ZWRITEENABLE) to 0; buckets 0/3 set ID 7 (ALPHAREF) to 0; all buckets set addresses (`0x6a`/`0x6b`) to 0 (clamp) and stage count (`0x19`) to 1.
- A dead conditional call `RenderStateSet(bucket, 0xffffffff, 0)` exists because the preceding `RenderStateSet` always returns 0.

### Frame lifecycle

- `StartScene`: QPC timestamp, reset timing accumulation, `InScene=1`. No `BeginScene`.
- `StartFrame`: asserts `InScene==1` and `InFrame==0`, sets `InFrame=1`. No D3D call.
- First deferred draw or direct draw calls `FUN_10003a20`: if `DAT_1001e044 != 0` calls `IDirect3DDevice7::Clear(0, 0, flags, color, ~1.0f, 0)`; calls `IDirect3DDevice7::BeginScene` (`vtable+0x14`) if not begun; sets `DAT_10078654=1`.
- `RenderAllBuffers`: sets timer slot, loops active buckets in order stored in active list (first-use order per pass), applies bucket state, binds stage textures, applies light state, draws all lock chains (non-indexed via `DrawPrimitiveVB` `+0x7c`; indexed via `DrawIndexedPrimitiveVB` `+0x80`; legacy helper paths use `DrawPrimitive` `+0x64` / `DrawIndexedPrimitive` `+0x68`), then flushes the order table via `FUN_10009550` (same state/texture bind; `DrawPrimitive(primType, 0x1C4, vertices, count, 0)`), clears active flags/lists, resets order-table pointers.
- `EndFrame`: asserts scene+frame flags, clears `InFrame`, runs the same active-bucket + order-table flush loop, timestamps, increments frame counter. No `EndScene` call and no present.
- `EndScene`: asserts `InScene`; calls `IDirect3DDevice7::EndScene` (`vtable+0x18`); if `DAT_1007866c == 0` presents via `FUN_10001a20(-2)`; resets timers/state, sets `InScene=0`. `DAT_1007866c` is set in OpenMode from descriptor `+0x18` bit 0x10 (suppress internal present).
- `FlipScene(mode)`: calls `FUN_10001a20(DAT_10022044, mode)` and timestamps. In `FUN_10001a20`, windowed path (`this+4==0`) blits to window with `IDirectDrawSurface7::Blt` (`+0x14`) flags `0x1000200` (fallback `0x1000000`); fullscreen path calls `IDirectDrawSurface7::Flip` (`+0x2c`) with flags: `mode==1` -> 1 (`DDFLIP_WAIT`) or 0x11 (`WAIT|STEREO`) based on `this+8`; other `mode` -> 9 (`WAIT|NOVSYNC`) or 0x19 (`WAIT|STEREO|NOVSYNC`). Reference claim of only WAIT/NOVSYNC missed the STEREO bit selection.

### Vertex layout and FVF selection

`FUN_10008dd0` maps `flags & 0x3f` through table at `0x1001f808` (valid entries only):

| flags&0x3f | FVF | Meaning |
|---|---|---|
| 8..15 | `0xC4 + (v-8)*0x100` | `XYZRHW|DIFFUSE|SPECULAR` plus `v-8` texcoord sets |
| 40..47 | `0xC2 + (v-40)*0x100` | `XYZ|DIFFUSE|SPECULAR` plus texcoords |
| 48..55 | `0x12 + (v-48)*0x100` | `XYZ|NORMAL|DIFFUSE` plus texcoords |
| 56..63 | `0xD2 + (v-56)*0x100` | `XYZ|NORMAL|DIFFUSE|SPECULAR` plus texcoords |

All other flag values assert. `AddDot/AddLine/AddTri/AddTriStrip/AddPrim` pass flags `0x49` -> index 9 -> FVF `0x1C4` = `XYZRHW(4)|DIFFUSE(0x40)|SPECULAR(0x80)|TEX1(0x100)`, 32 bytes per vertex (x,y,z,rhw floats; diffuse DWORD; specular DWORD; u,v floats). `flags & 0x20` selects transformed/lighted variant slots and copies `DAT_100786b8` matrices into the lock; `flags & 0x10` selects a light slot; `flags & 0x40` adds `D3DVBCAPS_WRITEONLY` (0x10000) to the vertex buffer caps.

The DLL does not inspect or modify vertex x/y/z/rhw or colour fields. The game computes projection on the CPU. `rhw` bands and `screenH - y` are game-side/exe behavior, not DLL logic. The reference's "vertex colours multiplied by about 2x" is **not** found in the DLL (default texture stage is plain MODULATE texture × diffuse); the measurement likely comes from game-authored values or a wrapper/driver path and needs capture verification.

### Order-table path

Order table object (`0x100786bc`, `0x4004c` bytes): z-bucket head array (size from `Initialise` desc[0], game `0x10000`), record array (`0x24` bytes entries), commit stack (`0xc` bytes entries), and a vertex pool. `Add*ToOrderTable(bucket, material, count, int* outZSlot, int mode)`:

- Appends records with type constant: Dot `0`, Line `0x100`, Tri `0x200`, TriStrip `0x300`; stores bucket, material+1 (0 means no texture), vertex pool offset, z-slot pointer.
- Allocates vertex pool space and returns the vertex pointer; `*outZSlot` receives a pointer to the z float slot (caller writes depth there before commit).
- `mode` 0 (loop count records) vs 1 (single entry) controls batch layout.

`Commit*ToOrderTable(bucket, material, count)` pops the top commit record, checks material marker (+1) and count, computes `sortIndex = (orderTableZSlots - 1) * zFloat` (reads float z via the stored pointer), asserts for z<0 or out-of-range, and prepends the entry to that z bucket's linked list. At flush, `FUN_10009550` iterates z buckets from `0` up to highest used and draws each entry with `DrawPrimitive` + FVF `0x1C4`.

### Texture pipeline

Texture cache object at `DAT_100786cc` (allocated `0x2380` bytes):

- 256 material slot records at `+0x1b54 + 4*slot` (`0x6c` bytes each)
- 256 video/cache entries at `+0x1f54 + 4*cacheIndex` (`0x50` bytes each; `+0x3c` = IDirectDrawSurface7 texture, `+0x48` = owning slot or -1, `+0x4c` = LRU stamp)
- 256 cache-manager records at `+0x1750 + 4*i` (`0x14c` bytes each), count at `+0x1b50`
- Decoder/encoder tables at `+0x102c` / `+0x10ac`; counts and stats around `+0x2354`..`+0x237c`

CreateTexture descriptor verified from game call site `0x6788a0` and `FUN_1000e930`:

| desc offset | Meaning | Game value |
|---|---|---|
| `+0x00` | unused/format helper? stored into record+0x14 | 0 |
| `+0x04` | source width | 0x100 |
| `+0x08` | source height | 0x100 |
| `+0x0C` | source format code | 1 (8-bit palette indices) |
| `+0x10` | surface format code | chosen 4 (A1R5G5B5) if device cap, else 0x80 (A8R8G8B8) or 2 (A4R4G4B4); legacy `[0x35767dc]!=0` forces 1 |
| `+0x14` | flags: bit0 -> DDSCAPS2_HINTDYNAMIC, bit1 -> DDSCAPS2_OPAQUE, bit0x40 -> force DXT1 pixel format if device format 0x10000 exists | 0x40 for font slots 0x4E..0x51, 0 for others; 0x41/0x42 for special limited slots |
| `+0x18` | byte/decoder field | 1 |
| `+0x1C` | decoder field | 0 |
| `+0x20` | mip count source (record+0x34; if zero and flags+0x30 bit0x10, becomes 1) | 0 |
| `+0x24` | copied to record+0x38 -> DDSURFACEDESC2.dwTextureStage | 0 |
| `+0x28` | copied to record+0x3c | 1 |
| `+0x2C` | copied to record+0x40 | 2 |
| `+0x30` | size flags: bit0x10 force 1 mip level if no mip count; bit0x20 double clamped result; bit0x80 clamp sizes >=512 to 256 | 0x10 |
| `+0x34` | palette pointer (decoder field) | 0x1ffdbcc |
| `+0x38` | float intensity added to 1.0 (record+0x4c becomes 1.0 or 2.0) | 0 or 1.0 |

Slot record layout (0x6c bytes): `+0x00` width, `+0x04` height, `+0x08` surface size, `+0x0C` source bytes per pixel (table at `0x1002060c`), `+0x10` DDSCAPS2 bits, `+0x14..+0x4c` copy of descriptor, `+0x20` source format code, `+0x24` requested surface format code, `+0x28` flags, `+0x2c` byte field, `+0x34` mip count, `+0x38` texture stage, `+0x48` palette pointer, `+0x4c` intensity, `+0x50` selected device pixel format entry, `+0x54` system-memory surface, `+0x60` video cache index (initially -1), `+0x68` flag set when allocated.

Format code bit-index helper `FUN_1000f7d0` returns (highest set bit index + 1): `0x1`->1, `0x2`->2, `0x4`->3, `0x8`->4, `0x10`->5, `0x20`->6, `0x40`->7, `0x80`->8, `0x200`->10, `0x400`->11, etc. Bytes-per-pixel table at `0x1002060c` for indices 0..21: `[0,1,2,2,2,2,3,4,4,1,1,2,1,2,2,3,2,0,0,0,0,0]` (0 for DXT/unsupported indices 17-21).

Size helper `FUN_1000f800(w,h,flags)` computes `p = 1 << floor(log2(min(w,h)))`; if `p >= 512` and bit1 (from desc bit0x80) set, `p = 256`; if `p == w == h` return `w`; else return `p << (flags & 1)` (bit0 = desc bit0x20). Thus power-of-two squares are returned unchanged unless the clamp applies.

`EndTextureCreation` creates surfaces per slot with `IDirectDraw7::CreateSurface` using DDSURFACEDESC2 (size 0x7c): flags `0x101007` (or `0x121007` when mip count nonzero), caps `0x5000` (`DDSCAPS_TEXTURE|DDSCAPS_VIDEOMEMORY`) or `0x405008` with mipmaps (`TEXTURE|VIDEOMEMORY|MIPMAP|COMPLEX`), pixel format from device format list, and a `DDSCAPS_NONLOCALVIDMEM` (0x20000000) retry on failure (actual constant verified at `0x1000e712`). If record flags bit0x40 is set and device format `0x10000` (DXT1) exists, the pixel format is replaced with the DXT1 `DDPIXELFORMAT` before `CreateSurface`.

This corrects two reference points:

1. All slots are not inherently A1R5G5B5. The game selects surface format code 4 when the device capability bit allows, else 0x80 or 0x2. The DX7 DLL passes that requested format to device format lookup; the observed all-A1R5G5B5 result is the game/device combination, not hardcoded DLL behavior.
2. Descriptor flag bit 0x40 means "force DXT1 pixel format if available", not merely "font page". Font pages (slots 0x4E..0x51) carry this flag, so a device exposing DXT1 would receive DXT1 font surfaces; on the reference machine/wrapper format 0x10000 was apparently unavailable and they stayed A1R5G5B5. This is a clear difference to verify on the target runtime.

`OverWriteTexture(slot, arg2≈0, pixels)` (`FUN_1000f380`): validates slot record, optionally resizes source pixels to surface size via `FUN_1000f880`, locks the system surface (`IDirectDrawSurface7::Lock` `+0x64`), runs decoder/encoder pixel conversion (`FUN_1000f9d0` using tables at TextureCache `+0x102c`/`+0x10ac`), unlocks (`+0x80`), and if the slot has a video cache index calls `FUN_1000e7f0`, which calls `IDirect3DDevice7::Load(vtable+0xac, texture, 0, systemSurface, 0, 0)`. Writing the system surface without that `Load` does not refresh the GPU texture. The A8R8G8B8-source alpha/colour behavior in the reference is consistent with decoder paths present in the tables but individual converter pixel math was not exhaustively re-derived here.

`ViewTexture` and order-table flush bind textures through `FUN_1000bcf0`/`FUN_1000d700` using `IDirect3DDevice7::SetTexture(stage, texture)` (`+0x8c`), selecting a video cache entry through `FUN_1000dff0` (LRU/sequential/random mode from slot field; `Load` on miss).

### Misc implementation notes

- `StealthExtension(1)` builds a gamma object from `IDirectDrawGammaControl::GetGammaRamp` (`+0xc`) on the device wrapper's `+0x44` interface, returning a heap object (stored by the game in `[0x2090cd0]`); selectors 2 and 4 set `DAT_10078674`/`DAT_10078678` which select alternative state-save/draw paths in `FUN_1000a150`/`FUN_10009f00`.
- `OsTaskSwitch(0/1)` restores/reloads textures and resets device state; used by the game at window task changes.
- Stub exports call `FUN_100134c0`, which closes the mode, appends the reason to `STAssert.Txt`, formats a message, and raises a break/assert. Stubs: `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget`, `DumpScene`, `RenderLogo`.
- `RenderStateValidate` returns `ValidateDevice() != 0` (nonzero = failure). The game uses this at setup (calling `StealthExtension(2)` on failure) and shutdown.
- Non-export helpers named in this note (preferred-base VAs): `FUN_1000b6d0` buffer allocator/locker, `FUN_1000c5a0` state apply, `FUN_1000a150` non-indexed VB draw, `FUN_1000ade0` indexed VB draw, `FUN_10009550` order-table flush, `FUN_1000a5a0` immediate buffer flush, `FUN_1000f800` size helper, `FUN_1000f7d0` format bit index, `FUN_1000f880` resize, `FUN_1000f9d0` pixel conversion, `FUN_1000e7f0` Load/refresh, `FUN_1000dff0` cache choose, `FUN_1000e300` surface create, `FUN_1000eeb0` EndTextureCreation, `FUN_10001a20` present/blit, `FUN_10003a20` lazy Clear+BeginScene, `FUN_100134c0` assert.

## Open questions / hypotheses

1. **Vertex colour 2x scaling**: not present in the DLL code. It may be game-authored data or a wrapper/driver effect. Confirm by capturing raw vertex DWORDs and comparing GPU output.
2. **DXT1 override (desc flags bit 0x40)**: device-dependent. Need to check what format 0x10000 reporting our target DirectDraw wrapper exposes and whether font pages become DXT1 there. Reference observed A1R5G5B5 surfaces; our static code shows the DXT1 path is real when format 0x10000 exists.
3. **`[0x35767dc]` meaning**: controls legacy surface format code 1, disables DXT1/font flag 0x40, disables RenderLogo and flips, and enables 17 `FlipScene(0)` call sites. Its exact user-facing setting (old 8-bit/DX6-style mode vs fullscreen fallback) was not identified; trace where `[0x34fa138]`/`[0x34fa134]` come from to settle it. Normal logged DX7 sessions appear to run with flag 0.
4. **Blend reset seed for bucket 1**: `RenderStateSet(1, 1, 1)` selects `FUN_1000ce20` which sets SRCBLEND and DESTBLEND selectors both to table index 1 (D3DBLEND_ONE / ONE = additive). Whether bucket 1 is a world/additive pass or this seed is only a base later overridden per material needs capture confirmation.
5. **D3D resource ownership details**: exact index buffer hardware creation path (whether `IDirect3DIndexBuffer7` is ever created or indexed draws pass host index arrays) was not fully traced; indexed exports are unused by the game EXE.
6. **DirectCommitPrim / DirectIndexedCommitPrim parameter roles**: Ghidra's decompilation of these two unused exports is ambiguous on several argument positions (marked partially inferred in TSV).
7. **Light API exact slot/light ID parameter semantics**: light exports are unused by the game EXE; Ghidra listed extra parameters for several setters that assembly shows are not all read. TSV records the assembly-observed used arguments and flags uncertainty.
8. **Per-material vs per-bucket state**: the DLL has one `0x950` state block per bucket (5 in game), not per material ID; blend/sampling state is selected by bucket (and TSS per stage). The reference phrase "per-material tables" likely refers to the bucket state seed/tables; verify with replay logs if further per-material state exists in EXE.
9. **Order-table add `mode` parameter**: value 0 vs 1 changes record batching; game calls use mode 0 (from stack writes at both sites) but exact call argument semantics for mode 1 were not exercised.
10. **Detection/launcher**: `Detect`/`SelectDevice` are not called by `SoulbringeVCnoeax.exe`; `Soulbringer.exe` contains those export names, consistent with launcher-side use, but launcher code was not analyzed in this pass.
