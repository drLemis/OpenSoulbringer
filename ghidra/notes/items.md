# Items, inventory, equipment, and shops (Phase 4.5)

Status: reverse-engineering notes from static inspection of
`E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(3,293,184 bytes, image base `0x400000`) and read-only inspection of
`data\obj.dat`, `data\iobjs.dat`, `data\globalob.dat`, `data\tnames.dat`,
`data\nwobj.dat`, `data\script\*.s`, and `data\save\save-1\s_main.sav`.
The original game was not launched. No original file was modified.

Evidence labels: **Confirmed** = read from code or data. **Likely** = strong
inference from code shape. **Hypothesis** = open.

Addresses are VAs (image base included). Ghidra 12.2 headless decompilation
and Capstone 5.0.7 cross-checks were used. Ghidra auto-analysis did not split
several handler bodies or helper entry blocks into functions, so some VAs
below are internal entry points inside larger routines.

Related notes: `docs/notes/save.md`, `docs/notes/nwobj.md`,
`docs/FORMATS.md`, `ghidra/notes/vm-dispatch.md`,
`ghidra/notes/dispatch-map.tsv`.

## 1. Summary

- `obj.dat` is a text database of 310 object definitions in 3 active type
  buckets. Each record is parsed into a fixed 248-byte (`0xf8`) struct.
- Live world items, inventory items, shop stock, and containers are all
  instances of one 192-byte (`0xc0`) item structure in a global pool at
  `0x359f52c`. Save `I` records are a direct serialization of this pool.
- A character holds gold at `+0xa4`, an embedded 25-slot backpack at
  `+0xb4` (item array at `+0x100`, capacity byte at `+0x164`), two held
  object pointers at `+0x174` and `+0x178` (right hand and mirrored
  equipped/drawn weapon), a script left-hand pointer at `+0x17c`, and 19
  equipment slots at `+0x180..+0x1c8`.
- Shop records at `0x200f548` (stride `0xfd8`) hold pointers to pool
  instances. They do not store definition IDs. Save shop entries are pool
  indices.
- Armor slot mapping, ring stat bonuses, gold, stacking, identification,
  durability damage, and shop stock operations are located. Combat damage
  linkage of armor fields and consumable use effects remain open.

## 2. `obj.dat` format

### 2.1 File shape

Source: `data\obj.dat`, 106,995 bytes, 310 CRLF lines. Every line starts
with `START` and ends with `END`. 309 lines have 130 whitespace tokens.
Line 202 (`mscroll_firefly`) has 129 tokens and misses one flag token
before `; ; ;`, so a strict positional parser must record the anomaly.

Record types are the token at index 1:

| Type | Records | Meaning |
|---:|---:|---|
| 1 | 206 | General item, quest item, container, gold, ring, food, potion, scroll |
| 5 | 46 | Weapons |
| 6 | 58 | Armor, cloak, and rings |

The manager supports 8 type buckets (indices 0..7), but retail data uses
only 1, 5, and 6. The 310 script/object IDs are unique. ID lookup is
case-insensitive via `0x6aa3d0`. All 167 distinct `nwobj.dat` type names
and all `AwardOb` IDs match an `obj.dat` ID case-insensitively.

Other data files:

- `data\globalob.dat` (713 bytes, 69 CRLF lines): flat list of `.ob`
  model filenames. It is not an item database. **Confirmed** from string
  reference `0x368d0b4` and dump.
- `data\iobjs.dat` (1,331 bytes, 123 CRLF lines): `MODELS=122` then 122
  `.ob` filenames. Model index 0..121 maps to the loaded model table at
  `0x2142740` (count at `0x2142744`, stride `0x2c`). Example: index 49 is
  `apple.ob`, index 96 is `Scroll01.ob`. **Confirmed** by save fixups and
  model-name checks.
- `data\tnames.dat` (6,948 bytes, 262 lines): teleport-name list loaded by
  `CTeleportNameList::Init` (`0x6744ea`). Fields are
  `<name> <tlNNNN> <a> <b> <c>`. It is not item data.
- `data\actions.dat`: character action database (`CActionList::Load`,
  string `0x3676c7c`, `objact.uni`). It is not item data.
- `.ob` files: 3D model meshes referenced by def `+0x14` and model index.

### 2.2 Loader and manager

| VA | Role |
|---|---|
| `0x5e37a0` | `CNewObjectManager::LoadObjectsTable` line reader |
| `0x5e3c50` | Per-record token parser |
| `0x5e52b0` | Load wrapper. Opens `obj.dat` and calls `0x5e37a0` |
| `0x359f508` | Global `CNewObjectManager*` |
| manager `+0x08` | Pointer to counts[8] (`int`) |
| manager `+0x0c` | Pointer to record-array pointers[8] |

`0x5e37a0` allocates type buckets and calls `0x5e3c50(record, line)` for
each `START` line. The record stride is `0xf8`. The parser reads numeric
fields with `atoi`-like helpers, reads floats into IEEE `f32`, and stores
strings into fixed buffers or a heap copy.

### 2.3 Record layout (`0xf8` bytes)

Token index = whitespace token number in the line (`START` = 0). `T18` is
token 18.

| Offset | Size | Source | Meaning and evidence |
|---:|---:|---|---|
| `+0x00` | `char*` | T7 | Object ID string, heap copy. Used by `AwardOb`, `Stock`, `ISINSHOP-`, `MAKEHELD`, NWOBJ types. **Confirmed** |
| `+0x04` | `char[...]` | T8 | 2D inventory icon name. Getter `0x5e6030` returns `+0x04`. **Confirmed** |
| `+0x14` | `char[...]` | T9 | 3D model filename (without `.ob`). Getter `0x536200` returns `+0x14`. **Confirmed** |
| `+0x24` | `char[8]` | T2 | Identified display-name localization key. Getter `0x536150` with third arg != 0. **Confirmed** |
| `+0x2b` | `char[9]` | T3 | Unidentified display-name key (`ude999` is common). Getter `0x536150` with third arg 0. **Confirmed** |
| `+0x32` | `u16` | T6 | Item class / cursor-sound class (low byte). Values: 0 none/equipment/container, 1 key/quest/wand, 2 food/herb/mushroom, 3 melee weapon, 4 potion/scroll/bomb, 5 bow. Used at `0x62ca85`, `0x62d132`. **Confirmed values, labels likely** |
| `+0x34` | `char[7]` | T10 | Identified description key. Used by `FillOutObjInfo` `0x5e54d1`. **Likely** |
| `+0x3b` | `char[9]` | T11 | Unidentified description key. **Likely** |
| `+0x44` | `i32` | T18 | Base condition/durability. Live item creation scales it by percent. **Confirmed** |
| `+0x48` | `i32` | T26 | Weight. `GetWeight` `0x535f60` returns `+0x48`. **Confirmed** |
| `+0x4c` | `i32` | T27 | Base value/price. `GetValue` `0x5e5f50` returns `+0x4c`. **Confirmed** |
| `+0x50` | `u8` | T28 | Max stack count. `IsMultiple` `0x5360c0` returns true when `>1`. **Confirmed** |
| `+0x51` | `u8` | T30 | Container max weight. `ContMaxWeight` `0x5e5fc0`. **Confirmed** |
| `+0x52` | `u8` | T31 | Container slot capacity. `ContMaxSlots` `0x535fd0` returns `+0x52`. Value is 25 for all 310 records. **Confirmed** |
| `+0x53` | `u8` | T32 | Body/equip slot. `GetBodySlotForObject` `0x5e5ee0`. **Confirmed** |
| `+0x54` | `u8` | T33 | Armor subtype/material class (0..6). Armor only. Use not traced. **Confirmed field** |
| `+0x56` | `u16` | T34 | Ranged/ammo class. Bow=1, crossbow=2, arrow=3, bolt=4, ebow=5, special arrow=6. **Confirmed values, labels likely** |
| `+0x58` | `u16` | T35 | Unknown. Nonzero only for `apple` (256). **Confirmed field** |
| `+0x5c` | `i32` | T36 | Armor rating/defense (armor only, 2..500). Combat use not traced. **Likely** |
| `+0x60` | `f32` | T37 | Armor coefficient 1. **Confirmed field** |
| `+0x64` | `f32` | T38 | Armor coefficient 2. **Confirmed field** |
| `+0x68` | `f32` | T39 | Armor coefficient 3. **Confirmed field** |
| `+0x6c` | `u16` | T40 | Charges/uses base. Nonzero only for 5 wands (value 5). Copied to live item `+0x0c`. **Confirmed copy, charge use likely** |
| `+0x70` | `u32` | T4, T5, T12..T17, T19..T25, T29 | Flag bitfield, layout below. **Confirmed** |
| `+0x74` | `u32` | T41..T120 | Attribute mask 0 (20 bits). **Confirmed field** |
| `+0x78` | `u32` | T41..T120 | Attribute mask 1 (20 bits). **Confirmed field** |
| `+0x7c` | `u32` | T41..T120 | Attribute mask 2 (20 bits). **Confirmed field** |
| `+0x80` | `u32` | T41..T120 | Attribute mask 3 (20 bits). **Confirmed field** |
| `+0x84` | `u8` | raw `;` field 3 | Count of u16 values at `+0x88` (max 15). **Confirmed loader** |
| `+0x85` | `u8` | raw `;` field 1 | Count of u16 values at `+0xa6` (max 15). **Confirmed loader** |
| `+0x86` | `u8` | raw `;` field 2 | Count of u16 values at `+0xc4` (max 15). **Confirmed loader** |
| `+0x88` | `u16[15]` | raw `;` field 3 | Effect/parameter list. Empty in retail data. **Confirmed empty** |
| `+0xa6` | `u16[15]` | raw `;` field 1 | Effect/parameter list. Empty in retail data. **Confirmed empty** |
| `+0xc4` | `u16[15]` | raw `;` field 2 | Effect/parameter list. Empty in retail data. **Confirmed empty** |
| `+0xe4` | `i32` | T121 | Unknown. Not traced. **Confirmed field** |
| `+0xe8` | `i32` | T122 | Unknown. Not traced. **Confirmed field** |
| `+0xec` | `i32` | T126 | Unknown selector/class (default 5, weapons 2/4/7/-1). **Confirmed field** |
| `+0xf0` | `f32` | T127 | Unknown float (commonly 0.0, weapons 0.1..0.2). **Confirmed field** |
| `+0xf4` | `f32` | T128 | Unknown float (commonly 1.0, weapons 0.44..1.4). **Confirmed field** |

The three semicolon-delimited fields occur after token 122 as `; ; ;` in
all retail lines. The loader consumes the three `;` separators as raw
text, then reads T126..T128 as the final numeric tokens before `END`.

### 2.4 Definition flag field `+0x70`

| Bit | Source | Meaning |
|---:|---|---|
| `0x00001` | T12 | Unknown boolean. Set on 38/46 weapons. |
| `0x00002` | T13 | Unknown boolean. Set on 2 weapons and 1 arrow. |
| `0x00010` | T14 | Unknown boolean. Set on 3 weapons and 1 arrow. |
| `0x00008` | T15 | Unknown boolean. Set on 2 weapons and 1 arrow. |
| `0x00004` | T16 | Unknown boolean. Set on 7 bows/crossbows and 1 arrow. |
| `0x00020` | T19 | Unknown boolean. |
| `0x00040` | T20 | Unknown boolean. |
| `0x00080` | T21 | Unknown boolean. |
| `0x00100` | T22 | Unknown boolean. |
| `0x00200` | T23 | Unknown boolean. |
| `0x00400` | T24 | Unknown boolean. |
| `0x00800` | T25 | Unknown boolean. |
| `0x01000` | T29 | Container flag. `IsContainer` returns this bit. **Confirmed** |
| `0x02000` | T4 | Unknown boolean. Tested with auto-identify at `0x66741c`. Set on many quest, armor, and weapon definitions. |
| `0x04000` | T17=0 | Subtype 0. One-hot subtype flag. Also sword/default weapons. **Confirmed** |
| `0x08000` | T17=1 | Subtype 1. No retail record uses it. |
| `0x10000` | T17=2 | Subtype 2 (dagger-type weapons: `knife`, `magicdagger`). **Likely** |
| `0x20000` | T17=3 | Subtype 3 (axes/poles/staves: `halberd`, `waraxe`, `dstaff`, `spade`, `execblade`). **Likely** |
| `0x40000` | T17=4 | Subtype 4 (blunt/staff: `mace`, `warhammer`, `club`, `staff`, `lore_staff`). **Likely** |
| `0x80000` | T17=5 | Subtype 5 (spear/bow: `spear`, `bow`, `xbow`, `pick`). **Likely** |
| `0x100000` | T5 | Auto-identified flag. Checked at `0x66739f` and `0x66741c`. Set on books, notes, scrolls, and special arrows. **Confirmed** |

`0x5a6185` converts T17 one-hot flags into class index 0..5
(`0x4000` -> 0, `0x8000` -> 1, ..., `0x80000` -> 5).

The four 20-bit masks at `+0x74..+0x80` are parsed from T41..T120 in
interleaved order. For bit `i` (0..19), tokens `41+4i+0..3` map to
`+0x74`, `+0x78`, `+0x7c`, `+0x80`. `WillBuy` at `0x5e5d70` resolves an
object ID and returns `(shopMask & mask[mode])` for mode 0..3. No direct
call site for `WillBuy` was found in this EXE, so the mask semantics are
unconfirmed. Masks are zero for `gold` and `backpack`, and nonzero for
tradeable items.

## 3. Live and saved item instances

### 3.1 Global item pool

**Confirmed** from `0x53b5dc`, `0x5998a0`, and `0x59a0a0`.

| Global / offset | Value |
|---|---|
| `0x359f52c` | Item instance pool base |
| `0xc0` | Instance stride (192 bytes) |
| `0x2142748` | Pool count (high-water mark). Save `ISTART` count = 199 |
| `byte +0x10 = 0xFF` | Deleted/free slot marker. Allocation reuses it |

Live item instance layout (save `I` record after pointer fixups):

| Offset | Size | Meaning |
|---:|---:|---|
| `+0x00` | `u32` | Unknown. Nonzero on map-placed records 0..7 in save. Zero on creation. |
| `+0x04` | `u16` | Unknown. Nonzero on map-placed records 0..7. Zero on creation. |
| `+0x06` | `u16` | Unknown/padding. |
| `+0x08` | `pointer` / `i32` | Live: pointer to model table entry (`0x2142740 + index*0x2c`). Saved: model index or `-1`/0. **Confirmed** |
| `+0x0c` | `u16` | Current charges/uses. Initialized from def `+0x6c` (T40). **Confirmed copy** |
| `+0x0e` | `u16` | Current condition/durability. Initialized to `int(percent*0.01*def+0x44)`. Award uses 100 percent. **Confirmed** |
| `+0x10` | `u8` | Definition type bucket (1, 5, 6). `0xFF` means deleted/free. Saved as low byte of u16. **Confirmed** |
| `+0x11` | `u8` | Padding (0). |
| `+0x12` | `u16` | Definition index inside the type bucket. **Confirmed** |
| `+0x14` | `pointer` / `i32` | Live pointer or saved index to another item slot. All `-1` in the retail save. Role unknown. |
| `+0x18` | `char[32]` | Instance name / custom name. `AwardOb` display name, `"err"` for shop stock, placed ID for map objects. **Confirmed** |
| `+0x38` | `char[32]` | Source tag. `"new"` for awarded and stock items, current map name (`eriv`) for placed objects. **Confirmed for both values** |
| `+0x48` | `u8` | Slot index in owning container/backpack. Player inventory slots 0..4 match P array order. **Confirmed** |
| `+0x49` | `u8` | Flags. Bit `0x01` set at creation. Bit `0x02` = identified (set by `IdentifyObject`). Bit `0x08` = examined (checked by `ISEXAMINED-`). **Confirmed** |
| `+0x4a` | `u16` | Stack count / quantity. Creation sets 1. **Confirmed** |
| `+0x4c` | `pointer[capacity]` | Container contents array. Live item pointers. Saved as pool indices or `-1`. Zeroed at creation when container. **Confirmed** |
| `+0xb0` | `u8` | Container capacity (from def `+0x52`, 25). `0` for non-containers. **Confirmed** |
| `+0xb1..+0xbf` | 15 bytes | Zero in retail save. Unknown. |

`0x53b464` finds a definition by object ID across all 8 buckets.
`0x53b5dc` creates a pool instance from `(objectId, instanceName, conditionPercent)`.
It resolves the definition, copies `new` to `+0x38`, stores type/index,
sets model pointer, capacity, flags, and count 1. `0x53b330` is a variant
that sets stack count from an argument.

Save `I` load `0x5998a0` reads a `u32` count, then 0xc0 bytes per slot, then
converts `+0x08`, `+0x14`, and `+0x4c` entries from indices to pointers.
Save `I` writer `0x59a0a0` does the inverse and writes the `IMID` grid.
The `IMID` live table is at `0x2142778`. It has
`[0x3559124]*[0x3559128]` dword cells (65,536 bytes in the retail save =
16,384 cells, consistent with 128 x 128). Each nonzero cell is an item-slot
pointer. Saved cells are slot indices or `-1`.

### 3.2 Save corrections relative to `docs/notes/save.md`

- Save `I` record `+0x08` is the `iobjs.dat` model index, not an opaque id.
  Save `+0x10` low byte is the type bucket and `+0x12` is the def index.
- Save `I` `+0x4a` is a little-endian `u16` stack count, not a `u8`.
- Save shop `+0xFCC` is an `i32` item count (read as dword at `0x2010514`).
- Save shop `+0x2C` array entries are pool indices of item instances, not
  definition IDs.
- Save `P` `+0x100` is a **25-entry** `i32` pointer array (`+0x100..+0x163`).
  `+0x164` is the capacity byte (25). The earlier note split this range as a
  20-entry array plus unknown bytes.
- Save `P` `+0xa4 = 7` for player is gold. Live `Gold+`/`Gold-` update
  character `+0xa4`. The P trailer value `3430` is not gold.

## 4. Characters, inventory, and equipment

### 4.1 Character storage

| Global / offset | Meaning |
|---|---|
| `0x365ad2c` | Character pointer array base |
| `0x3575f3c` | Character count (`int`) |
| `0x6b80dc` | Current player index |
| char `+0xa4` | Gold (`i32`). `Gold+` at `0x5396d0` adds, `Gold-` at `0x539760` subtracts. **Confirmed** |
| char `+0xb4` | Embedded backpack container structure |
| char `+0x100` | Backpack item pointer array (25 entries), equals container `+0x4c` relative to `+0xb4`. **Confirmed** |
| char `+0x164` | Backpack capacity byte (25), equals container `+0xb0`. **Confirmed** |
| char `+0x174` | Right hand / held item pointer. `MakeHeld` calls `0x469328`, which writes `+0x174`. |
| char `+0x178` | Equipped/drawn weapon mirror. Set from `+0x174` by `0x583644`, cleared by `0x5835a4`, checked by `ISEQUIPED-`. |
| char `+0x17c` | Script left-hand item pointer. `SetObjInLeftHand` writes it. `SetNoObjInLeftHand` clears it. |
| char `+0x180` | Equipment slot 0 |
| char `+0x180..+0x1c8` | 19 equipment slot pointers (indices 0..18). Save P converts 19 entries. **Confirmed** |
| char `+0x1cc` | Character sequence ID (`10000 + index` in save). Not item data. |
| char `+0x22` | Strength-like stat. Affected by `ring_str`/`ring_strb` (+5/+10). |
| char `+0x24` | Speed-like stat. Affected by `ring_spd`/`ring_spdb` (+5/+10). |
| char `+0x26` | Health-like stat. Affected by `ring_hlth`/`ring_hlthb` (+5/+10). |
| char `+0x2a` | Mind-like stat. Affected by `ring_mind`/`ring_mindb` (+5/+10). |
| char `+0x2e` | Stat adjusted by inventory UI for `ring_hlth`/`ring_hlthb` (-50/-100). Label open. |
| char `+0x32` | Stat adjusted by inventory UI for `ring_mind`/`ring_mindb` (-50/-50). Label open. |

Stat labels at `+0x22..+0x2a` are **likely** from ring IDs. The exact
HP/MP relationship of `+0x2e` and `+0x32` is open.

### 4.2 Backpack and container operations

The backpack is the embedded container at char `+0xb4`. The general
container layout matches live item instances: capacity byte at `+0xb0`
(char `+0x164`) and pointer array at `+0x4c` (char `+0x100`).

| VA | Role |
|---|---|
| `0x542458` | Add item instance to container |
| `0x5425c8` | Recursive add/search for nested containers |
| `0x67ce10` | Insert item pointer into free container slot |
| `0x48a93c` | Match/find item in container by definition type/index |
| `0x48a9e8` | Remove item pointer from container and clear slot index |

`0x542458(container, item)`:

1. Scans occupied slots for the same definition type/index.
2. If found and `IsMultiple` is true (`max stack > 1`), adds `item+0x4a`
   count to the existing stack, copies identified bit `0x02` if set, and
   marks the incoming item's type byte `+0x10 = 0xFF`. **Confirmed**
3. Otherwise searches nested containers or inserts the item into a free
   slot and writes the slot index to `item+0x48`. **Likely from code shape**

`0x542898(item, characterIndex)` is the award destination helper:

- If the destination character is the player and the item contains a
  child matching the `gold` definition type/index, it adds the child count
  to char `+0xa4`, marks the child deleted (`+0x10=0xFF`), clears the
  container slot, and emits event `0xd0`. **Confirmed**
- If the item itself matches the `gold` definition (globals `0x3669614`
  type and `0x3669618` index), it adds the item count to char `+0xa4`,
  marks the item deleted, and emits event `0xd0`. **Confirmed**
- Otherwise it adds the item to the destination character's backpack via
  `0x542458`. **Confirmed**

### 4.3 Equipment slots

`GetBodySlotForObject` (`0x5e5ee0`) returns definition byte `+0x53` (T32).
Two UI call sites (`0x62dcb7` and `0x6333de`) map T32 to internal slots
through jump tables `0x36a0044` and `0x36a0600`:

| T32 | Item class | Internal slot |
|---:|---|---:|
| 0 | Not armor/accessory (weapons, general items, containers) | Special drop/use path |
| 1 | Rings (`guild_ring`, `ring_*`, `mel_talisman`) | 9 or 10 (two ring slots) |
| 2 | No retail definitions | 4 |
| 3 | No retail definitions | Special drop/use path |
| 4 | Gloves | 7 |
| 5 | Boots | 8 |
| 6 | Head (hood/coif/helm/cap/crown) | 1 |
| 7 | Cloak | 0 |
| 8 | Body armor (leather/mail/plate) | 3 |
| 9 | Legs | 5 |
| 10 | Arms/sleeves | 6 |

Internal slots 2 and 11..18 have no definition mapping in retail data.
Their roles are open. Slots 9 and 10 correspond to char `+0x1a4` and
`+0x1a8`, both inside the 19-slot array `+0x180..+0x1c8`.

`ISEQUIPED-<char>-<objectId>` (`0x5c34d0`, helper `0x581ec8`): resolves
the character and definition, scans char `+0x180..+0x1c8`, and also checks
char `+0x178`. It returns 1 when type and def index match. It does not scan
the backpack and does not check `+0x174` or `+0x17c`. **Confirmed**

Weapons do not use the T32 slot map. `MakeHeld` (`0x542088`) searches the
character backpack for the definition, then calls `0x469328`, which sets
char `+0x174` and notifies the UI. `0x583644` copies `+0x174` into `+0x178`
for draw/equip checks. `0x5421e4` clears `+0x174`. `0x41bb44` clears
`+0x17c`. `0x41bbec` sets `+0x17c` from a backpack item. `0x542300` returns
`+0x178` for argument 12 and `+0x17c` otherwise.

### 4.4 Ring and equipment stat effects

Hardcoded ID checks apply ring bonuses. **Confirmed** in `0x46b430`,
`0x580d50`, `0x62d900`, `0x62e0d0`, and `0x633640`.

| Definition ID | Field | Bonus |
|---|---|---:|
| `ring_str` | char `+0x22` | +5 |
| `ring_strb` | char `+0x22` | +10 |
| `ring_spd` | char `+0x24` | +5 |
| `ring_spdb` | char `+0x24` | +10 |
| `ring_hlth` | char `+0x26` | +5 |
| `ring_hlthb` | char `+0x26` | +10 |
| `ring_mind` | char `+0x2a` | +10 |
| `ring_mindb` | char `+0x2a` | +5 |
| `ring_hlth` | char `+0x2e` (UI path) | -50 |
| `ring_hlthb` | char `+0x2e` (UI path) | -100 |
| `ring_mind` | char `+0x32` (UI path) | -50 |
| `ring_mindb` | char `+0x32` (UI path) | -50 |

The code also tests `ring_*` IDs when equipping from or moving items to a
container. The paired positive and negative paths call `0x46ab60` after
stat changes, likely to clamp or recompute derived stats. **Likely**

Armor definitions store rating `+0x5c` and three floats `+0x60..+0x68`.
No traced combat routine reads these fields into damage yet. **Open gap**

## 5. Script commands and predicates

### 5.1 Dispatch entries and handler VAs

All entries below were cross-checked against `dispatch-map.tsv` and
disassembly. Group G4 is `0x5eb490`. Group G6 is `0x5beb90`.

| Command | Group / handler block | Implementation | Semantics |
|---|---|---|---|
| `AwardOb <char> <objId> "<name>"` (3 args) | G4 `0x5eccb0` | `0x53b3dc` | Check def ID, find character index, create instance via `0x53b5dc(objId, name, 100)`, add via `0x542898`. **Confirmed** |
| `AwardOb ... <count>` (4 args) | G6 `0x5bedf0` | loop calls `0x53b5dc` + `0x542898` | Repeats the 3-arg award `count` times, so each award creates a separate 1-count instance. Stacking then merges compatible definitions in `0x542458`. **Confirmed** |
| `AwardObjToContainerInBackpack` (6 or 7 tokens) | G6 `0x5bf58b`, `0x5bf5f7` | `0x539d0c` | Find character by name, find container in backpack via `0x53a69c`, create item, set count `+0x4a`, add via `0x542458`. **Confirmed** |
| `AwardObjToContainerInWorld` (5..7 tokens) | G6 `0x5bf447`, `0x5bf4b4`, `0x5bf50d` | `0x539dbc` | Find world container instance by type/index and name, create item, set count and durability, add to container. **Confirmed** |
| `DeleteObjectsInWorldWithID <id>` | G6 `0x5bf340` | `0x53a3e4` | Delete matching world instances. **Confirmed** |
| `DeleteObjectsInBackpackWithID <char> <id>` | G6 `0x5bf377` | `0x53a208` | Find first matching backpack item, remove from container, mark type `0xFF`. **Confirmed** |
| `DeleteObjectsInBackpackWithID <char> <id> <n>` | G6 `0x5bf3b1` | `0x539b0c` | Decrement stack by `n`, or delete full stack, then repeat/delete remainder. **Confirmed** |
| `DeleteObjectInBackpackWithIDAndDebstr` | G6 `0x5bf40a` | `0x539f5c` | Delete matching backpack item by ID plus debug string. **Confirmed entry** |
| `DeleteObjectInWorldWithIDAndDebstr` | G6 `0x5bf3d0` | `0x539ff8` | Delete matching world item by ID plus debug string. **Confirmed entry** |
| `Gold+ <char> <n>` | G4 `0x5ec86e` | `0x5396d0` | Add `n` to char `+0xa4`, emit event `0xd0`. **Confirmed** |
| `Gold- <char> <n>` | G4 `0x5ec83d` | `0x539760` | Subtract `n` from char `+0xa4`, emit event `0xd1`. No clamp observed. **Confirmed** |
| `MakeHeld <char> <objId>` | G4 `0x5eccfe` | `0x542088` | Find matching backpack item and call `0x469328` to put it in char `+0x174`. **Confirmed** |
| `GetOutHeldOb <char>` | G4 `0x5eccda` | `0x544154` | Disassembly performs only the character-name search and returns. No state change found in this build. **Confirmed anomaly** |
| `LooseOb <char> <objId>` | G4 `0x5ecc89` | `0x546d68` -> `0x546de8` | Find matching backpack item, remove from backpack via `0x48a9e8`, drop to world via `0x469778`. **Confirmed** |
| `SetObjInLeftHand <char> <objId>` | G6 `0x5bf653` | `0x41bbec` | Find matching backpack item and store in char `+0x17c`. **Confirmed** |
| `SetNoObjInLeftHand <char>` | G6 `0x5bf765` | `0x41bb44` | Set char `+0x17c = 0` and clear inventory UI item. **Confirmed** |
| `Identify <objId>` | G6 `0x5c10a6` | `0x5812e4` | Resolve def and update matching player backpack items. Flag OR in the inner loop reads as `or cl, 0` in disassembly. Exact flag effect needs retest. **Confirmed entry** |
| `IdentifyObject <objId>` | G6 `0x5bef2b` | inline | Find map-placed item with def type/index and tag equal to current map name, then `or byte [item+0x49], 2`. **Confirmed** |
| `DamageItemInBackpackWithID <char> <objId> <n>` | G6 `0x5c21ac` | `0x536b1c` | Find backpack item, multiply durability word `+0x0e` by `n * double_0x3694148` (likely 0.01), store truncated result. **Confirmed** |
| `ShopPanel <shop> <a> <b> <keeper> <mode>` | G6 `0x5c0c20` | `0x5a8200` | Convert `a` and `b` to floats with constants `0x3694080`/`0x3694088` (percent factors), pass shop, keeper, mode, and factors. **Confirmed** |
| `Stock <shop> <objId> <n>` | G6 `0x5c0cc0` | `0x5a861c` | Resolve shop by name, create instance via `0x53b5dc(objId, "err", 100)`, set count `+0x4a=n`, set identified bit `0x02`, append to shop stock. **Confirmed** |
| `Restock <shop> <objId> <n>` | G6 `0x5c0d11` | `0x5a7d2c` | Count existing stock instances with matching def, call Stock for `max(0, n - existing)`. **Confirmed** |
| `DelStock <shop> <objId>` | G6 `0x5c0d62` | `0x5a7eb8` | Remove a stock entry matching def type/index by shifting array left and decrementing count. **Confirmed** |
| `StealAllPlayersEquipmentAndPlaceAt <pos>` | G6 `0x5c106f` | `0x5815a4` | Clear player hand (`0x469328` with null), clear `+0x178`, then process equipment slots against a position record. Full detail not traced. **Confirmed entry** |
| `SwapObj` | G6 `0x5c1035` | `0x557258` | Looks up two name arrays at `0x357e1e8` and `0x209bc18`. This appears to swap action/spell slots, not item instances. **Likely unrelated to inventory** |

### 5.2 Predicates

| Predicate | Handler | Helper | Semantics |
|---|---|---|---|
| `AFFORD-<n>` | `0x5f1a10` | `0x5f49c8("P", n)` | True when `n <= char+0xa4` gold for `"P"`. Unsigned compare. **Confirmed** |
| `ISEQUIPED-<char>-<objectId>` | `0x5c34d0` | `0x581ec8` | True when def type/index is in char `+0x180..+0x1c8` or `+0x178`. **Confirmed** |
| `ISEXAMINED-<objectId>` | `0x5c3620` | `0x5399c4` | True when a pool item matches the def type/index, has instance name equal to current map tag (`0x35376fc + mapIndex*0x100`), and has flag bit `0x08` in `+0x49`. **Confirmed** |
| `ISINSHOP-<shop>-<objectId>` | `0x5f2dc0` | inline | Resolve shop and def, scan shop stock array for matching def type/index. **Confirmed** |

`0x539ae0` sets or clears the examined bit `0x08` on an item instance.
`0x66738e` treats an item as identified when instance `+0x49` has bit
`0x02`, when a global auto-identify flag is set, or when definition
`+0x70` has bit `0x100000`. `0x66741c` also tests `0x102000` (auto-ident
or bit `0x2000`) in a separate examine path.

### 5.3 Item class use in UI

Live item `+0x32` class (definition token T6) selects cursor/drop feedback
sounds at `0x62ca85` and `0x62d132`:

| T6 class | Sound ID |
|---:|---:|
| 1 | `0x1c3` |
| 2 | `0x1c1` |
| 3 | `0x1c2` |
| 4 | `0x1c5` |
| 5 | `0x1c6` |

No hardcoded `ptn_*`, `herb_*`, `mscroll_*`, `apple`, or `bread` strings
exist in the EXE. Consumable effects are therefore likely scripted or
driven by untraced UI/action code. **Open**

## 6. Shops

### 6.1 Shop records

Global shop array base `0x200f548`, stride `0xfd8` (4,056 bytes), count
`0x202f048`. **Confirmed** from `0x59c480` and `0x5a8cd4`.

| Offset | Type | Meaning |
|---:|---|---|
| `+0x00` | `char[32]` | Shop ID (`HAMM_SHOP`, etc.) |
| `+0x20` | `u16` | `0x7FFF` or `0x00FF`. Role open. |
| `+0x22` | `u16` | Values 3, 7, 0x13, 0x1B. Role open. |
| `+0x24` | `f32` | Constant `0.6666667` in retail save. |
| `+0x28` | `f32` | Constant `1.0`. |
| `+0x2c` | `pointer[1000]` | Live stock pointers to pool item instances. Saved as pool indices or `-1`. **Confirmed** |
| `+0xfcc` | `i32` | Stock item count. Save parser should read dword. **Confirmed** |
| `+0xfd0..+0xfd7` | 8 bytes | Zero pad. |

Stock instances use instance name `"err"`, flag bit `0x02`
(identified), and stack count in `+0x4a`. `Stock` always creates a new
instance and does not merge with an existing stock entry. `DelStock`
removes one matching array entry per call in code shape. `0x5a7c10` is the
`IsInShop`-style membership helper with diagnostics at `0x36917b8` and
`0x36917d8`.

`0x5a8200` opens the shop panel. `ShopPanel` passes buy and sell integer
arguments scaled by float constants. The exact price formula is in the
untraced UI code. **Open**

## 7. World object placement and drops

`data\nwobj.dat` types match `obj.dat` IDs case-insensitively. Object
instance creation at `0x4d8aa0` resolves definition type/index, rejects
quantity greater than definition `+0x50` max stack, and builds an instance
from the placement data. The chance field (10..100) was not traced to its
consumer in this pass. **Open**

`0x368a660` logs missing map position in `PlaceIObject`. `0x469778`
removes a picked or dropped item from the character backpack and places
it in the world. `0x368a744` string is `Suspicious item drop, ok if player
is dying.` and is referenced around `0x53bde4`. Exact world drop rules are
outside this note's verified checks.

## 8. Minimum Rust model for Phase 4.5

Verified fields needed for behavior, scripts, rendering, and saving:

1. `ItemDef`: 8 buckets, each `Vec<ItemDef>` with the table in section 2.3.
   Include raw line and token count to preserve line 202.
2. Fields required by scripts and UI: ID, 2D icon, 3D model, name keys,
   description keys, class `+0x32`, durability base `+0x44`, weight
   `+0x48`, value `+0x4c`, max stack `+0x50`, container weight `+0x51`,
   capacity `+0x52`, body slot `+0x53`, armor subtype `+0x54`, ammo class
   `+0x56`, armor rating/coefficients, charges `+0x6c`, flags `+0x70`,
   and three 20-bit attribute masks if shop compatibility is implemented.
3. `ItemInstance`: model index, charges, durability, type byte, def index,
   optional link, name, tag, slot index, flags, u16 stack count, container
   capacity, and child slot indices. Keep save-only raw `+0x00..+0x07`,
   `+0xb1..+0xbf`, and optional `+0x14`.
4. `CharacterItems`: gold `+0xa4`, 25 backpack slots, right-hand pointer,
   equipped/drawn pointer, left-hand pointer, and 19 equipment slots.
   Preserve the difference between `+0x174`, `+0x178`, and `+0x17c`.
5. Effective stats: apply ring ID bonuses on equip and unequip if combat
   or UI must match. Keep armor rating/coefficient fields available for
   later combat work.
6. Inventory operations: award (and count loop), container add with stack
   merge rule, remove/decrement stack, mark deleted `0x10=0xFF`, durability
   scaling, gold add/sub, identify flag, examine flag, shop stock counts.
7. Save mapping: serialize item pool indices in `I +0x08/+0x14/+0x4c`,
   `IMID`, `P +0x100/+0x164/+0x174/+0x178/+0x17c/+0x180..+0x1c8`, and
   shop `+0x2c/+0xfcc`.

## 9. Verified facts vs hypotheses vs gaps

### Verified

- `obj.dat` record count, bucket distribution, all structural offsets, flag
  bit positions, and getters listed in section 2.
- Pool base/stride/count and live/save field mapping for item instances.
- Character gold, backpack array/capacity, hand pointers, and 19-slot
  equipment array.
- Armor slot mapping for T32 values 1, 4..10 and two ring slots.
- Ring bonus amounts and IDs in `0x46b430` and UI equip/unequip paths.
- Stack merge only when `max stack > 1`, container capacity 25, shop stock
  stores instance pointers, and shop count is an `i32` at `+0xfcc`.
- Handler VAs and high-level semantics in section 5.

### Hypotheses

- T6 is a combined item use/cursor class. It clearly selects cursor sounds,
  and its value groups keys, food, melee weapons, potions, and bows.
- Armor fields `+0x5c..+0x68` are armor rating and three absorption or
  resistance coefficients. Combat use is untraced.
- T40 `+0x6c` = 5 on wands is a max charge count.
- T17 subtype and T34 ammo class labels come from item IDs and model names,
  not from a combat trace.
- `0x46b430` and `0x580d50` are parts of stat recomputation around
  `0x46ab60`.

### Open gaps

- Consumer of the four 20-bit masks `+0x74..+0x80`. `WillBuy` has no found
  call site in this EXE.
- Consumer of T121/T122 (`+0xe4/+0xe8`), T126..T128 (`+0xec/+0xf0/+0xf4`),
  T35 (`apple` only), and the empty semicolon effect lists.
- T12..T16 boolean flag semantics and T19..T25 boolean flag semantics.
- Actual use/consume effects for food, herbs, potions, scrolls, bombs, and
  wands. No hardcoded item IDs exist for these. Wands likely use charges.
- Combat damage formulas that read armor rating `+0x5c`, armor coefficients
  `+0x60..+0x68`, weapon subtype `+0x70` bits, and weapon charge/durability.
- Purpose of live item `+0x00..+0x06` and `+0x14`, and purpose of equipment
  slots 2 and 11..18.
- `Identify` flag update appears as `or cl, 0` in disassembly. Confirm
  whether this is a compiler artifact or a bug in the retail build.
- `GetOutHeldOb` helper `0x544154` has no side effect in this build.
- Chance values in `nwobj.dat` and container loot generation rules.
- `SwapObj` target arrays `0x357e1e8` and `0x209bc18` were not identified.
- Only one save exists. Player has no equipped armor in it. Equipment
  behavior is verified from code, not from save diffs.
- `ContMaxWeight` enforcement for containers was not traced.
