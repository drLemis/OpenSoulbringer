# AI and combat (Phase 4.3 / 4.4)

Status: reverse-engineering notes for the GOG/Steam 2000-04-20 build.

- EXE: `E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
  (3,293,184 bytes, image base `0x400000`).
- AI DLL: `E:\SteamLibrary\steamapps\common\Soulbringer\data\ai.dll`
  (581,632 bytes, preferred base `0x10000000`).
- Data read only: `data\script\*.s`, `actions.dat`, `cinfo.dat`, `obj.dat`,
  `save\save-1\s_main.sav`, `ghidra\notes\dispatch-map.tsv`.
- No original file was modified. The original game was not launched.

Labels:

- **Confirmed**: read directly from instructions, globals, or data.
- **Likely**: strong inference from the code path.
- **Hypothesis**: not verified.
- **Open**: not traced far enough.

Helper script: `ghidra/scripts/ai_combat_Scan.java` (function inventory,
vtable dump, function creation, decompilation). Temporary Ghidra projects were
outside the repository.

## 1. Module boundary: EXE <-> ai.dll

### 1.1 Loading and interface exchange

| VA | Role | Evidence |
|---|---|---|
| `0x0044d524` | `LoadLibraryA("ai.dll")`, then `GetProcAddress("_exchangeinterfaces")`, fallback `GetProcAddress("exchangeinterfaces")` | **Confirmed**. Strings at `0x367a6d4` and `0x367a714`. Calls the export with `&DAT_035767c8`, stores return in `DAT_0357e1b4`; DLL handle in `DAT_006bd7f0`. |
| `0x100019b0` | `ai.dll` export `exchangeinterfaces` | **Confirmed**. Stores the argument (`&DAT_035767c8`) at `0x10085acc` and returns `0x10085ab0`. |
| `0x100019a0` | Static init of the AI interface object | **Confirmed**. Writes vtable pointer `0x1007c108` at `0x10085ab0`. |
| `0x1007c108` | AI interface function table | **Confirmed**. 218 entries, offsets `0x000..0x364`. |
| `0x006bd7f0` | `HMODULE` of `ai.dll` | **Confirmed** write in `0x0044d524`. |
| `0x035767c8` | Engine-side interface object passed to `ai.dll` | **Confirmed**. First dword is set to `0x6b8a50` by `0x0052ecf5`. |
| `0x006b8a50` | Engine-side function table called by AI | **Confirmed**. 111 entries up to offset `0x1b8`. |
| `0x0357e1b4` | AI interface object pointer | **Confirmed** write in `0x0044d524`. |

AI interface object layout:

- `0x10085ab0`: object start; dword `+0x00` = pointer to `0x1007c108`.
- `0x10085acc`: global slot holding the engine interface object pointer
  (`&DAT_035767c8`). AI reads it as
  `engine = [0x10085acc]; vtable = [engine]; call [vtable + off]`.
- `0x10085524`: global AI context pointer, allocated by AI `vtable+0x00`
  (`0x10002860`, 0x68 bytes).

### 1.2 AI interface vtable (`0x1007c108`) - offsets used by EXE

Offsets not listed are unclassified or unused by the script wrappers traced
here. Pointers are confirmed from the table; roles are confirmed where a
caller is named.

| Offset | Function VA | Role / caller |
|---:|---|---|
| `0x00` | `0x10002860` | Construct/allocate global AI context `0x10085524`; called through EXE `0x00689c50`. |
| `0x04` | `0x100029a0` | Destroy context/listing. |
| `0x08` | `0x10002a00` | Stub (`ret`). |
| `0x0c` | `0x100162e0` | Debug overlay/scripted visual routine (engine text/sprite calls). |
| `0x10` | `0x10002da0` | Per-frame AI update: `(ai, mapHandle, dt)`. Called from EXE wrapper near `0x00589ff2`, `0x0058a050`, `0x0058a0a1`. |
| `0x14` | `0x1000e970` | AI console/command interpreter. Contains all `USEAGE:` debug strings (`peacespell`, `action`, `wander`, `combatengager`, etc.). |
| `0x1c` | `0x10003f60` | Create/reset AI map (`width-1`, `height-1`), returns map handle stored at `0x034fa71c`. |
| `0x20` | `0x10004000` | Map setup step 2/terrain finalization (called by level activation). |
| `0x24` | `0x10003cc0` | Set one map cell surface: `(map, x, y, category, paramA, paramB)`. |
| `0x28` | `0x10003d20` | Map cell pass finalize (stub-like, 3 instructions). |
| `0x2c` | `0x10003f20` | Per-cell special pass (walls/hard collision/slopes). |
| `0x30` | `0x10003d30` | Load `pathfind.tyy` / `pathfind.tyz` or build fallback; finalize map. |
| `0x80` | `0x10004320` | Called by `KillC` cleanup helper `0x005f5d24` with `(actor, -1)`. |
| `0xa0` | `0x10004710` | Called by EXE script helper `0x005f7734`. |
| `0xa4` | `0x10006e50` | Damage notification from `0x0045e1ac`: calls current controller vtable `+0x34`, then `FUN_1005a6f0(actor, "nobody")` (string at `0x100811bc`). |
| `0xa8` | `0x1000a780` | Hurt/death animation code from `0x0045e1ac`; arguments `(actor, code)` where EXE passes `0,2,3,4,5,6,7`. Clears controllers unless actor kind `+0x13c == 4`, stores `actor+0x120=1`, `actor+0x124=code`. |
| `0xb0` | `0x10004620` | Controller cleanup/cancel helper (frees `+0x130`, `+0x12c`, `+0x134`); called from G7 handlers. |
| `0xb4` | `0x100046e0` | Busy/guard query used by all attack/controller commands; nonzero rejects the new command (`0x10004940`, `0x10005480`, `0x10007f50`, `0x10008000`, `0x10008090`, `0x10007100`). |
| `0xf0` | `0x1000ad40` | Called by EXE `LOCKED-` helper `0x5f77c0` (`world-load.md`); 17 instructions. Role likely lock/frozen query (**Open**). |
| `0xf4` | `0x10004730` | `MoveC` target movement, called via EXE helper `0x5ca7f0` (`call [edx+0xf4]` at `0x5ca8ea`). |
| `0xf8` | `0x100047b0` | `MoveCDir`, via `0x5ca230` (`0x5ca33e`). |
| `0xfc` | `0x10004840` | `MoveC_1tel`, via `0x5ca430` (`0x5ca5c3`). |
| `0x124` | `0x10004940` | `AttackDemo` (attacker actor only). |
| `0x128` | `0x10004f50` | `AttackDemo2` (also used inside conditional wrappers `AttackDemoIfProvoked`, `WanderButAttack...`). |
| `0x13c` | `0x10007f50` | `Engage` by target character name: `(actor, targetName, radiusFloat)`. |
| `0x140` | `0x10008000` | `EngagePoint` / `Engage` fallback when target has no live character: `(actor, x, y, radiusFloat)`. |
| `0x144` | `0x10008090` | `Follow`: `(actor, targetName, 500.0f)`. |
| `0x174` | `0x10006c60` | Controller filter helper called by G7 filter/wander helpers. |
| `0x17c` | `0x10006d90` | Push/attach 8-byte guard controller at `actor+0x130`; calls AI vtable `+0xb4`. |
| `0x188` | `0x10007100` | Reset actor to wander controller; called by `Wander`/`WanderNotFar` helper `0x5f7c3c` and G7 helpers. |
| `0x1a4` | `0x10009860` | Query helper called from EXE `0x00416940`, `0x0044f588`, `0x004f9a0b`, `0x005f8d2d`. |
| `0x1a8` | `0x100083a0` | Clear/free current controller at `actor+0x130`. |
| `0x1ac` | `0x10008260` | Controller helper called during wander setup. |
| `0x1b0` | `0x10008300` | Controller helper. |
| `0x1b4` | `0x10007060` | Wrap current controller in 0x10-byte wrapper vtable `0x1007c9fc`. |
| `0x1b8` | `0x10006ef0` | Wrap controller with rectangle/limits `(actor, x, y, width, height)`. Used by `Wander` helpers. |
| `0x1bc` | `0x10006f70` | Controller helper. |
| `0x1c8` | `0x100083d0` | `is idle`: returns `*(int*)(actor+0x130) == 0`. Used by blocking `EngageAndFace` loops. |
| `0x1cc` | `0x1000a8c0` | Pop controller: returns `actor+0x130`, sets `actor+0x130 = 0`. |
| `0x1d0` | `0x1000a8e0` | Push raw controller pointer into `actor+0x130`. |
| `0x1d4` | `0x1000a920` | Stack/wrapper helper. |
| `0x1d8` | `0x1000a9e0` | Push controller behind a wrapper. |
| `0x1dc` | `0x1000aaa0` | Apply wrapper flag 1 to current controller. |
| `0x1e0` | `0x1000ab30` | Apply wrapper flag 2 to current controller. |
| `0x1e4` | `0x1000abc0` | Apply wrapper flag 0 to current controller. |
| `0x210` | `0x10009c40` | Save AI state to `_ai.sav` (called from EXE `0x00598190`). |
| `0x214` | `0x10009ed0` | Load AI state from `_ai.sav`. |
| `0x218` | `0x1000a0d0` | Create AI actor from EXE 0x44-byte physics/move object; returns actor handle stored at `char+0xb0`. |
| `0x228` | `0x100085d0` | Capture/sequence helper called from G7 `Capture` handlers (`0x5c55d8`..`0x5c605f`). |
| `0x24c` | `0x1000a710` | Query weapon/model slot count; used after actor creation at `0x582c07`. |
| `0x250` | `0x1000a730` | Query slot index at `0x582c2e`. |
| `0x25c` | `0x1000a600` | Returns `*(int*)(actor+0x13c)` (actor kind/category). Engine damage wrapper `0x530dc0` compares `4` and `2`. |
| `0x264` | `0x1000a630` | String lookup in type table; `0x268` `0x1000a660` copies it. |
| `0x26c` | `0x1000a6b0` | Query counter/state; used by `FUN_0045cca4`. |
| `0x2cc` | `0x10006e80` | Called from G7 preamble `0x5c42f2`; calls `FUN_1005a6f0(actor, "nobody"?)`. |
| `0x2d0` | `0x10005480` | `StaticAttack`. |
| `0x2d4` | `0x100062e0` | `MeleeAttack`. |
| `0x2e8` | `0x10005940` | `StaticMeleeAttack`. |
| `0x358` | `0x100067a0` | `MeleeAttackBlands`. |
| `0x35c` | `0x10005e10` | `StaticMeleeAttackBlands`. |

The full 218-entry dump can be regenerated with `ai_combat_Scan.java
vt:0x1007c108:218`.

### 1.3 Engine-side callbacks (`0x6b8a50`) used by AI

| Offset | EXE VA | Role from AI call sites |
|---:|---|---|
| `0x0c` | `0x0052ede0` | Called by AI `0x1003e9a4`.. |
| `0x28` | `0x0052f610` | Coordinate/text helper (`0x100162e0`). |
| `0x44` | `0x0052fb30` | Draw color/text rectangle (GREEN/WHITE/YELLOW debug). |
| `0x50` | `0x00530320` | Key input test (`0x100162e0` tests key codes `0x24`/`0x25`). |
| `0x60` | `0x005303e0` | Per-object draw hook in tick (`0x10002da0`). |
| `0x9c` | `0x00530780` | Named lookup helper. |
| `0xb8` | `0x005307f0` | Color-selecting debug print; 29 AI call sites. |
| `0xc8` | `0x00530dc0` | Hit/contact response. Queries AI `vtable+0x25c(actor)`: if `4`, calls damage core `0x0045ac40` with base damage `50`, weights `(0, 1.0, 0.0)` then `0x0052bd3c`; if `2`, branches on actor name prefix `HR`/`EF`. |
| `0x140` | `0x00533590` | Stub/no-op (3 instructions). |
| `0x150` | `0x005339f0` | Stub/no-op. |
| `0x154` | `0x00533a00` | Stub/no-op. |
| `0x158` | `0x00533a10` | Helper called in collision/interface path. |
| `0x15c` | `0x00533bb0` | Query helper (`0x100162e0`). |
| `0x160` | `0x00681fa0` | AI warning log: `"%.40s(%d): Warning! ai (%.40s)."`. |
| `0x17c` | `0x00533db0` | Animation/model array count from actor model handle. |
| `0x180` | `0x00533e70` | Second animation/model count/query. |
| `0x184` | `0x00533f30` | Animation/model frame/capture data reader (uses names such as `shortsword`). |
| `0x188` | `0x005341f0` | Query count of animation/damage nodes; returns count, filled by `+0x18c`. |
| `0x18c` | `0x00534280` | Per-node data query (10 out arguments) used by all attack setup routines. |
| `0x194` | `0x005344a0` | Stub called between outer substeps. |
| `0x198` | `0x005344b0` | Hit/contact damage response. Looks up owner index from object in table `0x3537640` (stride `0x18`), then calls damage core `0x0045ac40` with base damage `30`, weights ST0=`0.1`, stack1=`0.1`, stack2=`0.8`. |
| `0x19c` | `0x00534540` | Stub. |
| `0x1a0` | `0x00534550` | Stub. |
| `0x1a4` | `0x00534560` | Calls `0x00534a80`. |
| `0x1a8` | `0x00534570` | Called by `FUN_10018de0` collision result. |
| `0x1b0` | `0x00534620` | Name-prefix check `S`/`B`/`E` + player index. |
| `0x1b4` | `0x00534680` | Reads `char+0x1cc` (unique character id/slot). |
| `0x1b8` | `0x005346a0` | Calls `0x0052bd3c`. |

## 2. Map, navigation, and pathfinding setup

EXE level activation `0x0058f810` feeds the AI map:

1. `AI+0x1c(width-1, height-1)` returns map handle `0x034fa71c`.
2. For each cell it derives category/paramA/paramB from `hcoll.dat`,
   `invis.dat`, `tile+0x2a`, and `.spt` plane type/thresholds (see
   `docs/notes/map-format.md` and `ghidra/notes/world-load.md`), then calls
   `AI+0x24(map, x, y, category, paramA, paramB)`.
3. Calls `AI+0x28(map)`.
4. Second cell pass calls `AI+0x2c(map, x, y)` for `invis != 0`, `hcoll != 0`,
   or slope tiles with plane height offset `< 350`.
5. Calls `AI+0x30(map)`.

### 2.1 `AI+0x30` (`0x10003d30`) and `pathfind.tyy` / `pathfind.tyz`

**Confirmed** from `0x10003d30`:

- `DAT_10085ad0` selects temporary files (`temppathfind.tyy/.tyz`) when
  nonzero.
- Context flag byte `[DAT_10085524+0x18] & 4` selects the "load existing
  pathfind file" branch when a file is found by `FUN_10031f80(path)`.
- Preferred names: `pathfind.tyy` (`0x10081108`) and `pathfind.tyz`
  (`0x1008114c`). Fallback path names exist at `0x10081118`/`0x1008115c`;
  error/temporary names at `0x10081128`/`0x1008116c` and
  `0x100810f4`/`0x10081138`.
- On the no-file path it builds the grid procedurally:
  - `FUN_10031010(map)`, then `FUN_100311a0(map)` (fallback loader/style).
  - Allocates a `0x94`-byte navigation object at `map+0x38` through
    `FUN_10032fa0(obj, 3000, 3000, 3000)`.
  - Sets fields `obj+0x88 = 0x43`, `obj+0x8c = &LAB_10060570`.
  - Calls `FUN_100631a0(map)`, `FUN_100330d0(obj)`.
  - For `i = 0 .. map+0x0c - 1`, feeds each `0x30`-byte cell record at
    `map+0x2c` into `FUN_100333b0(obj, cell)` then `FUN_100333e0(obj)`.
  - Calls `FUN_10060600(map)`.
  - Loads/writes `pathfind.tyz` through `FUN_10033bd0` / `FUN_10033680` /
    `FUN_10033b70`.
- On the file branch it uses Windows file-mapping helpers `0x10031c40` /
  `0x10031e70` / `0x10031f20` / `0x10031c50` and `FUN_10031260(map)`.

The exact `pathfind.tyy` / `pathfind.tyz` byte layout is **Open** (see
`docs/notes/map-format.md`). `ai.dll` source-path strings in the debug tables
include `E:\rpgai\ai.cpp` and `E:\rpgai\pathmaker.cpp` (**Confirmed** string
constants).

## 3. AI tick

### 3.1 Entry from EXE

EXE calls `AI+0x10(ai, mapHandle, dt)` from frame/editor wrappers near
`0x00589ff2`, `0x0058a050`, `0x0058a0a1`. The normal path computes `dt` from
timer globals (`0x006b8604`, `0x006b83c8`) and clamps it to constants around
`0x0368f060..0x0368f0a0`; debug paths call with fixed `dt` values `0.5f`
(`0x3f000000`) and `0.04f` (`0x3d23d70a`) and set `[0x355912c]` to `4`/`1`.

### 3.2 `AI+0x10` (`0x10002da0`) flow

**Confirmed** from `0x10002da0`:

1. `FUN_1005e480()`.
2. If `DAT_10085b4c != 0`, override `dt = DAT_10085b50`.
3. Add `dt` to the double timer at `context+0x10` (`DAT_10085524+0x10`).
4. Loop over the AI-side timed list around `DAT_10085b20` /
   `DAT_10085b98..0x10085bc0`; if an entry exists and its three floats are
   not all `0.0`, call engine callback `+0x60(engine, obj, f0, f1, f2)`.
5. Choose outer substep count `n` from `dt` using constants at
   `0x1007c498` (double `0.1` = `0x3fb999999999999a`) and `0x1007c4a0`
   (`120.0f`): `step = dt / n` is reduced until the `context+0x24 < 2 *
   (step * 120.0f)` test passes; stores `step` in `_DAT_10085a8c`. Exact
   variable meaning of `context+0x24` is **Open**.
6. Repeat `n` outer substeps:
   - If not first substep, call engine stub `+0x194(engine)`.
   - Register callback dispatch lists on `map+0x44` via `FUN_1000cda0`
     (`0x10002430`, `0x10002620`, `0x10002630`, `0x10002640`, `0x10002650`).
   - Run `FUN_10002660` on each `map+0x44` list item.
   - Compute inner substep count `DAT_10085528` from `step` and constant
     `_DAT_1007c498`; `step2 = step / innerCount`.
   - Repeat inner substeps: for each `map+0x44` item call `FUN_10002720`,
     then `FUN_1001a4b0(map, step2)`, then `FUN_100023e0`, then
     `FUN_10002490`.
7. Clear per-frame fields on `map+0x3c` list items (`+0x7c,+0x80,+0x8c,+0x90`),
   free that list via `FUN_10038870`, call `FUN_1005e490()`.

### 3.3 A single simulation substep: `FUN_1001a4b0(map, dt)`

**Confirmed** from `0x1001a4b0`. It sets globals `DAT_100a5cdc = map`,
`DAT_100a5c38 = map`, `DAT_100a5c40 = [map+0x54]`, `_DAT_100a5c44 = dt`.
Order of passes:

1. Clear `item+0x48` for all items in `map+0x54`.
2. For each item in `map+0x3c`: `FUN_100186e0(item)` — applies three
   per-substep rate fields (`item+0x7c,+0x80,+0x8c` * dt) via virtual methods
   `+0x10,+0x14,+0x18`, and if it has pending vector/impulse fields it
   enqueues the item into `map+0x54` (`FUN_10038830` node attached at
   `item+0x40`).
3. For each item in `map+0x54`, in this exact order:
   - `FUN_10019550(item)`: if `item+0x58 & 1`, free node `item+0x40` and zero
     fields `+0x5c,+0x60,+0x68,+0x6c,+0x70`, and `+0x40`/`+0x48`.
   - `FUN_1001ba60(item)`: if `item+0x58 & 2/4/8`, zero pairs of fields
     (`+0x5c/+0x68`, `+0x60/+0x6c`, `+0x64/+0x70`).
   - `FUN_100195b0(item)`: if all six vector floats are `0.0` and
     `item+0x58` conditions hold, free `item+0x40` and zero the same fields.
   - Virtual `(**(code**)(*item+0x48))()`.
   - `FUN_100197c0(item)`: add rounded velocity `item+0x5c,+0x60` into
     position object `item+0x28`? (decomp uses `item[10]` = `+0x28` pointer;
     calls virtual `+0x30` with integer result).
   - `FUN_10019860(item)`: same for second velocity pair `+0x68,+0x6c`.
   - `FUN_1001ba00(item)`: facing turn limiter using flags `item+0x58 & 0x10`.
   - `FUN_1001a6a0(item)`: AABB overlap test against `[map+0x34]` item;
     sets `item+0x50/+0x54 = 1` on overlap, else invokes virtual callbacks.
   - `FUN_10018de0(item)`: collision callback dispatch (see section 5.4).
   - `FUN_1001a0b0(item)`: integrate planar motion, terrain-constrained
     step (`FUN_10036680`), clamp speed using constants `256.0` and
     `0.0030676366`/`0.5`, AABB check, then callbacks.
   - `FUN_10018c90(item)`.
   - `FUN_100197a0(item)`: zero `+0x5c,+0x60,+0x64,+0x68,+0x6c,+0x70`.
   - `FUN_10019640(item)`: if `item+0x50 != 0`, finish callback (`+0x4c`) and
     call `FUN_10040ea0`/`FUN_10040dc0` (AI-visible surface event), else
     `FUN_10018580` and clear `item+0x40` when `item+0x0c..+0x14` equals
     `item+0x18..+0x20`.

The object type of `map+0x54` items is a moving collision/actor proxy;
**Likely** actor and animated model controllers are driven through virtual
method `+0x48` and `+0x30` calls. Exact per-class mapping is **Open**.

## 4. AI actors, controllers, goals, and script delegation

### 4.1 EXE character object and AI actor

Global character array: `DAT_03565ad2c`? Exact symbol used by EXE:
`(&DAT_0365ad2c)[index]`, count `DAT_03575f3c`. Each pointer refers to a
`0x1d0`-byte character object (confirmed in `0x005c9640` allocation and
`0x0059b0f0`).

| Character offset | Type | Meaning (evidence) |
|---:|---|---|
| `+0x00` | `char[]` | Character id/name (used by case-insensitive scan `0x6aa3d0`). |
| `+0x24` | `u16` | Level. Read by `0x466154`: level-indexed damage variance table `0x6b8260 + level*4`, clamp loop above 69. |
| `+0x2c` | `i16` | Current HP. Checked as zero for dead; set by `SetHP`; decremented in `0x45e1ac`. |
| `+0x2e` | `i16` | Max/reset HP. Player respawn path copies `+0x2e` to `+0x2c` at `0x45e2c6`; `HealCharacter` helper `0x5f68f4` does the same. |
| `+0x39` | `u8` | Blood/hit FX style `1..5` used in `0x45e1ac` alive branch. |
| `+0x3c` etc | `i16` + 3 `f32` | Four defensive stat groups (see section 5.3): group 0 at `+0x3c/+0x40/+0x44/+0x48`; group 1 at `+0x4e/+0x50/+0x54/+0x58`; group 2 at `+0x5e/+0x60/+0x64/+0x68`; group 3 at `+0x6e/+0x70/+0x74/+0x78`. |
| `+0x98..+0xa0` | `f32` | Elemental scaling values read by elemental damage cores (e.g. Air path `0x45a438` uses `+0x98`). |
| `+0xa8` | flags | bit `0x01` = damaged flag (`DAMAGED-`; cleared by `0x458b94`), bit `0x02` = skip gore/blood/damage-FX (`0x45e1ac` player guard; damage cores test it before `0x45beb8`). |
| `+0xac` | ptr | EXE `0x44`-byte movement/physics object. Fields `+0x0c u16` character index, `+0x14 u16` world X, `+0x16 u16` world Y (confirmed in `docs/notes/map-format.md` / `ghidra/notes/world-load.md`). |
| `+0xb0` | ptr | AI actor handle (created through `AI+0x218`). |
| `+0x174` | ptr | Equipped weapon/item runtime pointer used by EXE weapon damage `0x415a0c`. |
| `+0x1cc` | `i32` | Unique character id/slot (read through engine `+0x1b4`; save records end `10000..10003` for party). |

AI actor object is allocated by `0x1000a0d0` (`AI+0x218`) as `0x1e0` bytes via
`FUN_1000dfb0(0x1e0)` and initialized by `FUN_10051a60(actor, physicsObj)`.

| AI actor offset | Meaning (evidence) |
|---:|---|
| `+0x114` | List node pointer (`FUN_10038830`) attached to `world+0x48`. |
| `+0x118` | List node pointer attached to `world+0x1c` list. |
| `+0x11c` | EXE `0x44`-byte physics/move object pointer (`char+0xac`). Passed to engine model/animation callbacks. |
| `+0x120` | Flag set by `AI+0xa8` (0x1000a780) to `1` on hurt/death animation request. |
| `+0x124` | Value passed to `AI+0xa8` (hurt/death animation code). |
| `+0x12c/+0x130/+0x134` | Controller-related pointers. `+0x130` is the active controller pointer (zero = idle). |
| `+0x13c` | Actor kind/state integer returned by `AI+0x25c` (`0x1000a600`). Engine impact wrappers branch on `4` (damage) and `2` (script/FX branch). |
| `+0x94` | Optional overlay/scale helper allocated by `FUN_10052fc0` only when actor or physics scale values differ from 1.0 or offset values differ from 0.0. |
| `+0xe0/+0xe2` | Cached 16-bit coordinates updated by `AI+0xb0` (`0x10004620`) from `FUN_10059f00`/`FUN_10059f30`. |
| `+0x114..+0x1dc` | Extra controller/action slots and lists (many fields zero-initialized in `0x10051a60`). |

EXE `0x00582be4` creates an AI actor through `0x5837e0` and stores its return
at `char+0xb0`. EXE `0x0059838d` restores actors on load by calling
`AI+0x218(engine?, char+0xac)` and storing the result in `char+0xb0`.

### 4.2 Controller stack (`actor+0x130`)

Controllers are small C++ objects with a vtable at `+0x00`. The base controller
constructor is `FUN_1001f3c0` (vtable `0x1007d904`; secondary pointer at `+0x04`
to `0x1007d900`). Base field initialization:

| Offset | Value / meaning |
|---:|---|
| `+0x04` | Link/list helper (`FUN_1004f300`). |
| `+0x2c/+0x2e` | `u16` destination/cell coordinates passed to constructor (0,0 for wander). |
| `+0x38` | `float` speed: `[DAT_100a5c00+0x1c] * 2000.0` (`0x1007d974`). |
| `+0x3c` | `1` (initial state/active flag). |
| `+0x70` | `20.0f` (`0x41a00000`). |
| `+0x78` | `float` second speed: `[DAT_100a5c00+0x1c] * 2500.0` (`0x1007d978`). |

Base vtable `0x1007d904` methods (selected):

- `+0x00 = 0x1002e870` destructor.
- `+0x04 = 0x100201b0` reset: clears fields and calls virtual `+0x68`.
- `+0x08 = 0x1001f110` reset/free subfields.
- `+0x10 = 0x100201f0` **movement/arrival update**: builds a movement
  command list using `FUN_1006ea20`, `FUN_1006eb20`, `FUN_1002c630` with
  path/arrival thresholds (`70.0f` = `0x42700000`, `0.349...` =
  `0x3eb2b3ea`), cleans up sub-objects when arrived.
- `+0x18 = 0x10020470` **path/controller advance**: checks controller
  sub-path state, requests next path segment (`FUN_1001ff50`), uses global
  time `context+0x10` and a wait constant `_DAT_1007d9f0 = 0.0f`, calls
  sub-object vtable `+0x18`, or `+0x6c` when path ends.
- `+0x24 = 0x100206d0` completion/callback dispatch (delegates to object at
  `+0x20` or globals `DAT_100a5d7c` / `FUN_10057dc0`).
- `+0x30 = 0x1000d220` stub `return 0` (likely default callback).
- `+0x40/+0x44` etc are mostly trivial return stubs.

Derived controller classes confirmed by constructors:

| Class | Size | Constructor | Vtable | Notes |
|---|---:|---|---|---|
| Engage/approach | `0xa0` | `0x10020890` | `0x1007d9fc` | Created by `AI+0x13c` / `AI+0x140`. Fields `+0x80..+0x98`: destination/arrival state and path helper (`FUN_1004f300` at `+0x98`). Overrides `+0x10=0x10020cf0` (arrival state check / calls base update), `+0x18=0x10020d30` (launches path request `FUN_10020a40` then continues), `+0x24=0x10020d60` (arrival callback). `FUN_10020a40` requests path data via `FUN_1001b1b0` / `FUN_10062030` with destination and threshold, using `FUN_1001f110` cleanup. |
| Wander | `0x98` | `0x100210d0` | `0x1007da70` | Created by `AI+0x188` (`0x10007100`). Overrides `+0x10=0x100215c0`, `+0x18=0x10021600` (calls `FUN_10021220`), `+0x24=0x10021640`; fields `+0x80..+0x90`. |
| Follow | `0x50` + wrapper | `0x10022fa0` / `0x10008090` | `0x1007ccd0` / wrapper `0x1007cc68` | `AI+0x144`. Stores target name string copied from input. |
| Guard/filter wrapper | `0x10` | `0x10007060` | `0x1007c9fc` | `AI+0x1b4`; holds inner controller at `+0x08`. |
| Attack action controllers | `0x2c`/`0x80`/`0x14`/`0x20` | `0x10026900`, `0x10004940`, etc. | `0x1007c534`, `0x1007c5b0`, `0x1007c54c`, `0x1007c4d0`, `0x1007c6f0`, `0x1007c708` | Installed on `actor+0x130` by attack commands. |

Controller-stack rules:

- `AI+0xb4` (`0x100046e0`) is the busy guard used before setting a new
  controller in attack/engage/follow/wander commands.
- `AI+0x1c8` (`0x100083d0`) is "idle" = `actor+0x130 == 0`.
- `AI+0x1cc` (`0x1000a8c0`) pops and clears `actor+0x130`.
- `AI+0x1b4/+0x1b8/+0x1d0/+0x1d8/+0x1dc/+0x1e0/+0x1e4` push/wrap controller
  objects; wrappers keep the old controller in their `+0x08` slot and forward
  calls.
- `EngageAndFace` (`0x005f6dec`) and its follow-up helper `0x005f7028` spin in
  a blocking loop calling EXE frame helper `0x005edbd4` until `AI+0x1c8`
  reports idle (or timeout globals). This is a script-thread stall, not an AI
  timer.

### 4.3 Script command -> AI vtable dispatch

G4 handlers (EXE script group `0x005eb490`):

| Script command | Handler VA(s) | EXE helper | AI call |
|---|---|---|---|
| `Engage` 3/4 tokens | `0x005ed3d9`, `0x005ed410` | `0x005f749c` | `AI+0x13c(actor, targetName, radius)` or `AI+0x140(actor, x, y, radius)` if target path not live |
| `EngageAndFace` 3/4 | `0x005ed43c`, `0x005ed473` | `0x005f6dec` | Calls `0x005f749c` then blocking idle loop (`0x005edbd4`) |
| `EngagePoint` | `0x005ed5f1` | `0x005f7d4c` | `AI+0x140(actor, x, y, radius)` from name table `0x03571340` (`0x4c` stride) |
| `Follow` 2/3 | `0x005ece90`, `0x005eceb7` | `0x005f7608` | `AI+0x144(actor, targetName, 500.0f)` |
| `Wander` 2/4 | `0x005ed5be`, `0x005ed53f` | `0x005f7c3c` with flag 0 | `AI+0x188(actor)` then `AI+0x1b8(actor, curX, curY, a<<8, b<<8)` |
| `WanderNotFar` 2/4 | `0x005ed588`, `0x005ed4f3` | `0x005f7c3c` with flag 1 | Same as `Wander` |
| `KillC` | `0x005ed739` | `0x004d92d4`, `0x005f5d24` | Character table cleanup; `AI+0x80(actor, -1)` through `0x005f5d24` |
| `PlaceC` | `0x005ed765`, `0x005ed78f` | `0x005f620c` / `0x005f625c` | Creates/restores character; eventually `AI+0x14c` |
| `Capture` | `0x005ed2b7` | `0x005f6328` | Sequence/capture handling; uses `0x00615a4c` wait loop |

G7 handlers (EXE script group `0x005c4130`):

| Script command | Handler VA | EXE helper | AI call / action |
|---|---|---|---|
| `AttackDemo` 1/2 tokens | `0x005c4575`, `0x005c45d5` | `0x005cb580` | `AI+0x124(actor)` |
| `AttackDemo2` | `0x005c4635` | `0x005cb4f0` | `AI+0x128(actor)` |
| `StaticAttack` | `0x005c4695` | `0x005cb460` | `AI+0x2d0(actor)` |
| `MeleeAttack` | `0x005c46f5` | `0x005cb3d0` | `AI+0x2d4(actor)` |
| `StaticMeleeAttack` | `0x005c4755` | `0x005cb340` | `AI+0x2e8(actor)` |
| `MeleeAttackBlands` | `0x005c47b5` | `0x005cb2b0` | `AI+0x358(actor)` |
| `StaticMeleeAttackBlands` | `0x005c4815` | `0x005cb220` | `AI+0x35c(actor)` |
| `AttackDemoIfProvoked` | `0x005c44b5` | `0x005caaf0` | Guard/condition wrapper then `AI+0x128`; uses `+0x17c,+0x1cc,+0x1d8,+0x1b8,+0x188` |
| `WanderButAttackOnSight` | `0x005c4335` | `0x005cb120` | Wander then conditional attack (`AI+0x188,+0x1b8,+0x1cc,+0x128,+0x174`) |
| `RestrictedWanderButAttackOnSight`/`IfProvoked` | `0x005c4395`, `0x005c4455` | `0x005cafa0`, `0x005cac20` | Same pattern with restriction flag |
| `WanderButAttackIfProvoked` | `0x005c43f5` | `0x005cae30` | Same pattern |
| `BrigandControl6` | `0x005c4515` | `0x005ca910` | Same controller/filter pattern |
| `MoveC` / `MoveCDir` / `MoveC_1tel` | `0x005c9099`/`0x005c90e5`, `0x005c900e`/`0x005c905a`, `0x005c9124`/`0x005c9177` | `0x005ca7f0`, `0x005ca230`, `0x005ca430` | `AI+0xf4`, `+0xf8`, `+0xfc` |
| `WaitUntilDamaged` | `0x005c4ddf` | `0x005c9a50` | Controller/flag query; uses AI `+0xb0/+0x174...` wrapper family |
| `AddFilter` / `Filter` / `PushControl` / `PopControl` family | G7 handlers | `0x005c6xxx..0x005c7xxx` | Stack/wrapper commands through `AI+0x174,+0x188,+0x1b8,+0x1cc,+0x1d8` |

Control-predicate handlers (from `ghidra/notes/vm-runtime.md`):

- `ISDEAD-<char>` handler `0x5f1370`; `DAMAGED-<char>` `0x5f2940` (flag
  `char+0xa8 & 1`; `ClearDamaged` calls `0x458b94` to clear bit 0);
  `INCOMBAT-<char>` `0x5f2a00`; `HPLESSTHAN-<char>-<var>` `0x5f2af0`;
  `LOCKED-<char>` `0x5f3d80` -> AI `+0xf0`; candidate handlers `CANBEHIT-`
  `0x5f3e40`, `ISFROZEN-` `0x5f3f00` (not registered in the main list).

## 5. Combat

### 5.1 Attack command setup (AI side)

All seven attack commands (`0x10004940`, `0x10004f50`, `0x10005480`,
`0x100062e0`, `0x10005940`, `0x100067a0`, `0x10005e10`) share this structure
(**Confirmed**):

1. Call `AI vtable+0xb4` (`0x100046e0`) with `(ai, actor)`; nonzero return
   aborts (actor is already busy/guarded).
2. If `actor+0x130 != 0`, call its destructor `(**(code**)(**ctrl))(1)`.
3. Call `FUN_100180a0(actor)` to clear/prepare the actor action slots.
4. Allocate controller object(s) (`FUN_1000dfb0`):
   - `0x80`-byte action object from `FUN_10026900` (with `+0x10 = 1`),
   - optional `0x14`-byte object with vtable `0x1007c5b0` (AttackDemo),
   - optional `0x20`-byte object with vtable `0x1007c54c` carrying animation
     capture pointers and cooldowns `0x44960000` (`1200.0f`) and
     `0x451c4000` (`2500.0f`),
   - `0x2c`-byte object with vtable `0x1007c534` (list of animation frames
     from engine `+0x17c/+0x180/+0x184/+0x188/+0x18c`),
   - `0x7a5`/`0x4b8`-byte attack state object from `FUN_10026900`.
5. Query the actor model through engine callbacks:
   - `handle = engine[0] (ai, actor+0x11c)` — convert move object to model.
   - `engine+0x17c(handle)` returns node count.
   - `engine+0x180(handle)` returns second count/ID.
   - For each node call `engine+0x184(...)` to read keyframe/capture fields.
   - `engine+0x188(handle)` returns second-stage node count; for each node
     `engine+0x18c(...)` returns 10 values stored in `0x24`-byte records.
6. Install the new controller at `actor+0x130`; optionally wrap it with
   `AI+0x1b8` or `AI+0x17c` in the conditional G7 commands.
7. `AttackDemo`/`AttackDemo2` additionally call `AI+0x188(handle)`-style
   engine transformation and copy strings from engine node records.

Attack controllers use these vtables:

- `0x1007c534` (frame/node list action): `+0x00=0x1000d3c0`,
  `+0x04=0x1000d390`, `+0x08=0x1004eb00`, `+0x0c=0x1004ecf0`,
  `+0x10=0x1000d3a0`, `+0x18=0x1004ecd0`, `+0x24=0x1000d1c0`,
  `+0x34=0x1002b4c0`, `+0x40=0x1002b550`.
- `0x1007c5b0`: `+0x00=0x1000d2c0`, `+0x04=0x1000d380`,
  `+0x08=0x100688e0`, `+0x0c=0x1000d370`, `+0x10=0x10068940`,
  `+0x18=0x10068a30`, `+0x1c=0x1000cf30`.
- `0x1007c54c`: wrapper/delay object (`+0x08=0x1002b4c0`,
  `+0x18=0x1002b550`, `+0x0c=0x1000d110`, `+0x10=0x1000d120`).
- `0x1007c4d0`: secondary callback/handler used by all attack variants.
- `0x1007c6f0`/`0x1007c708`: variant-specific attack callback objects
  (`MeleeAttack` vs BLands variants).

Damage type (normal/fire/earth/water/air/spirit) is not stored in the attack
command; it comes from the scripted damage commands or collision payload.

### 5.2 Attack hit detection and damage entry

Hit events are collision-driven, not frame-event scripted:

1. `FUN_1001a4b0` runs `FUN_10018de0(param_1)` per moving object each inner
   substep.
2. `FUN_10018de0` calls `FUN_10018c90(param_1)` to set up a collision test
   (stores four 16-bit coords in globals `DAT_100a5cac..DAT_100a5cb8` from
   `param_1` vtable calls `+0x34,+0x38,+0x3c,+0x40`). If a contact occurs
   (`param_1[0x14] != 0`), it dispatches:
   - if `param_1[1] == 0` and `param_1[0xd] != 0` (secondary target):
     - callback with `DAT_100a5d1c+4` -> engine `+0x19c(engine, model, other)`
     - callback with `DAT_100a5d1c+0x34` -> engine `+0x1a0(engine, model,
       otherModel)`
   - if `param_1[1] != 0` (primary target):
     - with `DAT_100a5d1c+4` -> engine `+0x150(engine, model, other)`
     - with `DAT_100a5d1c+0x34` -> engine `+0x198(engine, model,
       otherModel)`.
3. Engine `+0x198` (`0x005344b0`) finds the owner character index from the
   collision argument table `0x03537640` (stride `0x18`, first `i16` is
   character index) and calls `0x0045ac40` with:
   - attacker char index = `-1` (no attacker credit on this path),
   - target char index from `arg3+0x0c` (the `0x44`-byte physics object's
     character index),
   - base damage = `30`,
   - stack weights = `0.1f` first stack arg, `0.8f` second stack arg,
   - x87 weight ST0 = `0.1f`.
   `0x0045ac40` is called with `edx = target index`, `eax = 0xffffffff`,
   `ecx = 30`, `ST0 = 0.1f`, stack floats `[esp+0x10]=0.1f`,
   `[esp+0x14]=0.8f`.
4. Engine `+0xc8` (`0x00530dc0`) is a second contact response:
   - Queries `AI+0x25c(actor)` (actor `+0x13c`).
   - If result `== 4`, calls `0x0045ac40` with `eax = targetIndex`,
     `edx = sourceIndex`, `ecx = 50`, ST0 = `0.0f`,
     `[esp+0x10] = 1.0f`, `[esp+0x14] = 0.0f`, then calls `0x0052bd3c`.
   - If result `== 2`, branches on target name prefix `HR`/`EF` and calls
     `0x534c2c` / `0x534dec` / `0x534fac`, then `0x0052bd3c`.
   Exact semantic distinction between the `+0x198` and `+0xc8` contact paths
   is **Open** (likely different collision shape classes: weapon/person vs
   projectile/fire/trap).

### 5.3 Damage formula (`0x0045ac40` -> `0x0045ce20`)

`0x0045ac40` is the "armored" damage core:

```
void damage_core(attackerIdx = EAX, targetIdx = EDX, baseDamage = ECX,
                 weightST0 = ST0, weightS1 = [caller esp+0x10],
                 weightS2 = [caller esp+0x14])
```

Confirmed behavior:

1. If `target.HP (+0x2c) == 0`, return.
2. `dmg = FUN_0045ce20(targetIdx = EAX, mode = 1, baseDamage = ECX)` with
   the same three weights. (Note: the target index is passed in EAX; the
   defense/level tables are read from the **target** character.)
3. Locate target world tile from `char+0xac` (`+0x14` X, `+0x16` Y), run the
   same slope-plane check used by `0x45b3f8`, then:
   - if target does not have `char+0xa8 & 2`, call `0x0045beb8` (hit/blood
     particle spawn);
   - if attacker index equals player index `DAT_006b80dc`, set
     `DAT_03557b1c = 1`;
   - call `0x0045e1ac(targetIdx = EBX, effectType = 0xb, ecx = 0,
     stackDamage = dmg)` where `dmg` is already negative;
   - clear `DAT_03557b1c`;
   - call `0x004693fc(attackerIdx, originalBaseDamage)` (aggro/credit helper
     hypothesis).

`0x0045ce20` formula (**Confirmed** structure; variable names chosen):

Inputs: `targetIdx = EAX`, `mode = EDX (0..3)`, `base = ECX`,
`w_st0 = x87 ST0`, `w_s1 = stack arg 1`, `w_s2 = stack arg 2`.

1. If global `0x03557ba4 != 0` (NA/no-armor flag), return `-base`
   immediately. NA damage wrappers set this flag to `1` around the call.
2. Compute level-based variance range:
   - `level = (s16)target[+0x24]` (table indexed by level; for level > 69
     the code falls back to fixed table entries around `0x6b8260` plus
     `[_DAT_006b8374 - _DAT_006b8370]` per excess level; exact table base is
     `0x6b8260 + level*4`, clamp `0x45`).
   - `R = (int) FUN_00466154(targetIdx)`.
3. First RNG call (variance):
   - `d0 = base - (int)((float)R * (float)_rand() * 0x38000000)` where
     `0x38000000 = 2^-15 = 3.0517578125e-05`.
4. Split into three channels using weights:
   - `C0_base = d0 * w_st0`
   - `C1_base = d0 * w_s2`
   - `C2_base = d0 * w_s1`
   (mapping confirmed by decomp `dVar3`/`dVar6`/`dVar7` in
   `0x0045ce20.c`; the three weights are not equal in general).
5. Read defense group selected by `mode` from the **target** character:
   - mode 0: `s = s16[+0x3c]`, `f0=[+0x40]`, `f1=[+0x44]`, `f2=[+0x48]`
   - mode 1: `s = s16[+0x4e]`, `f0=[+0x50]`, `f1=[+0x54]`, `f2=[+0x58]`
   - mode 2: `s = s16[+0x5e]`, `f0=[+0x60]`, `f1=[+0x64]`, `f2=[+0x68]`
   - mode 3: `s = s16[+0x6e]`, `f0=[+0x70]`, `f1=[+0x74]`, `f2=[+0x78]`
   All floats are `float32`; `s` is `int16` sign-extended.
6. For each channel `i = 0,1,2`:
   - `D_i = (float)(s * f_i * 0.5f)` (constant `0x3f000000 = 0.5f`).
   - `r_i = (int)((float)D_i * (float)_rand() * 2^-15)` (one further `_rand`
     call per channel).
   - `C_i = (C_i_base - r_i) - D_i`.
   - If `C_i < 0.0`, clamp `C_i = 0.0`.
7. `sum = C0 + C1 + C2`; convert to integer (truncate); return `-sum`.
8. `0x46945c` is called with the result/side-effect state (damage feedback
   into playback/UI; exact inputs partly lost in decomp, **Open**).

RNG call order per `0x45ce20` call: `FUN_00466154` (no rand) -> `_rand()` for
variance -> `_rand()` for channel 0 -> `_rand()` for channel 1 -> `_rand()`
for channel 2. All four calls use MSVC CRT `_rand()` (import/wrapper at
`0x006a857f`). The mode selection from EXE `0x41b4e0` (not the armored
collision path) is:

- If `FUN_0045cca4(target) == 0` (AI `+0x25c` -> `+0x26c` lookup returns 0),
  mode = 1.
- Else depends on damage-type argument `ebp`:
  - `0` -> mode 0,
  - `1..4` -> mode 2,
  - `5..10` -> mode 3,
  - `>= 11` -> mode 1.

`0x45ac40` always calls `0x45ce20` with mode 1. Therefore **mode 1 is the
verified path used by collision/melee damage**.

### 5.4 Scripted damage commands

G6 dispatch group handlers parse `(charName, amountString)`; amount is parsed
by `0x006aa0ea` (atoi) and passed in `EDX` with `charName` in `EAX`.

| Command | Handler VA | EXE core | Notes |
|---|---:|---|---|
| `SubtractHP` | `0x005c059a` | `0x00457f28` -> `0x0045e1ac` | Direct HP subtraction; no defense/variance. |
| `NormalDamage` | `0x005c05e8` | `0x00457ec8` -> `0x0045b3f8` | Flat normal damage; `0x45b3f8` negates amount and passes to `0x45e1ac`. |
| `FireDamage` | `0x005c0636` | `0x00457e58` -> `0x00480ce8` | Elemental core. |
| `EarthDamage` | `0x005c0684` | `0x00457de8` -> `0x00459c48` | Elemental core. |
| `WaterDamage` | `0x005c06d2` | `0x00457d78` -> `0x00459448` | Elemental core. |
| `AirDamage` | `0x005c0720` | `0x00457d08` -> `0x0045a438` | Elemental core; checks `target+0x98` float via `0x0045df48`. |
| `SpiritDamage` | `0x005c076e` | `0x00457c98` -> `0x005b38f8` | Elemental core. |
| `ClearDamaged` | `0x005c0a62` | `0x00458b94` | Clears `char+0xa8` bit 0. |
| `NormalDamageNA` | `0x005c07bc` | `0x00457c18` -> `0x0045b3f8` | Sets `0x03557ba4 = 1` around call. |
| `Fire/Earth/Water/Air/SpiritDamageNA` | `0x005c080a`..`0x005c0942` | same cores | Set `0x03557ba4 = 1`; NA = bypass defensive stats/variance. |

Elemental core helpers (`0x45a438`, `0x45df48`, etc.) add a terrain/plane
position check, optional `target+0xa8 & 2` skip, particle/blood FX
(`0x45beb8` or inline 32-particle loop), then call `0x45e1ac`. `0x45df48`
computes a float-tier resistance multiplier from a target float (Air uses
`char+0x98`) using constants at `0x0367b6f0..0x0367b738` and one `_rand()`
call; exact tier boundaries are **Open** (decomp shows branches at
`_DAT_0367b6f4`, `0x367b704`, `0x367b708`, `0x367b710`, `0x367b720`,
`0x367b730`, etc.).

### 5.5 HP change and death (`0x0045e1ac`)

`0x0045e1ac` is shared by script damage and combat damage.

Inputs (register/stack convention from call sites):

- `EAX` = target character index.
- `EDX` = effect/blood type (`0xb` from `0x45ac40`/`0x45b3f8`; also passed 0,
  1, 2, 3 by `0x41b2cc`/`0x41b4e0`).
- `ECX` = secondary flag/attacker-related value (0 in `0x45b3f8`/`0x45ac40`;
  attacker index in `0x41b4e0`).
- Stack arg at caller `[esp+0x10]` = negative HP delta (`[ebp+0x18]` in
  callee).
- Stack arg at caller `[esp+0xc]` = source/attacker index or 0
  (`[ebp+0x14]` in callee; passed to blood helper, not used for damage).

Verified flow:

1. If target is player (`index == DAT_006b80dc`) and `char+0xa8 & 2`, return.
2. If `DAT_035565c4 == 0`, local `relation = -1`; else call
   `FUN_00689aa0(char, DAT_035565c8)`; if relation == 3 return.
3. If `char.HP (+0x2c) == 0`, return (already dead).
4. Set `char+0xa8 |= 1` (damaged flag).
5. Call `AI+0xa4(actor)` (`0x10006e50`): interrupts current controller
   (calls controller vtable `+0x34`) and logs/clears "nobody".
6. `newHP = char.HP + delta`;
   - if `< 0`, set `char.HP = 0`;
   - else store `i16 newHP` at `char+0x2c`.
7. If still alive (`HP != 0`):
   - if not player and `char+0x39 != 0` and `ecx != 0`, spawn up to 5 blood
     particles (`FUN_0045ec3c`/`FUN_0045f3cc` selected by `char+0x39` 1..5),
     count = floor(|delta| / (s16[char+0x2e] * constant 0x0367b758)),
     clamped to 5; halved if `DAT_0357dbcc == 1`.
   - possible `FUN_00469ef4`/`0x5a26a0` aggro/audio hooks.
   - return.
8. If HP == 0:
   - player branch:
     - if `DAT_0355632c != 0`: set `char.HP = char[+0x2e]` (respawn/heal)
       and return.
     - else if `DAT_0357dbd0 == 0`: call `FUN_00455f4c()` (player death
       handler) and return.
     - else continue to generic death cleanup.
   - generic death:
     - `FUN_00469ef4()`, `FUN_00469328(charIdx, 0)`, `FUN_0041bb44(charIdx)`,
       `FUN_0068a330(charIdx)`, `FUN_00469684(charIdx)`.
     - Set `*(int*)(physics+0x40) = 1` if zero.
     - Choose death/hurt animation outcome from `FUN_0045fe8c()` and `_rand()`
       calls using constants at `0x0367b760..0x0367b778`; call
       `AI+0xa8(actor, code)` with code `0..7` (`7/5`, `0/3/4/6`, `3/2`
       branches observed in decomp).
     - Optional `0x5a26a0` audio/notification helper if `FUN_00469ef4`
       returned nonzero.

Note: `0x45e1ac` changes HP and triggers AI notices/FX. It does **not**
directly award XP or items. Reward behavior is driven by scripts observing
`ISDEAD-` / `DAMAGED-` / `INCOMBAT-` predicates and by reward commands.

### 5.6 Character stat/XP commands (G3)

| Command | Handler VA | Helper | Notes |
|---|---:|---|---|
| `SetHP` | `0x005eb294` | inline | Sets `char+0x2c` (and probably `+0x2e` max) through a large inline block; checks dead state strings. |
| `HealCharacter` | `0x005eb270` | `0x005f68f4` | If `char.HP > 0`, copies `char+0x2e` to `char+0x2c`. |
| `ResetStats` | `0x005eb2e9` | inline | Resets runtime stats. |
| `AwardEP` | `0x005eb2c5` | `0x005f69d4` | Updates character progression/quest rewards via `FUN_0060bc14`/`FUN_004d9c84`/`FUN_005177e4`. Exact EP field is **Open**. |
| `ChangeXP` | `0x005eaf08` | `0x005f8d58` | Looks up character in global list and writes `s16` at list entry `+0x13` from `FUN_004d9c84`. Exact character/profile offset is **Open**. |
| `AddCharacter` | `0x005eb451` | inline | Registers/instantiates character from template tables. |
| `ClearCharList` | `0x005edb68` | | Resets character array. |

## 6. Data-driven parts

- `data\actions.dat`: 368 records, 26 whitespace tokens per `START ... END`
  line. Confirmed token shape:
  `START <int id> <weapon|#> <actNNN> <adNNNN> <9 ints> <stance/capture token> <int> # <int> <int> <int> # <4 ints> END`.
  Parsed by EXE function `0x0040d8d0` (string `actions.dat` at `0x3676c7c`
  referenced from `0x0040da95`). It is the table of combat action / strike
  timings and cooldowns. Exact column-to-field mapping is **Open** (needs
  parser trace of `0x40d8d0`; not done here).
- `data\cinfo.dat`: 195 `START ... END` character profiles (e.g.
  `Erev_Gargos2`, `Erev_Incubah`). Contains stats, 10 `u16` attributes, HP
  pair, equipment/action IDs, 4 element/defense tuples, and 4 groups of
  `160 0.9000 0.8000 0.3000`. Loader uses string `cinfo.dat` at `0x36a4de8`
  referenced from `0x67393f`. Runtime character template array starts near
  `0x012b3a58`; runtime objects are copied from it in `0x005c9640`.
- `data\script\*.s`: all goals/commands/filters are script-driven
  (`VIG` blocks call `Engage`, `Follow`, `Wander`, `AttackDemo*`, damage/FX
  commands). Most AI state transitions in shipped content are therefore
  script + controller stacks, not a single hard-coded FSM.
- `data\hcoll.dat`, `.spt`, `invis.dat`: feed AI map surface cells
  (`AI+0x24/+0x2c`); `pathfind.tyy/tyz` is the AI precomputed navigation
  cache.

## 7. Determinism and headless testability

Deterministic pieces that can be implemented/tested headlessly:

- **Map surface import**: feed hcoll/invis/plane data into AI map; verify
  walkability/categories by comparing AI path queries.
- **Controller state machine**: actor idle (`actor+0x130 == 0`), wander
  rectangle limits (`+0x1b8` wrapper), engage/approach path target
  (`+0x2c/+0x2e`/`0x10020890`), follow target string, attack-action setup
  (frame lists and cooldowns). With fixed `dt` and no RNG in AI movement, the
  controller transitions are deterministic. Need exact constants:
  `0x1007c4a0 = 120.0f`, `0x1007d974 = 2000.0f`, `0x1007d978 = 2500.0f`,
  `0x1007c470 = 0.0f`, `0x1007d568 = 256.0f`, `0x1007cf3c ≈ 0.0030676`,
  `0x1007d2cc = 0.5f`.
- **Tick ordering**: `AI+0x10` with explicit `dt`; outer substep count
  depends on `context+0x24`, `0.1` (double at `0x1007c498`), and `120.0f`
  (`0x1007c4a0`); deterministic once `context+0x24` is initialized from the
  EXE side.
- **Damage math**: `0x45ce20` with a known CRT `_rand` seed and a mock
  `_rand` sequence. Scripted `*Damage` commands use direct integer amounts
  and `SubtractHP` bypasses all randomness; NA commands bypass mode/defense
  and return `-base` directly. These are easy deterministic tests.
- **Health/death**: `0x45e1ac` HP subtraction, clamp at 0, `char+0xa8` bit0,
  `ISDEAD-` / `DAMAGED-` predicates, `AI+0xa4/+0xa8` controller/notification
  effects, `KillC` cleanup. Death animation selection uses `_rand()` but can
  be made deterministic with a fixed PRNG stub.
- **Reward hooks**: script-level `AwardEP`/`ChangeXP`/`AwardOb` are handler
  calls; can be tested by scripting a VIG once `ISDEAD-` becomes true.

Unknown / needs more work before deterministic headless parity:

- Exact `pathfind.tyy`/`pathfind.tyz` layout and pathfinding algorithm inside
  `FUN_1002c630`/`FUN_10062030`/`FUN_1001b1b0`; fallback grid construction
  details.
- Full per-frame pass semantics for `map+0x54` item virtual methods
  `+0x10..+0x18`, `+0x30`, `+0x48`, `+0x4c` (actor vs entity vs collision
  proxy class identities).
- Exact meaning and field parsing of `actions.dat` columns and `cinfo.dat`
  profile fields; mapping to character stat offsets `+0x3c..+0x78`.
- `AI+0xb4` busy guard criteria, `+0xb0` cancel semantics, and all filter
  wrapper classes' virtual methods.
- Combat hit/collision geometry: how `FUN_10018de0`/`FUN_10018c90` compute
  overlap, weapon sweep vs target shape, and which shapes map to engine
  callbacks `+0xc8` vs `+0x198`.
- Target selection in `WanderButAttackOnSight`/`IfProvoked`: sight cone/range
  and "provoked" state (likely `char+0xa8` bit0 or AI actor field; **Open**).
- `_rand` seed setup in `ai.dll`/EXE (no `srand` call found in examined
  functions; initial CRT seed likely fixed, but verify).
- `0x45ce20` `FUN_00466154` table `0x6b8260` values and exact clamp behavior
  above level 69; `0x46945c` side effect.
- Automatic XP/item drop code vs script-only rewards (no auto reward found in
  `0x45e1ac`; `0x41b4e0`/`0x4693fc` may update combat credit/aggro).

## 8. Quick address index

### Verification helper commands (temp project)

- AI vtable: `0x1007c108` (218 entries).
- Engine vtable: `0x6b8a50` (111 entries).
- AI map handle: `0x034fa71c`.
- AI context: `0x10085524`.
- AI engine-interface slot: `0x10085acc`.
- EXE character array: `0x0365ad2c`, count `0x03575f3c`.
- EXE player index: `0x006b80dc`.
- NA-damage flag: `0x03557ba4`.
- Player-damage HUD flag: `0x03557b1c`.
- AI interface calls from EXE: `0x0058a050` (tick), `0x0058f810` (map surface
  setup), `0x00598190`/`0x00598880` (AI save/load), `0x005ed3d9` (Engage),
  `0x005ed43c` (EngageAndFace), `0x005f7608` (Follow), `0x005f7c3c`
  (Wander), `0x005cb580` (AttackDemo), `0x005cb4f0` (AttackDemo2),
  `0x005f5d24` (KillC cleanup).
- Damage cores: `0x0045ac40` (armored), `0x0045ce20` (formula),
  `0x0045e1ac` (HP/death), `0x00415a0c` (weapon base damage),
  `0x0041b4e0` (weapon damage -> defense roll), `0x0045b3f8` (normal),
  `0x00480ce8` (fire), `0x00459c48` (earth), `0x00459448` (water),
  `0x0045a438` (air), `0x005b38f8` (spirit), `0x0045df48` (elemental
  resistance scaling).
- Attack script helpers: `0x005caaf0` (`AttackDemoIfProvoked`),
  `0x005cb120` (`WanderButAttackOnSight`), `0x005ca910` (`BrigandControl6`).
