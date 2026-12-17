# `s_main.sav` - save file layout (Phase 1.4 finding)

Status: Phase 1.4 evidence-backed partial format. Parser: `src/data/save.rs`.

Source file:
`E:\SteamLibrary\steamapps\common\Soulbringer\data\save\save-1\s_main.sav`
(249,467 bytes, SHA-256 `61b70ae23d213456250b15136e5dd5ce48e44c823675f0b85b8ce3b4dd777cf6`).
No original file was modified and the original game was not launched.

Cross-reference files read only:
`data\save\save-1\s_ai.sav` (256,318 bytes) and
`data\save\save-1\s_script.sav` (112,050 bytes), plus the `.s` scripts in
`data\script\` (mainly `doors.s`, `chars.s`, `eriv.s`).

DLH.NET check: the Soulbringer FAQ page at
`http://www.dlh.net/de/cheats/26973/soulbringer.html` was inspected through
search excerpts; the accessible text contains walkthrough and `doors.s` editing
notes, not a `s_main.sav` hex dump. No offset below relies on DLH.NET.

## Verdict on the Phase 0 hypotheses

| Hypothesis | Verdict | Evidence |
|---|---|---|
| `s_main.sav` is a hex-dumpable structured binary | Confirmed | Little-endian, uncompressed, marker-delimited file with fixed-size records. Entropy averages ~0.60 bits/byte over 4 KiB blocks; most bytes are zero. |
| Save contains character position | Not confirmed | No float/fixed-point triple can be tied to the player. Plausible coordinate-like words exist in door components (`+0x04..+0x1B`), the `CAM` section, and `EM`, but none cross-references a known player position. |
| Save contains inventory | Partially confirmed (structure only, semantics unconfirmed) | I section has 199 slots of 192 bytes; record 198 is named `comoro-letter`, which is the item string in `eriv.s` line 56 (`AwardOb ER_BRIG_2 brignote "comoro-letter"`). P character records have a 20-entry `i32` array at `+0x100` whose non-`-1` entries are I-record indices: player -> 191..195, `ER_BRIG_2` -> 196..198. Whether that array is inventory, equipment, or object links is not confirmed. |
| Save contains flags | Confirmed for door state; global script flags live in `s_script.sav` | D door records store state `0=open`, `1=closed`, `2=locked` and all 159 records whose name appears in `doors.s` match at least one explicit `IDoorOpen`/`IDoorClosed`/`IDoorLocked` assignment for that name. `s_script.sav` starts with `GREG_LOGIC_START` and `FLAGS_START`, so script flags are not in `s_main.sav`. |
| Checksum present | Not found | No trailing checksum or per-section checksum is visible; file ends exactly at `ADEND` (`0x3CE76..0x3CE7B`). |

## Top-level layout

All offsets are absolute file offsets. Markers are ASCII literals.

| Offset | End | Marker/section | Payload |
|---:|---:|---|---|
| `0x00000` | `0x0011F` | `HEADERSTART` .. `HEADEREND` | 256-byte area buffer at `0x0000B` (`eriv`), 20-byte world-map buffer at `0x0010B` (`east.map`) |
| `0x0011F` | `0x00128` | `HEADEREND` | marker only |
| `0x00128` | `0x00146` | `LASTTELE_START` .. `LASTTELE_END` | 16-byte payload at `0x00136`: 5 zero bytes, `u16` length = 8 at `+5`, `char[9]` `ER_JETTY` at `+7` |
| `0x00152` | `0x00153` | gap | one `0x00` byte before release buffer |
| `0x00153` | `0x00253` | `*RELEASE*` block | 256 bytes: literal `*RELEASE*` + NUL at `0x00153..0x0015C`, 246 zero bytes |
| `0x00253` | `0x197A1` | `ISTART` .. `IEND` | `u32` count 199 at `0x00259`, 199 x 192-byte records from `0x0025D`, `IMID` marker at `0x0979D`, 65,536-byte table `0x097A1..0x197A1` |
| `0x197A5` | `0x1A034` | `PSTART` .. `PEND` | `u32` count 4 at `0x197AB`, `PBODY` at `0x197AF`, 4 x 532-byte character records from `0x197B4`, 48-byte trailer `0x1A004..0x1A034` |
| `0x1A038` | `0x23F87` | `DSTART` .. `DEND` | `u32` count 182 at `0x1A03E`, `DBODY` at `0x1A042`, 182 x 224-byte door records from `0x1A047` |
| `0x23F8B` | `0x23FE3` | `CAMSTART` .. `CAMEND` | 80 bytes at `0x23F93`: four `f32[3]` triples at `+0x00..+0x2F`, 32-byte tail at `+0x30..+0x4F` (`+0x4C` = `u32 1`) |
| `0x23FE9` | `0x24046` | `MISCSTART` .. `MISCEND` | 84 bytes at `0x23FF2`: `i32 -1` at `+0x06`, `i32 0` at `+0x0A`, `f64 0.01` at `+0x0E`, `u8 1` at `+0x27`, `u32 10004` at `+0x30`, rest zero |
| `0x2404D` | `0x2408C` | `EMSTART` .. `EMEND` | 56 bytes at `0x24054`: `u32 1`, six `f32` values at `+0x04..+0x1B`, zeros/scalars at `+0x1C..+0x37` (`u32 2.0` at `+0x24`, `u32 1,5,25` at `+0x2C..+0x37`) |
| `0x24091` | `0x24183` | `LSTART` .. `LEND` | 236 bytes at `0x24097`, all zero in this save |
| `0x24187` | `0x27CF3` | `MACSTART` .. `MACEND` | 15,204 bytes at `0x2418F`, sparse UTF-16LE text fragments, see below |
| `0x27CF9` | `0x2811E` | `MINESTART` .. `MINEEND` | 1052 bytes at `0x27D02`, sparse little-endian `i32` arrays |
| `0x28125` | `0x29134` | `LINTERSTART` .. `LINTEREND` | 4100 bytes at `0x28130`, all zero in this save |
| `0x2913D` | `0x3CE2B` | `SHOPSSTART` .. `SHOPSEND` | `u32` count 20 at `0x29147`, 20 x 4056-byte shop records from `0x2914B` |
| `0x3CE33` | `0x3CE76` | `ADSTART` .. `ADEND` | 60 bytes at `0x3CE3A`: 15 little-endian `u32` values (`193,3,-1,0,-1,0,-1,0,193,1,-1,0,-1,0,1`) |
| `0x3CE76` | `0x3CE7B` | `ADEND` | marker ends at EOF |

The fixed sizes above are observed for this save and are validated by the
parser. `I`, `P`, and `SHOPS` counts are read from the file; `D` has a count
too. Any other save whose variable counts differ still parses if the markers
and record sizes hold.

## Confirmed and structural fields

### Header and last teleport

- `header.area`: 256-byte NUL-terminated string at `0x0000B` = `eriv`.
  This matches the script file `data\script\eriv.s`.
- `header.world_map`: 20-byte NUL-terminated string at `0x0010B` = `east.map`.
  No `east.map` string exists in `data\script\*.s`; its consumer is unconfirmed.
- `LASTTELE` payload at `0x00136` (16 bytes):
  `00 00 00 00 00 08 00 45 52 5f 4a 45 54 54 59 00`.
  `u16` at `+0x05` = 8 equals `strlen("ER_JETTY")`; the five leading bytes are
  always zero in this save and their meaning is unknown.
- Release block starts with the literal `*RELEASE*` at `0x00153`; it looks like
  a fixed 256-byte flag buffer, not a counted record.

### I section: 199 object/item-like slots (`ISTART` .. `IMID`)

Each record is 192 bytes (`0xC0`) at `0x0025D + index * 0xC0`.

| Record offset | Type | Size | Sample values / notes |
|---:|---|---:|---|
| `+0x00` | `u32` | 4 | Nonzero only in records 0..7: `0x00EF4899`, `0x00DB48C6`, ... |
| `+0x04` | `u32` | 4 | Nonzero only in records 0..7: `0x39A7`, `0x3AB0`, ... |
| `+0x08` | `u32` | 4 | `80, 80, 79, 79, 80, 86, 86, 86`, records 191..198 hold `49, 96, 83, 63, 69, 49, 83, 96` |
| `+0x0C` | `u16` | 2 | Always zero in this save |
| `+0x0E` | `u16` | 2 | Usually 0; nonzero in 46/47 records (e.g. `2800`, `840`) |
| `+0x10` | `u16` | 2 | 1 in most records; `5` in records 152, 153, 193, 197 |
| `+0x12` | `u16` | 2 | 198/199, 144/145/146, 50, ...; role unknown |
| `+0x14` | `i32` | 4 | `-1` in all 199 records |
| `+0x18` | `char[32]` | 32 | NUL-terminated name: `erh1n3`, `err`, `P`, `Mbrigand_Wuss`, `comoro-letter` |
| `+0x38` | `char[32]` | 32 | NUL-terminated tag: `eriv` in records 0..7, `new` in the rest |
| `+0x48` | `u8` | 1 | Slot index inside the named group: `0..4` for `P`, `0..1` for `Mbrigand_Wuss`, `2` for `comoro-letter`, `0` for `err` |
| `+0x49` | `u8` | 1 | `3` for most records, `1` for record 198 (`comoro-letter`) |
| `+0x4A` | `u8` | 1 | Small value `0..4`; varies per record |
| `+0x4B` | `u8` | 1 | Always zero |
| `+0x4C` | raw | 116 | Unconfirmed tail. 191 records are all zero; records 38..44 and 138 have 101 bytes of `0xFF` from `+0x4C..+0xB0` then 15 zero bytes |

Named records (16 of 199; the other 183 are `err`/`new`):
- 0..7: `erh1n3`, `erh2n3`, `erh3p1`, `erh4p2`, `erh5n3`, `erm1dp`, `erm2sk`, `erm3sk`, all tag `eriv`.
- 191..195: five slots named `P` with `+0x48` = `0..4`.
- 196..197: `Mbrigand_Wuss` (tag `new`), from `chars.s` model name `mbrigand_wuss`.
- 198: `comoro-letter` (tag `new`), matching the `AwardOb ... "comoro-letter"` item string in `eriv.s:56`.

Record names `erh*`/`erm*` do not occur in `.s` scripts; they look like map
object identifiers rather than script tokens. The `err`/`new` entries look like
unused slots. The section is therefore best treated as a fixed 199-slot
object/item table whose exact semantics still need the original serializer.

### `IMID` table

Immediately after record 198 at `0x0979D` is ASCII `IMID`, followed by exactly
65,536 bytes (`0x097A1..0x197A1`). 65,504 bytes are `0xFF`, 25 are `0x00`, and
8 are small values `1..7`. The non-`0xFF` bytes form 8 four-byte groups at
relative offsets `0x3520`, `0x7320`, `0x7520`, `0x7920`, `0xDF24`, `0xE124`,
`0xE524`, `0xE724`; each group has a small first byte and three zero bytes.
The table size suggests a 256 x 256 grid, but the sparse pattern does not
establish what cells mean. Treated as unconfirmed data in the parser.

### P section: 4 character records (`PSTART` .. `PEND`)

`PSTART` at `0x197A5`, `u32` count 4 at `0x197AB`, `PBODY` at `0x197AF`, then
four 532-byte (`0x214`) records from `0x197B4`. A 48-byte trailer follows at
`0x1A004..0x1A034` before `PEND` at `0x1A034`.

| Record offset | Type | Size | Evidence |
|---:|---|---:|---|
| `+0x00` | `char[24]` | 24 | Names: record 0 raw bytes are `P\0name\0...` (first C string `P`, second string `name`); records 1..3 are `ALLIS`, `ER_BRIG_2`, `ER_SPIDER_2`. `ALLIS`, `ER_BRIG_2`, and `ER_SPIDER_2` are `AddCharacter` IDs in `chars.s:109-112`. |
| `+0x18` | `u16[10]` | 20 | Record 0: `9` x10. Records 1..3: `10,10,10,10,10,9,9,9,9,9`. |
| `+0x2C` | `u16[4]` | 8 | Record 0: `100,100,100,100`; `ALLIS`: `40,40,1,1`; `ER_BRIG_2`: `15,15,1,1`; `ER_SPIDER_2`: `30,30,1,1`. |
| `+0x34` | `u32` | 4 | `0, 0, 3, 2` |
| `+0x38` | `u32` | 4 | `0x101, 0x101, 0x101, 0x201` |
| `+0x40` | `f32[25]` | 100 | Values are multiples of `0.1`/`0.2`/`1.0` in records 0..3; record 3 has an embedded `"on"` text fragment at `+0x5E` inside this span. Semantics unknown. |
| `+0xA4` | `u32` | 4 | Record 0 = `7`; others `0` |
| `+0xA8` | `u32` | 4 | `0` |
| `+0xAC` | `u32` | 4 | `0x12C94C80`, `0x12C949D0`, `0x12C946B0`, `0x12C943E0` (pointer-like, decreases) |
| `+0xB0` | `u32` | 4 | `0x12B70C34`, `0x12B720D4`, `0x12B75544`, `0x12B7A1B4` (pointer-like) |
| `+0xB4..+0x100` | unknown | 76 | Zero in records 0..2; record 3 contains ASCII fragments `rigSeesPlayer`, `tflagcon`, `tflagcon` and extra values. These resemble tails of `gg_BrigSeesPlayer` and `setScriptFlagControl` seen in `s_script.sav` / `eriv.s:61`, but why truncated is unknown. |
| `+0x100` | `i32[20]` | 80 | `-1` = empty. Player: `191,192,193,194,195,-1...`; `ER_BRIG_2`: `196,197,198,-1...`; `ALLIS` and `ER_SPIDER_2`: all `-1`. Values index I-section records. |
| `+0x150..+0x1CC` | unknown | 124 | Mostly zeros/record-3 extras |
| `+0x1CC` | `u32` | 4 | `10000, 10001, 10002, 10003` (sequential; record 3 has extra text before it) |
| `+0x1D0..+0x214` | unknown | 68 | Mostly repeated `u32 1` values and zeros |

Record 0's first 24-byte field is not a clean C string: it contains `P\0name`.
The parser exposes both the parsed C-string `name` (`P`) and the raw
`name_bytes` so Phase 4.7 can decide whether `P` is a prefix marker and `name`
is the actual player name.

The 48-byte P trailer at `0x1A004` is ten `u32 1` values, then `u32 3430`
(`0x0D66`), then `u32 0`. `3430` is a plausible money/score candidate but is
not confirmed.

### D section: 182 door records (`DSTART` .. `DEND`)

`DSTART` at `0x1A038`, `u32` count 182 at `0x1A03E`, `DBODY` at `0x1A042`,
records at `0x1A047 + index * 224` (`0xE0`).

| Record offset | Type | Size | Evidence |
|---:|---|---:|---|
| `+0x00` | 4 x component | 4 x 36 | Four 36-byte component slots at `0x00`, `0x24`, `0x48`, `0x6C`; unused slots all zero |
| `+0x90` | `u8` | 1 | `0` (1 rec), `1` (66), `2` (108), `4` (7). Equals number of populated component slots in 179/182 records; exceptions are `dgargos`, `dmanor1_newdoor`, `dcand` with value 1 but 2 populated slots. Likely a slot/leaf count, name not confirmed. |
| `+0x91` | `u8` | 1 | Door state: `0=open` (25), `1=closed` (83), `2=locked` (74). All 159 door records whose name occurs in `doors.s` match at least one explicit `IDoorOpen`/`IDoorClosed`/`IDoorLocked` line for that name. Earlier lines can be overridden later in `doors.s` (e.g. `dhammer` starts `IDoorLocked` and later has `IDoorOpen`). |
| `+0x92` | `u16` | 2 | Always zero |
| `+0x94` | `char[32]` | 32 | Door id (`dash_1`, `dash_bed`, `dash_2`, `dash_guard`, `dguild-temple`, ..., `dwell_4`); matches `doors.s` ids |
| `+0xB4` | `f32` | 4 | `0.03` for 181 records, `0.003` for `guild_door` only. `doors.s` has `SetDoorSpeedAll 300` and `SetDoorSpeed guild_door 30`; values are exactly 300/10000 and 30/10000. Strong confirmation. |
| `+0xB8` | `f32` | 4 | `0.0` for 25 open doors, `1.0` for 157 closed/locked doors; exactly matches state `== 0` vs `!= 0`. Closed/blocking indicator candidate. |
| `+0xBC` | `u8` | 1 | Always zero |
| `+0xBD` | `char[32]` | 32 | Level/map name (`ash`, `eriv`, `BLOOD`, `MANOREXT`, `MANORINT`, ..., max observed length 8) |
| `+0xDD` | 3 bytes | 3 | Always zero padding |

Each 36-byte component slot:
- `+0x00 u32` id (`321`, `296`, ...; 0 when slot unused)
- `+0x04 u32[3]` first raw position triple (`x,y,z` candidate)
- `+0x10 u32[3]` second raw position triple
- `+0x1C f32` first angle
- `+0x20 f32` second angle

The position words divide cleanly by 256 into plausible small map coordinates
(e.g. `0x006000 / 256 = 96.0`, `0x000400 / 256 = 4.0`, `0x006800 / 256 = 104.0`
for `dash_1`), and angles are multiples of about pi/2. That suggests 24.8
fixed-point positions and radian angles, but without game code this is an
**unconfirmed** interpretation; the parser keeps the raw `u32` values and
provides the floats separately.

Sample decoded doors:
- `[0] dash_1`: closed, 2 slots, map `ash`, speed `0.03`, components id 321 and 296; first component positions `(0x6000, 0x400, 0x6800)` twice, angles `1.5708` and `3.1416`.
- `[1] dash_bed`: closed, 1 slot, map `ash`, speed `0.03`.
- `[23] dallis`: open, 2 slots, map `eriv`, speed `0.03`, `closed_flag=0.0`.
- `[45] guild_door`: locked, speed `0.003`, first pos `(0x4000, 0x280, 0x6C00)`, second pos `(0x4000, 0x280, 0x6800)`.

### SHOPS section: 20 shop records

`SHOPSSTART` at `0x2913D`, `u32` count 20 at `0x29147`, records at
`0x2914B + index * 4056` (`0xFD8`), `SHOPSEND` at `0x3CE2B`.

| Record offset | Type | Size | Evidence |
|---:|---|---:|---|
| `+0x00` | `char[32]` | 32 | Shop id NUL-terminated: `HAMM_SHOP`, `HEXK_SHOP`, `ALPH_SHOP`, `WILL_SHOP`, `EMMA_SHOP`, `BART_SHOP`, `CAND_SHOP`, `POWD_SHOP`, `ELRI_SHOP`, `CURT_SHOP`, `DELG_SHOP`, `CRUC_SHOP`, `MELI_SHOP`, `ADMP_SHOP`, `MM_A_SHOP`, `MM_G_SHOP`, `MM_S_SHOP`, `TM_F_SHOP`, `TM_W_SHOP`, `TM_A_SHOP` |
| `+0x20` | `u16` | 2 | `0x7FFF` or `0x00FF`; role unknown |
| `+0x22` | `u16` | 2 | `3`, `7`, `0x13`, `0x1B`; role unknown |
| `+0x24` | `f32` | 4 | Constant `0.6666667` (`0x3F2AAAAB`) in all 20 records |
| `+0x28` | `f32` | 4 | Constant `1.0` in all 20 records |
| `+0x2C` | `u32[1000]` | 4000 | Item/object integer ids; nonzero prefix then zeros |
| `+0xFCC` | `u8` | 1 | Item count; equals the number of nonzero ids in the `+0x2C` array for all 20 records (e.g. `HAMM_SHOP` count 11 ids `15..25`; `ALPH_SHOP` count 29 ids `26..54`; `CRUC_SHOP` and `ADMP_SHOP` count 0) |
| `+0xFCD` | 11 bytes | 11 | Always zero |

### Remaining sections

- `CAM`: 80 bytes. Four `f32[3]` triples at `0x23F93`:
  `[20102, 6512, 1340]` twice and `[20102, 4464, 340]` twice, then zeros and
  `u32 1` at `+0x4C`. Looks like view/camera state, but semantics are unconfirmed.
  No clear player position.
- `MISC`: 84 bytes. Known scalars: `i32 -1` at `+0x06`, `i32 0` at `+0x0A`,
  `f64 0.01` at `+0x0E`, `u8 1` at `+0x27`, `u32 10004` at `+0x30` (the value
  after P record sequence ids `10000..10003`). Meaning unconfirmed.
- `EM`: 56 bytes. `u32 1` at `+0x00`; six `f32` values at `+0x04`:
  `1366, 2662, 581` and `1466, 2762, 621`; `u32 0` at `+0x1C`;
  bytes `01 FF 00 00` at `+0x20`; `f32 2.0` at `+0x24`; `u32 0` at `+0x28`;
  `u32 1, 5, 25` at `+0x2C..+0x37`. Coordinates/bounds candidate, unconfirmed.
- `L`: 236 bytes, all zero.
- `MAC`: 15,204 bytes, mostly zero. First bytes are UTF-16LE `Cut`.
  Nonzero UTF-16LE strings at absolute offsets: `0x2418F` `Cut`, `0x24397`
  `Cut Low`, `0x245A1` `lash`, `0x247A9` `unge`, `0x249B1` `tab`.
  The last three look like truncated `Slash`/`Lunge`/`Stab` names, but the
  leading characters are absent in the data. Nonzero regions then repeat near
  0x200-byte spacing with small headers and later `0xFFFFFFFF` markers. The
  parser exposes the five strings but does not assign meaning to the blocks.
- `MINE`: 1052 bytes. Sparse arrays of small signed/unsigned `i32` values
  (for example `-2`, `-4`, `-62`, `250`, `113`, `3`, `16`, `6`, `14`, `87`,
  `-948`, `179`, `221`, `182`, `262`; the final `u32` before `MINEEND` is `1`).
  No confirmed field semantics.
- `LINTER`: 4100 bytes, all zero.
- `AD`: 60 bytes, 15 little-endian `u32` values:
  `193, 3, -1, 0, -1, 0, -1, 0, 193, 1, -1, 0, -1, 0, 1`. Semantics unknown.

## Cross-reference with sibling saves

- `s_script.sav` starts with `GREG_LOGIC_START`, contains `FLAGS_START` and a
  long list of named flags (`gd_PLACED_ALLIS_AND_PLAYER`, `gg_BrigSeesPlayer`,
  `hp_*`, `xp_*`, ...). Global script flags and the script VM state are
  therefore not stored in `s_main.sav`.
- `s_ai.sav` is dense/binary (average entropy ~2.0 over 4 KiB blocks) with
  only a few ASCII fragments (`gg_BrigSeesPlayer` near `0x32C58`). Its layout
  was not decoded here.
- P record 3 contains fragments `rigSeesPlayer` and `tflagcon`, which match
  parts of `gg_BrigSeesPlayer` and `setScriptFlagControl` from `eriv.s:61` and
  `s_script.sav`. This confirms a script-state link, but not the field layout.

## Unknown regions and parser behavior

`src/data/save.rs` is read-only and exposes:

- `parse_save_bytes(path, bytes) -> DataResult<SaveFile>`
- `inspect_bytes(path, bytes) -> DataResult<FileSummary>`
- `inspect_file(path) -> DataResult<FileSummary>`

`inspect_file` returns stable `key: value` lines with no path in them. For the
real save it reports header (`eriv`, `east.map`), last teleport (`ER_JETTY`),
release marker, I records (199, 16 named, samples), `IMID` table size and
non-`0xFF` count, P records (4, samples with reference counts and sequence
ids), D records (182; open/closed/locked counts 25/83/74; samples), shop count
and samples, fixed section byte sizes, `unknown_range_count: 224`, and up to
eight `unknown_range[...]` samples with absolute offset, length, section, and
note.

Unknown ranges listed in `SaveFile::unknown_ranges`:
- `LASTTELE` 5-byte zero prefix at `0x136`.
- `RELEASE` gap byte at `0x152` and 246 zero padding bytes at `0x15D`.
- One 116-byte unconfirmed tail per I record (`+0x4C`), 199 ranges.
- Three unknown ranges per P record (`+0xB4` len 76, `+0x150` len 124,
  `+0x1D0` len 68), 12 ranges, plus the 48-byte P trailer, 13 total.
- Whole `IMID` table (65,536 bytes).
- Whole `CAM`, `MISC`, `EM`, `L`, `MAC`, `MINE`, `LINTER`, and `AD` payloads
  (8 ranges), because their semantics are not confirmed even where candidate
  scalars are decoded.
- Total: 3 + 199 + 13 + 1 + 8 = 224 ranges.

Every record struct also keeps its full `raw: Vec<u8>`, and `SaveFile::raw`
plus `raw_slice(offset, len)` allow direct inspection of any byte without
losing unknown data. The parser rejects short files, bad markers, missing NUL
terminators, impossible counts, bad door state/component-slot bytes,
non-finite floats, trailing bytes after `ADEND`, and read failures with
`DataError`.

Tests: `cargo test data::save` (8 tests) covers synthetic structural parsing,
stable path-free summary lines, short/bad-header files, truncation at several
lengths, trailing bytes, bad markers, impossible counts, bad door state/slots,
unterminated shop names, and missing files. `opensoulbringer inspect --file`
was also run against the retail `s_main.sav` and parsed successfully.

## What Phase 4.7 still needs

1. **Second and third saves at different game states.** One save cannot
   distinguish per-save state from constants (for example the `IMID` table,
   `CAM`/`EM` values, shop `+0x20/+0x22`, P trailer `3430`, and P record 0's
   `P\0name` field). Diffing a new-game save against a progressed save would
   confirm which bytes change for position, inventory, gold, quests, and doors.
2. **Serializer/deserializer code or targeted game sessions.** Need the exe
   functions that write/read `s_main.sav` to turn candidate fields (24.8 fixed
   positions, angles, P floats, I numeric ids, door component semantics) into
   confirmed meaning. Launching the original game is out of scope for this
   subagent.
3. **Inventory/entity schema.** Confirm what I records represent (world object
   vs item vs character model), what P `+0x100` reference arrays mean, how item
   counts/stacking/equipment/containers are stored, and where player/NPC
   positions, health, and current stats live.
4. **Anchor player position.** No confirmed position field exists yet. Use a
   save with a known player location (matching `NWOBJ.DAT` door/map
   coordinates or screenshot/script probes) to identify the player transform.
5. **Decode or deprioritize the opaque sections.** `MAC` (UTF-16 move strings
   and sparse records), `MINE` (i32 arrays), `L`, `LINTER`, `AD`, `MISC`, `EM`,
   `CAM`, and the `IMID` table need either code inspection or state diffs.
6. **Confirm door component fields and the 3 slot-count exceptions**
   (`dgargos`, `dmanor1_newdoor`, `dcand`) once the door serializer is known.
7. **Map I/P record indices to script item/character names at scale.** Only 16
   I slots are named in this save; cross-reference more saves and `NWOBJ.DAT`
   ids to separate object ids, model names, and script item ids.
