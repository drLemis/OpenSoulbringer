# Save and Load Serialization (Phase 4.7)

Status: Phase 4.7 reverse-engineering notes from the retail EXE
`SoulbringeVCnoeax.exe` (image base `0x400000`) and `data\ai.dll`
(image base `0x10000000`). The original game was not launched, and no game
file was modified.

Evidence labels: **Confirmed** means a direct read of code or file bytes.
**Likely** means a strong inference from code shape. **Open** means the
field meaning is still unknown.

Files inspected (read only):

- `data\save\save-1\s_main.sav` (249,467 bytes, SHA-256 prefix `61b70ae23d213456`)
- `data\save\save-1\s_script.sav` (112,050 bytes, SHA-256 prefix `8ad146f5319a6a23`)
- `data\save\save-1\s_ai.sav` (256,318 bytes, SHA-256 prefix `6cc4ef36483a6df7`)
- `data\save.dat` (680 bytes, 5 x 136-byte records)
- `data\save\save-2` and `data\save\save0`..`save6` (empty at inspection time)
- `data\soul.opt` (32 bytes), `data\pos.txt` (6 bytes), `flags.dat` (155 bytes)

Ghidra projects used: a private copy of `sb_ghidra` for the EXE and the
existing `ai_ghidra` project (`AI`) for `ai.dll`.

## 1. Summary of findings

- All three save files are plain, little-endian, uncompressed, unencrypted
  binary. **Confirmed** at the write paths. No checksum, CRC, or hash exists
  in any save file. The only numeric footer checks are two file-position
  dwords in `s_ai.sav`.
- `s_main.sav` markers are written without NUL terminators by `0x59d614`.
  The `LASTTELE_START` / `LASTTELE_END` markers are written with NUL
  terminators by `0x616de8`. `s_script.sav` markers are written with NUL
  terminators by `0x59dab4` / `0x616de8`.
- `s_main.sav` has many variable-length sections. Phase 1 treated P records
  as fixed 532 bytes plus a 48-byte trailer, and treated L as a fixed
  236-byte block. The serializer shows that P records are variable length
  and that the 48-byte region is the tail of P record 3. The L section is a
  sequence of per-group counts, 59 zero counts in this save.
- `s_script.sav` holds all `CFlags` entries (including `gt_*`, `gg_*`,
  `gd_*`, `hp_*`, `xp_*`), timer atom flags, script-side linked lists,
  quest log, hex stone list, message pump, and loaded script file names.
- `s_ai.sav` is the AI subsystem state from `ai.dll`. Its first `0x300D8`
  bytes are a decoded header plus three 127 x 127 grids. The remaining
  `0xE860` bytes are polymorphic AI object records written through
  `ai.dll` virtual callbacks. That body is not field-decoded here.
- `data\save.dat` is a raw array of five 136-byte slot metadata records.
  Menu slots are indices 0..4. Slot -1 is the automatic/exit save used by
  the main loop. Slot -2 is a temporary save-and-reload slot.

## 2. Entry points and call flow

### 2.1 Function map

| VA | Role | Evidence |
|---|---|---|
| `0x00598880` | `SaveGame` orchestrator | **Confirmed** |
| `0x00598190` | `LoadGame` orchestrator | **Confirmed** |
| `0x00593bb0` | Save wrapper that sets base path `"s"` and calls `SaveGame` | **Confirmed** |
| `0x005980d4` | Load wrapper that sets cwd to data root, base path `"s"`, then calls `LoadGame` | **Confirmed** |
| `0x004c7020` | Slot -2 save-and-reload | **Confirmed** |
| `0x0058a100` | Main loop. Calls `0x593bb0(-1)` at `0x58a762` when `DAT_02092dec != 0` | **Confirmed** |
| `0x004493d0` | Front-end save/load menu. Reads and writes `save.dat` | **Confirmed** |
| `0x0044b0a0`, `0x0044baf0` | Menu save/load actions | **Confirmed** |
| `0x00534a80` | Builds `data\SAVE\SAVE<slot>` and changes cwd to it | **Confirmed** |
| `0x0059d660` | Builds `s_main.sav`, `s_script.sav`, `s_ai.sav` paths from base `"s"` | **Confirmed** |
| `0x00598b30` | Opens `s_main.sav` for load | **Confirmed** |
| `0x00598b90` | Opens `s_main.sav` for save | **Confirmed** |
| `0x00598aa0` | Closes `s_main.sav` | **Confirmed** |
| `0x0059c3c0` | Writes `HEADERSTART`..`HEADEREND` | **Confirmed** |
| `0x005a06b4` | Writes `LASTTELE_START`..`LASTTELE_END` | **Confirmed** |
| `0x005a0714` | Reads `LASTTELE_START`..`LASTTELE_END` | **Confirmed** |
| `0x0059a0a0` | Main writer for I..AD sections | **Confirmed** |
| `0x005998a0` | Main reader for I..AD sections and index fixups | **Confirmed** |
| `0x0059a950` | Reads and compares the 256-byte `*RELEASE*` block | **Confirmed** |
| `0x00599400` / `0x0059dab4` | Open `s_script.sav` for write / script serializer | **Confirmed** |
| `0x00599390` / `0x0059f424` | Open `s_script.sav` for read / script deserializer | **Confirmed** |
| `0x0059d810` | Post-save cleanup of dynamic AI/script references | **Confirmed** |
| `0x00598bf0` | Post-load world/level restore | **Confirmed** |
| `0x0058dc48` | Applies saved area and world-map names after load | **Confirmed** |

The `s_main.sav` marker helpers are `0x59d614` (write marker string without
NUL), `0x59d5a4` (read and compare fixed-length marker), `0x59ad78` (write
raw bytes), `0x59acb8` (read raw bytes), and `0x6a8c82` / `0x6a8b6b` (raw
stream write/read).

### 2.2 Save flow

1. Menu path (`0x4493d0` / `0x44b0a0`): the player selects slot index
   `0..4`, enters a name, and confirms. The menu stores the slot record in
   `save.dat`, writes all five records, sets `DAT_0202f054 = slot`, and calls
   `0x598880` (`SaveGame`).
2. Automatic slot -1 path: `0x58a100` calls `0x593bb0(-1)` when
   `DAT_02092dec != 0`. `0x593bb0` sets the base path to `"s"` and calls
   `0x598880`.
3. Slot -2 path: `0x4c7020` sets `DAT_0202f054 = -2`, calls `SaveGame`, then
   immediately calls `0x5980d4` (`LoadGame`).
4. `SaveGame` (`0x598880`) performs these steps in order. **Confirmed**:
   - `0x59d660` builds the three file names in `DAT_0202f060`,
     `DAT_0202f160`, and `DAT_0202f260`.
   - `0x534a80` changes cwd to `<data-root>\SAVE\SAVE<slot>`.
   - Calls AI interface `DAT_0357e1b4` methods `+0x200`, `+0x204`,
     `+0x208`, `+0x20c`. These write `s_ai.sav`.
   - `0x599400` opens `s_script.sav` (`"wb"` at `0x3690610`), calls
     `0x59dab4`, and closes the file.
   - `0x598b90` opens `s_main.sav` for write.
   - `0x59c3c0` writes header, `0x5a06b4` writes last teleport, then
     `SaveGame` writes `0x100` bytes from `DAT_02092cec` (`*RELEASE*`
     block) with `0x59ad78`.
   - `0x59a0a0` writes I..AD sections.
   - `0x598aa0` closes `s_main.sav`.
   - `0x59d810` cleans up runtime references.

The AI interface pointer `DAT_0357e1b4` is returned by `exchangeinterfaces`
in `ai.dll` at `0x100019B0`. The object is at `0x10085AB0`, and its vtable
pointer is `0x1007C108`. **Confirmed**.

### 2.3 Load flow

1. Menu path: `0x44b0a0` / `0x44baf0` checks record `+0 != 0xFFFF` for the
   selected record index `0..4`, then calls `0x5980d4(slot_index)`.
2. `0x5980d4` changes cwd to the data root, sets base path `"s"`, stores
   `DAT_0202f054`, and calls `0x598190` (`LoadGame`).
3. `LoadGame` (`0x598190`) performs these steps in order. **Confirmed**:
   - `0x59d660` builds the three file names, then `0x598b30` opens
     `s_main.sav` and calls `0x534a80` to change cwd to the slot folder.
   - Reads `HEADERSTART`, 256-byte area buffer, 20-byte world-map buffer,
     and `HEADEREND` (`0x59d5a4`, `0x59acb8`).
   - `0x5a0714` reads the last teleport record.
   - `0x58dc48` applies the area and world-map names.
   - `0x599390` opens and reads `s_script.sav` through `0x59f424`.
   - `0x598bf0` restores world and level state.
   - `0x59a950` reads 256 bytes into `DAT_02092cec` and compares the block
     with the `*RELEASE*` template at `DAT_0202f62c`.
   - `0x5998a0` reads I..AD sections and rebuilds in-memory pointers.
   - `0x598aa0` closes `s_main.sav`, then `0x59d810` performs post-load
     cleanup.
   - Calls AI interface methods `+0x210`, `+0x214`, `+0x218`, and `+0x21c`.
     `+0x21c` returns a pointer stored in `DAT_034fa71c`.
   - Applies door/object interpolation and updates runtime tables from saved
     indices.

The AI load methods are `+0x210 = 0x10009C40`, `+0x214 = 0x10009ED0`,
`+0x218 = 0x1000A0D0`, and `+0x21c = 0x1000A290`. **Confirmed**.

## 3. `s_main.sav` layout

All offsets below are absolute file offsets for `save-1\s_main.sav`.
Sections marked variable hold a count or size in the file.

### 3.1 Header and last teleport

| Offset | Size | Content | Notes |
|---:|---:|---|---|
| `0x00000` | 11 | `HEADERSTART` | No NUL |
| `0x0000B` | 256 | Area buffer | Copied from map entry `&DAT_035376FC + DAT_03561330 * 0x100`; starts with `eriv\0` |
| `0x0010B` | 20 | World-map buffer | Copied from `0x02BB3F38`; `east.map\0` |
| `0x0011F` | 9 | `HEADEREND` | No NUL |
| `0x00128` | 15 | `LASTTELE_START\0` | Written via `0x616de8` |
| `0x00137` | 4 | `DAT_01e786a8` | `0` in this save |
| `0x0013B` | 2 | `u16 length` | `8` = `strlen("ER_JETTY")` |
| `0x0013D` | 9 | String + NUL | `ER_JETTY\0`; source pointer is `DAT_01e4cfcc` |
| `0x00146` | 13 | `LASTTELE_END\0` | Written via `0x616de8` |
| `0x00153` | 256 | Release block | Raw copy of `DAT_02092cec`; starts with `*RELEASE*\0` and zero padding |

The byte at `0x00152` is not a standalone gap. It is the NUL terminator of
`LASTTELE_END\0`. The Phase 1 note counted it as a gap because the earlier
parser stripped the marker NUL. **Confirmed**.

The release block (`0x686c00` fills the template, `0x59a950` reads it) is a
fixed 256-byte buffer with no length prefix. **Confirmed**.

### 3.2 I section and IMID table

Writer: `0x59a0a0` lines for `ISTART`. Reader: `0x5998a0` lines 30-90.
Record size is `0xC0` (192 bytes). Count is a `u32` at `0x00259` (`199`).
Records start at `0x0025D`. **Confirmed**.

I record fields and load behavior:

| Offset | Type | Writer behavior | Loader behavior |
|---:|---|---|---|
| `+0x00` | `u32` | Raw | Read |
| `+0x04` | `u32` | Raw | Read |
| `+0x08` | `u32` | Nonzero pointer in `DAT_02142740` indexed by stride `0x2C` becomes index; zero becomes `0xFFFFFFFF` | Index becomes `DAT_02142740 + idx * 0x2C`; `0xFFFFFFFF` becomes `0` |
| `+0x0C` | `u16` | Raw | Read |
| `+0x0E` | `u16` | Raw | Read |
| `+0x10` | `u16` | Raw | Read |
| `+0x12` | `u16` | Raw | Read |
| `+0x14` | `i32` | Nonzero I-record pointer becomes `(ptr - 0x0359F52C) / 0xC0`; zero becomes `-1` | Index becomes `&DAT_0359F52C + idx * 0xC0` (Ghidra prints `* 0x60` because the symbol is a 16-bit pointer); `-1` becomes `0` |
| `+0x18` | `char[32]` | Raw name | Read |
| `+0x38` | `char[32]` | Raw tag | Read |
| `+0x48` | `u8` | Raw | Read |
| `+0x49` | `u8` | Raw | Read |
| `+0x4A` | `u8` | Raw | Read |
| `+0x4B` | `u8` | Raw | Read |
| `+0x4C` | `i32[25]` | Each nonzero I-record pointer becomes an index; zero becomes `-1` | Each index becomes an I-record pointer; `-1` becomes `0` |
| `+0xB0` | `u8` | Count of entries in `+0x4C` array | Loop bound for the array fixup |
| `+0xB1` | `15 bytes` | Raw | Read |

Correction to Phase 1: the 101 bytes of `0xFF` in records 38..44 and 138
are 25 dwords of `0xFFFFFFFF` at `+0x4C..+0xAF` plus the count byte `0x19`
at `+0xB0`. They are not 101 padding `0xFF` bytes. **Confirmed**.

`IMID` starts at `0x0979D` (4 bytes, no NUL). The table starts at `0x097A1`
and ends at `0x197A1` (`0x10000` bytes = 16,384 dwords). The loader clears
`DAT_02142778`, reads the table through `0x59acb8`, and converts each
`-1` to `0` and each other value to an I-record pointer. In this save the
product `DAT_03559124 * DAT_03559128` is 16,384, so this is a
`width * height` table (likely 128 x 128 cells). **Confirmed**.

`IEND` is at `0x197A1` (4 bytes). The writer writes the table size as
`product * 4` bytes.

### 3.3 P section

Writer: `0x59c8f0`. Reader: `0x59ce40`. Count is `DAT_03575F3C` (`4`).
**Confirmed**.

The section is variable length:

| Offset/size | Content |
|---|---|
| `PSTART` (6 bytes) | No NUL |
| `u32 count` | `4` |
| `PBODY` (5 bytes) | No NUL |
| For each record: `0x1D0` bytes | Raw character record copied from `DAT_0365AD2C[i]` |
| Then `u32 tail_count` | `14, 14, 14, 26` in this save |
| Then `u32 tail_array[tail_count]` | Mostly `1` and `0`; record 3 has 26 ones |
| Then `u32 field3c`, `u32 field40` | Record 0: `26924, 0`; 1: `23655, 0`; 2: `15574, 0`; 3: `3430, 0` |
| `PEND` (4 bytes) | No NUL |

There is no separate 48-byte P trailer. The `48` bytes at `0x1A004`
before `PEND` are the end of P record 3's tail: ten of the 26 one-dwords
plus the final two dwords. The Phase 1 note counted this tail fragment as
a section trailer. **Confirmed**.

The `0x1D0` base record has these serializer fixups:

| Offset | Type | Serializer/deserializer behavior |
|---:|---|---|
| `+0x000` | `char[24]` | Raw. Record 0 contains `P\0name\0...`; records 1..3 contain character names. |
| `+0x018` | `u16[10]` | Raw |
| `+0x02C` | `u16[4]` | Raw |
| `+0x034` | `u32` | Raw |
| `+0x038` | `u32` | Raw |
| `+0x040` | `f32[25]` | Raw |
| `+0x0A4` | `u32` | Raw |
| `+0x0A8` | `u32` | Raw |
| `+0x0AC` | pointer | Runtime pointer to a subobject. It is not stored directly. The subobject supplies the tail count, tail array, and two final dwords. The loader allocates a new subobject and restores its arrays. |
| `+0x0B0` | pointer | Runtime pointer. Not stored directly. |
| `+0x100` | `i32[25]` | Each entry is an I-record index. Writer converts 25 pointers to indices. Loader converts indices back to I-record pointers. `-1` becomes null. |
| `+0x164` | `u8` | Count for the `+0x100` array. Value is `25` in all four records. |
| `+0x165..+0x173` | bytes | Raw. Record 3 has stale non-zero bytes here. |
| `+0x174` | `i32[3]` | Three I-record references. Writer converts pointers to indices; loader converts indices to pointers. Record 2 has `197, 197, -1`. |
| `+0x180` | `i32[19]` | Nineteen I-record references at offsets `+0x180..+0x1C8`. Writer converts pointers to indices; loader converts indices to pointers. All are `-1` in this save. |
| `+0x1CC` | `u32` | Raw sequence id: `10000`, `10001`, `10002`, `10003`. |

The Phase 1 note described `+0x100` as `i32[20]` and the bytes after
`+0x150` as unknown. The serializer converts 25 dwords (`+0x100..+0x163`)
using the byte count at `+0x164`. **Confirmed**.

The loader calls `0x59b0f0` after copying each character record. That helper
resolves runtime fields and map data for the character record. Its internal
field meanings are **Open**.

The P base record contains raw stale bytes in records such as record 3
(`rigSeesPlayer`, `tflagcon` fragments). The serializer copies the whole
`0x1D0` struct memory. The loader reads those bytes but their meaning is
**Open**.

### 3.4 D section

Writer: `0x59a0a0`. Reader: `0x5998a0`. Records are raw `0xE0` (224) bytes
from `DAT_034FAC20`; count is `DAT_03532C20` (`182`). Layout:
`DSTART`, `u32 count`, `DBODY`, records, `DEND`. **Confirmed**.

On load the record is read unchanged. For records whose level name at
`+0xBD` equals the current level name, the loader also rebuilds runtime
object poses in `DAT_0357E1B8`. It does not modify the saved record.

Door record fields used by the loader:

- `+0x90` `u8`: populated component slot count.
- `+0x91` `u8`: door state (`0` open, `1` closed, `2` locked).
- `+0xB4` `f32`: door speed; observed `0.03` or `0.003`.
- `+0xB8` `f32`: open fraction `f`, `0.0` or `1.0` in this save.
- `+0xBD` `char[32]`: level name.
- Components begin at record offset `0`. Each component is 36 bytes
  (`9` dwords), and the loader steps by `0x24` for each populated slot:
  - `+0x00` `u32` component/object id.
  - `+0x04..+0x0C` `i32[3]` pose A coordinates in 24.8 fixed point.
  - `+0x10..+0x18` `i32[3]` pose B coordinates in 24.8 fixed point.
  - `+0x1C` `f32` angle A in radians.
  - `+0x20` `f32` angle B in radians.

The loader interpolates with `f` from `+0xB8`:

- `x = Bx + (Ax - Bx) * f`
- `y = By + (Ay - By) * f`
- `z = Bz + (Az - Bz) * f`
- `angle = Bangle + (Aangle - Bangle) * f`

For coordinates it converts the saved `i32` values to float, interpolates,
and truncates the result back to `i32`. It does not rescale the coordinates:
the saved values already use the 24.8 scale (for example `0x6000` = 96.0).
For angles it wraps the difference into `[-pi, +pi]` using the constants at
`0x36906A8..0x36906C0`, then stores the `f32` result in the runtime object
slot indexed by the component id. **Confirmed** from `0x5998A0` and the
disassembly around `0x599AD0..0x599C92`.

### 3.5 CAM, MISC, EM, L, MAC, MINE, LINTER, SHOPS, AD

#### CAM

Writer `0x59c140`; reader `0x59bff0`. Fixed 20 dwords = 80 bytes, copied
raw from globals `0x03575F4C..0x03575F98`. No pointer conversion. **Confirmed**.
Content is camera/view state; individual meanings are **Open**.

#### MISC

Writer `0x59bc70`; reader `0x59bad0`. Fixed 84 bytes in this save. The
serializer writes these fields in order:

| Payload offset | Size | Source/runtime global | Save value |
|---:|---:|---|---|
| `+0x00` | 6 | Constant at `0x36710D8` | all zero |
| `+0x06` | 4 | `0x006B80D8` | `-1` |
| `+0x0A` | 4 | `0x03556324` | `0` |
| `+0x0E` | `4 * count` | `count = [0x03556324]`; data at `0x035559A4`, stride `0x4C` | count `0` |
| `+0x0E` | 8 | `f64` at `0x00709BF0` | `0.01` (`0x3F847AE147AE147B`) |
| `+0x16` | 16 | dwords `0x0200F530`, `0x0200F534`, `0x0200F538`, `0x0200F53C` | `0,0,0,0` |
| `+0x26` | 1 | byte `0x0200F540` | `0` |
| `+0x27` | 1 | byte `0x034E9EB4` | `1` |
| `+0x28` | 4 | `0x03532C24` | `0` |
| `+0x2C` | 4 | `0x03554D90` | `0` |
| `+0x30` | `4 * count` | `count = [0x03554D90]`; data at `0x03540560`, stride `0x54` | count `0` |
| `+0x30` | 4 | `0x006B851C` | `10004` |
| `+0x34` | 4 | `0x020933E8` | `0` |
| `+0x38` | `count * 0x2AC` | `count = [0x020933E8]`; data at `0x02092F68` | count `0` |
| `+0x38` | 4 | `0x03575F40` | `0` |
| `+0x3C` | 4 | `0x03575F8C` | `0` |
| `+0x40` | 4 | `0x0359F4F8` | `0` |
| `+0x44` | 4 | `0x02A98750` | `0` |
| `+0x48` | 4 | `0x0359F4FC` | `0` |
| `+0x4C` | 4 | `0x0359F500` | `0` |
| `+0x50` | 4 | `0x0359F504` | `0` |

The offsets in the table after variable blocks assume zero counts, which is
true for this save. All fields are copied raw and are not converted on load.
**Confirmed**.

#### EM

Writer `0x59a0a0`; reader `0x5998a0`; field conversion via `0x59d734` and
`0x59d704`. Layout: `u32 count`, then `count` records of `0x34` bytes. In
this save `count = 1`.

Each record has 13 dwords. Offsets `+0x28`, `+0x2C`, and `+0x30` are indices
into the 114-entry (`0x72`) lookup table `DAT_0202F360`. The writer converts
the runtime pointers to indices and the loader converts the indices back to
pointers. E.g. `+0x28 = 1`, `+0x2C = 5`, `+0x30 = 25` in this save. The
other record bytes are raw. Record semantics are **Open** (coordinate-like
floats and flags).

#### L

Writer `0x59b4b0`; reader `0x59adb0`. Layout: `LSTART` (6 bytes), then for
each group `g = 0..DAT_034FAC14` (`59` groups in this save): `u32 count`,
then `count` records of `0x278` bytes. Each record has I-record reference
fields that are converted between pointers and indices. In this save every
count is `0`, so the payload is `59 * 4 = 236` zero bytes. **Confirmed**.
The record fields are not decoded; they use the same pointer fixup pattern
as P records but at offsets visible in `0x59b4b0`.

#### MAC

Writer `0x59a0a0`; reader `0x5998a0`. In this save:

- `MACSTART` (8 bytes)
- 16 raw records of `0x208` bytes from `0x0365AEBC` = 8,320 bytes
- 10 raw records of `0x2B0` bytes from `0x0365CF3C` = 6,880 bytes
- Two `u16` values written with `0x59ad78`: `0x202F524` and `0x202F528` = 4 bytes
- `MACEND` (6 bytes)

Total payload: `8,320 + 6,880 + 4 = 15,204` bytes. **Confirmed**. All
record bytes are copied raw with no pointer conversions. Phase 1's UTF-16
fragments (`Cut`, `Cut Low`, `lash`, `unge`, `tab`) are inside these raw
records.

#### MINE

Writer `0x59a0a0`; reader `0x5998a0`. Layout:

- `MINESTART` (9 bytes)
- 7 raw records of `0x18` bytes from `0x03537640` = `0xA8` bytes.
  Before writing, the writer updates each record's `+0x10` and `+0x14`
  fields by calling AI interface methods `+0x310` and `+0x314`.
- `DAT_034FAC18` pairs of `u32`: `DAT_0357E1F4[i]` and `DAT_0357E1F8[i]`,
  stride `0x44` on disk output but two dwords written per entry. In this
  save `DAT_034FAC18 = 110`, so 880 bytes.
- One final `u32` from `0x006B8384`.
- `MINEEND` (7 bytes)

Total `0xA8 + 110 * 8 + 4 = 1,052` bytes. **Confirmed**. Loader reads the
same fields back through `0x59acb8`.

#### LINTER

Writer `0x59aa80`; reader `0x59aa40`. Layout:
`LINTERSTART` (11 bytes), `u32 count` from `DAT_02140474`, raw `0x1000`
bytes from `DAT_0213F474`, `LINTEREND` (9 bytes). In this save `count = 0`,
buffer all zero, payload `4 + 4,096 = 4,100` bytes. **Confirmed**.

`DAT_0213F474` and `DAT_02140474` are the `PostMsg` message buffer and its
count from `ghidra/notes/vm-runtime.md` section 10. LINTER therefore preserves
up to 16 queued 256-byte message entries. **Likely**. The loader reads the
count and the fixed 4,096-byte buffer without size conversion.

#### SHOPS

Writer `0x59a0a0`; reader `0x5998a0`. Layout:
`SHOPSSTART` (10 bytes), `u32 count` from `DAT_0202F048` (`20`), then
`count` records of `0xFD8` (4,056) bytes from `0x0200F548`, then `SHOPSEND`
(8 bytes). **Confirmed**.

Each shop record:

- `+0x00` `char[32]`: shop id.
- `+0x20` `u16`, `+0x22` `u16`, `+0x24` `f32`, `+0x28` `f32`: raw.
- `+0x2C` `i32[1000]`: item/object indices.
- `+0xFCC` `u32`: item count.
- `+0xFCD` 11 bytes: raw zero padding.

Writer converts the first `count` entries of `+0x2C` from I-record pointers
to indices (`-1` for null). Loader converts them back to I-record pointers
(`0` for `-1`). The rest of the array is raw. **Confirmed**.

#### AD

Writer `0x59a0a0`; reader `0x5998a0`. Layout:
`ADSTART` (7 bytes), 15 dwords, `ADEND` (5 bytes). In this save:
`193, 3, -1, 0, -1, 0, -1, 0, 193, 1, -1, 0, -1, 0, 1`.

Interpretation from the writer/reader conversions:

- `+0x00`: I-record pointer converted to index or `-1`.
- `+0x04`: raw dword.
- Six alternating pairs from `+0x08` to `+0x34`: I-record pointer converted
  to index (at `+0x08, +0x10, +0x18, +0x20, +0x28, +0x30`), then raw dword
  (at `+0x0C, +0x14, +0x1C, +0x24, +0x2C, +0x34`).
- `+0x38`: raw dword from `0x006B80E4` (`1` here).

There are 7 I-record references and 8 raw dwords. On load, the reader
converts each reference index back to an I-record pointer or null.
**Confirmed**.

### 3.6 What the loader recomputes versus reads

| Section | Read directly | Recomputed or fixed up on load |
|---|---|---|
| Header, LASTTELE, RELEASE | All bytes | Area/world names applied to current map by `0x58dc48`; last teleport applied through `0x54c434` |
| I records | All fields | `+0x08`, `+0x14`, `+0x4C[0..+0xB0)` converted from indices to pointers; no new values generated |
| IMID | All entries | `-1` to null, other values to I pointers |
| P records | Base, tail count, tail array, final dwords | I indices at `+0x100..+0x163`, `+0x174..+0x17C`, `+0x180..+0x1C8` converted to pointers; subobject allocated; `0x59b0f0` resolves runtime fields |
| D records | All bytes | Runtime poses in `DAT_0357E1B8` rebuilt for current level only |
| CAM, MISC, MAC, MINE, SHOPS, AD | Raw fields | Pointer/index fields converted as listed above |
| EM | Record bytes | Three lookup-table indices converted to pointers |
| L | Group counts and records | I-index fields converted to pointers |
| LINTER | Count and 4 KiB buffer | None |

## 4. `s_script.sav` layout

Serializer: `0x59dab4` (`SaveScript` logic). Deserializer: `0x59f424`.
Markers include NUL terminators. **Confirmed**.

### 4.1 Header

| Offset | Type | Content |
|---:|---|---|
| `0x00` | 17 bytes | `GREG_LOGIC_START\0` |
| `0x11` | `u32` | Format version `3`. Loader compares it with `DAT_006B8704`; mismatch aborts load. |
| `0x15` | `u32` | `DAT_01E786A0` (`0`) |
| `0x19` | `i32[7]` | Timer deltas written as `counter - timeGetTime()` in this order: `DAT_01E4CFF0`, `DAT_01E4CFD8`, `DAT_01E4CFDC`, `DAT_01E4CFE0`, `DAT_01E4CFE4`, `DAT_01E4CFE8`, `DAT_01E4CFEC`. In this save all are `-892898897` (`0xCAC771AF`). |
| `0x35` | `u32[6]` | Timer atom flags: `TENTHSEC` (`0x6B86EC`), `HALFSEC` (`0x6B86F0`), `ONESEC` (`0x6B8518`), `FIVESEC` (`0x6B8520`), `TENSEC` (`0x6B8524`), `ONEMIN` (`0x6B86E8`). All `1` here. |
| `0x4D` | `u16` + bytes | `name_len` (strlen, `8`), then `name_len + 1` bytes: `PCstage1\0` (`DAT_01E4CFC8`) |
| `0x58` | `u32` | Flag `DAT_01E4D014` (`1`) |
| `0x5C` | `char[32]` | Present only when the flag is nonzero: current script file `eriv.s` from `DAT_01E4CFF4` |

Important timer behavior: the loader reads the seven timer deltas into stack
locals and never stores them back to the runtime timer counters. Only the
six timer atom flag dwords are restored. **Confirmed** from `0x59F424` and
the absence of any later use of the stack locals.

### 4.2 Sections in order

All marker strings below include their NUL terminator in the file.

1. `FLAGS_START\0`
   - `u32 count` (`128`).
   - Each entry: `u16 len` (strlen + 1), `char[len]` name including NUL,
     `i16 value`.
   - The loader frees and clears `CFlags` (`DAT_01E4EF78`), then inserts
     each entry through `0x4D9FC0` (`CFlags::Add` with value).
   - This section holds all script variables and flags (`gd_*`, `gg_*`,
     `gt_*`, `hp_*`, `xp_*`, etc.). `ClearFlags` clears this same table at
     runtime, so a script `ClearFlags` removes entries from the next save.
   - `FLAGS_END\0`

2. `CHAR_WOBJ_MAN_START\0`
   - `u32 count` (`609`).
   - Each entry: counted string (u16 strlen + 1 + bytes including NUL),
     counted string again, `u32`, `u32`.
   - Writer output matches `0x59dab4` lines 140-188. Loader is `0x5FFB14`.
   - `CHAR_WOBJ_MAN_END\0`

3. `CHARSET_START\0`
   - `u32 count` (`58`).
   - Each entry: counted string, counted string.
   - Loader calls `0x5A0250` to insert a pair.
   - `CHARSET_END\0`

4. `CHARINFO_START\0` (via `0x673F90` writer, `0x673D50` loader)
   - `u16 count` (`897`).
   - Each entry is `CHAR_START\0`, serialized character-init record, then
     `CHAR_END\0` (record helpers `0x6713B0` / `0x671150`).
   - `CHARINFO_END\0`
   - Inner record fields are not decoded here; they contain character model
     and script identifiers plus numeric fields.

5. `SCRIPT_START\0` (via `0x6029C0` writer, `0x602DB4` loader)
   - `u16 count` (`11`).
   - Each entry: `u16 len` (strlen + 1), `char[len]` file name including NUL.
     In this save: `hcompass.s`, `xp.s`, `hexstns.s`, `common.s`, `demo.s`,
     `shops.s`, `doors.s`, `chars.s`, `macros.s`, `setup.s`, `eriv.s`.
   - Loader reads each name and calls `0x603840` (`LoadScript`).
   - `SCRIPT_END\0`

6. `DOORKEY_START\0`
   - `u16 count` (`11`).
   - Each entry: counted key string, counted door/level string.
   - `DOORKEY_END\0`

7. `CHAR_PROFMAN_START\0` (via `0x602604` / `0x601C20`)
   - `u32 count` (`195`).
   - Each entry: counted name string, `CHAR_PROF_START\0`, `u32`, optional
     counted string (u16 length `0` when absent), `u32`, `CHAR_PROF_END\0`.
   - `CHAR_PROFMAN_END\0`

8. `CHAR_MACRO_MAN_START\0`
   - `u32 count` (`47`).
   - Each entry: `CHAR_MACRO_START\0`, optional counted string, `u32`,
     `u32`, `15` dwords, `15` bytes, `15` words, `CHAR_MACRO_END\0`.
   - The first entry in this save is `0x180ED..0x1818C` (160 bytes):
     `M_HAMM_SWORD\0`, `0`, `2`, then 15 dwords starting `0x224, 0x225, -1...`.
   - `CHAR_MACRO_MAN_END\0`

9. `QUESTLOG_START\0`
   - `u32 count` (`0` in this save).
   - Each entry: three counted strings, `u32`, `u32`.
   - `QUESTLOG_END\0`

10. `HEX_STONE_START\0` (loader `0x5FDB20`)
    - `u32 count` (`15`).
    - Each entry: counted string, counted string, `u32`, `u16`, `u16`,
      counted string, `u32`, counted string.
    - `HEX_STONE_END\0`

11. `HEXCOMPLIST_START\0` (loader `0x5FBB10`)
    - `u32 count` (`131`).
    - Each entry: `HEXCOMP_START\0`, counted string, `HEXCOMP_END\0`.
    - `HEXCOMPLIST_END\0`

12. `MESSAGEPUMP_START\0` (loader `0x5FAE60`)
    - `u32 manager_field` (`1`).
    - `u32 count` (`0`).
    - Each node: `MESSAGEPUMPNODE_START\0`, `u32 nonzero_flag`, two state
      dwords (raw when flag is zero, absolute `timeGetTime()` offsets when
      nonzero), counted UTF-16LE string (`u16` character count, then
      `count * 2 + 2` bytes including UTF-16 NUL), `u32`, `MESSAGEPUMPNODE_END\0`.
    - `MESSAGEPUMP_END\0`

13. `CSWAPMODELLIST_START\0` (loader `0x5FA890`)
    - `u32 count` (`0` in this save).
    - Each entry: `CSWAPMODEL_START\0`, two counted strings,
      `CSWAPMODEL_END\0` (writer uses `0x616de8` / `0x616c88`; entry format
      not exercised by this save).
    - `CSWAPMODELLIST_END\0`

14. `GREG_LOGIC_END\0` at EOF.

The script flags are a complete snapshot of `CFlags`; there is no separate
flag store in `s_main.sav` or `s_ai.sav`. **Confirmed**.

## 5. `s_ai.sav` layout

Writer entry is `ai.dll` `0x100098B0` (`SaveGame` calls it through vtable
`+0x200`). Reader entry is `0x10009C40` (vtable `+0x210`).

### 5.1 Header: `0x000000..0x0300D7`

| Offset | Size | Content | Save value |
|---:|---:|---|---|
| `0x00` | `u32` | Format constant | `12` (`0xC`) |
| `0x04` | `u32` | `*(u32 *)(DAT_10085524 + 0x64)` | `7` |
| `0x08` | 8 | `*(8 bytes *)(DAT_10085524 + 0x10)` | `00 00 00 00 00 90 8f 40` |
| `0x10` | `u32` | `*(u32 *)(DAT_10085524 + 0x18)` | `4` |
| `0x14` | `u32` | `DAT_10085B4C` | `0` |
| `0x18` | `f32` | `DAT_10085B50` | `0.2` |
| `0x1C` | `u32` | `DAT_10085B54` | `0` |
| `0x20` | `u16[4]` | `DAT_10085B60`, `+2`, `DAT_10085B64`, `+2` | `200, 200, 400, 400` |
| `0x28` | counted string | Length `u32`, then bytes without NUL; source `DAT_10085B20` | empty |
| `0x2C` | list | `u32 count` from `DAT_100AA140` (`0`), then per entry counted string and 3 dwords; writer `0x1005DF30` | count `0` |
| `0x30` | opaque block | Output of `0x1003FCD0` / input of `0x1003FD00`; variable length in this save `0xC90` bytes | `0x30..0xCBF` |
| `0xCC0` | `u32` | Grid width | `127` |
| `0xCC4` | `u32` | Grid height | `127` |
| `0xCC8` | `4 * 127 * 127` | First grid of `i32` cells, from grid object `+0x60` | `64,516` bytes |
| `0x108CC` | `4 * 127 * 127` | Second grid, from `+0x100` | `64,516` bytes |
| `0x204D0` | `4 * 127 * 127` | Third grid, from `+0x68` | `64,516` bytes |
| `0x300D4` | `u32` | Current file offset after header (`0x300D4`) | `0x300D4` |

The writer `0x10031810` writes the three grids as `width * height * 4` bytes
each from the grid object at `param_1 + 0x60`, `+0x100`, and `+0x68`. Header
end is at `0x300D8`. **Confirmed**.

### 5.2 Body: `0x0300D8..0x03E935`

The body is written by virtual callbacks during the `SaveGame` AI loops:

- Vtable `+0x204` = `0x10009A20`: write a 4-byte object handle. If nonzero,
  call object virtual methods `+0x2c` and `+0x1c` with callback `0x10009A60`.
- Vtable `+0x208` = `0x10009A80`: write a 4-byte handle from object `+0x98`.
  If nonzero, serialize through virtual methods. If zero, write handle,
  write `object + 0x114`, and call `0x10051390`.
- Callbacks are invoked by `SaveGame` for:
  - `DAT_034FAC18` entries in the first loop.
  - Current-level entries in `DAT_0214047C` (two writes each).
  - `DAT_03575F3C` character objects (`4`).
  - Zone records in `DAT_012B3A50` groups (`DAT_034FAC14 + 1` groups).

The load side uses `+0x214` = `0x10009ED0` and `+0x218` = `0x1000A0D0` to
read handles and construct objects. `FUN_10066F20` resolves object
identifiers during `+0x214`. The body contains polymorphic, class-specific
records and raw object handles. It is not field-decoded in this phase.
**Confirmed for mechanism; Open for per-class fields.**

### 5.3 Footer

- `0x3E936`: `u32` = current file offset (`0x3E936`).
- `0x3E93A`: `u32` = `0`.
- EOF at `0x3E93E` (`256,318` bytes).

`SaveGame` finalizer `0x10009AF0` (vtable `+0x20c`) writes the two callback
tables, one zero dword, the current-offset dword, one zero dword, then
closes the stream through `0x10031F40`. There is no checksum. **Confirmed**.

### 5.4 Relation to other saves

`s_ai.sav` does not contain `CFlags` or script timer atoms. It contains AI
object state, map grids, and AI-created linked-list data. It references
engine objects by saved handles; it is not a simple copy of `s_main.sav`.

## 6. `save.dat` and slot conventions

### 6.1 Path resolution

`0x534A80` builds:

```
<data-root> + "\\SAVE\\SAVE" + itoa(DAT_0202f054, 10)
```

and calls `0x4D8944` (`chdir`). Example: slot `0` maps to
`data\SAVE\SAVE0` = `data\save\save0`; slot `-1` maps to
`data\save\save-1`; slot `-2` maps to `data\save\save-2`. **Confirmed**.

After the chdir, `0x59D660` uses base path `"s"` and appends:

- `_main.sav` -> `s_main.sav`
- `_script.sav` -> `s_script.sav`
- `_ai.sav` -> `s_ai.sav`

Special slots:

- `-1`: automatic/exit save. Main loop `0x58A100` calls `0x593BB0(-1)` when
  `DAT_02092DEC != 0`. The shipped original `data\save\save-1` is this slot.
- `-2`: temporary save then immediate reload, called by `0x4C7020`.
- `0..4`: the five menu records in `data\save.dat`.

Observed directories at inspection: `save-1` contains the three save files;
`save-2` and `save0`..`save6` were empty.

### 6.2 `data\save.dat`

The file is exactly five 136-byte (`0x88`) records, little-endian, with no
header or checksum. The menu loads all `5 * 0x88` bytes into `DAT_01E48920`
at `0x4493D0`; if the file is missing it creates it with all five records
set to slot `-1` (`0xFFFF`) and zeros. **Confirmed**.

Each record:

| Offset | Type | Meaning |
|---:|---|---|
| `+0x00` | `u16` | Slot validity. Value is the slot index when written (`0..4`); `0xFFFF` means empty. |
| `+0x02` | `wchar_t[64]` (UTF-16LE) | Display name, NUL-terminated. Bytes after the NUL are left unchanged. |
| `+0x82` | `i16` | Character level/class byte from character object `+0x38` (`movsx`). |
| `+0x84` | `u32` | Timestamp written by `0x6A9202` (CRT `mktime`-style value). |

The current file contains these names and values:

| Record | Slot field | Name (UTF-16LE) | Level `+0x82` | Timestamp `+0x84` |
|---:|---:|---|---:|---:|
| 0 | `0` | `11` | `12` | `0x383E757B` |
| 1 | `1` | `12` | `12` | `0x383E7C70` |
| 2 | `2` | `13` | `12` | `0x383E7DDB` |
| 3 | `3` | `14` | `13` | `0x383EAE00` |
| 4 | `4` | `oldtest` | `1` | `0x3845010D` |

Stale bytes remain after the NUL terminator in several name fields (for
example `es`, `s`, `jf`, `test`, `sh`, `m all`). The menu copies a new name
into `+0x02` and writes a NUL at the end, but does not clear the rest of the
64-wchar field. **Confirmed**.

The save menu path writes all five records after a new save in `0x44B0A0` /
`0x44BAF0` using mode `"wb"` on `save.dat`. Load menu `0x44B0A0` checks
record `+0 == 0xFFFF` to reject empty slots and then calls `0x5980D4`
with the record index as the slot number. **Confirmed**.

### 6.3 Requirements for a slot to display and load

- `save.dat` must contain the five-record array (or be absent, in which case
  the game creates all-empty records).
- The menu row uses record index `0..4`; the record `+0x00` field must not
  be `0xFFFF`. The name at `+0x02` should be a non-empty UTF-16LE string.
- The directory `data\save\save<slot>` must exist and contain
  `s_main.sav`, `s_script.sav`, and `s_ai.sav`.
- `s_main.sav` must start with `HEADERSTART`, contain all markers in the
  order above, and end at `ADEND`.
- `s_script.sav` must start with `GREG_LOGIC_START\0`, have version `3`, and
  end with `GREG_LOGIC_END\0`.
- `s_ai.sav` must start with format constant `12`, have the three grids at
  the header offsets, and have a body readable by the AI object callbacks.
- No checksum, CRC, or encryption key is required.

## 7. Other files

- `data\soul.opt` (32 bytes): option values, not a save state.
- `data\pos.txt` (6 bytes, `52,52\n`): cached position text, not used by
  save/load.
- `flags.dat` in the install root (155 bytes): per-install runtime switches
  (`TOMS_LOCK`, `TOMS_IN_CONTROLL`, `FULL`, `EDITOR`, `FRONTEND`, etc.).
  It is not a save file.
- User profile search found no Soulbringer save files outside the game
  folder. Only unrelated game saves and a temporary backup copy of
  `flags.dat` / `soul.opt` exist.

## 8. Phase 4.7 implications and open questions

1. **Parser corrections needed in `src/data/save.rs`**
   - P records are variable length: `0x1D0` bytes, then `u32 count`,
     `count * 4` bytes, and 8 bytes. There is no separate 48-byte trailer.
   - `+0x100` in P records is `i32[25]` with count at `+0x164`; `+0x174`
     has 3 references and `+0x180` has 19 references.
   - I record `+0x4C` is `i32[25]` plus count byte at `+0xB0`.
   - L is a list of group counts and variable records, not a fixed 236-byte
     opaque blob.
   - LASTTELE payload is a 4-byte dword, `u16 strlen`, and
     `strlen + 1` bytes. The extra zero seen in Phase 1 is the marker NUL.
   - AD has 7 I-record references and 8 raw dwords, not 15 raw dwords.
   - MISC/CAM/MAC/MINE/EM/LINTER sizes follow their count/record rules;
     the observed fixed sizes are consequences of the current save values.

2. **Minimal compatible save writer**
   - Write all five `save.dat` fields, the slot directory, and the three
     save files.
   - For `s_main.sav`, preserve raw bytes for unknown or stale fields, or
     zero them consistently. The original loader reads P/I/L/AD indices and
     expects `-1` for null references.
   - For `s_script.sav`, write version `3`, all `CFlags` entries, and the
     linked-list sections. A zero-count section is valid for most lists in
     a limited state, but all markers must be present.
   - For `s_ai.sav`, the body cannot yet be generated field-by-field. To load
     the original `save-1` body as-is, keep the original `s_ai.sav` or
     round-trip its header and opaque body. A freshly generated minimal body
     is **Open** and may fail AI object callbacks in the original game.

3. **Loading `save-1` into `GameSession`**
   - Known state: area `eriv`, world map `east.map`, last teleport
     `ER_JETTY`, 199 I slots, 4 character records, 182 door records, 20
     shops, 128 CFlags entries, 609 character WOBJ pairs, 58 charset pairs,
     897 character init records, 11 loaded script files, 11 door keys, and
     15 hex stone entries.
   - Player/NPC position and stats still need mapping from P records and
     live engine state. The P record contains candidate character fields at
     `+0x018`, `+0x02C`, `+0x040`, but no verified position triple yet.
   - Door poses can be reconstructed for the current level from component
     fields and `+0xB8`.
   - Inventory links are P `+0x100` entries pointing to I records 191..198
     in this save. I record meanings beyond names and references remain
     **Open**.

4. **Open questions**
   - Semantics of MISC/CAM/EM/L/MAC/MINE globals and record fields.
   - Semantics of P tail arrays and `+0x0AC` subobject.
   - Inner `CHARINFO` and `CHAR_PROF` record fields.
   - Per-class `s_ai.sav` body layout and whether original slot handles must
     match exact heap allocation order.
   - Whether the game creates missing `data\save\save<N>` directories or
     requires them to exist. Empty directories were observed after tests,
     but the save path only calls `chdir`.
   - The shipped `data\save.dat` lists five non-empty records while only
     `save-1` had files at inspection. The original records may be template
     or stale data; only `save-1` was loadable at inspection time.
