# Entity system: live objects, save mapping, and script handlers (Phase 4.2)

Status: Phase 4.2 reverse-engineering note. Source binary:
`E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(PE32, image base `0x400000`, 2000-04-20 GOG/Steam build). All VAs include the
image base. The original game was not launched or modified.

Evidence labels:

- **Verified**: read directly from executable code, data, or the retail save.
- **Likely**: strong inference from code shape or cross-file data.
- **Open**: not resolved in this pass.

Helper script added: `ghidra/scripts/entity_Query.java` (decompile, disassemble,
string/xref search, raw dumps). Temporary Ghidra project and decompiled C files
are outside the repository (`Temp\opencode\entity_ghidra`,
`Temp\opencode\entity_decomp`).

## 1. Summary of the live entity model

The engine has five separate live entity stores. They are parallel arrays or
pointer tables, not one polymorphic entity class.

| Entity kind | Live store | Element size | Count / lookup |
|---|---|---:|---|
| Script characters (player, NPCs, monsters, doves, frogs, kraken) | `0x0365AD2C` pointer array | `0x1D0` main record + `0x44` actor record at `+0xAC` | `DAT_03575F3C`; linear name search (case-insensitive `0x6AA3D0`) |
| Ground / inventory objects and containers | `0x0359F52C` array | `0xC0` | `DAT_02142748`; active when byte `+0x10 != 0xFF`; identity `(layer +0x10, index +0x12)` |
| Doors | `0x034FAC20` array | `0xE0` | `DAT_03532C20`; linear lookup by door id and map name |
| Shops | `0x0200F548` array | `0xFD8` | `DAT_0202F048`; linear name lookup |
| Carts | `0x035565EC` array | `0x34` | `DAT_03557A3C`; indexed by numeric cart id |

Related managers:

- `DAT_0359F508` is the placement/object manager. It has 8 layers (indices
  0..7). `manager+0x08` points to `int layer_count[8]`; `manager+0x0C` points
  to the 8 layer base pointers. Each placement record is `0xF8` bytes. **Verified**
  from `0x4C2070`, `0x53B5DC`, `0x5F1CA0`, `0x53A3E4`. Field detail is partial:
  entry `+0x00` is `char*` placement name, `+0x44` is a count/value used for
  stack size, `+0x6C` is a `u16` orientation candidate, `+0x70` flags include
  bit `0x2000`.
- `DAT_02142778` is the current-level cell grid of world-object pointers
  (`u32` per cell, index `y * DAT_03559124 + x`, with `DAT_03559124` = map width
  and `DAT_03559128` = map height). The backing buffer is sized for 256 x 256
  cells (65,536 dwords). Only `W * H` cells are saved. **Verified** from
  `0x5998A0`, `0x59A0A0`, `0x53A3E4`.
- `DAT_02142740` is the object definition array, count `DAT_02142744`, record
  size `0x2C`. Definition name is at `+0x10`. **Verified** from `0x53B5DC`.
- `DAT_0213F044` is the model/profile definition count. `0x034BCF18` is the
  pointer array; each entry has its model/profile name at `+0x0C` and an array
  count at `+0x04`. **Verified** from `0x59B0F0`, `0x54BB24`.
- Pending character placements use layers based at `0x012B3A50` (counts) and
  `0x012B3A58` (records). Each layer is `0x17258` bytes: one `int` count at
  `+0x00`, then up to 150 records of `0x278` bytes. Layer count is
  `DAT_034FAC14 + 1`; layer index `DAT_034FAC14` acts as the "limbo" layer.
  **Verified** from `0x5C9640`, `0x4D92D4`.
- `DAT_0357E1B4` is a global engine/render object with a vtable. Most AI,
  movement, visibility, collision, and animation commands only pass the
  character handle at `char+0xB0` to this object. Actor/AI state is therefore
  inside that engine object, not in the serialized character record. **Likely**
  for the class identity; **Verified** for vtable calls in `0x5F7AD8`,
  `0x5F76B8`, `0x5F749C`, `0x5F7C3C`, `0x5C9640` callers.
- `DAT_03571330` is the named position table (`spos.dat`-style), count
  `DAT_034EA0EC`, record size `0x4C`. Name at `+0x10`; `u16` fields at
  `+0x04`, `+0x06`, `+0x08`, `+0x0A`; `f32` at `+0x0C`. **Verified** from
  `0x5F625C`, `0x5CB910`, `0x5F7D4C`.
- `0x03532C2C` is the named-area array (`areas.dat`), count `DAT_03532C28`,
  record size `0x128`. Rectangles occupy `+0x00..+0xFF` (up to 32 rectangles of
  4 x `u16`), count is at `+0x100`, and name is at `+0x108`. **Verified** by
  `0x688310`, `0x688FA0`.

## 2. Character record (`0x1D0` bytes at `0x0365AD2C[]`)

The saved P record body (`0x1D0` bytes) is a raw copy of this record. The save
code (`0x59C8F0`) and load code (`0x59CE40`) convert selected object pointers to
and from indices. Therefore every offset below is both a live offset and a P
record body offset. **Verified** by `0x59C8F0`, `0x59CE40`, and the script
helpers that access the same offsets.

| Offset | Type | Field | Evidence / confidence |
|---:|---|---|---|
| `+0x00` | `char[24]` | Character script id / name | Used as a C string by every lookup and by `0x6AA3D0`. Bytes after the NUL are often uninitialized heap data. **Verified** |
| `+0x18` | `u16[10]` | Stat/attribute block | Values 9/10 in the retail save. Exact meanings open. **Open** |
| `+0x28` | unknown | Padding/unknown | Zero in save. **Open** |
| `+0x2C` | `i16` | Current HP | Read by `ISDEAD-` (`0x5F6D64`), `HPLESSTHAN-` (`0x5F2AF0`), `SetHP` (`0x5F6968`), `HealCharacter` (`0x5F68F4`). **Verified** |
| `+0x2E` | `i16` | Maximum HP | Used by `HealCharacter` as the refill value. **Verified** |
| `+0x30` | `i16[2]` | Secondary pair (mana/energy candidate) | Values 100/100 for player, 1/1 for NPCs. **Open** |
| `+0x34` | `u32` | EP / experience value | `RememberEP` (`0x5F68D0`) copies `char+0x34` into `DAT_01E786A0`. **Verified** |
| `+0x38` | `u32` | Character flag word | Values `0x101` / `0x201`. Exact bits open. **Open** |
| `+0x3C` | `u32` | Unknown/zero | Zero in save. **Open** |
| `+0x40` | `f32[25]` | Profile/rate floats | Four 4-float groups (`0.33` or `1.0` plus trailing `0.0`) and nine `0.2` values. Exact meanings open. **Open** |
| `+0xA4` | `u32` | Gold / money | `0x542898` adds item stack count at object `+0x4A` to `char+0xA4` when the item matches the gold definition pair. Player has 7. **Likely** |
| `+0xA8` | `u32` | Unknown/zero | Zero in save. **Open** |
| `+0xAC` | pointer | Actor-model record (`0x44` bytes) | Allocated by `0x59B0F0` / `0x534750`. **Verified** pointer; see section 2.1 |
| `+0xB0` | pointer/handle | Engine actor handle | Passed to `DAT_0357E1B4` vtable methods. Saved raw in P record, not converted by serializer. Restoration path is open. **Verified** use; **Open** reload creation |
| `+0xB4..+0xFF` | bytes | Mostly zero; stale strings in record 3 | Contains uninitialized leftovers (`rigSeesPlayer`, `tflagcon`) in the retail save. Do not model as fields. **Verified** as uninitialized bytes **Likely** |
| `+0x100` | pointer[25] | Backpack/top-level inventory references | Live null = `0`; saved null = `-1`. `0x59C8F0` converts 25 pointers. Object lookup compares layer/index. **Verified** |
| `+0x164` | `u8` | Inventory slot capacity/count | Always 25 in this save. Loops use it as slot count. **Verified** |
| `+0x165..+0x173` | bytes | Unknown/zero | Zero in save. **Open** |
| `+0x174` | pointer | Held/equipped object reference 1 | Converted by serializer. `ER_BRIG_2` has index 197 here and in `+0x100`. **Verified** pointer; role **Open** |
| `+0x178` | pointer | Held/equipped object reference 2 | Converted by serializer. **Verified** pointer; role **Open** |
| `+0x17C` | pointer | Held/equipped object reference 3 | Converted by serializer. **Verified** pointer; role **Open** |
| `+0x180` | pointer[19] | Additional object/equipment references | `0x59C8F0` converts 19 entries (`+0x180..+0x1C8`). All null in this save. **Verified** storage; role **Open** |
| `+0x1CC` | `u32` | Character serial id | Sequential `10000..10003` in the retail save. Not converted as a pointer. **Likely** |

Null pointer serialization rule for char references: live `0` becomes saved
`-1`; a live pointer into the world object array becomes
`(ptr - 0x0359F52C) / 0xC0`. On load, `-1` becomes `0`, and an index becomes
`0x0359F52C + index * 0xC0`. **Verified** by `0x59C8F0` and `0x59CE40`.

### 2.1 Actor-model record at `char+0xAC` (`0x44` bytes)

Constructed by `0x534750`; allocated and attached by `0x59B0F0` during load and
by `0x5C9640` during `PlaceC`. **Verified**.

| Offset | Type | Meaning | Confidence |
|---:|---|---|---|
| `+0x00..+0x07` | unknown | Constructor fields | **Open** |
| `+0x08` | `u32` | Set to 0 | **Verified** |
| `+0x0C` | `i16` | Index of the owning character in `0x0365AD2C[]` | **Verified** in `0x59B0F0` and `0x5C9640` |
| `+0x10` | `u32` | Set to 0 | **Verified** |
| `+0x14` | `u16` | Current world X | Read by `INAREA-` (`0x4870C8`) and `DISTFROM-` (`0x5F2680`), and by `0x5F749C`/`0x5F7C3C`. Writer is not in the traced helpers. **Verified** read; writer **Open** |
| `+0x16` | `u16` | Current world Y | Same readers. **Verified** read; writer **Open** |
| `+0x18` | `f32` | Scale/radius candidate, initial `1.0` | `0x534750` writes `1.0`; also stored in diagnostics as `%f`. **Likely** |
| `+0x1C`, `+0x20`, `+0x24` | `f32` | Scale/bounds candidates, initial `1.0` | `0x534750` writes `1.0` and logs as `%f`. **Open** |
| `+0x28`, `+0x2C` | `u32` | Zero | **Verified** |
| `+0x30` | pointer | Model/profile definition entry in `0x034BCF18` | **Verified** |
| `+0x34` | `u32*` | Array of `profile+0x04` dwords | Initialized to 0 / copied from template. **Verified** storage |
| `+0x38` | `u32*` | Array of `profile+0x04` dwords | Initialized to 1 / copied from template. Saved as the extra P array. **Verified** |
| `+0x3C` | `u32` | Random value from `rand()` | Constructor writes `rand()`. Saved as first extra word after the array. **Verified** |
| `+0x40` | `u32` | Zero in this save | **Verified** |

The actor-model pointer is also inserted into `0x021827B4[DAT_02183754++]`, a
global list of live actor-model records. `0x54AEDC` removes it when the
character is destroyed. **Verified**.

### 2.2 Character selection and lifetime

- Lookup by script id is always a linear scan of `0x0365AD2C[0..DAT_03575F3C-1]`
  with case-insensitive compare `0x6AA3D0`. There is no numeric script id.
  **Verified** in `0x5F6D64`, `0x5C9640`, `0x5F6968`, `0x5F61A4`, and many helpers.
- The player id is the literal string `"P"` (`0x0368B3B8`, `0x0367BE60`,
  `0x036B920`). The player index is `DAT_006B80DC`. `DAT_006B80D8` tracks
  another active character index; it is cleared with the player on removal.
  **Verified** in `0x59CE40`, `0x5C9640`, `0x54AEDC`.
- Removal compacts the array by moving the last character into the removed
  slot and updates the moved character's actor-model index at `sub+0x0C`.
  `0x54AEDC` performs this compaction. **Verified**.
- `0x4D92D4` and `0x5F5D24` also patch secondary tables that store raw character
  indices: per-cart byte `+0x1D` in the `0x34`-byte cart records, plus tables at
  `0x021F8188`/`0x02A98858` and `0x0209BBE4`/`0x02094CCC`. **Verified**.
- `ClearCharList` (`0x5EDB68` -> `0x673C30`) clears the script-character
  definition linked list (`next` at node `+0x1C`). `AddCharacter` (`0x5EB451` ->
  `0x675460`) inserts a `0x20`-byte definition node and resolves the profile
  through `0x4D9AD0`; the node stores profile data at `+0x18`. **Verified**.
- `0x613FF0` is the fallback spawn path when no pending placement matches
  `PlaceC`. It builds a character from the `AddCharacter` definition list and
  an optional special-model name prefix. **Likely**, logic inspected but not
  fully traced.

## 3. Ground/inventory object record (`0xC0` bytes at `0x0359F52C[]`)

The I save record is a raw copy of this record, with pointer conversion for
`+0x08`, `+0x14`, and the child pointer array at `+0x4C`. **Verified** by
`0x59A0A0` and `0x5998A0`.

| Offset | Type | Field | Evidence / confidence |
|---:|---|---|---|
| `+0x00` | `u16` | World X | Matches `NWOBJ.DAT` `x` exactly for `eriv` records. Used for cell index in `0x53A3E4`. **Verified** |
| `+0x02` | `u16` | Vertical/height candidate | Values 199..340 on `eriv` placed objects; close to map cell heights but not exact. **Open** |
| `+0x04` | `u16` | World Y | Matches `NWOBJ.DAT` `y` exactly. **Verified** |
| `+0x06` | `u16` | Zero/padding | **Verified** |
| `+0x08` | pointer | Object definition in `0x02142740` | Saved as index or `-1` for null. **Verified** |
| `+0x0C` | `u16` | Orientation candidate | Copied from placement `+0x6C` by `0x53B5DC`; zero in this save. **Likely** |
| `+0x0E` | `u16` | Scaled placement value | Computed from placement `+0x44`, quantity, and a float constant in `0x53B5DC`. **Verified** computation; meaning **Open** |
| `+0x10` | `u8` | Placement layer (0..7) | `0xFF` means free slot. Match key with `+0x12`. **Verified** |
| `+0x11` | `u8` | Zero/padding | **Verified** |
| `+0x12` | `u16` | Placement index within layer | Match key with `+0x10`. **Verified** |
| `+0x14` | pointer | Next object in the cell chain | Saved as index or `-1`. Head is in `DAT_02142778[y*W+x]`. **Verified** |
| `+0x18` | `char[32]` | Placement/item id string | Copied from the placement name argument in `0x53B5DC`. **Verified** |
| `+0x38` | `char[32]` | Map name or `"new"` | Compared with current map name and `"new"` (`0x368A728`) in object queries. **Verified** |
| `+0x48` | `u8` | Sub-slot/group index | 0..4 in save; writer not identified. **Open** |
| `+0x49` | `u8` | Flags | Bit 0 set on creation. Bit 1 set by `IdentifyObject` and by placement flag `0x2000`. **Verified** |
| `+0x4A` | `u16` | Stack count / quantity | Read and decremented by backpack delete helpers; added to gold on pickup. **Verified** |
| `+0x4C` | pointer[25] | Child/container object references | Live null = `0`; saved null = `-1`. **Verified** |
| `+0xB0` | `u8` | Child slot count | `0` for ordinary items, `25` for containers in the retail save. **Verified** |
| `+0xB1..+0xBF` | bytes | Zero | **Verified** |

Cell insertion and lookup:

- In-cell object identity is the `(u8 layer, u16 placement_index)` pair at
  `+0x10` and `+0x12`, not the object pointer and not the name alone.
  **Verified** in `0x53B5DC`, `0x53A3E4`, `0x5F36C4`, and inventory scans.
- `0x53B5DC` finds a free slot (`byte+0x10 == 0xFF`), creates the record from a
  placement found by name across the 8 layers, and sets the definition pointer.
  **Verified**.
- `0x53A3E4` (`DeleteObjectsInWorldWithID`) resolves the placement name to
  `(layer, index)`, scans active objects for that pair and current map, unlinks
  the object from the cell chain, clears `+0x14`, sets byte `+0x10` to `0xFF`,
  clears `+0x12`, and overwrites the name with `"Someone"`. **Verified**.
- Container scans use `+0x4C[count at +0xB0]` recursively through
  `0x48A93C`. **Verified**.
- The I save records with name `P`, `Mbrigand_Wuss`, and `comoro-letter` are
  inventory objects with `+0x10 = 1 or 5`, map tag `"new"`, and zero
  coordinates. They are ordinary object records, not a second character table.
  **Verified**.

## 4. Door record (`0xE0` bytes at `0x034FAC20[]`)

The D save record is a raw copy of this record. **Verified** by `0x5998A0` /
`0x59A0A0`. Runtime interpolation of door component transforms is stored in
the global render table at `0x0357E1B8` (stride `0x44`). The save loop rebuilds
those transforms from the component open/closed positions and the `+0xB8`
closed ratio. **Verified** in `0x5998A0` and `0x488F94`.

| Offset | Type | Field | Confidence |
|---:|---|---|---|
| `+0x00` | 4 x 36 bytes | Door component slots | Each slot: `+0x00 u32` object index, `+0x04 u32[3]` closed position (24.8 fixed, `v/256`), `+0x10 u32[3]` open position, `+0x1C f32` angle 1, `+0x20 f32` angle 2. Component object ids match `<level>.dat` object indices. **Verified** for format; 3 slot-count exceptions open |
| `+0x90` | `u8` | Populated component count | **Verified** use in interpolation loops |
| `+0x91` | `u8` | Door state / transition | `0` open, `1` closed, `2` locked, `4` closing transition, `8` opening transition, `0x10` locking transition. **Verified** by setters `0x488F94`, `0x48B424`, `0x488874`, `0x48B0E4`, `0x488144`, `0x48ACE4` |
| `+0x92` | `u8` | Door flags | Bit 0 set by `NotADoor` (`0x481B34`). **Verified** |
| `+0x94` | `char[32]` | Door script id | Matches `doors.s`. **Verified** |
| `+0xB4` | `f32` | Door speed | `SetDoorSpeed` and `SetDoorSpeedAll` scale the script integer by `1/10000` (300 -> `0.03`). **Verified** |
| `+0xB8` | `f32` | Closed ratio / blocker flag | `0.0` open, `1.0` closed. State setters write `0` or `1.0`. **Verified** |
| `+0xBD` | `char[32]` | Map name | Used with `+0x94` for map-scoped door lookup. **Verified** |

Door state predicates:

- `DOOROPEN-` (`0x5F2500` -> `0x482934`): true when door state is `0` or `8`.
  **Verified**.
- `DOORCLOSED-` (`0x5F25C0`): true when `0x482934` is false, therefore states
  `1`, `2`, `4`, or `0x10`. **Verified**.
- `DOORSTILL-` (`0x5F1950` -> `0x5F5AF4`): true when the door does not exist or
  its state is not in `{4, 8, 0x10}`. **Verified**.
- `UUDoorStill` handler (`0x5EC9D4`) blocks in a game-update loop while the
  door is in `{4, 8, 0x10}`. **Verified** in `0x5EB490` handler body.

## 5. Shops, carts, areas, and spawn positions

### Shops (`0xFD8` bytes at `0x0200F548[]`)

- `+0x00 char[32]` shop id, `+0x20 u16`, `+0x22 u16`, `+0x24 f32` constant
  `2/3`, `+0x28 f32` constant `1.0`, `+0x2C pointer[1000]` stock references to
  world-object records, `+0xFCC u32` stock count (low byte nonzero, upper bytes
  zero in the retail save). **Verified** field storage; `+0x2C` pointer
  conversion **Verified** by `0x5998A0` / `0x59A0A0`.
- Semantics of `+0x20`, `+0x22`, `+0x24`, `+0x28` remain **Open**.

### Carts (`0x34` bytes at `0x035565EC[]`, count `0x03557A3C`)

- Character index field is byte `+0x1D`. `0x4D92D4`/`0x5F5D24` patch this byte
  during character array compaction. **Verified**.
- `CARTINAREA-` (`0x5F1F30` -> `0x482CC8`) parses a numeric cart index and area
  name. It obtains the cart's renderer object index from the table at
  `0x03537640` (stride `0x18`), reads current X/Y from `0x0357E1B8[obj*0x11]`
  and `0x0357E1C0[obj*0x11]`, then tests the area with `0x688FA0`.
  **Verified**. Full cart record layout is **Open**.

### Areas (`0x128` bytes at `0x03532C2C[]`, count `DAT_03532C28`)

- Named rectangles from `areas.dat`: 32 rectangles at `+0x00`, count at
  `+0x100`, name at `+0x108`. `0x688310` resolves a name to an area index;
  `0x688FA0` tests all rectangles of that area. **Verified**.

### Named positions (`0x4C` bytes at `0x03571330[]`, count `DAT_034EA0EC`)

- `PlaceC` (`0x5F625C`) resolves the position id by name, computes the center
  as `x + sizeA/2` and `y + sizeB/2` from the `u16` fields, reads the angle
  `f32` at `+0x0C`, and calls `0x5C9640`. **Verified** from disassembly
  `0x5F625C`..`0x5F6310`.
- `MoveC`, `MoveCDir`, `EngagePoint` resolve the same table through
  `0x5CB910` / direct loops. **Verified**.

## 6. Save file mapping and corrections to `docs/notes/save.md`

The serializer and deserializer are monolithic functions:

- Save: `0x59A0A0` (I objects, IMID grid, P, D, CAM/MISC/EM/L/MAC/MINE/LINTER,
  SHOPS, AD), calling P save `0x59C8F0`. Write helper `0x6A8C82`; marker/int
  helpers include `0x59D614` and `0x59AD78`.
- Load: `0x5998A0`, calling P load `0x59CE40`. Read helper `0x6A8B6B`.
- These roles are **Verified** by the read/write helper calls and the pointer
  conversion direction.

| Save section | Live target | Conversion / notes |
|---|---|---|
| `I` records (`0xC0`) | `0x0359F52C[]` | Raw copy except `+0x08` def pointer <-> index, `+0x14` next pointer <-> index, and `+0x4C[+0xB0]` child pointers <-> indices. Null pointer saves as `-1` and loads as `0`. **Verified** |
| `IMID` | `0x02142778` cell grid | `W * H` dwords, row-major `y * W + x`. Value is object index or `-1`. For the retail save, `W=H=128`, size 65,536 bytes, 8 entries map cells to object indices 0..7. `save.md` treated it as an opaque table. **Verified** |
| `P` records | `0x0365AD2C[]` chars | Body `0x1D0` bytes copied raw. See variable length correction below. Pointer fixes: `+0x100[25]`, `+0x174`, `+0x178`, `+0x17C`, `+0x180[19]`. Empty live `0` -> saved `-1`; pointer -> object index. **Verified** |
| `D` records (`0xE0`) | `0x034FAC20[]` doors | Raw copy; loader rebuilds runtime door component transforms in `0x0357E1B8` from components and `+0xB8`. **Verified** |
| `SHOPS` records (`0xFD8`) | `0x0200F548[]` shops | Raw copy except `+0x2C[1000]` stock references <-> object indices, count at `+0xFCC u32`. **Verified** |
| `MAC`, `CAM`, `EM`, `MISC`, `L`, `MINE`, `LINTER`, `AD` | Not traced here | Out of scope for entities. |

### 6.1 P record size correction

`save.md` assumed four fixed 532-byte P records and treated the last 48 bytes as
a trailer. The code shows that each P record has variable length:

```text
0x1D0 bytes  raw char struct (with pointer fields converted)
u32          profile array count N = *(*(char+0xAC+0x30)+4) = model_def+0x04
u32[N]       copy of char+0xAC -> +0x38 array
u32          char+0xAC -> +0x3C random value
u32          char+0xAC -> +0x40
```

Total size is `0x1D0 + 12 + 4*N`. In the retail save:

| Record | Name | N | Record size | Start | Notes |
|---:|---|---:|---:|---|---|
| 0 | `P` | 14 | `0x214` (532) | `0x197B4` | `+0x1CC = 10000`; `sub+0x3C = 26924` |
| 1 | `ALLIS` | 14 | `0x214` | `0x199C8` | `+0x1CC = 10001`; `sub+0x3C = 23655` |
| 2 | `ER_BRIG_2` | 14 | `0x214` | `0x19BDC` | `+0x1CC = 10002`; `sub+0x3C = 15574` |
| 3 | `ER_SPIDER_2` | 26 | `0x244` (580) | `0x19DF0` | `+0x1CC = 10003`; `sub+0x3C = 3430` |

The end of record 3 is exactly `PEND` at `0x1A034`. Pattern:
`3 * 0x214 + 0x244 = 0x880 = 0x1A034 - 0x197B4`. **Verified**.
The `3430` value reported by `save.md` as a money/trailer candidate is record 3's
`sub+0x3C` random value, not money. The actual gold field is `char+0xA4`
(player = 7). **Verified**.

Other corrections to `save.md`:

- I record `+0x10` is `u8 layer` and `+0x11` is padding, not a `u16`.
- I record `+0x12` is placement index within the layer.
- I record `+0x14` is the cell-chain next pointer, not an unknown `-1`.
- I record `+0x4C..+0xAF` is `pointer[25]`, not a 116-byte opaque tail.
- I record `+0xB0` is child slot count (`0` or `25`), not part of the tail.
- P record `+0x100` is `pointer[25]`, and `+0x164` is slot capacity (`25`).
- P record `+0x180..+0x1CC` is 19 pointers plus the serial id at `+0x1CC`.

## 7. Script predicates and condition handlers

All predicate handlers have ABI `int handler(char* token, uint ctx)`. They return
`1` when `ctx != 0`. **Verified** in `vm-runtime.md` and sampled handlers.

| Predicate | Handler VA | Inner helper | Semantics and fields |
|---|---:|---:|---|
| `POS-` | `0x5F0D20` | `0x546CC8`, `0x4245F8`, `0x53A69C` | Splits `<char>-<object>`. Resolves the object name to `(layer, index)` via placement manager `0x0359F508`; scans `char+0x100[0..0x164-1]` and recursively child arrays `obj+0x4C[0..obj+0xB0-1]` for matching `(obj+0x10, obj+0x12)`. **Verified** |
| `INAREA-` | `0x5F1140` | `0x4870C8`, `0x688310`, `0x688FA0` | Splits `<char>-<area>`. Reads `char+0xAC -> +0x14` and `+0x16` as point and tests against area rectangles. **Verified** |
| `OBJINAREA-` | `0x5F1CA0` | `0x688310`, `0x688FA0` | Splits `<object>-<area>`. Finds placement `(layer,index)`, scans active objects for that pair with map name equal to current map or `"new"`, and tests object point `+0x00`/`+0x04`. **Verified** |
| `CARTINAREA-` | `0x5F1F30` | `0x482CC8`, `0x688310`, `0x688FA0` | Splits `<cart#>[-<area>]`. Uses cart table `0x03537640` and renderer positions `0x0357E1B8`/`0x0357E1C0`. **Verified** |
| `DISTFROM-` | `0x5F2680` | none | Splits two character ids and a distance integer. Uses `(u16 sub+0x14 >> 5)` and `(u16 sub+0x16 >> 5)`. Computes `sqrt(dx^2+dy^2) * 32.0 <= dist * 256`. **Verified** |
| `HPLESSTHAN-` | `0x5F2AF0` | `0x535AC4` | Splits `<char>-<flag>`. Reads signed `char+0x2C` HP and compares with CFlags value read by name. **Verified** |
| `ISDEAD-` | `0x5F1370` | `0x5F6D64` | True when char is absent or signed `i16 char+0x2C < 1`. **Verified** |
| `DAMAGED-` | `0x5F2940` | `0x458B14` | Char name passed to helper; internal field not resolved. **Open** |
| `INCOMBAT-` | `0x5F2A00` | `0x5F8C94` | Char name passed to engine helper; internal field not resolved. **Open** |
| `THISLEVEL-` | `0x5F2350` | none | Compares argument with current map name at `0x035376FC + DAT_03561330 * 0x100`. **Verified** |
| `DOORSTILL-` | `0x5F1950` | `0x5F5AF4` | True when door is absent or state not in `{4,8,16}`. **Verified** |
| `DOOROPEN-` | `0x5F2500` | `0x482934` | True when door exists and state is `0` or `8`. **Verified** |
| `DOORCLOSED-` | `0x5F25C0` | `0x482934` | True when door is absent or state is not `0`/`8`. **Verified** |
| `LOCKED-` | `0x5F3D80` | `0x5F7754` | Calls renderer vtable `+0xF0` with `char+0xB0`. Not registered in the main `0x5F3FC0` list. **Verified** code, registration **Open** |
| `CANBEHIT-` | `0x5F3E40` | `0x5F77F4` | Same pattern. **Open** registration |
| `ISFROZEN-` | `0x5F3F00` | `0x5F77F4` | Same pattern. **Open** registration |
| `MSG-`, `FLYING-`, `ONMAP-`, `GOTORE-`, `AFFORD-`, `CC-` | `0x5F0E90`, `0x5F12B0`, `0x5F1AF0`, `0x5F1BC0`, `0x5F1A10`, `0x5F1060` | - | Not traced in this pass. **Open** |

## 8. Script action handlers

`handler_va` is from `ghidra/notes/dispatch-map.tsv`. `core` is the helper called
by that handler block.

### 8.1 Character lifecycle, stats, and AI

| Command | Handler VA | Core helper | Fields / behavior |
|---|---:|---:|---|
| `AddCharacter` | `0x5EB451` | `0x675460` | Inserts `0x20`-byte definition node into script-char list; profile resolved by `0x4D9AD0`; node `+0x18` stores profile data. **Verified** |
| `ChangeProfile` | `0x5EB417` | `0x6755D0` | Updates definition list. **Likely** |
| `ClearCharList` | `0x5EDB68` | `0x673C30` | Frees/clears definition linked list (`node+0x1C` next). **Verified** |
| `PlaceC` (3 tokens) | `0x5ED78F` | `0x5F625C`, `0x5C9640` | Resolves pos id, then either moves existing active char (`0x6139E0`) or instantiates pending template record from `0x012B3A50` layers. Copies `0x1D0` bytes, allocates char, sets actor index, model from `0x54BB24`, pulls profile arrays `+0x34`/`+0x38` and words `+0x3C`/`+0x40`, sets player index if name `"P"`, removes template entry. **Verified** |
| `PlaceC` (4 tokens) | `0x5ED765` | `0x5F620C` | Compares arg 3 with `"mcap"`; passes flag 0 for `mcap`, 1 otherwise into `0x5F625C`. **Verified** |
| `RemoveC` | `0x5ED7B8` | `0x5F61A4`, `0x4D92D4` | Active char: hides actor, copies `0x1D0` record into limbo layer `DAT_034FAC14` with name `"Sent to limbo: <id>"`, compacts active array, patches raw indices. Pending-only char: removes template entry. **Verified** |
| `KillC` | `0x5ED739` | `0x4D92D4`, `0x5F5D24` | Removes active char and updates raw-index references. `ISDEAD-` then returns true because the char is absent. **Verified** behavior shape; exact distinction from `RemoveC` **Open** |
| `SetHP` | `0x5EB294` | `0x5F6968` | Requires current `char+0x2C > 0`; writes `atoi(arg)` into `i16 char+0x2C`. **Verified** |
| `HealCharacter` | `0x5EB270` | `0x5F68F4` | Sets `i16 char+0x2C = i16 char+0x2E` when alive. **Verified** |
| `RememberEP` | `0x5EB255` | `0x5F68D0` | Copies `char+0x34` of player (`DAT_006B80DC`) to `DAT_01E786A0`. **Verified** |
| `AwardEP` | `0x5EB2C5` | `0x5F69D4` | Uses CFlags lookup `0x60BC14`/`0x4D9C84` and `0x5177E4`. **Partially verified** |
| `ResetStats` | `0x5EB2E9` | `0x5F6894` | Clears `definition_node+0x14`. **Likely** |
| `SetMCap` | `0x5EB3D3` | `0x5F67FC` | Passes char/profile data to `0x673C90`. **Open** |
| `FreezeC` / `UnFreezeC` | `0x5ED710` / `0x5ED6EA` | `0x5F7AD8` | Calls renderer vtable `+0xBC`/`+0xB8` with `char+0xB0`. **Verified** |
| `CanBeHit` / `CannotBeHit` | `0x5ED6C1` / `0x5ED69B` | `0x5F7A08` | Calls renderer vtable `+0xC4`/`+0xC8`. **Verified** |
| `Lock` / `UnLock` | `0x5ED672` / `0x5ED64C` | `0x5F7938` | Calls renderer vtable `+0xEC`/`+0xE8`. **Verified** |
| `SetWalkType` | `0x5ED4CD` / `0x5ED49F` | `0x5F76B8` | Calls renderer vtable `+0xA0` with walk-mode value. **Verified** |
| `StopC` | `0x5ED2DE` | `0x674F60` | Calls renderer vtable `+0x1A8` with `char+0xB0`. **Verified** |
| `Face` | `0x5ED3B2` | `0x5F7028` | Orientation helper. **Open** details |
| `Engage` | `0x5ED410` / `0x5ED3D9` | `0x5F749C` | Looks up actor + target char. Calls renderer vtable `+0x13C` or `+0x140` (if target is dead, uses target actor `sub+0x14`/`+0x16` position). **Verified** |
| `EngageAndFace` | `0x5ED473` / `0x5ED43C` | `0x5F6DEC` | `StopC`, `Engage`, then loops game update until target dead/close/timeout, then `Face`. **Verified** |
| `EngagePoint` | `0x5ED5F1` | `0x5F7D4C` | Resolves pos id and calls renderer vtable `+0x140` with position. **Verified** |
| `Wander` / `WanderNotFar` | `0x5ED5BE`, `0x5ED53F`, `0x5ED588`, `0x5ED4F3` | `0x5F7C3C` | Calls renderer vtable `+0x188` and `+0x1B8`, using `sub+0x14`/`+0x16` and radius args shifted by 8. **Verified** |
| `LookAt` / `LookAtFollow` / `LookAtTurn` / `LookAtTurnFollow` | `0x5ED389`, `0x5ED35D`, `0x5ED305`, `0x5ED331` | `0x615A4C` | Target/orientation helper. **Open** details |
| `Follow` | `0x5ECEB7` / `0x5ECE90` | - | Movement/follow helper; not traced. **Open** |
| `MoveC` | `0x5C90E5` / `0x5C9099` | `0x5CA7F0` | Resolves char and pos id (2- or 3-arg form; third arg is mode via `0x5CB9D0`); calls renderer vtable `+0xF4` with pos xy and mode. **Verified** |
| `MoveCDir` | `0x5C905A` / `0x5C900E` | `0x5CA230` | Same but calls renderer vtable `+0xF8`. **Verified** |
| `MoveC_1tel` | `0x5C9177` / `0x5C9124` | `0x5CA430` | Resolves a teleport/anim id via table `0x02183784`/`0x0218378C` and calls renderer vtable `+0xFC`. **Verified** |
| `Capture` | `0x5ED2B7` | `0x5F6328` | Blocking capture/animation helper with `special` prefix and timing. **Partially verified** |
| `WanderInRectangle` / `MakeCorpse` / `WaitUntilDamaged` | `0x5C513B` / `0x5C4D0D` / `0x5C4DDF` | - | G7 handlers; not fully traced. **Open** |

`0x5CB9D0` maps movement mode strings to small integers: `0`/`2`/`3`/`4`/`5`
and one default path returning `0`. **Verified** in `0x5CB9D0`.

### 8.2 Objects, inventory, and reveal

| Command | Handler VA | Core helper | Fields / behavior |
|---|---:|---:|---|
| `AwardOb` (4 tokens) | `0x5ECCB0` | `0x53B3DC` | Resolves object placement by name (`0x53B464`), finds char, creates object with `0x53B5DC`, merges/notifies with `0x542898`. **Verified** outline |
| `AwardOb` (5 tokens) | `0x5BEDF0` | loop `0x53B464`/`0x53B5DC`/`0x542898` | Loops count from arg 4 using `0x6AA0EA`. **Verified** |
| `DeleteObjectsInWorldWithID` | `0x5BF340` | `0x53A3E4` | Resolves placement `(layer,index)`, unlinks matching active objects from cell chain, sets `+0x10=0xFF`, `+0x14=0`, name `"Someone"`. **Verified** |
| `DeleteObjectsInBackpackWithID` (3 tokens) | `0x5BF377` | `0x53A208` | Resolves placement key, scans char backpack and child containers (`0x53A9D8`, `0x48A93C`), marks object `+0x10=0xFF` and clears cell chain. **Verified** |
| `DeleteObjectsInBackpackWithID` (4 tokens) | `0x5BF3B1` | `0x539B0C` | Same, but decrements `obj+0x4A` stack count, frees object when count reaches 0. **Verified** |
| `DeleteObjectInWorldWithIDAndDebstr` | `0x5BF3D0` | `0x539FF8` | World delete with extra debstr argument. **Partially verified** |
| `DeleteObjectInBackpackWithIDAndDebstr` | `0x5BF40A` | `0x539F5C` | Backpack delete with debstr. **Partially verified** |
| `AwardObjToContainerInWorld` (3 compares) | `0x5BF447` / `0x5BF4B4` / `0x5BF50D` | `0x539DBC` | Creates object at placement, sets `obj+0x4A` count and `obj+0x0E` value. **Verified** |
| `AwardObjToContainerInBackpack` (2 compares) | `0x5BF58B` / `0x5BF5F7` | `0x539D0C` | Creates object and inserts into char `+0x100[25]` or container. **Verified** outline |
| `MakeHeld` | `0x5ECCFE` | `0x542088` | Finds char and backpack object by placement key; calls `0x469328`. **Verified** lookup |
| `GetOutHeldOb` | `0x5ECCDA` | `0x544154` | Resolves char only in this decompile; rest in helper. **Open** |
| `LooseOb` | `0x5ECC89` | `0x546D68` -> `0x546DE8` | Drops an item from a character. **Open** details |
| `SetObjInLeftHand` | `0x5BF653` | - | Handler body mutates held-item state; not fully traced. **Open** |
| `SetNoObjInLeftHand` | `0x5BF765` | - | Clears held item. **Open** |
| `IdentifyObject` | `0x5BEF2B` | inline | Resolves object by placement key, sets `obj+0x49 |= 2`. **Verified** |
| `SwapObj` | `0x5C1035` | - | Object swap helper. **Open** |
| `Reveal` | `0x5ECC3B` | `0x4D9A04`, `0x5F36C4` | Marks a reveal-list node (`+0x24=1`) matching `<id>` and `<target>`, then walks current-map entries with flag set and not processed. Each entry has nested placement list at `+0x2C` (`+0x08`/`+0x0C` u16 coords; `+0x10` next). For each matching free placement, creates object with `0x53B5DC`, sets `obj+0x4A` and `obj+0x0E`. **Verified** |
| `StealAllPlayersEquipmentAndPlaceAt` | `0x5C106F` | - | Equipment helper, not traced. **Open** |

### 8.3 Doors, shops, teleport, positions

| Command | Handler VA | Core helper | Fields / behavior |
|---|---:|---:|---|
| `IDoorOpen` | `0x5ECBC7` | `0x5F5778` -> `0x488F94` | Finds door by id, sets state `+0x91 = 0`, closed ratio `+0xB8 = 0`. **Verified** |
| `RDoorOpen` | `0x5ECB52` | `0x5F5778` -> `0x48B424` | Sets state `+0x91 = 8` (transitional; predicate treats as open). **Verified** |
| `IDoorClosed` | `0x5ECBA1` | `0x5F56F8` -> `0x488874` | Sets state `+0x91 = 1`, closed ratio `+0xB8 = 1.0`. **Verified** |
| `RDoorClosed` | `0x5ECB29` | `0x5F56F8` -> `0x48B0E4` | Sets state `+0x91 = 4`, then reaches `1`. **Verified** |
| `IDoorLocked` | `0x5ECB7B` | `0x5F5678` -> `0x488144` | Sets state `+0x91 = 2`, closed ratio `1.0`. **Verified** |
| `RDoorLocked` | `0x5ECB00` | `0x5F5678` -> `0x48ACE4` | Sets state `+0x91 = 0x10`, then reaches `2`. **Verified** |
| `SetDoorSpeed` | `0x5EC9A3` | `0x5F5878` | Finds by id, writes `door+0xB4 = atoi(arg) * 0.0001`. **Verified** |
| `SetDoorSpeedAll` | `0x5EC8F4` | inline | Writes `door+0xB4` for every door. **Verified** |
| `AddDoorKey` | `0x5EC8C3` | `0x5A03A0` | Allocates `0xC`-byte key node in a linked list; `+0x08` is next. **Verified** |
| `NotADoor` | `0x5EC89F` | `0x481B34` | Finds by map+id and sets bit 0 of `door+0x92`. **Verified** |
| `UUDoorStill` | `0x5EC9D4` | `0x5F5AF4` | Blocks while door state is in `{4,8,16}`. **Verified** |
| `MoveCart` | `0x5ECE16` | - | Cart mover; layout open. **Open** |
| `EnableTeleport` / `DisableTeleport` / `EnableMover` | `0x5ED800` / `0x5ED824` / `0x5ED7DC` | `0x546304` / `0x546394` | Teleport/mover state arrays; not traced here. **Open** |

## 9. Update order and tick model

- Main loop `0x58A100` runs `FUN_0058A820` then `FUN_0058AC70` repeatedly.
  **Verified** from disassembly of the loop.
- `0x58AC70` advances six timer counters, sets global timer flags, polls all VIG
  blocks in script-list order, then calls `0x5EDBD4`. **Verified** (see
  `vm-runtime.md`).
- `Wait` and several blocking commands (`EngageAndFace`, `Capture`,
  `UUDoorStill`) call `0x5EDBD4` directly inside their handler loop.
  **Verified**.
- `0x5EDBD4` is the main game update. Its call sequence includes script,
  input, rendering, and several subsystem updates, but this pass did not map
  each called function to a specific entity update order. AI/actor state is
  updated behind the `DAT_0357E1B4` vtable, not in the saved character record.
  **Open** exact per-entity update order.

Script-visible timer atoms (`ONESEC`, `HALFSEC`, `TENTHSEC`, `TENSEC`,
`FIVESEC`, `ONEMIN`) are global one-tick flags set before the VIG scan and
cleared after `0x5EDBD4`. There are no per-entity timers in the script VM.
**Verified** from `vm-runtime.md`.

## 10. Clean-room Rust boundary

The minimum model that covers script behavior, rendering, and saving is:

1. **Character store**
   - Stable internal handle (generational index preferred), script id string,
     serial id (`+0x1CC`), and optional `index` mirror for save/load ordering.
   - `hp: i16`, `max_hp: i16`, `ep: u32` (`+0x34`), `gold: u32` (`+0xA4`),
     flags `u32` (`+0x38`), stat block and opaque profile floats preserved.
   - Inventory slots `Vec<Option<ObjectHandle>>` with length 25 (`+0x100`,
     `+0x164`), plus three held/equipment slots and 19 extra reference slots
     preserved for save parity.
   - Actor state separate from serialized record: world X/Y (`u16`), facing,
     model/profile id, AI behavior mode, frozen/can-be-hit/locked/walk flags,
     movement target, animation state. These map to the engine actor object and
     the `DAT_0357E1B4` vtable calls.
   - Character definitions (`AddCharacter`) keyed by script id with profile id.

2. **Object store**
   - `Vec<Object>` with free-slot marker, placement key `(u8 layer, u16 index)`,
     name, map tag or `"new"`, `x/y` (`u16`) plus unknown `+0x02` preserved,
     definition id, cell-chain next link, flags, stack count, and 25 child slots.
   - Cell grid keyed by `y * width + x` holding the chain head.
   - Placement table with 8 layers and `0xF8` entries, at minimum name, value
     `+0x44`, orientation `+0x6C`, and flags `+0x70`.

3. **Door store**
   - `id`, map name, up to 4 components (object id, closed/open position in
     24.8 fixed, two angles), state enum `Open/Closed/Locked/Closing/Opening/Locking`,
     speed, closed ratio, flags, key list.
   - State machine must preserve transitional states because `UUDoorStill` and
     the predicates observe them.

4. **Other entity data**
   - Shops with id and stock object handles plus count.
   - Areas (rect lists by name), named positions (name, x, y, sizes, angle),
     carts (index, char index, position lookup).
   - Reveal-list entries (id, target, map, revealed flag, processed flag,
     nested placement list).

5. **Save adapter**
   - Serialize character `0x1D0` body with the exact pointer conversion tables,
     then variable-length profile array block (`N`, `N` dwords, random word,
     zero word).
   - Serialize objects with definition index, cell-next index, 25 child refs as
     indices or `-1`, and the `W * H` cell grid in `IMID`.
   - Serialize doors raw; serialize shops with stock indices.

Do not depend on uninitialized bytes in character `+0xB4..+0xFF`, `+0x165..+0x173`,
or P trailing bytes. They contain allocator leftovers.

## 11. Open questions

1. Exact meanings of character `+0x18` stats, `+0x30` secondary pair, `+0x40`
   profile floats, `+0x38` flag bits, `+0x48` object sub-slot, and the 3 + 19
   character object references.
2. Writer of the actor world position fields at `sub+0x14`/`sub+0x16`, and the
   reload path for the engine actor handle at `char+0xB0`.
3. Internal layout of the engine actor object behind `DAT_0357E1B4` and its
   vtable methods (AI state, facing, animation, movement).
4. Exact entity update order inside `0x5EDBD4`, including character, object,
   door, cart, and AI subsystems.
5. Layout of the `0x2C`-byte object definition record at `0x02142740` and of
   the `0xF8`-byte placement record at `0x0359F508` layers.
6. `Reveal` manager global address and full node layout; `0x4D9A04` and
   `0x5F36C4` were traced, but the manager base was not identified.
7. Cart `0x34`-byte record fields other than the character index byte `+0x1D`.
8. Semantics of `DAMAGED-`, `INCOMBAT-`, `ONMAP-`, `GOTORE-`, `AFFORD-`, `CC-`,
   `MSG-`, `FLYING-`.
9. `Setup`/`ClearCharList` ordering and whether `AddCharacter` definitions can
   produce active characters without a pending template.
10. Stale/serialized heap pointers in P records at `+0xAC` and `+0xB0`; the
    loader rebuilds `+0xAC`, but the `+0xB0` restoration path is not confirmed.
11. 3 door records (`dgargos`, `dmanor1_newdoor`, `dcand`) have component count
    1 but 2 populated slots; the live meaning of that count was not traced.
