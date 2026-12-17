# Renderer API (Phase 3.1 authoritative reference)

Status: verified against the shipped renderer DLL and the game executable for Phase 3.2/3.3 work. This document replaces the Phase 0 skeleton and corrects specific claims from `docs/reference/soulbringer-modern.md`.

Machine-readable companion: `ghidra/notes/renderer-exports.tsv` (all 76 exports with signature summary, D3D7 behavior, engine mapping, notes). Analysis method, helper VAs, and open questions: `ghidra/notes/renderer-dll.md`.

**Labels used below:** **Verified** means read directly from DLL or EXE bytes (Ghidra 12.2 with Capstone/pefile cross-checks). **Exe-verified** means a static caller scan in `SoulbringeVCnoeax.exe` found the call path. **Reference** means inherited from `soulbringer-modern` and re-checked here; disagreements are called out. **Hypothesis/Unknown** marks unproven inference.

## 0. Binaries, exports, and ABI

| Item | Verified value |
|---|---|
| Renderer DLL | `data\Stealth\Render\D3d7Lib.dll`, 151,552 bytes, SHA-256 `a76cdfb79a4a238d117ab599f8b6834e187b19617986192ee660de2b4a87152b` |
| Root duplicate | `D3d7Lib.dll` in the game root has the same size and SHA-256 (byte-identical) |
| Preferred DLL base | `0x10000000`; all DLL VAs in this document use this base |
| Build string | `Stealth II: Type: Direct3D 7 Render Dll(C) Copyright Infogrames Interactive Ltd 1999. Version:0.9(Beta), Build:0 `; embedded `Time:14:40:20`, `Date:Apr 13 2000` |
| Game EXE verified | `SoulbringeVCnoeax.exe`, 3,293,184 bytes, SHA-256 prefix `4816ee96b7077b5f` (matches the reference's GOG/Steam 2000-04-20 build); image base `0x400000` |
| Export count | **76**; ordinal base 1; ordinals **1..76**; one name per ordinal |
| Calling convention | **cdecl** for all 76 exports: every export ends with a plain `ret` and callers clean stack arguments |
| Export directory | PE directory RVA `0x1d110`; ordinal table RVAs `0x1d138`/`0x1d268`/`0x1d398` |
| Game loader | `FUN_00694d50` resolves every export with `GetProcAddress` and writes `[rendererObject + offset]` |
| Renderer object pointer | `[0x35767d4]` in the EXE; a flat table of 76 function pointers |
| Export table offsets | **All 76 exports** have object offsets `0x14` through `0x140` inclusive (stride 4) in ordinal order. The reference's "67 offset rows, 9 exports without offsets" is incorrect for the object table |

Exports missing from the reference offset table have these offsets in the real loader table:

| Offset | Export |
|---|---|
| `0x120` | `DirectIndexedCommitPrim` |
| `0x124` | `GetDllDescription` |
| `0x128` | `DumpScene` |
| `0x12c` | `RenderTest` |
| `0x130` | `RenderLogo` |
| `0x134` | `ViewTexture` |
| `0x138` | `OsSetWindowHandle` |
| `0x13c` | `OsTaskSwitch` |
| `0x140` | `StealthExtension` |

### 0.1 ABI conventions

- All exports are cdecl. Descriptor/array arguments are 32-bit pointers, coordinates/sizes are 32-bit `float`, counts/IDs/handles are 32-bit integers unless noted.
- `AddDot`, `AddLine`, `AddTri`, `AddTriStrip` have three meaningful arguments `(bucket, material, count)`. Game call sites reserve a fourth stack slot (often `0x34fa318` or similar) that the DX7 DLL ignores; the function returns a pointer to writable vertex memory instead. `AddLine` call sites sometimes pass `count = -1` as a sentinel; the DLL then clamps the request to the configured buffer size and `CommitLine` supplies the real vertex count.
- `AddPrim` and `AddIndexedPrim` take explicit primitive type and flags/out pointers; see section 3.
- The first argument of draw calls is the **bucket** (0..4 in this game), the second is the **material/texture slot** (0..255; material 0 is treated as untextured/chain index 0 internally). Order-table records store `material + 1`, so 0 in a record means "no texture".
- `SetGlobalPalette` and `SetMaterial` share VA `0x10004210` (`xor eax,eax; ret`). MSVC identical-code folding merged them; both are argument-ignoring no-ops returning 0.

## 1. Runtime architecture verified in the DLL

### 1.1 Globals and object pointers (DLL base `0x10000000`)

| Address | Meaning |
|---|---|
| `0x10078658` | InFrame flag (StartFrame sets 1, EndFrame clears 0) |
| `0x10078698` | InScene flag (StartScene sets 1, EndScene clears 0) |
| `0x10078654` | Lazy `BeginScene`/`Clear` completed flag |
| `0x10078690` | Active bucket count |
| `0x10078688` / `0x1007868c` | Active bucket order list / active bucket flag array |
| `0x100786c0` | Bucket state base (5 entries of `0x950` bytes; bucket id at `+0x94c`) |
| `0x100786c8` | Applied render-state object (`0x154` bytes, allocated in OpenMode) |
| `0x100786cc` | Texture cache object (`0x2380` bytes) |
| `0x100786bc` | Order-table object (`0x4004c` bytes) |
| `0x1007869c` | Light manager (`0x14` bytes) |
| `0x100786b8` | Transform manager (`0x20` bytes) |
| `0x100786a0` / `0x100786a4` / `0x100786a8` | Index-buffer manager / vertex-buffer manager / index-buffer pool |
| `0x100786d4` | Timing diagnostics object |
| `0x10078630` | HWND stored by `OsSetWindowHandle` |
| `0x10078694` | StealthExtension gamma object pointer |
| `0x10078674` / `0x10078678` | Draw-path flags toggled by `StealthExtension(2)` / `(4)` |
| `0x10021fc8` | Active `IDirect3DDevice7*` |
| `0x10022004` | `IDirect3D7*` used for vertex buffer creation (`vtable+0x14`) |
| `0x10022044` | DirectDraw/device wrapper object used by present (`FUN_10001a20`) |
| `0x100785e4` / `0x10022048` | Device capability/format table object |
| `0x1001e044` / `0x10022050` | Clear flags / clear color (default 0; set by `SetBufferClear`) |
| `0x100786c4` | Two-pass helper flag derived from texture stage state bits |

### 1.2 `Initialise` descriptor and buffer counts

`Initialise(const TdInitDesc* desc)` reads these struct fields only:

| Offset | Meaning | Game value at EXE `0x597602` |
|---|---|---|
| `+0x00` | Order-table z-slot count | `0x10000` |
| `+0x04` | Order-table entry capacity | `[0x6b86dc]` |
| `+0x08` | Bucket count | **5** (buckets 0..4; DLL supports arbitrarily many within memory) |
| `+0x28` | Vertex buffer capacity (vertices per buffer; 0 -> default `0x5dc` = 1500) | **`0x7d0` = 2000** |

The game passes a 0x30-byte struct; fields `+0x0c`=1, `+0x10`=0x7d0, `+0x14`=3*[0x6b86dc], `+0x18`=0, `+0x1c`=0x5dc, `+0x20`=0, `+0x24`=1, `+0x2c`=0 are not read by the DX7 DLL. The index-buffer manager is fixed at `0x5dc` (1500) entries.

Each bucket has a `0x950`-byte state block with per-material chains at `+0x13c + (material+1)*4` (non-indexed) and `+0x140 + material*4` (indexed; equivalent to chain index offset). Per-bucket per-primitive-type lock lists use 7 primitive/slot variants at `+8 + variant*4` (non-indexed) and `+0x78 + variant*4` (indexed). When a buffer lacks room, `FUN_1000b6d0` first reuses a chain buffer that fits; if bucket state byte `+1` is set (engine state ID 3) it can flush a buffer through `FUN_1000a5a0`; otherwise it allocates a new buffer clamped to at least the configured vertex capacity. Draws stay deferred until `RenderAllBuffers` or `EndFrame`.

### 1.3 Per-bucket state blocks and state IDs

`RenderStateSet(bucket, stateId, value)` updates the bucket state block without an immediate D3D call. `RenderStateSetStage(bucket, stage, stateId, value)` updates per-stage state. State is applied lazily by `FUN_1000c5a0` when a flush or `RenderStateValidate` occurs; it diffs against the applied state object and issues only changed `IDirect3DDevice7::SetRenderState` and `SetTextureStageState` calls, then sets `D3DRS_TEXTUREPERSPECTIVE` (4) = 1.

`RenderStateSet` state IDs (verified switch at `FUN_1000d250`):

| ID | Effect / D3D7 state |
|---|---|
| `1` | Reset seed: value 0 -> `FUN_1000cda0` (SRCALPHA / INVSRCALPHA), value 1 -> `FUN_1000ce20` (ONE / ONE), value 2 -> nop |
| `3` | Bucket byte `+1`: buffer reuse/flush flag |
| `4` | Source blend selector bits 23-26 -> `D3DRS_SRCBLEND` (0x13), table `0x100203f4` |
| `5` | Dest blend selector bits 19-22 -> `D3DRS_DESTBLEND` (0x14), table `0x100203f4` |
| `6` | Alpha test enable -> `D3DRS_ALPHATESTENABLE` (0x0f) |
| `7` | Alpha ref bits 10-17 -> `D3DRS_ALPHAREF` (0x18) |
| `8` | Alpha blend enable -> `D3DRS_ALPHABLENDENABLE` (0x1b) |
| `9` | Specular enable -> `D3DRS_SPECULARENABLE` (0x1d) |
| `0x0a` | Bit 17 stored; overlaps alpha-ref field; no separate consumer found (obsolete) |
| `0x0b` | Z write enable bit 6 -> `D3DRS_ZWRITEENABLE` (0x0e) |
| `0x0c` | Z func bits 2-5 -> `D3DRS_ZFUNC` (0x17), table `0x100204d0` |
| `0x0d` | Cull mode bits 0-1 -> `D3DRS_CULLMODE` (0x16), table `0x100204c4` |
| `0x0e` | Bit 27 stored; no consumer found in `FUN_1000c5a0` (dead ZENABLE-style bit) |
| `0x0f` | Stencil enable bit 19 (+0x28) -> `D3DRS_STENCILENABLE` (0x34) |
| `0x10` | Stencil fail bits 15-18 -> `D3DRS_STENCILFAIL` (0x35), table `0x100204f0` |
| `0x11` | Stencil zfail bits 11-14 -> `D3DRS_STENCILZFAIL` (0x36) |
| `0x12` | Stencil pass bits 7-10 -> `D3DRS_STENCILPASS` (0x37) |
| `0x13` | Stencil func bits 3-6 -> `D3DRS_STENCILFUNC` (0x38), table `0x100204d0` |
| `0x14` / `0x15` / `0x16` | Stencil ref / mask / write mask -> `D3DRS_STENCILREF` (0x39) / `STENCILMASK` (0x3a) / `STENCILWRITEMASK` (0x3b) |
| `0x17` | Bit 2 (+0x28) stored; no consumer found |
| `0x18` | Fill mode bits 0-1 (+0x28) -> `D3DRS_FILLMODE` (8), table `0x10020518` |
| `0x19` | Texture stage count byte `+2` (game sets 1) |
| `0x1a` | Alpha func bits 28-30 -> `D3DRS_ALPHAFUNC` (0x19), table `0x100204d0` |
| `0x1b` | Bit 20 (+0x28) stored; no consumer found |
| `0x1c` | Shade mode bit 0 (+0x38) -> `D3DRS_SHADEMODE` (9), table `0x10020524` |
| `0x1d` | Bit 1 (+0x38) stored; no consumer found |
| `>99` | Routed to stage state path with stage 0 (`FUN_1000cea0`) |

Stage state IDs (also accepted by `RenderStateSet` for stage 0 when >99, and by `RenderStateSetStage` for stages 0..7):

| ID | Stage field -> `IDirect3DDevice7::SetTextureStageState` |
|---|---|
| `100` | Bits 25-28 -> TSS 2 `COLORARG1` |
| `101` | Bits 20-24 -> TSS 1 `COLOROP` |
| `102` | Bits 16-19 -> TSS 3 `COLORARG2` |
| `103` | Bits 12-15 -> TSS 5 `ALPHAARG1` |
| `104` | Bits 7-11 -> TSS 4 `ALPHAOP` |
| `105` | Bits 3-6 -> TSS 6 `ALPHAARG2` |
| `106` | Bit 2 -> TSS 0x0d `ADDRESSU` |
| `107` | Bit 1 -> TSS 0x0e `ADDRESSV` |
| `109` | Bits 29-30 -> `D3DRS_WRAP0..7` (0x80+stage) |
| `110` | Bits 13-15 -> TSS 0x11 `MINFILTER` |
| `111` | Bits 10-12 -> TSS 0x10 `MAGFILTER` |
| `112` | Bits 7-9 -> TSS 0x12 `MIPFILTER` |
| `114` | Bits 3-6 -> TSS 0x13 `MIPMAPLODBIAS`, float(value - 7.0) |
| `115` | Bits 0-2 -> TSS 0x15 `MAXANISOTROPY` |
| `116..121` | Arrays 2..7 -> TSS 7, 8, 9, 10 (bump matrix 00/01/10/11), 0x16 (bump env scale), 0x17 (bump env offset) |

IDs 108 and 113 have no case and assert if used.

### 1.4 State defaults and game setup

Default applied device state verified from `FUN_1000be60`: `SRCBLEND=SRCALPHA(5)`, `DESTBLEND=INVSRCALPHA(6)`, `ALPHATESTENABLE=1`, `ALPHAREF=0`, `ALPHAFUNC=GREATER(5)`, `ALPHABLENDENABLE=1`, `SPECULARENABLE=0`, `DITHERENABLE=1`, `ZWRITEENABLE=1`, `ZENABLE=1`, `ZFUNC=LESSEQUAL(4)`, `CULLMODE=NONE(1)`, stencil disabled/defaults, `FILLMODE=SOLID`, `SHADEMODE=GOURAUD`.

Default bucket stage state seed (`0x06313188`): `COLOROP=MODULATE`, `COLORARG1=TEXTURE`, `COLORARG2=DIFFUSE`, `ALPHAOP=MODULATE`, `ALPHAARG1=TEXTURE`, `ALPHAARG2=DIFFUSE`, `MINFILTER=LINEAR(2)`, `MAGFILTER=LINEAR(2)`, `MIPFILTER=NONE(1)`, addresses default clamp when game writes 0 via state `0x6a`/`0x6b`.

Game setup `FUN_00597110` (`0x5975b0`-`0x597d30`) initializes all five buckets:

- Bucket reset: buckets 0, 2, 3, 4 call state ID 1 with value 0 (`FUN_1000cda0`, SRCALPHA/INVSRCALPHA); bucket 1 calls value 1 (`FUN_1000ce20`, ONE/ONE additive seed, hypothesis that this is world/additive pass or base later overridden).
- Bucket 0 and bucket 3 set state IDs `0x6e`/`0x6f` = 1 -> `MINFILTER`/`MAGFILTER` map to POINT. Buckets 1, 2, 4 keep default LINEAR (bilinear). This confirms the reference sampling observation at the state level: bucket 0 point, bucket 2 linear.
- Buckets 1 and 4 set state ID `0x0b` = 0 (Z write disabled); buckets 0/3 set ID 7 = 0 (`ALPHAREF=0`); all buckets set stage count `0x19`=1 and address states `0x6a`/`0x6b`=0. Stage op ID `0x65`=4 is set when `[0x1ffdecc] != 0`.

### 1.5 Frame lifecycle and presentation

- `StartScene`: starts/reset timing, sets `InScene=1`. Does not call `BeginScene`.
- `StartFrame`: asserts `InScene==1`, `InFrame==0`; sets `InFrame=1`. No D3D call.
- First draw through `FUN_10003a20`: if clear flags (`0x1001e044`) are nonzero calls `IDirect3DDevice7::Clear(0,0,flags,color,~1.0f,0)`; calls `IDirect3DDevice7::BeginScene` (`vtable+0x14`) once and marks `DAT_10078654=1`.
- `RenderAllBuffers`: runs the active-bucket loop in active-list order (first use in pass): apply bucket state, bind textures for each stage, apply lights, draw each lock chain via `DrawPrimitiveVB` (`+0x7c`) or `DrawIndexedPrimitiveVB` (`+0x80`), or legacy `DrawPrimitive` (`+0x64`) / `DrawIndexedPrimitive` (`+0x68`), then flushes the depth-sorted order table via `FUN_10009550` (`DrawPrimitive(primType, FVF 0x1C4, vertices, count, 0)`). Clears active bucket flags/list and resets order-table pointers.
- `EndFrame`: asserts scene and frame flags, clears `InFrame`, runs the same active-bucket + order-table flush as `RenderAllBuffers`, stamps timing, increments frame counter. It does **not** call `D3D EndScene` or present.
- `EndScene`: asserts `InScene`, calls `IDirect3DDevice7::EndScene` (`vtable+0x18`), and when mode flag `DAT_1007866c == 0` presents through `FUN_10001a20(-2)`. `DAT_1007866c` is set in `OpenMode` from open-descriptor `+0x18` bit `0x10` (suppress internal present). Resets timing, sets `InScene=0`.
- `FlipScene(mode)`: explicit present through `FUN_10001a20(DAT_10022044, mode)`. Windowed path (`this+4==0`) calls `IDirectDrawSurface7::Blt` (`+0x14`) with flags `0x1000200` (fallback `0x1000000`). Fullscreen path calls `IDirectDrawSurface7::Flip` (`+0x2c`) with:
  - `mode == 1`: flags `1` (`DDFLIP_WAIT`), or `0x11` (`WAIT + STEREO`) when wrapper `this+8 != 0`
  - `mode != 1`: flags `9` (`WAIT + NOVSYNC`), or `0x19` (`WAIT + STEREO + NOVSYNC`)
  The reference mentioned WAIT and NOVSYNC only; the STEREO bit `0x10` is also selected.
- **FlipScene usage correction:** the EXE has 17 static `FlipScene(0)` call sites, each guarded by `[0x35767dc] != 0`, placed after `EndScene`. `[0x35767dc]` is set in one mode-setup branch (`0x597db0`) and also changes resource creation (forces surface format code 1 and clears desc flags 0x40). In normal DX7 sessions this flag can be 0, consistent with zero FlipScene calls in the reference captures, but the path exists.
- Lazy `BeginScene` means `StartScene`/`StartFrame` can both map to `Renderer::begin_frame`; `EndFrame` maps to final draw flush, and `EndScene` maps to `end_frame` plus present/capture boundary.

### 1.6 Vertex format and deferred buffer paths

`FUN_10008dd0` maps `flags & 0x3f` through table `0x1001f808` (valid ranges only):

| flags & 0x3f | FVF | Layout |
|---|---|---|
| 8..15 | `0xC4 + (v-8)*0x100` | `XYZRHW(4) + DIFFUSE(0x40) + SPECULAR(0x80)` plus `v-8` texcoord sets |
| 40..47 | `0xC2 + (v-40)*0x100` | `XYZ(2) + DIFFUSE + SPECULAR` plus texcoords |
| 48..55 | `0x12 + (v-48)*0x100` | `XYZ + NORMAL(0x10) + DIFFUSE` plus texcoords |
| 56..63 | `0xD2 + (v-56)*0x100` | `XYZ + NORMAL + DIFFUSE + SPECULAR` plus texcoords |

`AddDot`, `AddLine`, `AddTri`, `AddTriStrip`, `AddPrim` pass flags `0x49` (index 9) -> FVF `0x1C4` = `XYZRHW + DIFFUSE + SPECULAR + TEX1`. Vertex size is 32 bytes: four floats `x,y,z,rhw`, DWORD diffuse, DWORD specular, two floats `u,v`. Other flag bits: `0x20` selects transformed/lighted variants and copies `DAT_100786b8` matrices (world/view/projection) into the lock (applied via `IDirect3DDevice7::SetTransform` `+0x2c` states 1,2,3); `0x10` attaches the current light slot (applied via `SetLight` `+0x48` and `LightEnable` `+0xb0`); `0x40` adds `D3DVBCAPS_WRITEONLY` (`0x10000`).

The DLL never inspects or modifies vertex x/y/z/rhw/color fields. The game transforms/projects on the CPU. The reference's "vertex colours multiplied by about 2x" is **not present in the DLL**; default stage state is plain `MODULATE` (texture × diffuse). Treat the 2x measurement as a game-side/wrapper/driver effect or unverified reference claim until raw vertex captures are compared.

Deferred flow: `Add*` returns pointer `bufferBaseData + startIndex*32` from a locked `IDirect3DVertexBuffer7` (Lock via `vtable+0x0c`; new buffers via `IDirect3D7::CreateVertexBuffer` `+0x14`). The caller fills vertices. `Commit*` adds vertex count to the lock's used counter at `+0x48`, checks capacity against the buffer object's `+0x24`, asserts `"Vertex Buffer OverFlow!"` on overflow, and clears the current lock pointer. Drawing occurs only at `RenderAllBuffers`/`EndFrame` (and order-table flush).

### 1.7 Order-table depth-sorted path

Order table (`0x100786bc`) holds a z-bucket head array (size `desc[0]`, game `0x10000`), `0x24`-byte records, a `0xc`-byte commit stack, and a vertex pool.

- `Add{Dot,Line,Tri,TriStrip}ToOrderTable(bucket, material, count, int* outZSlot, int mode)`: appends records with primitive code Dot `0`, Line `0x100`, Tri `0x200`, TriStrip `0x300`; stores bucket, `material+1`, vertex offset, and z-slot pointer; allocates vertex pool storage and returns the vertex pointer; writes a pointer to the float z slot into `*outZSlot`. `mode` 0 creates per-primitive records; mode 1 creates a single entry. The game uses mode 0 at both observed AddTriToOrderTable sites.
- `Commit{Dot,Line,Tri,TriStrip}ToOrderTable(bucket, material, count)` (3 args): pops the top commit record, validates material marker (`+1`) and count, computes `sortIndex = (zSlots - 1) * (*zSlot)` with `__ftol`, asserts on `z<0`/out-of-range, prepends the entry to that z-bucket list, and copies `material` comparison.
- Flush at `RenderAllBuffers`/`EndFrame`: `FUN_10009550` walks z buckets 0..highest-used, applies state/textures, and issues `IDirect3DDevice7::DrawPrimitive` (`+0x64`) with FVF `0x1C4`, mapping record codes to `D3DPT_POINTLIST(1)`, `LINELIST(2)`, `TRIANGLELIST(4)`, `TRIANGLESTRIP(5)`. Optional two-pass state save/restore occurs when `DAT_100786c4` is set by certain stage-state bits.
- Game usage: only `AddTriToOrderTable`/`CommitTriToOrderTable` are statically called (2 sites each: `0x552d3a`/`0x55327d` and `0x5574e5`/`0x558c82`). Other order-table add/commit exports are implemented but unused by this EXE.

### 1.8 Texture slots, descriptors, formats, and upload

Texture cache object (`0x2380` bytes at `DAT_100786cc`):

- **256** material slot records at `+0x1b54 + 4*slot` (`0x6c` bytes each). The DLL supports slots 0..255; the game creates a dynamic count `[0x6b86d0]` (reference observed about 113 at startup). The number 113 is **not** a DLL constant.
- **256** video/cache entries at `+0x1f54 + 4*cacheIndex` (`0x50` bytes each): `+0x3c` `IDirectDrawSurface7*` texture, `+0x48` owning slot or -1, `+0x4c` LRU/use stamp. Cache-manager records at `+0x1750 + 4*i` (`0x14c` bytes), count `+0x1b50`.
- Decoder function table `+0x102c` (source format index), encoder table `+0x10ac` (surface format index); index helper `FUN_1000f7d0` returns highest-set-bit+1. Bytes-per-source-pixel table at `0x1002060c`: indices 0..21 = `[0,1,2,2,2,2,3,4,4,1,1,2,1,2,2,3,2,0,0,0,0,0]` (0 for indices 17-21 = DXT/unsupported as source).

Descriptor passed to `CreateTexture(slot, desc)` (verified from `FUN_1000e930` and game loop at `0x6788a0`):

| Offset | Meaning | Game startup value |
|---|---|---|
| `+0x00` | Stored in record; not interpreted for sizing | 0 |
| `+0x04` | Source width | 0x100 (256) |
| `+0x08` | Source height | 0x100 (256) |
| `+0x0C` | Source format code | 1 (8-bit palette indices) |
| `+0x10` | Requested surface format code | 4 (A1R5G5B5) if device caps allow, else 0x80 (A8R8G8B8), else 2 (A4R4G4B4); legacy `[0x35767dc]!=0` forces 1 |
| `+0x14` | Flags: bit0 -> `DDSCAPS2_HINTDYNAMIC` (4), bit1 -> `DDSCAPS2_OPAQUE` (0x80), bit6 (0x40) -> force DXT1 pixel format if device supports format 0x10000 | 0x40 for font slots 0x4E..0x51, 0 normally; 0x41/0x42 for limited special slots |
| `+0x18` | Byte passed to source decoder | 1 |
| `+0x1C` | DWORD passed to source decoder | 0 |
| `+0x20` | Mip-level source count (record+0x34; if 0 and +0x30 bit0x10 then becomes 1) | 0 |
| `+0x24` | Copied to record+0x38 -> `DDSURFACEDESC2.dwTextureStage` | 0 |
| `+0x28` | Copied to record+0x3c | 1 |
| `+0x2C` | Copied to record+0x40 | 2 |
| `+0x30` | Size/creation flags: bit0x10 force 1 mip when no mip count; bit0x20 double clamped size; bit0x80 clamp >=512 to 256 | 0x10 |
| `+0x34` | Palette pointer (for 8-bit source decode) | 0x1ffdbcc |
| `+0x38` | Float intensity offset; record+0x4c = value + 1.0f (1.0 or 2.0) | 0 or 1.0 |

Slot record layout (`0x6c` bytes): `+0x00` width, `+0x04` height, `+0x08` surface size, `+0x0c` source bytes/pixel, `+0x10` DDSCAPS2 bits, `+0x14..+0x4c` descriptor copy (`+0x20` source format, `+0x24` surface format, `+0x28` flags, `+0x2c` byte, `+0x34` mip count, `+0x38` texture stage, `+0x48` palette, `+0x4c` intensity), `+0x50` matched device pixel format entry, `+0x54` system-memory surface, `+0x60` video cache index (-1 until created), `+0x68` allocated flag.

Surface size helper `FUN_1000f800(w,h,flags)`: `p = 1 << floor(log2(min(w,h)))`; if `p >= 512` and desc bit0x80 set then `p = 256`; if `p == w == h` return `w`; else return `p << (desc bit0x20 ? 1 : 0)`. Thus non-square sizes become power-of-two squares based on the smaller dimension; power-of-two squares stay unchanged unless the clamp applies.

Format codes are bit flags (source/surface): `0x1` 8-bit palette (source only decoder), `0x2` A4R4G4B4, `0x4` A1R5G5B5, `0x8` X1R5G5B5, `0x10` R5G6B5, `0x20` (3 bytes/pixel), `0x40` X8R8G8B8, `0x80` A8R8G8B8, `0x200` L8, `0x400` A8L8, plus 2-byte/3-byte variants; DXT codes `0x10000`..`0x100000` (indices 17..21) have zero bytes/pixel table entries and no converter registered in the tables used here.

`CreateTexture` only allocates the slot record and computes caps/format match; **no surface is created yet**. `EndTextureCreation` creates the `IDirectDraw7::CreateSurface` surfaces (`DDSURFACEDESC2` size `0x7c`, flags `0x101007` or `0x121007` with mips, caps `0x5000` = `TEXTURE|VIDEOMEMORY` or `0x405008` = `TEXTURE|VIDEOMEMORY|MIPMAP|COMPLEX`, pixel format from device format list). On `CreateSurface` failure it ORs `DDSCAPS_NONLOCALVIDMEM` `0x20000000` into caps and retries (verified immediate at `0x1000e712`). If slot flags bit0x40 is set and device format `0x10000` exists, the pixel format is replaced with the DXT1 `DDPIXELFORMAT` before `CreateSurface`.

**Important corrections to the reference:**

- A1R5G5B5 is **not hardcoded**: the DX7 DLL uses the requested surface format code; the game chooses code 4 when device caps allow, else 0x80/0x2.
- Font-page descriptor flag `0x40` in the DLL means "force DXT1 pixel format if the device exposes format `0x10000`", not just "font page". On the reference machine format `0x10000` was apparently absent, so the 113 slots stayed A1R5G5B5. If our runtime exposes DXT1 in the DX7 format list, font pages would take the DXT1 path. This is a real environment-dependent branch to test.
- `EndTextureCreation` output buffer observed from game: at least `0x128` bytes; first `0x100` bytes are per-slot status flags, then stats/counters; game checks EAX==1 as error/failure path. Low DWORD return is 0 on success, 1 on error (Ghidra typed the function as returning 64-bit because of EDX:EAX, but the game tests EAX).

`OverWriteTexture(slot, arg2, pixels)`: validates/allocates slot record, resizes/matches source via `FUN_1000f880`, locks the system surface (`IDirectDrawSurface7::Lock` `+0x64`), converts pixels via decoder/encoder tables (`FUN_1000f9d0`), unlocks (`+0x80`), then if the slot's video cache index >= 0 calls `FUN_1000e7f0` which calls `IDirect3DDevice7::Load` (`vtable+0xac`) from slot surface to cached texture. Writing the surface without that Load does not reach the screen. `arg2` is observed as 0 at all game sites and appears reserved/unused in the body.

Texture binding at flush: `FUN_1000bcf0`/`FUN_1000d700` select a video cache entry (`FUN_1000dff0`, LRU/sequential/random mode from descriptor `+0x2c` (=2 for game), `Load` on miss) and call `IDirect3DDevice7::SetTexture(stage, texture)` (`+0x8c`).

### 1.9 Stubs, debug paths, and vendor extension

- Assert stubs call `FUN_100134c0`, which invokes `CloseMode`, appends the reason to `STAssert.Txt` in the working directory, formats an assertion message, and raises a break/message path. Stub exports: `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget`, `DumpScene`, `RenderLogo`.
- `DumpScene`: 8 static call sites guarded by debug flags (e.g. `[0x1e48d40]`, `[0x2080888]`); not part of normal rendering.
- `RenderLogo`: 4 static call sites guarded by `[0x35767d8] != 0 && [0x35767dc] != 0`; legacy mode only, normal DX7 path inactive. Still an assert stub if reached.
- `RenderTest`, `ViewTexture`: implemented direct `DrawPrimitive` test/diagnostic draws; neither has a static call site in this game EXE.
- `StealthExtension`: selector 1 returns a gamma-ramp object built from `IDirectDrawGammaControl::GetGammaRamp` (`+0x0c`) on device wrapper `+0x44` (game stores it at `[0x2090cd0]`); selector 2 sets `DAT_10078674=1` (alternative legacy draw state-save paths); selector 4 sets `DAT_10078678=1`; other selectors return 0.
- `RenderStateValidate(bucket, materialArray, unused)`: applies bucket state, binds textures for the stage count, and calls `IDirect3DDevice7::ValidateDevice` (`+0x98`); returns `!= 0` when `ValidateDevice` returns nonzero (failure). Game uses this at setup (calls `StealthExtension(2)` on failure) and shutdown.

## 2. Export inventory and per-export behavior

All 76 exports are cdecl. The tables below cover every export exactly once; the "Engine operation" column is the Phase 3.2 contract mapping (expanded in section 3). Signature parameter names follow verified assembly/decompilation; entries marked `(inferred)` or with explicit uncertainty are noted in the TSV notes.

### 2.1 Mode, device, session, and vendor utilities (10 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `Detect` (31, `0x10002810`, `+0x14`) | `int cdecl Detect(DeviceList* list)`; returns 0 | No D3D device call. Fills caller device records (0xb4 bytes each) from enumerated adapters/modes (DirectDrawEnumerateExA import path) and updates `list->count` | None in game EXE; launcher `Soulbringer.exe` contains `Detect` name | Host adapter/mode enumeration -> `RenderConfig`/backend selection, not a draw op |
| `SelectDevice` (57, `0x10002db0`, `+0x1c`) | `int cdecl SelectDevice(int index, void* adapterRecord, void* modeEntry)`; returns 0 | None; stores selected device/adapter globals used by `OpenMode` | None in game EXE; launcher contains `SelectDevice` name | Host device/mode selection -> `RenderConfig` |
| `Initialise` (43, `0x10002a00`, `+0x18`) | `int cdecl Initialise(const TdInitDesc* desc)`; returns 0 ok, 1 error | No device calls; allocates order table, bucket state blocks (game 5), vertex/index managers (game vertex capacity 2000 from `desc+0x28`; index 1500 fixed), transforms/lights; returns 0/1 | Yes: `0x597602` (FUN_00597110) | Renderer configuration/lifecycle init -> `Renderer::new` + `RenderConfig`; replay adapter allocates buckets/pools |
| `OpenMode` (45, `0x100033a0`, `+0x20`) | `int cdecl OpenMode(const TdOpenDesc* desc)`; returns 0 ok, 1 fail | Creates DirectDraw/D3D7 device (`DirectDrawCreateEx` path), window/display mode via Win32, state object and texture cache; clears buckets; `IDirect3DDevice7::Clear(+0x28)` with stored clear flags/color/z; `SetRenderState(+0x50)` antialias if mode flag; stores descriptor bit for present suppression | Yes: `0x5972d9` | Session/device/mode creation -> `Renderer::new`/`RenderConfig` + windowed setup |
| `CloseMode` (15, `0x100037e0`, `+0x24`) | `int cdecl CloseMode(void)`; returns 0 (1 if no mode open) | Releases D3D device/surfaces, texture cache, render state, buckets, order table, lights, transforms and display objects | Yes: `0x5970dc` (FUN_005970d0) | Session shutdown -> drop `Renderer`, release textures |
| `GetDllDescription` (39, `0x10007080`, `+0x124`) | `int cdecl GetDllDescription(char* out)`; returns 0 | None; formats identity string plus `Time:14:40:20, Date:Apr 13 2000\n` into caller buffer | Yes: `0x597611` | Informational metadata only; no draw effect |
| `OsSetWindowHandle` (46, `0x10007480`, `+0x138`) | `int cdecl OsSetWindowHandle(HWND hwnd)`; returns 0 | None; stores HWND global `0x10078630` used by display/OpenMode | Yes: `0x597274` | Windowed host integration; headless ignores |
| `OsTaskSwitch` (47, `0x10007490`, `+0x13c`) | `int cdecl OsTaskSwitch(int active)`; returns 0 | `active=1`: restores surfaces/display via DirectDraw wrapper; `active=0`: resets device state, re-Loads cached textures via `IDirect3DDevice7::Load(+0xac)`, resets default state, presents (`FUN_10001a20(-2)`) | Yes: 2 sites (`0x58b777`, `0x58b7c1`) | Device-lost/activation recovery: restore textures/state, present; optional on wgpu |
| `StealthExtension` (74, `0x100077e0`, `+0x140`) | `void* cdecl StealthExtension(int selector)`; selector 1 returns gamma object pointer, others 0 | Selector 1: allocates 0xc04-byte gamma object and calls `IDirectDrawGammaControl::GetGammaRamp(+0x0c)`; selector 2/4 set draw-path flags `DAT_10078674`/`DAT_10078678`; other selectors return 0 | Yes: 7 sites (selectors 4, 1, 2); selector 1 result at `[0x2090cd0]` | Vendor extension: optional gamma/display control and legacy draw-mode flags; host-side or no-op |
| `SetBufferClear` (58, `0x10003a00`, `+0x28`) | `int cdecl SetBufferClear(unsigned flags, unsigned color)`; returns 0 | None immediate; stores clear flags at `0x1001e044` and color at `0x10022050`, later used by `IDirect3DDevice7::Clear(+0x28)` in lazy `BeginScene` helper and OpenMode | None in game EXE (defaults stay 0 -> no color clear) | Frame clear configuration -> `Renderer::clear(color)`; flags=0 means no clear |

### 2.2 Frame lifecycle, presentation, and debug draw (10 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `StartScene` (73, `0x10003af0`, `+0x2c`) | `int cdecl StartScene(void)`; returns 0 | No `BeginScene`; starts/reset timing, sets `InScene=1` | Yes: 17+ sites, 16 funcs | Frame begin lifecycle -> `Renderer::begin_frame`; timing/diagnostic only |
| `StartFrame` (72, `0x10003b30`, `+0x30`) | `int cdecl StartFrame(void)`; returns 0 | Asserts `InScene==1` and `InFrame==0`; sets `InFrame=1`; no D3D call | Yes: 23 sites, 17 funcs | Frame begin guard -> `Renderer::begin_frame` (dedupe with StartScene in adapter) |
| `RenderAllBuffers` (49, `0x10003f50`, `+0x48`) | `int cdecl RenderAllBuffers(void)`; returns 0 | Applies bucket state (`SetRenderState+0x50`, `SetTextureStageState+0x94`), binds textures (`SetTexture+0x8c`, `Load+0xac` on cache miss), applies lights (`SetLight+0x48`, `LightEnable+0xb0`), draws all active bucket lock chains (`DrawPrimitiveVB+0x7c`, `DrawIndexedPrimitiveVB+0x80`, or legacy `DrawPrimitive+0x64`/`DrawIndexedPrimitive+0x68`), flushes order table (`DrawPrimitive`), clears active lists | Yes: 45 sites, 20 funcs | Mid-frame deferred draw flush -> execute pending recorded primitives; existing `Renderer` records immediately, adapter batches by bucket/material |
| `EndFrame` (35, `0x10003ba0`, `+0x34`) | `int cdecl EndFrame(void)`; returns 0 | Clears `InFrame`; runs the same active-bucket and order-table flush as `RenderAllBuffers`; timing stamps; no `D3D EndScene` and no present | Yes: 23 sites, 17 funcs | Final draw flush before end-of-frame -> `Renderer` flush/end-frame preparation |
| `EndScene` (36, `0x10003dd0`, `+0x38`) | `int cdecl EndScene(void)`; returns 0 | Asserts `InScene`; calls `IDirect3DDevice7::EndScene(+0x18)`; if `DAT_1007866c==0` presents via `FUN_10001a20(-2)` (`IDirectDrawSurface7::Flip+0x2c` or windowed `Blt+0x14`); resets timing; `InScene=0` | Yes: 17 sites, 16 funcs | End frame + present/capture boundary -> `Renderer::end_frame`; windowed present via `WindowPresenter` |
| `FlipScene` (38, `0x10003eb0`, `+0x3c`) | `int cdecl FlipScene(int mode)`; returns 0 | Explicit present: `IDirectDrawSurface7::Flip(+0x2c)` with flags 1/0x11 (`mode==1`) or 9/0x19; windowed `Blt(+0x14)`; timestamps; no D3D `EndScene` | 17 static sites, all guarded by `[0x35767dc]!=0`, passing 0; normal DX7 sessions likely skip | Explicit present boundary -> `WindowPresenter` present; no-op for headless capture |
| `DumpScene` (34, `0x100070b0`, `+0x128`) | `int cdecl DumpScene(void)`; returns 0 after assert | None; assert stub (`CloseMode` + `STAssert.Txt` + break) | 8 sites guarded by debug flags (`[0x1e48d40]`, `[0x2080888]`, etc.); inactive normally | Debug/capture hook -> diagnostic capture/log or no-op; unsupported stub |
| `RenderLogo` (50, `0x100071e0`, `+0x130`) | `int cdecl RenderLogo(void)`; returns 0 after assert | None; assert stub | 4 sites guarded by `[0x35767d8]!=0 && [0x35767dc]!=0`; legacy mode only | Legacy logo draw -> unsupported/no-op for DX7 path |
| `RenderTest` (54, `0x100070e0`, `+0x12c`) | `int cdecl RenderTest(void)`; returns 0 | Resets state (`FUN_1000be60`: many `SetRenderState`/`SetTextureStageState`/`SetTexture`/`SetTransform`/`SetLight`), lazy `BeginScene`/`Clear` (`FUN_10003a20`), draws random colored 4-vertex fan via `DrawPrimitive(6, 0x1C4, verts, 4, 0)` | None | Diagnostic self-test draw -> test pattern/no-op; not game path |
| `ViewTexture` (76, `0x10007210`, `+0x134`) | `int cdecl ViewTexture(int slot1Based, float x, float y, float w, float h, float zOrAlpha)`; returns 0 ok, 1 missing slot | Resets state (`FUN_1000be60`), resolves/binds texture (`Load+0xac` if needed, `SetTexture+0x8c`), draws 4-vertex textured fan via `DrawPrimitive(6, 0x1C4, verts, 4, 0x10)` | None | Debug textured quad -> `Renderer::draw_screen_quad` with filter/UV; optional overlay |

### 2.3 Texture lifecycle and palette (7 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `BeginTextureCreation` (12, `0x10004150`, `+0x54`) | `void cdecl BeginTextureCreation(void)` | No D3D call; resets conversion scratch state, sets cache flag `+0x236c=1` to permit `CreateTexture` | Yes: `0x6788be` (FUN_006788a0 startup loop) | Begin texture-creation transaction -> batch `Renderer::create_texture_*` / slot registration |
| `CreateTexture` (27, `0x10004160`, `+0x58`) | `int cdecl CreateTexture(int slot, const TextureDesc* desc)`; returns 0 ok, nonzero error | No immediate D3D call; validates slot 0..255 and creation flag; allocates `0x6c` slot record; copies `0x3c` bytes of descriptor to record+0x14; computes surface size (`FUN_1000f800`), format bytes/pixel (`FUN_1000f7d0`), matches device pixel format entry; no surface yet | Yes: 4 static call sites in loop at `0x6788a0` (dynamic slot count `[0x6b86d0]`) | Texture create/registration -> `Renderer::create_texture_rgba`/`create_texture_b16_page` plus material-slot table and source-format conversion descriptor |
| `EndTextureCreation` (37, `0x10004180`, `+0x5c`) | `int cdecl EndTextureCreation(TextureEndStats* out)`; low DWORD 0 ok / 1 error | Creates `IDirectDraw7::CreateSurface(+0x18)` surfaces for flagged slots using DDSURFACEDESC2; queries device caps/render target/surface desc; retries with `DDSCAPS_NONLOCALVIDMEM`; DXT1 override if flags bit0x40 and format 0x10000; fills out status array/counters | Yes: `0x678bb1` | Complete deferred texture creation -> upload/create textures for slots, populate status/report |
| `OverWriteTexture` (48, `0x100041a0`, `+0x60`) | `void cdecl OverWriteTexture(int slot, int arg2_observed0, const void* pixels)`; returns undefined/0 | Resizes source (`FUN_1000f880`); locks system surface (`IDirectDrawSurface7::Lock+0x64`), converts pixels via decoder/encoder tables (`FUN_1000f9d0`), unlocks (`+0x80`); if video cache index >=0 calls `IDirect3DDevice7::Load(+0xac)` (`FUN_1000e7f0`) to refresh GPU texture | Yes: 11 sites, 4 funcs (raw scan 14) | Texture in-place update/upload -> needs `update_texture`/upload API; current Renderer only creates/uploads new textures; adapter needs slot conversion (palette/format) |
| `DestroyAllTextures` (28, `0x100041f0`, `+0x64`) | `int cdecl DestroyAllTextures(void)`; returns 0 ok, 1 if cache null | Releases every system surface and video texture (`Release+0x8`) and frees slot/cache records; resets counters | Yes: `0x5c402a` (shutdown/error path; outside Ghidra-defined function bodies, found by raw scan) | Release all texture slots -> `Renderer::release_texture` for all / drop renderer |
| `SetGlobalPalette` (61, `0x10004210`, `+0x68`) | `int cdecl SetGlobalPalette(void)`; ignores args, returns 0 | No-op (`xor eax,eax; ret`); shares VA with `SetMaterial` due identical-code folding | Yes: 21 sites, 20 funcs (raw 22), passing `(0,256,0x1ffdbcc)` | No-op upload; palette affects 8-bit source conversion in `CreateTexture`/`OverWriteTexture`, not D3D7 state |
| `SetMaterial` (67, `0x10004210`, `+0xb0`) | `int cdecl SetMaterial(void)`; ignores args, returns 0 | No-op alias of `SetGlobalPalette` (same VA) | None | Legacy material stub; no-op in Direct3D 7 pipeline |

### 2.4 State, fog, transforms, and lights (17 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `RenderStateSet` (51, `0x100042a0`, `+0x78`) | `int cdecl RenderStateSet(int bucket, unsigned stateId, unsigned value)`; returns 0 | No immediate D3D call; updates bucket state block; `stateId > 99` delegates stage 0 via `FUN_1000cea0`; applied lazily by `FUN_1000c5a0` with `SetRenderState(+0x50)` / `SetTextureStageState(+0x94)` | Yes: 41 sites, 1 func (`FUN_00597110`; raw 46) | Per-bucket/per-stage state config -> state operation; map IDs in section 1.3 to filter/blend/depth/cull/address state; current Renderer needs adapter layer |
| `RenderStateSetStage` (52, `0x10004270`, `+0x74`) | `int cdecl RenderStateSetStage(int bucket, int stage, unsigned stateId, unsigned value)`; returns 0 | No immediate D3D call; updates stage arrays for stages 0..7; applied by `FUN_1000c5a0` | None | Per-stage texture state -> sampler/filter/address/bump state; map to Renderer filter state or adapter |
| `RenderStateValidate` (53, `0x100042c0`, `+0x7c`) | `int cdecl RenderStateValidate(int bucket, const int* stageMaterials, void* unused3)`; returns nonzero on failure | Applies bucket state (`SetRenderState+0x50`, `SetTextureStageState+0x94`), binds textures stage 0..stageCount-1 (`SetTexture+0x8c`, cache Load+0xac if miss), calls `IDirect3DDevice7::ValidateDevice(+0x98)`; returns `ValidateDevice()!=0` | Yes: 5 sites in setup plus `0x5c3ff9` (6 total) | State/texture validation -> can be no-op success in wgpu adapter; no Renderer contract method |
| `SetUpFog` (69, `0x10004220`, `+0x6c`) | `int cdecl SetUpFog(int fogMode, float start, float end, unsigned color)`; returns 0 | Stores fog params in state object; calls `SetRenderState(+0x50)` for FOGCOLOR(0x22), FOGTABLEMODE(0x23), FOGSTART(0x24), FOGEND(0x25), FOGDENSITY(0x26) | None | Fog configuration; unsupported/no-op in current Renderer |
| `SetFog` (60, `0x10004250`, `+0x70`) | `int cdecl SetFog(unsigned enable)`; returns 0 | Stores fog enable and calls `IDirect3DDevice7::SetRenderState(D3DRS_FOGENABLE=0x1c, enable)` | None | Fog enable state; no-op/unsupported |
| `SetLocalToWorldTransform` (66, `0x100042e0`, `+0x80`) | `int cdecl SetLocalToWorldTransform(const float* matrix16)`; returns 0 | No immediate D3D call; copies matrix to transform manager; copied into lock and applied by draw path via `IDirect3DDevice7::SetTransform(+0x2c, D3DTS_WORLD=1)` when flags bit0x20 set | None (game projects on CPU) | Model transform state; no-op/identity for screen-space pipeline |
| `SetWorldToViewTransform` (71, `0x10004300`, `+0x84`) | `int cdecl SetWorldToViewTransform(const float* matrix16)`; returns 0 | Copies matrix; applied via `SetTransform(+0x2c, D3DTS_VIEW=2)` in flags bit0x20 draw path | None | View transform state; no-op/unsupported |
| `SetViewToScreenTransform` (70, `0x10004320`, `+0x88`) | `int cdecl SetViewToScreenTransform(const float* matrix16)`; returns 0 | Copies matrix; applied via `SetTransform(+0x2c, D3DTS_PROJECTION=3)` in flags bit0x20 draw path | None | Projection transform state; no-op/unsupported |
| `CreateLightSlot` (26, `0x10004340`, `+0x8c`) | `void cdecl CreateLightSlot(void)` | No D3D call; allocates software light-slot node in light manager | None | Lighting bookkeeping; no-op for game |
| `AddLight` (4, `0x10004350`, `+0x90`) | `int cdecl AddLight(int slotId, int slotId2, const LightDesc* desc)`; returns 0 | No immediate D3D call; copies 0x68-byte D3DLIGHT7-like descriptor into software light node; applied at draw via `SetLight(+0x48)`/`LightEnable(+0xb0)` | None | Lighting state; no-op/unsupported |
| `SetLightState` (65, `0x10004370`, `+0x94`) | `int cdecl SetLightState(int slotId, int lightId, unsigned state)`; returns 0 | No immediate D3D call; updates software light node state; invalidates active-light cache; applied at draw via `SetLight`/`LightEnable` | None | Light enable/type state; no-op/unsupported |
| `SetLightPosition` (64, `0x10004420`, `+0x98`) | `int cdecl SetLightPosition(int slotId, int lightId, const float* xyz)`; returns 0 | Updates light position (3 floats); invalidates active-light cache | None | Light position state; no-op/unsupported |
| `SetLightDirection` (63, `0x100044e0`, `+0x9c`) | `int cdecl SetLightDirection(int slotId, int lightId, const float* xyz)`; returns 0 | Updates light direction (3 floats); invalidates active-light cache | None | Light direction state; no-op/unsupported |
| `SetLightColour` (62, `0x100045a0`, `+0xa0`) | `int cdecl SetLightColour(int slotId, int lightId, const float* argb)`; returns 0 | Copies 4 floats into light node colour fields; invalidates active-light cache | None | Light colour state; no-op/unsupported |
| `DestroyLight` (29, `0x100046b0`, `+0xa4`) | `int cdecl DestroyLight(int slotId, int listId, int lightId)`; returns 0 | Unlinks/frees light node; invalidates active-light cache if current; no immediate D3D call | None | Lighting cleanup; no-op/unsupported |
| `DestroyLightSlot` (30, `0x10004830`, `+0xa8`) | `int cdecl DestroyLightSlot(int slotId)`; returns 0 | Frees slot node and contained lights; no immediate D3D call | None | Lighting cleanup; no-op/unsupported |
| `SetCurrentLights` (59, `0x10004900`, `+0xac`) | `int cdecl SetCurrentLights(int lightSlotId)`; returns 0 | Stores current light-slot id; draw path applies slot lights on change via `SetLight+0x48`/`LightEnable+0xb0` | None | Lighting selection state; no-op/unsupported |

### 2.5 Immediate/deferred primitive and buffer exports (22 exports)

The DLL exposes a general deferred vertex/index buffer API in addition to the game's `AddTri`/`AddLine` subset. `Add*` returns a writable pointer (or sets output offsets for indexed/generic paths); `Commit*` publishes actual counts for the next flush. None of `AddPrim`, indexed, `Direct*`, or buffer-pool exports is statically called in `SoulbringeVCnoeax.exe`.

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `AddDot` (1, `0x10004910`, `+0xb4`) | `void* cdecl AddDot(int bucket, int material, int count[, ignored4])`; returns pointer for `count` 32-byte vertices | Deferred VB alloc/lock (`IDirect3D7::CreateVertexBuffer+0x14`, `IDirect3DVertexBuffer7::Lock+0x0c`); flush draws `DrawPrimitiveVB(D3DPT_POINTLIST=1)` or legacy `DrawPrimitive` | None | Point primitive -> needs Renderer dot/point extension; deferred batch |
| `AddLine` (5, `0x100049b0`, `+0xb8`) | `void* cdecl AddLine(int bucket, int material, int lineCount[, ignored4])`; returns pointer for `2*lineCount` vertices | Deferred VB path; flush `DrawPrimitiveVB(D3DPT_LINELIST=2, FVF 0x1C4)` / `DrawPrimitive` | Yes: 13 sites, 5 funcs; `lineCount=-1` sentinel at some sites | Line primitive -> needs line extension; Commit supplies actual count |
| `AddTri` (8, `0x10004a50`, `+0xbc`) | `void* cdecl AddTri(int bucket, int material, int triCount[, ignored4])`; returns pointer for `3*triCount` vertices | Deferred VB path; flush `DrawPrimitiveVB(D3DPT_TRIANGLELIST=4, FVF 0x1C4)` / `DrawPrimitive`; order-table variant separate | Yes: 28 sites, 25 funcs (raw scan 34) | Triangle-list batch -> `Renderer::draw_world_triangles` (depth) or `draw_ui`/`draw_screen` primitives for screen-space buckets; deferred Add/Commit replay adapter |
| `AddTriStrip` (9, `0x10004af0`, `+0xc0`) | `void* cdecl AddTriStrip(int bucket, int material, int triCount[, ignored4])`; returns pointer for `triCount+2` vertices | Deferred VB path; flush `DrawPrimitiveVB(D3DPT_TRIANGLESTRIP=5, FVF 0x1C4)` | Yes: 9 sites, 9 funcs | Triangle strip -> expand to `TriangleBatch` triangle list |
| `AddPrim` (7, `0x10006710`, `+0xf4`) | `void cdecl AddPrim(int bucket, int material, int primType, int vertexCount, int flags, int* outStartVertex)` | Deferred VB alloc/lock with caller primType and FVF flags (`flags & 0x3f` table); flush via `DrawPrimitiveVB(+0x7c)` | None | Generic deferred primitive submission -> map primType to Renderer primitive; line/point variants need extension |
| `AddIndexedPrim` (3, `0x10006870`, `+0xfc`) | `void cdecl AddIndexedPrim(int bucket, int material, int primType, int vertexCount, int indexCount, int flags, int* outVertexStart, int* outIndexStart)` | Deferred indexed path: reserves/locks vertex/index buffers; flush `DrawIndexedPrimitiveVB(+0x80)` or legacy `DrawIndexedPrimitive(+0x68)` | None | Indexed primitive -> expand index buffer to `TriangleBatch`/draw; no index buffer API in Renderer |
| `CommitDot` (16, `0x10005690`, `+0xd4`) | `void cdecl CommitDot(int bucket, int material, int count)` | No immediate D3D call; adds count to VB lock used counter `+0x48`, checks capacity (`+0x24`), asserts on overflow, clears lock pointer | None | Finalize deferred point batch |
| `CommitLine` (19, `0x10005760`, `+0xd8`) | `void cdecl CommitLine(int bucket, int material, int lineCount)` | Adds `2*lineCount` to lock used counter, overflow check, clears lock | Yes: 13 sites, 5 funcs | Finalize deferred line batch |
| `CommitTri` (22, `0x10005830`, `+0xdc`) | `void cdecl CommitTri(int bucket, int material, int triCount)` | Adds `3*triCount` to lock used counter, overflow check against VB capacity, clears current lock pointer; draw deferred | Yes: 25 sites, 25 funcs | Finalize deferred triangle batch; adapter maps to Renderer draw |
| `CommitTriStrip` (23, `0x10005900`, `+0xe0`) | `void cdecl CommitTriStrip(int bucket, int material, int triCount)` | Adds `triCount+2` to lock used counter, overflow check, clears lock | Yes: 9 sites, 9 funcs | Finalize deferred strip; expand to triangles |
| `CommitPrim` (21, `0x100067a0`, `+0xf8`) | `void cdecl CommitPrim(int bucket, int material, int vertexCount)` | Adds vertexCount to VB lock used counter, overflow check, clears lock | None | Finalize generic primitive |
| `CommitIndexedPrim` (18, `0x10006910`, `+0x100`) | `void cdecl CommitIndexedPrim(int bucket, int material, int vertexCount, int indexCount)` | No immediate D3D call; adds vertex/index counts to indexed lock counters (`+0x50`/`+0x48`) and clears lock; flush via `DrawIndexedPrimitiveVB` | None | Finalize indexed batch |
| `BufferLock` (13, `0x10003ef0`, `+0x40`) | `int cdecl BufferLock(void)`; returns 0 after assert | None; assert stub (closes mode, STAssert.Txt, break) | None | Unsupported legacy framework operation |
| `BufferUnLock` (14, `0x10003f20`, `+0x44`) | `void cdecl BufferUnLock(void)`; assert stub | None; assert stub | None | Unsupported legacy framework operation |
| `GetVertexBuffer` (42, `0x100069a0`, `+0x104`) | `void* cdecl GetVertexBuffer(int minVertices, int flags)`; returns VB handle | Allocates/reuses VB wrapper from pool; `IDirect3D7::CreateVertexBuffer(+0x14)` on create; locks via `IDirect3DVertexBuffer7::Lock` | None | Internal vertex-buffer pool; replay adapter/backend concern |
| `ReturnVertexBuffer` (56, `0x100069c0`, `+0x108`) | `void cdecl ReturnVertexBuffer(void* vbHandle)` | Decrements refcount; when zero releases hardware VB via `Release` (`+0x8`) and returns to pool | None | Internal VB pool |
| `LockVertexBuffer` (44, `0x10006ab0`, `+0x10c`) | `void cdecl LockVertexBuffer(void* vbHandle)` | Locks VB via `IDirect3DVertexBuffer7::Lock(+0x0c)` flags `0x2000` | None | Internal VB staging |
| `UnLockVertexBuffer` (75, `0x10006ac0`, `+0x110`) | `void cdecl UnLockVertexBuffer(void* vbHandle)` | Unlocks VB via `IDirect3DVertexBuffer7::Unlock(+0x10)` | None | Internal VB staging |
| `GetIndexBuffer` (40, `0x10006ad0`, `+0x114`) | `void* cdecl GetIndexBuffer(int minIndexCount)`; returns index buffer handle | No immediate D3D call observed; gets/reuses software index-buffer wrapper from fixed 1500-entry pool | None | Internal index pool; indexed exports unused by game |
| `ReturnIndexBuffer` (55, `0x10006af0`, `+0x118`) | `void cdecl ReturnIndexBuffer(void* ibHandle)` | Decrements refcount and returns wrapper to pool/free list; no D3D call | None | Internal index pool |
| `DirectCommitPrim` (32, `0x10006b50`, `+0x11c`) | `void cdecl DirectCommitPrim(int count?, int bucket, int* materialPtr, int primType, int arg5, int arg6, int* descPtr)` (7 args; role inference incomplete) | Creates/links lock record into bucket/material chain with optional matrices/light from descriptor; flush uses VB draw path; source data not copied through Add flow | None | Direct primitive commit with explicit transform/light state; unused by game; generic renderer primitive mapping |
| `DirectIndexedCommitPrim` (33, `0x10006dd0`, `+0x120`) | `void cdecl DirectIndexedCommitPrim(int arg1..int arg10)` (10 args; role inference incomplete) | Creates/links indexed lock record; flush uses `DrawIndexedPrimitiveVB(+0x80)`/legacy indexed path | None | Direct indexed primitive commit; unused by game |

### 2.6 Order-table deferred depth-sorted exports (8 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `AddDotToOrderTable` (2, `0x10004b90`, `+0xc4`) | `void* cdecl AddDotToOrderTable(int bucket, int material, int count, int* outZSlot, int mode)`; returns vertex pointer | No immediate D3D call; appends order-table records type 0 (1 vertex each), allocates vertex pool storage, writes z-slot pointer to `*outZSlot`; flush `DrawPrimitive(1, 0x1C4)` | None | Depth-sorted point path -> sorted draw node + point extension |
| `AddLineToOrderTable` (6, `0x10004e50`, `+0xc8`) | `void* cdecl AddLineToOrderTable(int bucket, int material, int count, int* outZSlot, int mode)`; returns vertex pointer | Appends records type `0x100` (2 vertices each), allocates pool, writes z-slot pointer | None | Depth-sorted line path -> sorted draw node + line extension |
| `AddTriToOrderTable` (11, `0x100050f0`, `+0xcc`) | `void* cdecl AddTriToOrderTable(int bucket, int material, int triCount, int* outZSlot, int mode)`; returns vertex pointer | Appends records type `0x200` (3*triCount vertices), allocates pool, writes float-z slot pointer; later Commit sorts by z; flush `DrawPrimitive(4, 0x1C4)` | Yes: `0x552d3a`, `0x5574e5` | Depth-sorted world triangles -> needs order-table sorted draw node (keyed by z value supplied by caller) |
| `AddTriStripToOrderTable` (10, `0x100053c0`, `+0xd0`) | `void* cdecl AddTriStripToOrderTable(int bucket, int material, int triCount, int* outZSlot, int mode)`; returns vertex pointer | Appends records type `0x300` (triCount+2 vertices), allocates pool, writes z-slot pointer | None | Depth-sorted strip path -> sorted node + strip expansion |
| `CommitDotToOrderTable` (17, `0x100059d0`, `+0xe4`) | `void cdecl CommitDotToOrderTable(int bucket, int material, int count)` | Pops top commit stack entry, validates material marker (`+1`) and count, computes z sort index (`(zSlots-1)*zFloat`), checks z range, links into z bucket; no immediate D3D call | None | Finalize depth-sorted point batch |
| `CommitLineToOrderTable` (20, `0x10005d20`, `+0xe8`) | `void cdecl CommitLineToOrderTable(int bucket, int material, int count)` | Same order-table commit/sort path for line record | None | Finalize depth-sorted line batch |
| `CommitTriToOrderTable` (25, `0x10006070`, `+0xec`) | `void cdecl CommitTriToOrderTable(int bucket, int material, int triCount)` | Pops commit entry, validates material+count, computes sort index from z float, links into z bucket; flush draws with `DrawPrimitive(4, 0x1C4)` | Yes: `0x55327d`, `0x558c82` | Finalize depth-sorted triangle batch -> sorted draw node |
| `CommitTriStripToOrderTable` (24, `0x100063c0`, `+0xf0`) | `void cdecl CommitTriStripToOrderTable(int bucket, int material, int triCount)` | Same order-table commit/sort path for strip record | None | Finalize depth-sorted strip batch |

### 2.7 Remaining stubs (2 exports)

| Export (ord, VA, offset) | Signature and returns | D3D7 calls, state, and visible effect | Game EXE usage (static) | Engine operation |
|---|---|---|---|---|
| `GetStatusData` (41, `0x100040f0`, `+0x4c`) | `int cdecl GetStatusData(void)`; returns 0 after assert | None; assert stub (`FrameWork Function:GetStatusData Api Call Missing!`) | None | Unsupported status query; no-op/stub |
| `SetRenderTarget` (68, `0x10004120`, `+0x50`) | `int cdecl SetRenderTarget(void)`; returns 0 after assert | None; assert stub (message text says `AddScPrim Api Call Missing!`) | None | Unsupported render-target switch; Renderer always targets configured frame/surface |

## 3. Engine-level operation mapping for Phase 3.2

This section groups low-level exports into operations the Rust `Renderer` (and its Phase 3.3 replay adapter) needs. Every export is listed at least once; counts cover all 76.

### 3.1 Existing `Renderer` contract alignment

| Engine operation | Existing `Renderer` API (Phase 3.2) | DLL exports mapped | Notes / adapter work |
|---|---|---|---|
| Backend/adapter/mode setup | `Renderer::new(&RenderConfig)`, `RenderConfig`, `resize`, `ui_canvas_size` | `Detect`, `SelectDevice`, `Initialise`, `OpenMode`, `CloseMode`, `GetDllDescription` | `Detect`/`SelectDevice` are launcher-side; `OpenMode`/`CloseMode` mode open/close; `Initialise` supplies the 5-bucket/2000-vertex/1500-index/order-table config. Headless has no display modes. |
| Frame lifecycle | `begin_frame`, `clear`, `end_frame`, `is_in_frame`, `last_frame` | `StartScene`, `StartFrame`, `SetBufferClear`, `RenderAllBuffers`, `EndFrame`, `EndScene`, `FlipScene`, `OsTaskSwitch`, `OsSetWindowHandle` | StartScene/StartFrame = begin frame; lazy D3D BeginScene/Clear on first draw; SetBufferClear maps to `clear`; RenderAllBuffers/EndFrame flush deferred draws; EndScene/FlipScene are present/capture boundary; OsSetWindowHandle/OsTaskSwitch windowed/recovery only. |
| Texture creation/registration | `create_texture_rgba`, `create_texture_b16_page`, `upload_b16_page`, `create_textures_b16` | `BeginTextureCreation`, `CreateTexture`, `EndTextureCreation`, `SetGlobalPalette` | Slot model is 0..255 material IDs; `Renderer` currently returns opaque `TextureId` and uploads RGBA8/A1R5G5B5 `.b16`; Phase 3.3 adapter must map slots and source format conversion (8-bit palette, etc.); `SetGlobalPalette` itself is no-op for D3D state. |
| Texture update/upload | No in-place update method; use `upload_b16_page`/`create_texture_rgba` or add extension | `OverWriteTexture` | Must lock/update slot surface and refresh GPU texture (D3D7 uses `Load`); needs `update_texture` or release+recreate strategy; preserve cache alias/LRU semantics if ordering matters. |
| Texture release/teardown | `release_texture`, drop `Renderer` | `DestroyAllTextures` | Release all 256 possible slots; reset cache counters. |
| Per-bucket/per-stage state | `FilterMode` per Quad/TriangleBatch, `Color`, `z`; no full state-block API yet | `RenderStateSet`, `RenderStateSetStage`, `RenderStateValidate`, `SetMaterial` | Adapter interprets engine state IDs (section 1.3) into filter (states 110/111/112), blend (4/5/8), alpha test (6/7/0x1a), depth (0x0b/0x0c/0x0e), cull (0x0d), stencil/fill/shade. At minimum bucket 0/3 -> `FilterMode::Nearest`, buckets 1/2/4 -> `FilterMode::Linear`; alpha test + blend emulate 1-bit alpha cutout. RenderStateValidate can return success. |
| Fog/lighting/transforms | None in Renderer | `SetUpFog`, `SetFog`, `SetLocalToWorldTransform`, `SetWorldToViewTransform`, `SetViewToScreenTransform`, `CreateLightSlot`, `AddLight`, `SetLightState`, `SetLightPosition`, `SetLightDirection`, `SetLightColour`, `DestroyLight`, `DestroyLightSlot`, `SetCurrentLights` | None used by game EXE; game supplies CPU-projected screen vertices and no lights. Safe no-op/unsupported for DX7 game replay; keep API hooks if future world pipeline requires them. |
| World deferred draws | `draw_world`, `draw_world_quad`, `draw_world_triangles` | `AddTri`, `AddTriStrip`, `CommitTri`, `CommitTriStrip`, `AddPrim`, `CommitPrim`, `AddIndexedPrim`, `CommitIndexedPrim`, `DirectCommitPrim`, `DirectIndexedCommitPrim` | Add* returns writable vertex storage and Commit* publishes count; adapter records pending batch and issues `draw_world_triangles` with texture/filter/color/z; strips expand to triangles; indexed/Direct paths expand index/vertex data; lines/dots need extension (or screen-space conversion). |
| Depth-sorted world / order table | Needs new sorted draw node; `draw_world` slices could be sorted by z before submission | `AddDotToOrderTable`, `AddLineToOrderTable`, `AddTriToOrderTable`, `AddTriStripToOrderTable`, `CommitDotToOrderTable`, `CommitLineToOrderTable`, `CommitTriToOrderTable`, `CommitTriStripToOrderTable` | Caller writes z float via out slot; Commit computes bucket index and inserts into z buckets; flush in ascending z with same bucket state/type filtering. Current Renderer records immediately, so Phase 3.3 needs deferred sorted list (order-table path ~1/90 draws per reference). |
| UI and 2D draws | `draw_ui`, `draw_ui_quad`, `draw_ui_rect`, `draw_screen_quad`, `draw_screen_rect`, clipping stack | `AddTri`, `AddTriStrip`, `AddLine`, `AddDot`, `CommitTri`, `CommitTriStrip`, `CommitLine`, `CommitDot` (when bucket is screen-space/UI) | Bucket 0/2/3/4 screen-space `XYZRHW` draws; UI canvas 640x480 scaling is an engine-level mapping in `Renderer` (`draw_ui*`), not a DLL constant. Bucket 3 text/glyph quads use textured `draw_ui_quad`/`draw_screen_quad` with nearest filter and slot 0x4E..0x51 font page textures. |
| Text and font pages | No text layout in Renderer; draw glyph quads via `draw_ui` / `draw_screen_quad` | No dedicated text export. Uses `CreateTexture`/`OverWriteTexture` for font slots 0x4E..0x51, and `AddTri`/`CommitTri` quads in bucket 3 plus state `RenderStateSet`/`RenderStateSetStage` | Font pages are 8-bit palette source converted to A1R5G5B5 (or DXT1 if device exposes it and flag 0x40 applies). Phase 3.3 glyph layer must handle `.fnt` records, UVs, alpha cutout (ALPHATEST > 0, alpha blend), nearest filtering, and 640x480 canvas scaling. |
| Debug/diagnostics/vendor | No direct Renderer method; map to no-op or test overlay | `RenderTest`, `ViewTexture`, `DumpScene`, `RenderLogo`, `StealthExtension` | RenderTest/ViewTexture implemented diagnostic DrawPrimitive fans; DumpScene/RenderLogo assert stubs; StealthExtension optional gamma/draw flags; none required for normal game draw stream except guarding legacy flags off. |
| Unsupported stubs / internal pools | No Renderer equivalent (no-op/stub or internal backend) | `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget`, `GetVertexBuffer`, `ReturnVertexBuffer`, `LockVertexBuffer`, `UnLockVertexBuffer`, `GetIndexBuffer`, `ReturnIndexBuffer` | Assert stubs if called (game never calls); buffer pool helpers encapsulated by backend/adapter; do not expose as non-fail `Renderer` public methods unless needed by replay. |

### 3.2 Coverage check (all 76 exports accounted)

- Lifecycle/session/utilities (10): `Detect`, `SelectDevice`, `Initialise`, `OpenMode`, `CloseMode`, `GetDllDescription`, `OsSetWindowHandle`, `OsTaskSwitch`, `StealthExtension`, `SetBufferClear`.
- Frame/present/debug (10): `StartScene`, `StartFrame`, `RenderAllBuffers`, `EndFrame`, `EndScene`, `FlipScene`, `DumpScene`, `RenderLogo`, `RenderTest`, `ViewTexture`.
- Texture/palette (7): `BeginTextureCreation`, `CreateTexture`, `EndTextureCreation`, `OverWriteTexture`, `DestroyAllTextures`, `SetGlobalPalette`, `SetMaterial`.
- State/fog/transform/light (17): `RenderStateSet`, `RenderStateSetStage`, `RenderStateValidate`, `SetUpFog`, `SetFog`, `SetLocalToWorldTransform`, `SetWorldToViewTransform`, `SetViewToScreenTransform`, `CreateLightSlot`, `AddLight`, `SetLightState`, `SetLightPosition`, `SetLightDirection`, `SetLightColour`, `DestroyLight`, `DestroyLightSlot`, `SetCurrentLights`.
- Immediate/generic primitive and buffer API (22): `AddDot`, `AddLine`, `AddTri`, `AddTriStrip`, `AddPrim`, `AddIndexedPrim`, `CommitDot`, `CommitLine`, `CommitTri`, `CommitTriStrip`, `CommitPrim`, `CommitIndexedPrim`, `BufferLock`, `BufferUnLock`, `GetVertexBuffer`, `ReturnVertexBuffer`, `LockVertexBuffer`, `UnLockVertexBuffer`, `GetIndexBuffer`, `ReturnIndexBuffer`, `DirectCommitPrim`, `DirectIndexedCommitPrim`.
- Order-table depth-sorted (8): `AddDotToOrderTable`, `AddLineToOrderTable`, `AddTriToOrderTable`, `AddTriStripToOrderTable`, `CommitDotToOrderTable`, `CommitLineToOrderTable`, `CommitTriToOrderTable`, `CommitTriStripToOrderTable`.
- Remaining stubs (2): `GetStatusData`, `SetRenderTarget`.

Total: 10+10+7+17+22+8+2 = **76**.

## 4. Reference claim reconciliation (`docs/reference/soulbringer-modern.md`)

| Reference claim | Status in our binaries | Correction / detail |
|---|---|---|
| 76 renderer exports, all cdecl | Confirmed | 76 ordinals 1..76, all cdecl; full list and VAs verified |
| 67 offset rows; 9 exports without offset row; `StealthExtension` at `0x140` | **Corrected** | Loader table covers all 76 exports at offsets `0x14..0x140`; the other 8 are `DirectIndexedCommitPrim=0x120`, `GetDllDescription=0x124`, `DumpScene=0x128`, `RenderTest=0x12c`, `RenderLogo=0x130`, `ViewTexture=0x134`, `OsSetWindowHandle=0x138`, `OsTaskSwitch=0x13c` |
| `AddTri(bucket, material, nTris, ptr)` / 4-arg cdecl; returns pointer to `3*nTris` vertices; game fills then `CommitTri` | Mostly confirmed, clarified | Used args are 3: `(bucket, material, triCount)`; game reserves a 4th stack slot that the DLL ignores; returns pointer to 32-byte vertex memory; CommitTri adds `3*nTris` to lock count and clears lock; draw deferred |
| `CommitTri` only increments count at slot record/chain | Confirmed | Adds count to lock `+0x48`, checks VB capacity at buffer `+0x24`, asserts `"Vertex Buffer OverFlow!"` on overflow, clears current lock pointer `+0xe8` |
| `Initialise` takes struct pointer; `+0x28` vertex buffer size, game 2000, default 1500 | Confirmed, expanded | Game struct at `0x597602`: `[0]=0x10000`, `[1]=[0x6b86dc]`, `[2]=5` buckets, `[10]=2000`; other fields ignored by DX7 DLL; index manager fixed 1500; buckets are 5 (0..4) |
| `SetGlobalPalette(0,256,rgb)` called, return ignored, DX7 returns 0 | Confirmed | VA `0x10004210` is `xor eax,eax; ret` no-op; ignores all args; same VA as `SetMaterial` (ICF) |
| `FlipScene` marked used in table but game never calls it | **Static correction** | 17 static call sites exist, each guarded by `[0x35767dc] != 0`, passing 0; flag is legacy/mode-dependent and can be 0 in normal DX7 captures (matching zero observed calls). EndScene presents internally unless mode descriptor `+0x18` bit 4 suppresses it |
| Flip flags only `DDFLIP_WAIT` / `WAIT + NOVSYNC` | **Corrected** | Fullscreen flags are 1 or 0x11 (`WAIT` or `WAIT + STEREO`) when `FlipScene` arg=1, and 9 or 0x19 (`WAIT + NOVSYNC` or `WAIT + STEREO + NOVSYNC`) otherwise, selected by wrapper field `+8` |
| `RenderAllBuffers` and `EndFrame` run same active-bucket loop | Confirmed | Both flush active buckets and order table; EndFrame also clears InFrame/timing; neither calls D3D EndScene/present |
| `StartScene`/`StartFrame`/`EndFrame`/`EndScene` frame flow | Confirmed, clarified | No `BeginScene` in StartScene/StartFrame; first draw lazily calls `IDirect3DDevice7::BeginScene` and optional `Clear`; EndScene calls `IDirect3DDevice7::EndScene` and presents unless mode flag suppresses it |
| Vertex format 32 bytes, `XYZRHW + DIFFUSE + SPECULAR + TEX1`, FVF `0x1C4` | Confirmed in DLL | FVF selection table at `0x1001f808`; Add* use flags `0x49` -> `0x1C4`; other flags ranges support 3D/lit/multitex layouts |
| Game computes transforms/projection on CPU; never calls transform exports | Confirmed | EXE static scan finds zero calls to `SetLocalToWorldTransform`, `SetWorldToViewTransform`, `SetViewToScreenTransform`; DLL only copies/applies matrices in flags-bit0x20 paths |
| `screenH - y`, `rhw` bands, 640x480 UI canvas | Game/EXE-side, not DLL | The DLL does not inspect vertex components or hardcode 640x480; those are EXE/projection/replay conventions. `Renderer` implements canvas mapping separately |
| Bucket meanings 0/2/3/4; bucket 4 UI models/cursor | Confirmed 5 buckets, game uses 0..4 | Game initializes buckets 0..4 in setup; bucket-level state seeds differ: bucket 0/2/3/4 use alpha blend seed, bucket 1 uses ONE/ONE seed |
| Bucket 0 point sampled, bucket 2 bilinear; exact filter code unknown | Confirmed at state level | Game calls `RenderStateSet` state `0x6e`/`0x6f` = 1 (POINT) on buckets 0 and 3; buckets 1, 2, 4 retain default LINEAR (2). Exact per-draw overrides, if any, are in EXE call stream |
| `AddTriToOrderTable`/`CommitTriToOrderTable` depth-sorted path ~1/90 draws | Confirmed | Only tri order-table pair is statically used (2 sites each); Add returns vertex pointer and z-slot pointer; Commit computes sort index `(zSlots-1)*zFloat` into z buckets; flush uses `DrawPrimitive(4,0x1C4)` |
| 113 texture slots created at startup; renderer slot model | Capacity corrected | DLL supports **256** slots (`0..0xff`); game loop uses `[0x6b86d0]` dynamic count, observed ~113 at runtime (reference observation, not a static constant) |
| All 113 slots A1R5G5B5 | Environment/game-dependent | Game requests code `0x4` (A1R5G5B5) if device cap allows, else `0x80` (A8R8G8B8) or `0x2` (A4R4G4B4); DX7 DLL does not hardcode A1R5G5B5 |
| Font page flags `+0x14 = 0x40` | Confirmed game descriptor, DLL meaning corrected | DLL flag bit `0x40` forces DXT1 pixel format when device format `0x10000` is available; on devices without DXT1 it falls back to requested A1R5G5B5. Font pages slots `0x4E..0x51` carry this flag |
| Descriptor fields: width +4, height +8, source code +0xC, surface code +0x10, flags +0x14, 2 at +0x2C, size flags +0x30, palette +0x34, float +0x38 | Confirmed | Also `desc+0x20` mip count source (becomes 1 with size flag 0x10), `desc+0x24` -> DDSURFACEDESC2 texture stage, `desc+0x28`/`+0x2C` stored fields, `desc+0x38` float added to 1.0; game sets `[0x30]=0x10`, `[0x34]=0x1ffdbcc`, `[0x38]` 0 or 1.0 |
| Format codes bit flags / converters; DXT source unsupported | Largely confirmed | Index helper = highest bit +1; bytes/pixel table and decoder/encoder tables verified; DXT entries 17-21 have 0 bytes/pixel and no converter in the normal tables. Low-bit converter pixel math not exhaustively re-derived |
| Size flags: bit 0x20 doubles, bit 0x80 clamps >=512 to 256 | Confirmed with nuance | `FUN_1000f800`: power-of-two of min dimension; clamp to 256 happens before square-equality early return; bit0x20 doubles clamped result |
| DXT1 slots request surface `0x10000`; renderer cannot upload; write locked surface and Load | Partly confirmed / clarified | DXT1 override is triggered by descriptor flag `0x40` if device format `0x10000` exists (not only by surface code `0x10000`). Surface creation uses `DDSCAPS_NONLOCALVIDMEM` retry. `Load` requirement confirmed |
| `OverWriteTexture(slot,0,pixels)`, refreshes through 0x1000E7F0 -> `Load`, result ignored | Confirmed | 3 args, second observed 0/unused; Lock/convert/Unlock; calls `FUN_1000e7f0` -> `IDirect3DDevice7::Load(+0xac)` when cached; callers ignore return |
| A8R8G8B8 source reads A,R,G,B, preserves 1-bit alpha | **Unverified in detail** | Decoder/encoder paths exist; alpha/color byte-order pixel math was not independently verified beyond the reference observation |
| Default state: ALPHATESTENABLE TRUE, ALPHAREF 0, ALPHABLENDENABLE TRUE; blend factors from per-material tables | Confirmed for defaults; corrected scope | Defaults exactly verified (`SRCALPHA`/`INVSRCALPHA`, `ALPHAFUNC=GREATER`, `ALPHAREF=0`). State lives in **per-bucket** blocks (`0x950` bytes each), not per-material tables; bucket seeds differ as above |
| Vertex colours multiplied by about 2x | **Not found in DLL** | DLL never modifies vertex color fields; default stage `COLOROP=MODULATE` texture×diffuse. Likely game data/wrapper effect; needs raw capture verification |
| `z=0` UI/panel depth behavior and 0.0001 fail | Not DLL logic; consequence of state | Default `ZENABLE=1`, `ZWRITEENABLE=1`, `ZFUNC=LESSEQUAL`; game buckets 1/4 disable Z write via state `0xb=0`; exact z tests are EXE/driver state-dependent |
| `EndFrame` and `EndScene` both run active-bucket draw loop | **Corrected** | `RenderAllBuffers` and `EndFrame` run the active-bucket + order-table loop; `EndScene` does not draw, it ends D3D scene and presents |
| When current buffer has no room, `0x1000a5a0` draws immediately and restarts at index 0 | **Conditional/narrower** | Default overflow path allocates a new buffer and keeps it deferred; immediate flush `FUN_1000a5a0` is invoked only in the reuse path when bucket state byte `+1` is set (engine state ID 3, not observed in game setup), otherwise new buffers accumulate in chains until `RenderAllBuffers`/`EndFrame` |
| `SetGlobalPalette`/`SetMaterial`/other unused exports | Verified | `SetMaterial` and `SetGlobalPalette` are no-op alias; `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget`, `DumpScene`, `RenderLogo` are assert stubs; `RenderTest`, `ViewTexture` implemented diagnostic draws; lights/fog/transforms/order-table non-tri variants unused by EXE |
| D3D7Lib build/version and root duplicate | Confirmed | Version 0.9(Beta) Build:0, Apr 13 2000 14:40:20; both copies identical SHA-256 |
| Loader address `0x694D50`, renderer object pointer `[0x35767D4]` | Confirmed | EXE `FUN_00694d50`; `[0x35767d4]` |
| Game build is GOG/Steam 2000-04-20 | Confirmed for `SoulbringeVCnoeax.exe` | Size 3,293,184, SHA-256 prefix `4816ee96b7077b5f`; no North-American retail exe used |

## 5. Phase 3.2/3.3 gaps and required follow-up

The Phase 3.2 `Renderer` contract exists in `src/renderer/` (headless/windowed wgpu renderer, `.b16` upload, 640x480 UI canvas, quads/triangle batches, clip stack, PNG capture). Mapping the authoritative DLL behavior onto that contract leaves these concrete adapter gaps:

1. **Slot-indexed textures and source conversion.** `Renderer` handles are opaque `TextureId`s; the game addresses textures by material slot 0..255 (`CreateTexture`/`OverWriteTexture`/font pages 0x4E..0x51). A Phase 3.3 adapter needs a slot table, 8-bit palette source decode, `CreateTexture` descriptor handling (`desc+0x0C` source, `desc+0x10` surface, flags, size flags, mip count, palette, intensity), and an in-place update path for `OverWriteTexture` (current API only creates/uploads new textures). DXT1 override behavior (flag 0x40 with format 0x10000) must be tested against our DirectDraw wrapper.
2. **Per-bucket/per-stage state emulation.** `Renderer` currently has fixed straight-alpha blending, one filter mode per draw, and flat depth-ignoring UI. The DLL uses five 0x950-byte bucket state blocks with delayed D3D state diffing, point-vs-linear per bucket (bucket 0 and 3 point; 1/2/4 linear by default), alpha test GREATER+ref 0 (1-bit alpha cutout), Z write disabled for buckets 1/4, bucket 1 ONE/ONE seed, and stencil/fill/shade/bump support in the state enum. Add an adapter state layer or extend the contract for bucket state and alpha test.
3. **Deferred Add*/Commit* replay and buffer semantics.** `Renderer` records draws immediately. The game calls `AddTri`/`AddTriStrip`/`AddLine` (and Commit*) to get writable vertex memory, fills 32-byte `XYZRHW + DIFFUSE + SPECULAR + TEX1` vertices, then commits counts; actual GPU draws occur at `RenderAllBuffers`/`EndFrame`. The replay adapter must stage vertex data, handle `lineCount=-1`, respect 2000-vertex buffer capacity (overflow asserts in DLL; chains hold multiple buffers until flush), and translate buckets/materials to `draw_ui`/`draw_screen`/`draw_world` with texture slot binding.
4. **Order-table sorted draw node.** `AddTriToOrderTable`/`CommitTriToOrderTable` are used by the EXE (2 sites each). The adapter must allocate vertex storage, accept the caller's float z via the out z-slot, bucket entries with `(zSlots-1)*z` after Commit, and flush ascending z buckets at `RenderAllBuffers`/`EndFrame` using the same state/texture path. Current Renderer has no sorted deferred node.
5. **Primitive types.** Lines and points (`AddLine`/`CommitLine` used by EXE; AddDot/CommitDot implemented but unused) and triangle strips (`AddTriStrip`/`CommitTriStrip` used) need support: strips expand to triangle lists; lines/dots need wgpu line/point primitives or a reliable rasterization strategy matching D3D7.
6. **Flush/present boundaries and clear.** `StartScene`/`StartFrame` begin; first draw lazily calls D3D `BeginScene` and optional Clear (game never calls `SetBufferClear`, so clear flags stay 0 and Clear is skipped); `RenderAllBuffers` and `EndFrame` flush deferred draws; `EndScene` calls D3D `EndScene` and presents (unless suppressed); `FlipScene` is an alternative guarded path. Headless capture maps `end_frame`/`capture_frame` to `EndScene`; windowed `WindowPresenter` maps presentation. Clear default in current Renderer is opaque black; the original game does not issue an explicit clear by default, so full-screen tile draws carry initial screen content.
7. **Text/font pipeline.** No DLL text export exists. Text glyphs are quads built by the EXE (bucket 3) using font page textures slots `0x4E..0x51` created as 8-bit palette source with A1R5G5B5 (or DXT1) surfaces. The Phase 3.3/4 text layer must parse `.fnt`, build glyph quads on the 640x480 UI canvas, use nearest filtering and 1-bit alpha cutout, and handle kerning/VRAM/UV scaling per the reference text notes; the DLL side only needs slot textures and state.
8. **Debug/stub exports.** `DumpScene`, `RenderLogo`, `BufferLock`, `BufferUnLock`, `GetStatusData`, `SetRenderTarget` are assert stubs in the DLL; they must not be invoked as silent no-ops if a replay stream contains them. `RenderTest`/`ViewTexture` are real diagnostic draws; `StealthExtension` gamma and legacy flags can be no-op/host-side, but note selector 1 returns a gamma object the EXE stores.
9. **Verification items before pixel parity.** Confirm on our target runtime: (a) DirectDraw/D3D7 format list exposure for `0x10000` (DXT1) and resulting font page surfaces; (b) vertex colour 2x observation origin; (c) whether `[0x35767dc]` is 0 in our launcher config (normal DX7 mode); (d) bucket 1 ONE/ONE seed behavior in captures; (e) actual `OverWriteTexture` conversion output for 8-bit palette and any other source formats used.

## 6. Quick reference card

| Fact | Verified value |
|---|---|
| DLL | `D3d7Lib.dll`, 151,552 B, SHA-256 `a76cdfb7...7152b`; base `0x10000000` |
| Exports | 76 cdecl, ordinals 1..76, loader table offsets `0x14..0x140` all present |
| Object pointer | `[0x35767d4]` in `SoulbringeVCnoeax.exe` (`4816ee96...`, GOG/Steam 2000-04-20 build) |
| Loader | EXE `FUN_00694d50` |
| Buckets | 5 (0..4), state block `0x950` B; id at `+0x94c`; active order list first-use order |
| Buffers | Vertex capacity game `2000` (`desc+0x28`), DLL default `1500`; index capacity fixed `1500` |
| Vertex layout | 32 B, FVF `0x1C4` = `XYZRHW + DIFFUSE + SPECULAR + TEX1` (flags `0x49` -> table index 9) |
| Defaults | `ALPHATEST=1`, `ALPHAREF=0`, `ALPHAFUNC=GREATER`, `ALPHABLEND=1`, `SRC=SRCALPHA`, `DST=INVSRCALPHA`, `ZFUNC=LESSEQUAL`, `ZWRITE=1`, cull none |
| Sampling | Bucket 0 and 3 set MIN/MAG=POINT; buckets 1/2/4 default LINEAR; MIP=NONE |
| Order table | z-sorted buckets, record `0x24` B, flush `DrawPrimitive` FVF `0x1C4`; only tri pair used by EXE |
| Texture slots | 256 (`0..255`); game count dynamic (`[0x6b86d0]`, reference observed ~113) |
| Font pages | slots `0x4E..0x51`, 8-bit source -> A1R5G5B5 (or DXT1 if format `0x10000` exposed and flag 0x40 set) |
| Update path | `OverWriteTexture` locks/converts/unlocks surface then `IDirect3DDevice7::Load(+0xAC)` refreshes cached texture |
| Present | `EndScene` calls D3D `EndScene` + Flip/Blt unless mode flag `+0x18` bit 0x10; `FlipScene` guarded alternative |
| Text/capture | Text is EXE-built glyph quads; capture via `end_frame`; `DumpScene` is an assert stub guarded by debug flags |

