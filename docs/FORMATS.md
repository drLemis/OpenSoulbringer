# Data Formats

Status: Phase 1 authoritative format reference. It records confirmed layouts, parser behavior, and open questions.

Detailed evidence and sample analysis live in:

- `docs/notes/b16.md`
- `docs/notes/nwobj.md`
- `docs/notes/save.md`
- `docs/notes/bink.md`
- `docs/notes/lang.md`
- `docs/SCRIPT_LANG.md` for the complete script language reference

The original game files stay outside the repository. The `opensoulbringer inspect` command validates the parsers against a local game root.

## Format inventory

The retail game root contains 767 supported files.

| Format | Files | Locations | Reader |
|---|---:|---|---|
| `.s` scripts | 69 | `data\script\` | `src/data/script.rs` |
| `.b16` textures | 580 | `data\` (515 raw), `levels\**\b16s.b16` (65 containers) | `src/data/b16.rs` |
| `NWOBJ.DAT` | 1 | `data\nwobj.dat` | `src/data/nwobj.rs` |
| `s_main.sav` | 1 | `data\save\save-1\s_main.sav` | `src/data/save.rs` |
| Localization | 115 | `data\lang.dat`, `data\lang\**\*.uni`, `data\lang\**\*.ppu` | `src/data/lang.rs` |
| Bink video | 1 | `data\intro.bik` | `src/data/bink.rs` |

The game has both `data\` and `levels\`. The inspection command accepts the game root as its data root and scans both trees.

## Script language (`.s`)

- 69 files, all in `data\script\`, total 1,030,794 bytes.
- Pure 7-bit ASCII with CRLF line endings. `mirespit.s` is empty.
- One statement per physical line. Leading and trailing whitespace is ignored.
- `//` starts a whole-line comment. Legacy `<< ... >>` and `REM` lines are comment-like directives.
- Command names and control keywords are case-insensitive. The corpus has 341 command spellings that collapse to 281 first-token names: 12 control keywords, 2 legacy directives, and 267 action commands.
- Top-level blocks are `SETUP ... END` and `VIG <name> <condition...> ... END`.
- Statements are `command argument*`. Control flow uses `IF`/`ELSE`/`ENDIF`, `WHILE`/`ENDWHILE`, and `SWITCH`/`CASE`/`DEFAULT`/`ENDSWITCH`.
- Condition expressions use `&&`, `||`, `!`, parentheses, `=`, `<`, and `>`. See `docs/SCRIPT_LANG.md` for the full grammar, expressions, predicates, command catalog, and per-file inventory.

The Phase 1 scanner counts files, lines, and first tokens only. Full parsing and execution belong to Phase 2.

## B16 textures (`.b16`)

### Raw pages

The 515 raw `.b16` files are exactly 131,072 bytes. They have no magic, header, palette, footer, checksum, or trailing data.

| Property | Value |
|---|---|
| Dimensions | 256 x 256 pixels, fixed by loader |
| Layout | Row-major, row 0 first, 512 bytes per row |
| Pixel size | 16 bits, little-endian |
| Format | `A1R5G5B5` (Noesis string `b5 g5 r5 a1`) |
| Decode | `r = bits 14..10`, `g = bits 9..5`, `b = bits 4..0`, `a = bit 15` |
| Alpha | 1 bit: 0 means transparent, 1 means opaque |
| Trailing data | None |

The reader expands 5-bit channels to 8-bit with bit replication. The exact five-to-eight expansion used by the original renderer remains a Phase 3 check.

### Level texture containers

The 65 `levels\<level>\<code>\b16s.b16` files have sizes `129 + N * 131072`, where `N` is 2 to 27.

| Offset | Size | Meaning |
|---:|---:|---|
| `0` | 1 | Constant prefix byte `0x00`; meaning unknown |
| `1` | 128 | Slot table: `0xFF` is unused, otherwise a zero-based page index |
| `129` | `N * 131072` | `N` raw pages in the same 256 x 256 `A1R5G5B5` layout |

- The used slot values are exactly `0..N-1`.
- All 65 use a contiguous ascending slot run. Typical runs are in slots 29..55. Six files shift the run.
- The headers of sibling `bins.bin` files match the `b16s.b16` headers in all 65 directories.
- Parent `levels\<level>\bins.bin` files use a related 129-byte header for 65,536-byte pages, not `.b16` pages. Those files are outside the `.b16` reader.
- Container headers carry no names, dimensions, flags, checksum, or explicit count.

The container reader validates the size, prefix, slot table, page order, and bounds. Total pages across the 65 containers are 968, all unique.

## Object placement (`NWOBJ.DAT`)

`data\nwobj.dat` is not binary. It is a 34,113-byte CRLF-terminated ASCII text list. The earlier float32 and numeric map-index hypotheses are rejected.

```text
Line 1 (header): <declared_count>
Top-level record: <item_type> <id> <map> <count> <x> <y> <field6> <field7> <contents_count> <chance>
Contained record: <item_type> <id> <count> <chance>   (leading space or tab)
```

| Field | Status | Notes |
|---|---|---|
| `item_type` | Confirmed | 167 distinct names, all present as tokens in `obj.dat` |
| `id` | Partially confirmed | Object identity. 43 distinct IDs occur as exact script tokens. All 16 `Reveal` calls match `(type, id)` pairs. |
| `map` | Confirmed | Case-insensitive level name, 50 distinct names. All match a `.s` script and `maps.dat`. |
| `count` | Structure confirmed | Quantity or stack value |
| `x`, `y` | Confirmed coordinates | Unsigned decimal integers. Units unknown. |
| `field6` | Unknown | Mostly 0. Nonzero values look angle-like. |
| `field7` | Unknown | 0 or 1. All 16 `Reveal` targets have value 0. |
| `contents_count` | Confirmed | Equals the number of following indented contained records for all 35 containers |
| `chance` | Value confirmed, meaning unconfirmed | 10..100, mostly 100 |

Observed totals: 611 top-level records, 103 contained items, 35 containers, and 51 map spellings that collapse to 50 names.

The header declares 609. The file contains 611 records, but only 609 distinct exact-case `(item_type, id)` pairs because `pick dipick1` appears three times. The header may count distinct pairs or it may be stale. The parser stores the header and does not reject the file for this mismatch.

Contained records belong to the most recent top-level record. Blank lines do not end a container (`melsack` has a blank line inside its child list).

## Save files (`s_main.sav`)

`data\save\save-1\s_main.sav` is 249,467 bytes. It is an uncompressed, little-endian, marker-delimited file with fixed-size sections. No checksum was found.

Top-level sections in this save:

| Section | Count or size | Confirmed contents |
|---|---:|---|
| `HEADER` | 256-byte area, 20-byte map | Area `eriv`, world map `east.map` |
| `LASTTELE` | 16-byte payload | `ER_JETTY` teleport name with length 8 |
| `*RELEASE*` | 256-byte block | Release marker plus zero padding |
| `ISTART`..`IMID` | 199 x 192 bytes plus 65,536-byte table | 16 named records, slot 198 `comoro-letter`; table mostly `0xFF` |
| `PSTART`..`PEND` | 4 x 532 bytes plus 48-byte trailer | Records `P`, `ALLIS`, `ER_BRIG_2`, `ER_SPIDER_2` with I-slot reference arrays |
| `DSTART`..`DEND` | 182 x 224 bytes | Door name, map, state (`0=open`, `1=closed`, `2=locked`), speed, component fields |
| `CAM` | 80 bytes | Four `f32[3]` triples plus tail |
| `MISC`, `EM`, `L`, `MAC`, `MINE`, `LINTER` | fixed sizes | Fixed state blocks; `LINTER` is zero in this save |
| `SHOPS` | 20 x 4,056 bytes | Shop names, item counts at `+0xFCC`, item IDs at `+0x2C` |
| `AD` | 60 bytes | 15 little-endian `u32` values |

Confirmed fields include door state and speed, shop item lists, character reference arrays, and named records. Player position, most item numeric fields, and the `IMID` grid semantics are still open. The parser lists 224 unknown byte ranges and is read-only. Phase 4.7 owns writing saves.

## Localization data (`lang.dat`, `.uni`, `.ppu`)

### Selector (`data\lang.dat`)

`data\lang.dat` is an 11-byte ASCII selector: `english e\r\n`. It contains two fields:

```text
<language-directory> SP <one-letter-prefix> CRLF
```

The directory is `data\lang\english\` and the prefix is `e`. Other language directories use matching prefixes: `d` (Dutch), `f` (French), `g` (German), `i` (Italian), and `s` (Spanish). The parser accepts optional blank lines and CRLF or LF endings. It rejects missing or multi-letter prefixes, extra fields, and multiple non-empty selector lines. The original game's handling of multiple lines or case is unconfirmed.

### Localized text (`.uni`)

The 60 `.uni` files are plain UTF-16LE text with a BOM and CRLF line endings. They have no compression, checksum, length table, or trailing NUL. Each language has 10 files: 9 keyed text resources plus one `*_wavs_stage1.uni` file with 0 keyed entries.

Keys have the form `<prefix>_<suffix>`, where the suffix is normally 6 ASCII letters, digits, or underscores. Entries use a common syntax plus documented variants:

```text
e_una012 - "Leather Boots"
e_pan004 "Strength"
e_ad0001 - Arad Dhom Vo: "And who in Hades would you be?"
e_faf204: "The Dragon Soldiers are demanding extra corn..."
```

Values can span lines, and speaker or stage text can appear before the opening quote. Keys are case-sensitive. Localized files often contain both local-prefix entries and English `e_` fallback entries. The reader scans the UTF-16LE text and extracts keyed entries with line numbers; it tolerates the observed dash, colon, speaker, and multi-line variants. English keyed entry counts include 683 in `e_obj.uni`, 217 in `e_objact.uni`, 187 in `e_panel.uni`, 104 in `e_qltext.uni`, 1,227 in `e_Stage1.uni`, 158 in `e_cinfo.uni`, 189 in `e_credit.uni`, 32 in `e_hwdialog.uni`, and 84 in `e_tnames.uni`.

Other files in each language directory, such as `e_credit.dat`, `vssver.scc`, and `*_remap.dat`, are outside the `.uni`/`.ppu` readers.

### Binary index (`.ppu`)

The 54 `.ppu` files are binary indexes over paired `.uni` files. Pair by language prefix and resource stem, case-insensitively. All values are little-endian.

| Offset | Size | Field | Notes |
|---:|---:|---|---|
| `0x00` | 8 | Timestamp | Observed as a plausible Windows FILETIME value. Exact meaning is unconfirmed. |
| `0x08` | 4 | Entry count | Confirmed by file size in all 54 files. |
| `0x0C` | `count * 24` | Record table | Starts at `0x0C`. |

Each 24-byte record has this layout:

| Record offset | Size | Field | Notes |
|---:|---:|---|---|
| `+0x00` | 8 | Key suffix | 6 ASCII characters followed by a NUL at `+6`. The byte at `+7` varies and is ignored. |
| `+0x08` | 4 | `.uni` byte offset | In 17,252 of 17,370 records, it points to the first character inside the entry's opening quote. All 118 bad offsets are in Italian `i_obj.ppu`. |
| `+0x0C` | 8 | Reserved or unused | All-zero or varying bytes; not needed for lookup. |
| `+0x14` | 4 | Padding or uninitialized data | `0xCDCDCDCD` in all non-English records; varying values in English files. Ignored. |

Two Italian indexes miss one key present in their `.uni` file (`i_cinfo.ppu` misses `spd666`, and `i_obj.ppu` misses `deimgv`). The reader therefore treats `.ppu` offsets as untrusted hints and falls back to the `.uni` text. All 54 indexes pass structural parsing.

## Bink video (`.bik`, `.bk`)

The only original video is `data\intro.bik` (23,774,996 bytes). The reader accepts `.bk` and `.bik`.

### Bink 1 header

All multi-byte fields are little-endian. The file starts with `BIK` plus a revision byte (`b`, `f`, `g`, `h`, `i`, or `k`). `KB2*` is Bink 2 and is rejected.

The header holds file size, frame count, largest frame size, repeated frame count, width, height, frame-rate numerator and denominator, video flags, and audio track count. Per-track tables hold maximum decoded audio size, sample rate, flags, and track ID. A `u32` frame index with `frame_count + 1` entries follows. Each entry packs the keyframe bit in bit 0 and the absolute frame offset in bits 1..31. The final entry is a file-size sentinel.

### Actual `intro.bik` metadata

| Field | Value |
|---|---|
| Signature | `BIKh` (Bink 1 revision h) |
| Dimensions | 320 x 240 |
| Frame rate | 25/1 = 25.000 fps |
| Frames | 2,461 |
| Duration | 98.440 s (98,440 ms) |
| Video flags | `0x00000000` |
| Audio | 1 track, 44,100 Hz, stereo, Bink Audio RDFT, prefer 16-bit, flags `0xe000`, max decoded size 138,240 bytes, track ID 0 |
| Frame index | offset 56, 2,462 entries, first frame offset 9,904, one keyframe |
| FFmpeg cross-check | `ffprobe` 8.1.2 matches the streams and duration |

### Decoder decision

- Chosen decoder: FFmpeg Bink demuxer and decoders (`libavformat/bink.c`, `libavcodec/bink.c`, `libavcodec/binkaudio.c`), LGPL-2.1-or-later for the Bink files.
- Invocation: call the locally installed `ffmpeg` 8.1.2 as an external process behind the `VideoSource` contract. Do not commit a binary or link the local GPL-enabled build.
- Fallback: `raynorpat/libbink` (C99, LGPL-2.1-or-later), which needs a CMake build or vendoring.
- Rejected: the Rust `bink-decoder` crate (GPL-3.0 and DCT audio only; it cannot decode `intro.bik` audio).

Phase 1 parses metadata only. Playback timing, presentation, audio synchronization, and triggers belong to Phase 5.3.

## Format validation command

`opensoulbringer inspect` is the Phase 1 validation seam.

```text
opensoulbringer inspect [--data-root <DIR>] [--format <FORMAT>] [--file <PATH>]...
```

- With no `--file`, it scans the data root recursively for supported files. The data root defaults to `SOULBRINGER_GAME_DIR`. Pass the game root to include `levels\`.
- `--format` accepts `script`, `b16`, `nwobj`, `save`, `lang`, or `bink`.
- `--file` inspects one named file and can repeat. Relative paths resolve against the data root.
- Output groups files by format in a fixed order. Each section lists files, parsed count, failures, and path-free summary lines for every file. Script sections also print aggregate line and token counts.
- Exit code 0 means every selected file parsed. Exit code 1 means at least one file failed. Exit code 2 means a usage or data-root error.

The command reads files only. It does not modify the game data.

## Cross-references

- `NWOBJ.DAT` map names match script names and `maps.dat`.
- `NWOBJ.DAT` item type names match tokens in `obj.dat`.
- `NWOBJ.DAT` IDs and `s_main.sav` names cross-reference script tokens such as `Reveal`, `AwardOb`, `doors.s` state assignments, and `chars.s` model names.
- `s_main.sav` header area `eriv` matches `eriv.s`; item `comoro-letter` matches `eriv.s` line 56.
- Bink metadata is independent of the game scripts; trigger points are a Phase 5.3 concern.
- `data\BINKW32.DLL_org` matches the root `BINKW32.DLL`; `data\bink32.dll` is a different version. Phase 5.3 uses FFmpeg, not the original Bink DLL.

## Update rule

Later phases must update this document and the matching `docs/notes/*.md` file when they confirm or correct a field. A parser output change also requires updating the golden summaries in tests.
