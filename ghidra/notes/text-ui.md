# Text, fonts, HUD and main UI notes (Phase 5.1)

Status: reverse-engineering survey of the shipped executable and data.
Sources: `SoulbringeVCnoeax.exe` (3,293,184 bytes, image base `0x400000`,
GOG/Steam 2000-04-20 build), `data\*.fnt`, `data\RPG.PAL`,
`data\tpage*.bin`, `data\tpage73..77.b16`, `data\UI.BIN`, `data\UI2.BIN`,
`data\lang\english\e_panel.uni`, reference frames
`captures\original\main-menu-windowed.png` and
`captures\original\map-eriv.png`, `docs\RENDERER_API.md`,
`docs\reference\soulbringer-modern.md`, `docs\notes\lang.md`,
`ghidra\notes\dialogue.md`, `ghidra\notes\world-load.md`, and the external
`soulbringer-modern` reference clone (labelled Reference).

Method: direct file inspection with Python, plus Ghidra 12.2 headless against
the temp project `vm-ghidra/sbvm` (program `SoulbringeVCnoeax.exe`) using the
helper `ghidra\scripts\text_ui_Query.java`. No game file was modified and the
original game was not launched.

Labels: **Verified** = read from the EXE, DLL, or game data in this session
or in a cited repo note; **Reference** = from `soulbringer-modern` and not
re-verified here; **Likely** = strong inference; **Open** = unproven.

---

## 1. Font file formats

### 1.1 Current `.fnt` format (Verified from all 16 files)

Files in `data\`: `16xB.fnt`, `16xX.fnt`, `16xY.fnt`, `5PxB.fnt`, `5PxG.fnt`,
`5PxR.fnt`, `5PxX.fnt`, `5PxY.fnt`, `cred.fnt`, `hbut.fnt`, `magc.fnt`,
`mgrn.fnt`, `mred.fnt`, `phil.fnt` (110,664 bytes each) and `numg.fnt`,
`numr.fnt` (770 bytes each). Names are case-insensitive on disk; the EXE
strings use `5pxb/5pxr/5pxx/5pxy`, `16xb/16xx/16xy`, `16xB`, `cred`, `hbut`,
`magc`, `mgrn`, `mred`, `phil`, `numg`, `numr`.

Header: `u16 count` at offset 0 (202 for the 110,664-byte files, 24 for
`numg`/`numr`).

Record table: `count` records of 32 bytes starting at offset 2. Record
layout (Verified from file bytes and the record access in `0x433714`):

| Offset | Size | Meaning |
|---:|---:|---|
| `+0x00` | u16 | UTF-16 code unit |
| `+0x02` | u16 | `0xBFF7` in every record (unused) |
| `+0x04` | i32 | texture material: `0` = no texture (spaces), or `0x4E`..`0x51` |
| `+0x08` | i32 | texture `u` (texels, 0..255) |
| `+0x0C` | i32 | texture `v` |
| `+0x10` | i32 | glyph width in screen pixels and texels |
| `+0x14` | i32 | glyph height in screen pixels and texels |
| `+0x18` | i32 | rotated flag; 0 in all shipped fonts |
| `+0x1C` | i16 | vertical offset (`y` from pen y to glyph top) |
| `+0x1E` | u16 | `0x65` (`'e'`) in every record |

Verified facts:

- The 202-record files have 202 records but only 192 distinct codes: code
  `0x20` (space) has 11 records (widths 4,5,6,...), one per font size/style
  slot. `numg`/`numr` have 24 records (14 distinct codes: space x11, digits
  `0`..`9`, `-`, `+`, `=`). Counted material use (distinct rectangles):
  `0x4E` 465, `0x4F` 745, `0x50` 982, `0x51` 508 (2,700 total).
- On-disk record order is not sorted by code (first record of `16xB.fnt` is
  `0xDF` `ß`, material `0x4E`, `u=0`, `v=39`, 13x9, y offset 4). The loader
  sorts records by code in memory (`0x628044`) and builds a direct table.
- Space glyphs have material 0, width 4..6 (usually 4, 5 or 6 depending on
  slot), height 0, y offset 0.
- The 110,664-byte files have a trailing kerning block of 104,198 bytes:
  `u16 groupCount` (114), `u16 pairCount[groupCount]` (all 114), then
  `groupCount * pairCount` 8-byte pair records `{u16 groupCode, u16 pairCode,
  i32 adjust}` (`adjust` range -7..+1; mostly +1 in 16x fonts, more negative
  in `cred`/`magc`/`phil`). Verified by matching the file length exactly and
  the loader read sequence (`0x628394`). `numg`/`numr` have no kerning block.
- Line height = max over glyphs of `(i16 y_offset + height)`, computed by
  `0x628394` into font object `+0x18` (running max, not reset on reload).
  Examples: `5Px*` 10, `16x*` 15, `phil`/`hbut`/`mgrn`/`mred` 17, `magc` 19,
  `cred` 35, `numg`/`numr` 13 (Reference; matches file math).

### 1.2 Font object layout (Verified: constructor `0x4D9160`, loader `0x681ED0`, read `0x628394`, sort `0x628044`)

`0x30` bytes, allocated by the font loader.

| Offset | Meaning |
|---:|---|
| `+0x00` | file name string (allocated copy) |
| `+0x04` | sorted record array (`count * 0x20`) |
| `+0x08` | 1 = direct table present (`0x628394` sets it) |
| `+0x0C` | direct table `256 * 0x20` (allocated `0x2000`, filled for codes 0..255; absent entries have material `-1` at table entry `+4`) |
| `+0x10` | unused in loader |
| `+0x14` | record count |
| `+0x18` | line height (max yoff+height) |
| `+0x1C` | loaded/sorted flag: set to 1 by the merge sort `0x628044`; `0` = linear scan mode |
| `+0x20` | line gap, default 1 (constructor) |
| `+0x24` | kerning table pointer (`groupCount` entries of `0xC`: `{u16 code, pad, pairs*, pairCount}`) |
| `+0x28` | kerning group count (114) |
| `+0x2C` | letter spacing, default 0; set by `0x691F50(font, value)` |

The lookup in `0x433714`/`0x432820`/`0x4345A4` is: if `+0x1C == 0` linear scan
records; else if `code < 256 && +0x08 != 0` index the direct table (absent when
entry `+4 == -1`); else binary search the sorted records. After sorting, a
code outside 0..255 can still be found by binary search.

### 1.3 Font page textures (Verified from data + slot mapping)

The four font materials are texture slots `0x4E`..`0x51` (256x256, 8-bit
palette indices, uploaded from one shared buffer; descriptor source format 1,
surface format A1R5G5B5 code 4, flags `0x40`, palette pointer `0x1FFDBCC`).

The page images are the 65,536-byte 8-bit files below. Mapping was verified by
testing every `.fnt` glyph rectangle against every candidate page: all glyphs
of a material have nonzero pixels on its page (100% coverage, including the
anti-aliased ring pixels), and each page is mostly index 0 outside glyphs.

| Slot / material | File | Size | Zero texels | Distinct indices |
|---:|---|---:|---:|---:|
| `0x4E` (78) | `data\tpage78.bin` | 256x256 u8 | 35,989 / 65,536 | 90 |
| `0x4F` (79) | `data\tpage79.bin` | 256x256 u8 | 30,535 | 120 |
| `0x50` (80) | `data\tpage80.bin` | 256x256 u8 | 31,012 | 119 |
| `0x51` (81) | `data\tpage81.bin` | 256x256 u8 | 59,673 | 66 |

- Palette: `data\RPG.PAL` (768 bytes, 256 RGB triples). Index 0 is transparent
  (encoded as `0x0000` in A1R5G5B5); any index != 0 is opaque palette colour
  (Reference for the palette upload; data verified; EXE strings reference
  `rpg.pal`). Glyphs are anti-aliased and multi-coloured in the page; the
  palette has 66-120 distinct entries per page.
- The pages hold all 16 fonts mixed (`phil`, `hbut`, `magc` on `0x4E`-`0x50`,
  `0x51` mostly `16x*`/`5Px*`; Reference, consistent with the rectangle
  counts above).
- `0x51` is sparse and its other-material glyph rectangles often land on
  unrelated art, so only material `0x51` is valid for it.
- Do not confuse with `PAGE0.BIN`..`PAGE11.BIN` (twelve 64 KiB pages with the
  same zero mask; not referenced by the font materials) or `data\UI.BIN` /
  `UI2.BIN` (see section 5).

### 1.4 Legacy `FONT.*` files (Open; not used by main UI)

`FONT.DAT` (1,375 bytes, ASCII CSV), `FONT.TAB` (2,384 bytes binary),
`FONT.WID` (448 bytes, ASCII CSV widths) and `FONT.BIN` (4,096 bytes, 1-bit
bitmap data) are an older bitmap-font format. The EXE contains the strings
`font.wid`, `font.bin` and `error reading font.bin` around file offset
`0x2ccbd2`, so a reader exists, but the current UI text pipeline uses `.fnt`
and `tpage78..81.bin`. Role in this build: Open (likely dev/legacy path).

---

## 2. Text drawing API in the EXE

### 2.1 Function map

| Function | VA | Notes |
|---|---:|---|
| Font constructor | `0x4D9160` | `this = font`; zeroes fields, line gap `+0x20 = 1` |
| Font load | `0x681ED0` | `thiscall(font, name, flag)`, ret 8: copies name, calls `0x628394`, then `0x628044` sort; allocates/reloads into same object (32 call sites) |
| Font file read | `0x628394` | `thiscall(font)`: reads count + 32-byte records, line height (`+0x18` running max), builds `0x2000` direct table, reads kerning block |
| Record merge sort | `0x628044` | Sorts records by `u16 code`, sets `+0x1C = 1` |
| Letter-spacing setter | `0x691F50` | `thiscall(font, spacing)`; `font+0x2C = spacing`; `16xy`/`16xb`/`16xx` are set to `-1` after load at width >= 1000 |
| Text object constructor | `0x4559D0` | Reference; 0x210 bytes |
| Text object init/localize | `0x6899F0`, `0x5E1104` | `0x6899F0` sets font at `+0x208`; `0x5E1104` loads UTF-16 localized string from dictionary into `+0x04` (`dialogue.md`) |
| Auto-fit box | `0x411634` | Called when box rect is empty; measures text, picks box size |
| Screen rect compute | `0x549FC4` | box + position/offset, clamped inside clip rect (`+0x1D8`) |
| Layout at width | `0x413A64` | Returns wrapped height and max line width for a width |
| Measure word | `0x4345A4` | Width of word at string index; uses font metrics, spacing, kerning |
| Line start / alignment | `0x434284` | x from `+0x1C0` alignment (0 left, 1 right, 2 center) |
| Draw paragraph | `0x432094` | `thiscall(text)`, ret 8: line-by-line wrap and word drawing |
| Draw word | `0x432820` | `thiscall(text, index, x, y, clipL, clipT, clipR, clipB)`, ret `0x1C`; per-character clip and advance |
| Draw glyph | `0x433714` | `thiscall(font, code, x, y, clipL, T, R, B, layer, colour, double, double)`, ret `0x34`; computes clipped quad + texels, calls add glyph |
| Add glyph | `0x626480` | `thiscall(textSystem)`; selects/creates batch by material; calls `0x626720 -> 0x626960 -> 0x626AE4` |
| Glyph batch append/copy | `0x626720`, `0x626960`, `0x626AE4` | Batch size `0x518`, max 10 glyphs per batch, glyph record `0x80` bytes, next batch at `+0x510` |
| Per-frame text flush (all layers) | `0x635430` | Walks lists at globals `0x1E4CFBC`, `0x1E4CFC0`, `0x1E4CFC4`, calls `0x42B024` per batch, frees batches |
| Glyph flush | `0x42B024` | `thiscall(batch)`: calls renderer `AddTri(3, material, glyphCount*2)` at `0x42B0BC` (`+0xBC` export), fills 6 vertices/glyph, then `CommitTri` (`+0xDC`) |
| Tooltip/message box | `0x456A50` (builder `0x4572B8`) | Black box using material `0x4D`, grows around text rect; caller `0x00456ABD` |
| Full-screen tile draw | `0x4B680C` (AddTri caller `0x4B686A`) | Draws 6-tile background/HUD tiles in bucket 0 |
| Sprite draw | `0x4A912C` (AddTri caller `0x4A9195`) | Sprites in bucket 2: ornaments, cursor, portraits |
| Cursor block | `0x3559114` | `int x, y` then `z`, `buttons[4]` at `0x3559120` |

### 2.2 Text object fields (Verified where read in decomp; Reference for defaults)

`TextObject` is `0x210` bytes:

| Offset | Meaning |
|---:|---|
| `+0x00` | UTF-16 string pointer |
| `+0x04` | localized UTF-16 text buffer (dictionary path) |
| `+0x08` | key string (`0x5E1104`) |
| `+0x0C..+0x18` | clip/screen rect (left, top, right, bottom) |
| `+0x1C..+0x28` | box rect (local) |
| `+0x2C..+0x38` | text rect on screen = box + position + offset, kept inside clip |
| `+0x58` | sizing mode (3 = fixed target width) |
| `+0x5C` | target width |
| `+0x60`, `+0x64` | position x, y |
| `+0x68`, `+0x6C` | offset x, y |
| `+0x70` | draw/layout mode (1 = wrapped; 6 used for copyright line) |
| `+0xAC` | layer (0/1/2 selects text system `0x1E4CFBC/0x1E4CFC0/0x1E4CFC4`) |
| `+0x1B8` | kerning enable, default 1 (Reference) |
| `+0x1C0` | alignment: 0 left, 1 right, 2 center |
| `+0x1C4` | remap mode (1 = use remap field `+2`, 2 = field `+4`) |
| `+0x1C8` | trial width count for auto-fit |
| `+0x1CC`, `+0x1D0` | cached layout width/height |
| `+0x1D0` | draw mode (Reference: 1 = wrapped) |
| `+0x1D8` | keep-inside clip flag |
| `+0x1DC` | extra leading |
| `+0x1E0` | text limit for ellipsis (`0x621E44`) |
| `+0x1E8`, `+0x1F0` | two 8-byte values passed to draw glyph (stored in glyph record `+0x70/+0x78`, unused by flush) |
| `+0x1F8` | **glyph colour DWORD** (passed as `colour` to `0x433714` -> add glyph -> batch glyph `+0x68` -> vertex diffuse) |
| `+0x204` | character remap table pointer (6-byte entries) |
| `+0x208` | font object pointer |
| `+0x200` | text dictionary pointer (`0x5E1104`) |

Shared pool of 200 text objects at `0x3576878`, stride `0x94`, count
`0x357DBA0` (Reference; verified in main-menu builder `0x6647B0` using
`&DAT_035767E4 + count*0x94`).

### 2.3 Layout, spacing, wrapping, colour

- Draw glyph `0x433714`: unclipped `x0 = x`, `y0 = y + yoff`, `x1 = x + width`,
  `y1 = y0 + height`. Clip to (clipL, clipT, clipR-1, clipB-1). Empty clip =>
  no glyph. Texels are one texel per pixel: `u = rec.u + (clipped_x - x0)`,
  `v = rec.v + (clipped_y - y0)`. The rotated path swaps u/v and is unused by
  shipped fonts (flag 0). The two doubles `text+0x1E8/+0x1F0` are forwarded
  unchanged. `layer` (text `+0xAC`) selects the text system global; `colour`
  (text `+0x1F8`) is stored with the glyph.
- Advance in `0x432820`: `x += width + font.spacing(+0x2C) + 1`. If kerning is
  enabled (`text+0x1B8`), a pair found in the font kerning table replaces the
  `+1` with the pair `adjust` (binary search: group by code at `font+0x24`,
  pair by next code, 8-byte pair `{u16 code, pad, i32 adjust}`).
- Space width: width of glyph `0x20` in the current font, or 10 if absent.
- Wrapping (`0x432094`): wrap width = text rect width; line step =
  `font.lineHeight(+0x18) + font.lineGap(+0x20, default 1) + text.extraLeading
  (+0x1DC)`. For words: if word width > remaining width, break before it,
  then draw the word and subtract its width; spaces are drawn as material-0
  glyphs too. Remaining height starts at text rect height - one line; once
  negative, remaining lines are not drawn (fixed boxes clip text, no overflow).
- Alignment: `0x434284` returns x for left (0), right (1) or center (2) based
  on remaining line width and word widths; used at start of each line and
  when a word is moved to the next line.
- No shadow/outline render pass and no scaling: the colour fringe/outline is
  baked into the font page bitmap; blend is vertex colour x texture. The
  game draws at 1:1 font pixels (at higher resolutions text does not scale).
- Text colour is the DWORD in `text+0x1F8`; it is multiplied by the font page
  palette colour through D3D `MODULATE`. Alpha in that DWORD affects
  SRCALPHA/INVSRCALPHA blending in bucket 3. Exact per-screen colour values
  are Open (set by each widget builder; not dumped here).
- Glyph flush `0x42B024` (Verified from disassembly/decomp):
  - Calls renderer object `[0x35767D4]` offset `+0xBC` (`AddTri`) with
    `(bucket = 3, material = batch+8, triangleCount = glyphCount * 2)` and
    stores returned vertex pointer.
  - For each glyph (batch + k*0x80): 6 vertices forming 2 triangles, 32-byte
    layout `x, y, z, rhw, diffuse, specular, u, v`.
  - Screen xy = glyph corner `+0x14/+0x18` etc. minus `1/32` (0.03125 at
    `0x3678450/0x3678454`); corners get +/-1/32 offsets (glyph quads are
    expanded by 1/32 px).
  - `z` and `rhw` come from constants `0x3678444`/`0x3678448` scaled by
    alpha global `0x6B8144` (flat UI, `rhw ~ 1`; confirmed by UI analysis).
  - `diffuse` = glyph colour dword (`batch glyph +0x68`), `specular` = 0.
  - `u, v` = integer texel coords (`+0x20/+0x24`, `+0x38/+0x3C`, `+0x50/+0x54`)
    times `1/256` (double constants `0x3678458`/`0x3678460`), with the same
    +/-1/32 px corner bias.
  - Then calls `[renderer+0xDC]` `CommitTri(3, material, glyphCount * 2)`.
  - Each batch holds at most 10 glyphs; new batches are `0x518` bytes linked
    at `+0x510`.

### 2.4 Font selection and loading in `0x67F950` (Verified from decomp)

`0x67F950` is the dialogue/UI text init. It loads, in order:

| Global | Font | Loaded condition / use |
|---|---|---|
| `0x0213F3D8` | `magc.fnt` | main menu buttons, copyright, quit dialog, conversations, save list, credits list |
| `0x0213F3DC` | `hbut.fnt` | tooltips, place names, HUD bar labels, message boxes |
| `0x035565DC` | `5pxy.fnt` if screen width < 1000 else `16xy.fnt` (spacing -1) | interface labels: options, character stats, HUD column labels (normal) |
| `0x0213F3E0` | `5pxb.fnt` else `16xb.fnt` (spacing -1) | selected HUD slot label (e.g. `16xB` confusion: see next row) |
| `0x0213F3E4` | `5pxx.fnt` else `16xx.fnt` (spacing -1) | alternate HUD label state |
| `0x0213F3E8` | `5pxr.fnt` | small red text (uihex/other) |
| `0x0213F3EC` | `5pxb.fnt` | small blue/black text |
| `0x035590FC` | `numr.fnt` | red numbers |
| `0x03559100` | `numg.fnt` | green numbers |
| `0x03559104` | `16xB.fnt` | separate big bold font object |
| `0x035565E0` | `cred.fnt` | credits roll |

Separately loaded: `phil.fnt` (journal, 2 objects), `mgrn.fnt`/`mred.fnt`
(names over world characters), another `hbut.fnt` object(s) for tooltips.
Reference font map: `magc` main menu / conversations / save list / quit
dialog; `phil` journal; `hbut` tooltips, place names, HUD bar labels; `16xY`
options/character stats/HUD labels; `16xB` selected HUD slot; `mgrn`/`mred`
world names; `numg`/`numr` numbers; `cred` credits; `16xX`/`5px*` small text.

---

## 3. 640x480 canvas, HUD and main UI layout

All 2D art is designed on a 640x480 canvas and drawn as screen-space quads in
bucket 0 (full-screen tiles/tiles), bucket 2 (sprites), bucket 3 (text), and
bucket 4 (UI 3D models; cursor is also listed in bucket 4 by later Reference
notes, while the sprite caller `0x4A9195` draws the cursor with material
`0x52` in bucket 2). At 640x480 canvas units equal screen pixels.

### 3.1 Screen texture slots and sources

- **Font pages**: slots `0x4E`..`0x51` = `tpage78.bin`..`tpage81.bin` (above).
- **HUD pages** (materials / slots, Reference + data):
  - `0x49` = `tpage73.b16/.bin`: right action column (pipe frame, selector,
    six action icons, slot rows).
  - `0x4A` = `tpage74.b16/.bin`: bottom bar strips and orb tops.
  - `0x4B` = `tpage75.b16/.bin`: near-identical column copy (used for the
    dim selector/weapon-box piece).
  - `0x4C` = `tpage76.b16/.bin`: bar strips with gauge fills.
  - `0x4D` = `tpage77.b16/.bin`: gauge fills, black panel/fill, five bulbs;
    also the black fill/letterbox material (its texel `(250,1)` is solid
    black, drawn as a 1x1 sprite for boxes and letterbox bands).
  - `0x59` = `tpage89.b16`: compass sprite.
  - `0x52` = cursor sprite page (`tpage82` per slot sequence; 32x32 sprite
    drawn 1:1 at the cursor, Reference).
  - `0x6D`, `0x6E`, `0x6F`: three cached conversation portrait slots (loaded
    from `data\ports\*.bin`, 64 KiB 256x256 8-bit; default no-portrait slot
    is `0x4E` per `dialogue.md`).
  - `0x6C`: per-screen extra sprite sheet (`invex.bin` for inventory,
    `spellex.bin`, `traddoor`, `uihex.bin`).
- **Full-screen 6-tile screens**: 12 tile slots `0x60`..`0x6B` are reloaded per
  screen with one of the 12-file tile sets. Six tiles for the normal set
  (`d`) occupy slots `0x60..0x65` in order `tld, tmd, trd, bld, bmd, brd`;
  six `u` tiles occupy `0x66..0x6B` in order `tlu, tmu, tru, blu, bmu, bru`.
  Each tile is 256x256 (b16 131,072 bytes, A1R5G5B5) drawn into a 213.33x240
  canvas cell:

  | Tile | Slot (d / u) | Canvas rect |
  |---|---|---|
  | top-left | `0x60` / `0x66` | (0, 0) - (213.33, 240) |
  | top-middle | `0x61` / `0x67` | (213.33, 0) - (426.67, 240) |
  | top-right | `0x62` / `0x68` | (426.67, 0) - (640, 240) |
  | bottom-left | `0x63` / `0x69` | (0, 240) - (213.33, 480) |
  | bottom-middle | `0x64` / `0x6A` | (213.33, 240) - (426.67, 480) |
  | bottom-right | `0x65` / `0x6B` | (426.67, 240) - (640, 480) |

  Verified slot order from EXE string tables/loaders (`0x635820`..`0x635960`
  and per-screen loader call sites) and by rendering the tiles. The `d` vs
  `u` sets are 6 alternate full-screen backgrounds (likely normal/hover or
  dark/lit state; exact use per screen Open). **Main menu (front end)**
  uses only the six `u` tiles `fetlu.b16`, `fetmu.b16`, `fetru.b16`,
  `feblu.b16`, `febmu.b16`, `febru.b16` loaded into `0x66`..`0x6B` (confirmed
  by tiling them at 3x2: exact match to the main-menu reference frame).
  Other screen sets: `ls*` (load/save), `opt*` (options), `inv*` (inventory),
  `exa*` (examine/description panel), `trd*` (trade/container panel), `qst*`
  (quest/journal), `map*` (map screen, 6 files + `maphrt.b16` as `0x67`).
  `mac*` (12 files) is another panel screen not yet identified; `mac*` tiles
  show a stone-circle with slots and scrollbars (Likely character/inventory
  related). `fe*` has no `d` set.
- **UI.BIN / UI2.BIN**: both 256,000 bytes = 640x400 bytes, 8-bit pages with
  only 13 / 32 distinct indices, long zero runs at the start of each 640-byte
  row. No `ui.bin`/`ui2.bin` string reference exists in the EXE. Likely old
  development/640x400 fallback assets, not used by the current UI (Likely).

### 3.2 Main menu (front end) — Verified from builder `0x6647B0` and reference frame

The screen draws the six `fe` tiles full screen (bucket 0, caller
`0x4B686A`), five centered magc text labels over the baked-in gold button
pills, the copyright line at bottom right, and the cursor sprite.

Button text keys in `e_panel.uni` (`0x640D64` dictionary lookup): `opt0ng`,
`opt0lg`, `optopt`, `optcrd`, `optqut`, copyright `pancop`. Text rects at
640x480 (from double constants `0x36A3B50`..`0x36A3BF0`, rounded):

| Label | Key | Rect (left, top, right, bottom) | Center |
|---|---|---|---:|
| New Game | `opt0ng` | (240.83, 75.94) - (398.33, 121.88) | (319.58, 98.9) |
| Load Game | `opt0lg` | (240.83, 146.25) - (398.33, 192.19) | (319.58, 169.2) |
| Options | `optopt` | (240.83, 216.56) - (398.33, 262.50) | (319.58, 239.5) |
| Credits | `optcrd` | (240.83, 286.88) - (398.33, 332.81) | (319.58, 309.8) |
| Quit | `optqut` | (240.83, 357.19) - (398.33, 403.12) | (319.58, 380.2) |

- All five use font `magc` (`0x0213F3D8`), auto-fit `0x411634`.
- Copyright (`pancop`) is created with `0x62C45C` at x = W*512/768 (426.67),
  y = H*480/512 (450), limit = W*500/768 (416.67), font `magc`, draw mode
  `+0x70 = 6`; final position right/bottom aligned: roughly right edge
  `W - w*W/768`, bottom `H*510/512 - h*H/512` (Reference formula; at 640x480
  the line sits at the bottom right, ~y 465-479).
- Quit confirmation subdialog (built when `DAT_01E48D5C != 0`): prompt
  `optqt2` ("Quit the game?") centered around x = W*384/768 (320), y =
  H*180/512 (168.75) with limit 200 px; `Yes` (`optlso`) and `No` (`optlsn`)
  buttons in a centered box using constants `0x36A3C00`..`0x36A3D08`
  (approx. Yes rect x 213..319, y 232..284; No rect x 321..427, y 248..284;
  exact rounding from the `0.8333` mix constant Open). Font `magc`.
- Hovered/selected button state: `DAT_006B8114` is the selected button index
  (writing `0xFFFFFFFF` resets). Button state colours are applied to the text
  objects in `0x6647B0`; exact colour values Open.

### 3.3 HUD (gameplay) — Verified UV/canvas table from Reference capture analysis

Drawn by caller `0x4B686A` (bucket 0 tiles), `0x4A9195` (bucket 2 sprites),
`0x42B0BC` (bucket 3 text), UI 3D icons bucket 4. Coordinates in canvas units
(640x480 = pixels at 1:1):

| Piece | Caller, bucket | Material | Texels (u0-v0..u1-v1) | Canvas rect |
|---|---|---|---:|---|
| Column top | `4B686A` b0 | `0x49` | u 132-255, v 0-255 | x 536.67-640, y 0-240 |
| Column lower | `4B686A` b0 | `0x49` | u 0-123, v 0-191 | x 536.67-640, y 240-420 |
| Column dim piece (weapon box/selector) | `4B686A` b0 | `0x4B` | u 140-172, v 78-99 | x 543.33-570.83, y 73.13-93.75 |
| Bar left third | `4B686A` b0 | `0x4A` | u 0-255, v 192-255 | x 0-213.33, y 420-480 |
| Bar middle third | `4B686A` b0 | `0x4A` | u 0-255, v 96-159 | x 213.33-426.67, y 420-480 |
| Bar right third | `4B686A` b0 | `0x4A` | u 0-255, v 16-79 | x 426.67-640, y 420-480 |
| Orb top left (compass) | `4A9195` b2 | `0x4A` | u 33-93, v 177-191 | x 27.5-78.33, y 405.94-420 |
| Orb top right (portrait) | `4A9195` b2 | `0x4A` | u 161-221, v 1-15 | x 560.83-611.67, y 405.94-420 |
| Compass sprite | `4A9195` b2 | `0x59` | u 12-51, v 12-51 | x 30.44-76.46, y 411.85-473.21 |
| Player health fill | `4B686A` b0 | `0x4D` | u 0-147*value, v 0-13 | from x 162.67, y 431.33-446.89 |
| Player mana fill | `4B686A` b0 | `0x4D` | u 0-147*value, v 17-30 | from x 162.67, y 455.78-471.33 |
| Enemy health fill (red row, lower) | `4B686A` b0 | `0x4D` | u 0-147*value, v 0-13 | from x 355.17 (full to 477.33), y 455.78-471.33 |

Button hit rectangles (canvas units, Reference `hud_buttons.txt`, from
screenshots/captures):

- Bottom bar: compass (22.2,408.9)-(85.6,473.3); inventory
  (94.4,420)-(144.4,474.4); hit points (162.7,431.3)-(288.9,446.9); mana
  (162.7,455.8)-(288.9,471.3); options (297.8,420)-(346.7,474.4); enemy
  (348.9,427.8)-(483.3,447.8); enemy hit points (348.9,452.2)-(483.3,472.2);
  character/portrait (496.7,420)-(547.8,474.4); right orb
  (555.6,408.9)-(618.9,473.3) (locked initially, becomes character-screen
  related later).
- Right column: weapon prev `<` (547.8,8.9)-(566.7,41.1); weapon
  (566.7,8.9)-(612.2,41.1); weapon next `>` (612.2,8.9)-(631.1,41.1); six
  icons row 1 y 51.1-71.1 (potion x 545.6-572.2, spell 575.6-602.2, ranged
  606.7-633.3) and row 2 y 74.4-94.4 (melee, food, help same x intervals);
  move slots x 540-633.3 at y 100.0-116.4 (`CUT`), 116.9-133.3 (`CUT LOW`),
  134.2-150.2, 151.1-167.1, 168.0-184.0; `COMBO` y 188.9-208.9; then ten
  slots x 540-633.3, height 18.6 starting y 215.6, 234.2, 252.9, 271.6,
  290.2, 308.9, 327.6, 346.2, 364.9, 383.6.
- Column labels (font `16xY` normal, `16xB`/`16xX` selected state, Reference):
  `CUT`, `CUT LOW`, `COMBO`, move names and slot labels; drawn by `0x41E910`
  (place `0x41E939`/`41E9D0`/`68A418`). Tooltips/HUD labels use `hbut`.
- Coarse HUD mouse test `0x5171E8(x,y)`: true if x > 5/6 W or y > 7/8 H
  (Reference/verified in docs).

### 3.4 Conversation / dialogue UI (from `dialogue.md` + Reference frame capture)

- HUD hidden. The reference capture shows no dimming scrim over the world:
  letterbox bands y 0-60 and y 420-480 use material `0x4D` (solid black fill
  from `tpage77`). The legacy full-screen overlay rect is not drawn.
- Portrait: one sprite via `0x4A9195` in bucket 2, material `0x6D`/`0x6E`/
  `0x6F` (cached `data\ports\*.bin` page), canvas rect x 470.5-614.5,
  y 19.1-163.1 (144x144) including the gold frame. Player portrait mirrors
  to the left when the player speaks.
- Dialogue box: `0x456ABD` black box material `0x4D` sized to the text screen
  rect, right edge at canvas ~467.2, e.g. a one-line box at x 353.0-467.2,
  y 65.8-116.4; text uses `magc`, right-aligned, wrapped, inside the box.
  Text box geometry and modes are computed in `0x5444AC`/`0x683040` using
  screen size and widescreen flag `0x0357DBA4` (see `dialogue.md`).
- Choices: up to 16 preallocated choice text objects (`0x0213F3F0`), rows
  drawn with `0x456ABD` boxes starting at x = 1 top-left (below dialogue),
  font `magc`, wrapped, hit-tested by `0x58DEF0` on row bounds; state fields
  `+0x60`/`+0x64` select normal/hover colours (values 0x14/0x1E etc.).
- Speaking/choice globals and line advance state are documented in
  `dialogue.md` section 3 (`0x0213F46C`, `0x0213F444`, `0x0213F448`,
  `0x02140478`, `0x0213F440`, `0x021404E8`).

### 3.5 Other panels (load/save, options, inventory, credits) — partial

- All full-screen panels draw the current 6-tile `u` set at 0x66..0x6B (plus
  sprites from `0x4A9195`, box/text via `0x456ABD`/`0x42B0BC`).
- **Load/Save screen**: function `0x4493D0` (called from front end
  `0x4248C4` for Load Game with `DAT_006B888C = 1`; also called from in-game
  `0x457830`/`0x4691E0`). Uses `ls*` tiles; reads `data\save\save.dat`
  records (`0x88` = 136 bytes each, 7 slots `0x01E48920`.., Reference
  `docs/notes/save.md`); save list text uses `magc` (save name, "Level",
  level number, date/time; places `0x64575F`, `0x6459B6`, `0x645C73`,
  `0x645EEC`, builder `0x64541C`), and buttons for load/save/exit/delete
  from `e_panel.uni`. Exact row/button rectangles Open.
- **Options screen**: function `0x447020` (return code `0xF`); uses `opt*`
  tiles, sliders/frames via sprites `0x4A9195`; labels/values in `16xY`
  (places `0x4471BB`, `0x64EF68`; text: Music, Sound, Speech, FX, Effects,
  Gore, Blood, Tool Tips, Delay, Run Always, Text, High, Low, Off/On, 25/40,
  Load, Save, Quit, Resume). Exact slider rects Open.
- **Inventory screen**: 6 `inv*` tiles + extra `invex.bin` (slot `0x6C`) +
  UI item 3D models (caller `0x48EA4B`, bucket 4, z≈0, rhw≈0.333). Text in
  `16xY` (Encumbrance, Weight, stack counts; places from `0x6899F0` argument
  sites) and `hbut` tooltips. Exact grid rectangles Open (draw function near
  `0x667160`-`0x667C60`, Reference notes).
- **Credits screen**: `0x4285A0`, returns to main menu; `cred.fnt` rolling
  text from `e_credit.uni` + `e_credit.dat` layout (`docs/notes/lang.md`).
- **Quit dialog** (from main menu): inside `0x6647B0`/`0x664610` as above.
- **Message boxes**: `0x456A50` one-line black box centred horizontally just
  above HUD (`0x00456ABD`, material `0x4D`), e.g. "Empty.", "Locked.",
  "Gained object: ..." with `hbut` text.

---

## 4. Front-end menu flow (Verified from decomp + references)

### 4.1 Entry points

- `FUN_004248C4` is the front-end screen dispatcher (called from
  `0x4204F0` at `0x420C4B/0x420C5D/0x420C6F/0x4218A6...` with initial state
  in EAX: `1`, `2`, `0xE`, `0xF`, `0xA` variants; case `0xE` enters the
  main-menu loop, case `0x10`/`0xF` enter Load/Options directly, etc.).
  It calls panel builders (`0x429160`, `0x42CB10`, `0x430730`, `0x437ED0`,
  `0x43BBC0`, `0x435650`, `0x43F770`, `0x443CD0`, `0x4493D0`, `0x447020`,
  `0x424CA0`) and loops on screen return codes until `0`.
- Main menu screen loop: `FUN_00424CA0` (body `0x424CA0`-`0x425F0C`).
  - Resets the shared text pool (`0x3576878`), clears hover globals
    `0x6B8110`/`0x6B8114`/`0x6B84EC`/`0x6B8884`/`0x6B8888` to `-1`, calls
    `0x6C31A00` and the main-menu layout builder `0x6647B0`.
  - Main loop: reads mouse via `0x69DB20`/`0x69DBD0`, draws the `fe` tiles
    and cursor, calls `FUN_00425F10` at `0x424F56`, returns its code.
- Main menu selection/input handler: `FUN_00425F10` (body `0x425F10`-`0x427289`).
  Selected item index is `DAT_006B8114` (0..4); `DAT_01E48D5C` is the
  quit-confirm subdialog flag; `DAT_006B88BC`/`0x6B88B8` store the quit
  prompt/Yes/No text object indices.
- Main menu text builder: `FUN_006647B0` (body `0x6647B0`-`0x666641`), called
  from `0x424CA0` at startup and from `FUN_00664610` at `0x66470F`.
  `FUN_00664610` resets the text pool and calls `0x6647B0` (used when
  toggling the quit confirmation or redrawing the menu).

### 4.2 Selections and return codes (Verified)

`FUN_00425F10` maps `DAT_006B8114`:

| Index | Button | Action in `0x425F10` | Return code | Dispatcher `0x4248C4` reaction |
|---:|---|---|---:|---|
| 0 | New Game | calls `FUN_00664740` (clears per-char data arrays `0x365D13C`.. and `DAT_0357DC0C`/`0x6B8624`), `FUN_005A55E8`, sets `DAT_02092DEC = 1`; if `DAT_006B856C == 0` also `FUN_005980D4` | `0` | leaves front-end loop; case `in_EAX == 0` clears `DAT_0213ACEC`, calls `FUN_0068A3A0` (UI/init), `FUN_00542280` (loads option/flag config into `DAT_034E9EB4`), returns to caller `0x4204F0` -> game starts |
| 1 | Load Game | `FUN_005A55E8` | `0x10` | sets `DAT_006B888C = 1`, calls `FUN_004493D0` (load/save screen in Load mode) |
| 2 | Options | `FUN_005A55E8` | `0xF` | calls `FUN_00447020` (options screen) |
| 3 | Credits | `FUN_005A55E8` | `0x12` | calls `FUN_004285A0` (credits), then loops back to state `0xE` (main menu) |
| 4 | Quit | sets `DAT_01E48D5C = 1`; `FUN_00664610` (rebuilds menu with quit prompt/Yes/No) | loops in `0x425F10` until Yes/No chosen | Yes (`DAT_006B8114 == DAT_006B88B8`): clears `DAT_01E48D5C`, rebuilds menu, plays `garble.wav`/`garble...` sound if enabled, eventually returns `0xFFFFFFFF`? then exits/quit path; No: returns to main menu |
| any | (state `0xE` main menu) | — | `0` | front-end ends; `FUN_0068A3A0` runs |

- New-game map start: `world-load.md` section 1.2/1.3 (Verified): startup/
  new-game flow `FUN_0058A100` calls `0x0058DC40("eriv", "east.map")` then
  `0x0058F810`; `FUN_0054C694` handles script map changes by 2-char map code
  via `maps.dat` (`0x5FA334` level name, `0x5FA2D4` map file,
  `0x0058BCF8`). So a new game starts at level `eriv`, map `east.map`
  (the `map-eriv.png` reference frame).
- Loaded-save path: load/save screen `FUN_004493D0` reads `data\save\save.dat`
  136-byte entries (`0x01E48920`), loads the chosen slot's state; on success
  returns `0` to `0x4248C4`, which exits the front-end loop and resumes the
  game with the loaded world state (no `eriv/east.map` new-game init).
- In-game Load/Save/Options/Resume screens call `0x4493D0` (`0x457830`,
  `0x4691E0`), `0x447020` (`0x424CA0` also called from these for options),
  and resume returns to the game loop; the same main-menu dispatcher code
  handles `0xE`/`0xF`/`0x10`/`0x11` etc.

---

## 5. Minimum clean-room implementation for Phase 5.1

1. **Font loader** (`src/data/font.rs` or renderer-side):
   - Parse `.fnt`: `u16 count`, then `count * 32` records as in section 1.1.
     Keep a map `code -> record` (first/appropriate record; for duplicates
     such as space, keep the one that matches the UI size or the first).
     Parse kerning optionally; skip the trailing 104,198-byte block safely.
   - Compute `line_height = max(yoff + height)`, line gap = 1, spacing = 0.
   - Load `tpage78..81.bin` as 256x256 8-bit textures; build RGBA8 using
     `RPG.PAL`: index 0 -> `(0,0,0,0)`, otherwise `(pal.r, pal.g, pal.b, 255)`.
     Use nearest sampling (font texels map 1:1 to canvas pixels at 640x480).
2. **Text layout/draw** (at 640x480 1:1):
   - API: `measure_word(text, font, idx, kerning)`, `layout_and_draw(text_obj)`
     with alignment 0/1/2, wrap width, line step `line_height + 1`, clip rect
     and fixed box cut-off.
   - Per glyph: skip material 0/width 0 (advance by space width); compute
     unclipped rect `(pen_x, pen_y + yoff, width, height)`; clip to text rect;
     emit one textured quad with UV `(u + dx, v + dy)/256` to
     `(u + dx + cw, v + dy + ch)/256`; tint by text colour DWORD (default
     white/appropriate font colour); advance `width + spacing + 1` or kerning
     adjust. Draw as its own batch in text bucket (bucket 3 equivalent).
   - The font page bitmap already contains the outline/fill; no extra outline
     pass is needed. If the clean-room renderer wants larger text at higher
     resolutions, scale layout metrics and glyph screen quads while keeping the
     source texel rectangle, as the Reference mod does.
3. **Main menu first** (best visual payoff, requires only `fe` tiles):
   - Draw the six `fe` tiles (`fetlu/fetmu/fetru/feblu/febmu/febru`) into
     213.33x240 cells of the 640x480 canvas (nearest point sample, bucket 0).
   - Draw the five labels from `e_panel.uni` (`opt0ng`, `opt0lg`, `optopt`,
     `optcrd`, `optqut`) in `magc` centered in the five button rects from
     section 3.2; draw `pancop` at bottom right.
   - Cursor sprite from the cursor page (if tpage82 available) at cursor x-2,y-2
     (or later).
   - Handle button hits with the five rects (or slightly expanded pill rects)
     to switch a simple screen state: New Game -> start map `eriv/east.map`;
     Load -> load/save screen; Options -> options stub; Credits -> credits
     roll/stub; Quit -> confirmation prompt with Yes/No.
4. **Rough HUD**:
   - Draw right column tiles from `tpage73.b16` (UVs in section 3.3) at
     x 536.67-640 y 0-240 and 240-420, and bottom bar from `tpage74.b16`
     three strips at y 420-480.
   - Draw compass sprite (`tpage89.b16` UV 12-51, 12-51) at 30.44-76.46,
     411.85-473.21; orb top sprites from `tpage74`.
   - Draw health/mana fills from `tpage77.b16` scaled by values (UV u 0..147*value)
     at the two rects; draw enemy fills similarly.
   - Draw HUD labels (`CUT`, `CUT LOW`, `COMBO`, slot numbers) in `16xY`/`16xB`
     and tooltips/messages in `hbut`; placeholder icons optional (3D icons can
     be omitted in the first pass; the baked `tpage73` icons are background
     tile art, the dynamic item/weapon icons are 3D models).
5. **Dialogue UI (rough)**: letterbox bands (material `0x4D` black pixel, no
   visible dimming scrim in the reference capture), portrait panel at
   (470.5,19.1)-(614.5,163.1) using
   `data\ports\*.bin` or placeholder, black dialogue box near (353,66)-(467,116)
   sized to text, `magc` right-aligned wrapped text, choice rows top-left.
6. **Data/text**: reuse `src/data/lang.rs` to load `e_panel.uni` keys and
   `Stage1.uni` for dialogue; `e_panel.uni` supplies menu/HUD labels.

---

## 6. Open questions

- Exact glyph colour (`text+0x1F8`) per screen/state (normal, hover, selected,
  disabled, dialogue, tooltips, HUD labels); need pixel/colour capture or
  decompile of each builder's assignments.
- Exact main-menu hover visuals: does hover change text colour, add highlight
  quad, or use a second tile set? The `fe` set has only 6 `u` tiles; `d`/`u`
  alternate 6-tile sets for other screens are not explained (fourth-state?
  overlay? two-layer background?).
- Exact quit-dialog Yes/No rect rounding and click order; and where
  `0x425F10` returns after confirming Quit (does it return a special code to
  terminate the process?).
- Which functions load the tile sets for each screen into slots 0x60..0x6B
  (Only the slot order and the `ls` loader around `0x6358xx` were mapped);
  confirm the `mac` screen identity and all per-screen loader VAs.
- `FONT.*` (`FONT.DAT/TAB/WID/BIN`) and `UI.BIN`/`UI2.BIN` roles in this
  build (strings exist for `font.wid`/`font.bin`, no direct reference found
  for `UI.BIN`/`UI2.BIN`; likely legacy).
- Exact inventory, options, load/save, and map panel rectangles and widget
  styles (only main menu, HUD, and conversation rects measured). Need frame
  captures or static constant extraction for `0x4493D0`, `0x447020`,
  `0x667160`, and `0x64541C`.
- Font page 0x51 (`tpage81.bin`) overlaps non-font art; confirm no glyphs of
  materials 0x4E..0x50 use it.
- Dialogue box geometry modes (`0x0213F3C4`/`0x0213F3C8`/`0x021404E0`), choice
  hover colours, and multi-part line layout.
- Text remap tables (`+0x204`) used for non-English languages; `.ppu` offset
  anomalies noted in `docs/notes/lang.md`.
- Cursor bucket: `0x4A9195` sprite path uses bucket 2, but later Reference
  notes place cursor/UI models in bucket 4; confirm from captures.
- Exact palette upload path for `rpg.pal` into `0x1FFDBCC` and whether index 0
  is always transparent after conversion (Reference says yes).
