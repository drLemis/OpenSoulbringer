# Localization formats (`lang.dat`, `.uni`, `.ppu`)

Status: Phase 1.5 reverse-engineering notes and reader contract for `src/data/lang.rs`.

The game stores localized text under `data/lang/<language>/`. The root `data/lang.dat` file selects one language directory and one filename/key prefix. The text resources are UTF-16LE plain text (`.uni`). The `.ppu` files are binary offset indexes over paired `.uni` files. This analysis used the English resources as primary evidence and the Dutch, French, German, Italian, and Spanish resources to test structural assumptions.

Paths below are relative to the game installation directory. Unless marked as unknown, each statement comes from direct file inspection or from the parser tests in `src/data/lang.rs`.

## 1. `data/lang.dat`

Observed bytes (11 bytes):

```text
65 6E 67 6C 69 73 68 20 65 0D 0A    english e\r\n
```

Observed layout:

```text
<language-directory> SP <one-letter prefix> CRLF
```

Evidence:

- The only shipped selector is `english e`.
- The directory `data/lang/english/` exists, and its keyed files use the `e_` key prefix (`e_obj.uni`, `e_stage1.uni`, and so on).
- The other language directories use the matching prefixes:

| Directory | Prefix | Example files |
|---|---|---|
| `english` | `e` | `e_obj.uni`, `e_Stage1.ppu` |
| `dutch` | `d` | `d_obj.uni`, `d_stage1.ppu` |
| `french` | `f` | `f_obj.uni`, `f_stage1.ppu` |
| `german` | `g` | `g_obj.uni`, `g_stage1.ppu` |
| `italian` | `i` | `i_obj.uni`, `i_stage1.ppu` |
| `spanish` | `s` | `s_obj.uni`, `s_stage1.ppu` |

- `Soulbringer.exe` contains the ASCII string `%s %s` at file offset 32984. The strings `lang.dat` (offsets 33005 and 33044) and `Fatal error: lang.dat not found.` (offset 33024) are adjacent in the same string area. This supports a two-field selector format, but the binary was not disassembled to confirm the exact read call.
- Localized `.uni` files contain both local-prefix entries and `e_` English fallback entries. Each `.ppu` contains only the local-prefix keys. For example, Dutch `d_obj.uni` has 696 `d_` entries and 687 `e_` entries, and `d_obj.ppu` has 696 records.

Confirmed parser behavior in `parse_lang_dat`:

- It accepts ASCII/UTF-8 text, optional blank lines, CRLF or LF, and one non-empty `language prefix` line.
- It rejects missing prefixes, prefixes that are not one ASCII letter, extra fields, and multiple non-empty selector lines.

Unknown:

- Whether the original game accepts multiple selector lines. The parser rejects them.
- Whether the game parses the prefix as a `%c` field or a `%s` field.
- Whether case matters in the selector line or in the directory name.
- How the game combines the directory and prefix to build every resource name.

## 2. File inventory

Total under `data/lang/`: 131 files in six language directories, plus `data/lang.dat`.

| Extension | Count | Files per language | Notes |
|---|---:|---|---|
| `.uni` | 60 | 10 | 9 keyed text resources plus one `*_wavs_stage1.uni` file |
| `.ppu` | 54 | 9 | One binary index for each keyed `.uni` resource |
| `.dat` | 11 | varies | One `*_credit.dat` per language, plus `*_remap.dat` for all languages except English |
| `.scc` | 6 | 1 | `vssver.scc`, binary metadata, not parsed |

The English directory has 21 files (976,429 bytes). Each other language directory has 22 files (adds `*_remap.dat`).

English files:

| File | Size (bytes) | Parsed entries | Role |
|---|---:|---:|---|
| `e_obj.uni` / `e_obj.ppu` | 154,544 / 16,404 | 683 | Object names, unidentified names, descriptions, letters, notes |
| `e_objact.uni` / `e_objact.ppu` | 29,804 / 5,220 | 217 | Object action and spell descriptions |
| `e_panel.uni` / `e_panel.ppu` | 27,748 / 4,500 | 187 | Character, trade, quest-log, message, and epilogue UI text |
| `e_qltext.uni` / `e_qltext.ppu` | 22,076 / 2,508 | 104 | Quest log titles and bodies |
| `e_stage1.uni` / `e_Stage1.ppu` | 326,738 / 29,460 | 1,227 | Stage 1 dialogue entries with speakers |
| `e_cinfo.uni` / `e_cinfo.ppu` | 8,610 / 3,804 | 158 | Character names and related labels |
| `e_credit.uni` / `e_credit.ppu` | 11,314 / 4,548 | 189 | Credit text entries |
| `e_hwdialog.uni` / `e_hwdialog.ppu` | 3,002 / 780 | 32 | Hardware selection dialog text |
| `e_tnames.uni` / `e_tnames.ppu` | 5,428 / 2,028 | 84 | Place names and map labels |
| `english_wavs_stage1.uni` | 315,852 | 0 keyed entries, 1,425 lines | WAV filename to dialogue line mapping; no `.ppu` |
| `e_credit.dat` | 1,853 | n/a | ASCII tab-delimited credit layout |
| `vssver.scc` | 208 | n/a | Binary, not parsed |

Notes:

- File name casing for `Stage1` varies by file and language. For example, English has `e_stage1.uni` with `e_Stage1.ppu`, and Dutch has `d_Stage1.uni` with `d_stage1.ppu`. Pair files by language prefix and resource stem in a case-insensitive way on Windows.
- The `.ppu` count equals the local-prefix entry count in the paired `.uni` for 52 of 54 pairs. The two exceptions are Italian `i_cinfo` and `i_obj`, listed in section 5.

## 3. `.uni` text resource format

### 3.1 Encoding and physical layout

- All 60 `.uni` files start with the UTF-16LE BOM `FF FE`.
- All 60 files have an even byte length after the BOM and contain no unpaired surrogate code units.
- All 60 files use CRLF line endings. No lone LF line endings occur.
- English `.uni` files are mostly ASCII plus a few characters such as `©`, tabs, and comment lines. Localized files contain real Unicode text in UTF-16LE, such as French accents and German umlauts.
- There is no compression, no checksum, no length prefix table, and no null terminator after entries. The files are human-editable text resources. They contain comments, headings, tabs, inconsistent spacing, and manual translator edits.

### 3.2 Keys

A keyed entry starts with a key token of the form:

```text
<prefix>_<suffix>
```

- `<prefix>` is one ASCII letter and normally equals the selector prefix (`e`, `d`, `f`, `g`, `i`, or `s`).
- In shipped keyed files, `<suffix>` is 6 ASCII letters, digits, or underscores. Suffixes are not always numeric (`una012`, `ad0012`, `una012`, `ad008a`). Upper-case suffix letters occur (`e_At0001`, `e_Hx0308`, `e_Ba9000`).
- Keys are case-sensitive.
- A localized `.uni` can contain both local-prefix keys and English `e_` fallback keys. Some files contain no `e_` fallback keys, for example Spanish `s_stage1.uni`.
- `.ppu` records store only the 6-character suffix and omit `<prefix>_`. The `.uni` entry stores the full key including the prefix.

### 3.3 Entry syntax and observed variants

The common syntax is:

```text
e_una012 - "Leather Boots"
```

The shipped files also use these variants:

| Variant | Example | Notes |
|---|---|---|
| No dash separator | `e_pan004 "Strength"` | Common in `e_panel.uni` and `e_qltext.uni` |
| Speaker before the quote | `e_ad0001 - Arad Dhom Vo: "And who in Hades would you be?"` | Speaker text before the first `"` is not part of the value |
| Colon directly after the key | `e_faf204: "The Dragon Soldiers are demanding extra corn..."` | 80 such lines across all Stage1 files |
| Double spaces or missing space around `-` | `e_ag0006 - Alphonse Getts Vo:  "Looking..."`, `e_ad008a- Arad Dhom Vo: "Bane left..."` | Whitespace is not significant |
| Key and quote on separate lines | `e_eplog0 - Epilogue Heading` then `"Epilogue"` | The quoted value starts on a following line |
| Speaker or stage line before the quote | `e_ad0001 - Arad Dhom Vo:` then `"And who..."` | Very common in Dutch, German, Italian, and Spanish Stage1 files |
| Two-line key plus speaker plus quote | `e_el007a` then ` Elric` then `"I have been looking..."` | French Stage1 files mix these forms |
| Multiple entries on one line | `e_opt021 "Save" f_opt021 "Sauvegarde"` | 8 lines across all `.uni` files contain two keyed entries |
| Next key header after a closing quote | `"...English text..." d_ad0014 - Arad Dhom Vo:` then `"Dutch text"` | Occurs on 10 lines, mostly in Dutch Stage1 |
| Multi-line quoted value | `e_det001 - "Day four.  ` then lines ending at `Credo."` | `e_obj.uni` letters and notes span lines; CRLF inside quotes is part of the value |
| Comment line | `// STAGE 1` | Counted in `comment_lines` |
| Inline comment after quote or tab | `e_pan011 "Mana Points"\t\t// Mana = ...` | Ignored after the closing quote |
| Heading or translator prose | `THE CHARACTER PANEL`, `(Player statistic labels.)`, `Title for the hardware selection program` | Counted in `unkeyed_lines` |

Other parser rules confirmed against all 60 files:

- The first `"` after a key opens the value. The next `"` closes the value. No backslash escape sequences (`\"`) occur in the shipped data.
- If a line ends while a value is open, the CRLF and all following lines become part of the value until the closing `"`.
- If a keyed line has no opening quote, the parser waits through optional unquoted speaker or header lines until the next quoted value. If another key or comment starts first, the waiting keyed line becomes an unkeyed note. No shipped file triggers that fallback for a real entry.
- Quoted text outside an entry, such as an example inside a heading, is ignored as unkeyed text.
- `text_offset` is the byte offset of the first character inside the opening quote: `2 + 2 * (UTF-16 code units before that character)`. For an entry split across lines, `text_offset` points to the quote on the later line, while `UniEntry::line` is the 1-based line of the key header.

Example parsed entries from English `e_obj.uni` (`text_offset` in parentheses):

| Key | Value |
|---|---|
| `e_una012` | `Leather Boots` |
| `e_ude999` | `*` |
| `e_dei001` | `Boots made from soft leather.` |

Example parsed entries from Dutch `d_panel.uni`: `d_pan004` = `Kracht`, and from Dutch `d_obj.uni`: `d_una012` = `Leren Laarzen`.

English file parse counts (from the current reader):

| File | Lines | Entries | Comment lines | Unkeyed lines |
|---|---:|---:|---:|---:|
| `e_obj.uni` | 1,422 | 683 | 0 | 0 |
| `e_objact.uni` | 436 | 217 | 0 | 0 |
| `e_panel.uni` | 411 | 187 | 8 | 74 |
| `e_qltext.uni` | 174 | 104 | 3 | 0 |
| `e_stage1.uni` | 2,441 | 1,227 | 0 | 0 |
| `e_cinfo.uni` | 316 | 158 | 0 | 0 |
| `e_credit.uni` | 245 | 189 | 0 | 0 |
| `e_hwdialog.uni` | 53 | 32 | 0 | 7 |
| `e_tnames.uni` | 169 | 84 | 0 | 0 |
| `english_wavs_stage1.uni` | 2,850 | 0 | 0 | 1,425 |

### 3.4 `*_wavs_stage1.uni`

This file uses the same UTF-16LE BOM and CRLF encoding, but its lines map WAV filenames to text and have no keyed entry syntax:

```text
(ad0001a.wav) "And who in Hades would you be?"
```

There are 1,425 such lines in the English file. The current reader reports `entries: 0` and `unkeyed_lines: 1425` for this file. There is no paired `.ppu`.

## 4. `.ppu` binary index format

All 54 `.ppu` files are little-endian binary files with the exact size `12 + 24 * count`. There is no string table, no compression, and no checksum field.

### 4.1 Header (12 bytes)

| Offset | Size | Type | Meaning | Confidence |
|---:|---:|---|---|---|
| `0x00` | 8 | `u64` LE | Timestamp value | Observed. It decodes as a plausible Windows FILETIME date. Exact meaning is not confirmed. |
| `0x08` | 4 | `u32` LE | Entry count | Confirmed by matching file size in all 54 files. |

Timestamp examples decoded as Windows FILETIME:

| File | Raw value | Decoded local time |
|---|---|---:|
| `e_obj.ppu` | `0x01DD8DEE1BBD00C0` | 2026-12-17 09:16:09 |
| `e_tnames.ppu` | `0x01DD8DEE1BAF97B6` | 2026-12-17 09:16:09 |
| `d_obj.ppu` | `0x01BFA86D8CFDAD00` | 2000-04-17 17:05:06 |
| `f_obj.ppu` | `0x01BFA86D92F38E00` | 2000-04-17 17:05:16 |
| `g_obj.ppu` | `0x01BFA86D9EDF5000` | 2000-04-17 17:05:36 |
| `i_obj.ppu` | `0x01BFA86DA141AA00` | 2000-04-17 17:05:40 |
| `s_obj.ppu` | `0x01BFA86DA4D53100` | 2000-04-17 17:05:46 |

The timestamps vary by file and language. They are not checksums. They may be generation times or source file times. That semantic is unknown.

### 4.2 Record table (`count * 24` bytes, starts at `0x0C`)

| Offset | Size | Type | Meaning | Evidence |
|---:|---:|---|---|---|
| `+0x00` | 8 | ASCII key | 6-character key suffix, NUL at `+6`, byte at `+7` varies | All records have a NUL at `+6`. Non-English files use `0xCD` at `+7`. English files contain varying values at `+7`. The parser stops at the first NUL and ignores the rest of the field. |
| `+0x08` | 4 | `u32` LE | Byte offset into the paired `.uni` | In 17,252 of 17,370 records, the offset points to the first character inside the entry's opening quote. The 118 failures are all in `i_obj.ppu`. |
| `+0x0C` | 8 | bytes | All zero in all 54 files | Purpose unknown. Possibly reserved fields. |
| `+0x14` | 4 | bytes | Uninitialized/padding bytes? | All 50 non-English files contain `0xCDCDCDCD` in every record. English files contain varying values. `0xCD` is the MSVC debug uninitialized-fill byte, so this field is not reliable data. Its meaning is unknown and the parser ignores it. |

Example (`e_tnames.ppu`, record 0):

```text
header:  B6 97 AF 1B EE 8D DD 01  54 00 00 00
record0: 74 6C 30 30 30 30 00 10  1A 00 00 00  00 00 00 00  00 00 00 00  0A 00 00 00
         "tl0000"  NUL pad       offset=0x1A   reserved...              unused
```

`tl0000` maps to `e_tl0000` in `e_tnames.uni`. Offset `0x1A` (26) points to the `T` of `Tomb of Alvaris` after the opening quote.

Index properties:

- Keys are sorted in ascending byte order and unique in all 54 `.ppu` files.
- All 54 files pass structural parsing: exact size, NUL-terminated printable ASCII keys, 24-byte records.
- The header and record fields above are the complete file content. There is no text storage in a `.ppu`.

## 5. Index mismatches and anomalies

Cross-checks between `.ppu` and `.uni` found these real anomalies:

| Resource | Observation |
|---|---|
| Italian `i_cinfo.uni` / `i_cinfo.ppu` | `i_cinfo.uni` has 158 `i_` entries, including `i_spd666 "Ragno testa di morto"` on line 315. `i_cinfo.ppu` has 157 records and has no `spd666` key. |
| Italian `i_obj.uni` / `i_obj.ppu` | `i_obj.uni` has 696 `i_` entries, including `i_deimgv` on line 1,579. `i_obj.ppu` has 695 records and has no `deimgv` key. |
| Italian `i_obj.ppu` offsets | 118 records fail the opening-quote check. 117 records point 40 bytes after the actual start of their text. Record 273 (`dei123`, offset 122052) points into the entry for `det016` near `Contratto dell'Assassino` instead of its own text. |
| Everything else | Local-prefix entry counts match `.ppu` counts. All `.ppu` key sets match local-prefix keys except the two Italian cases above. |

These anomalies may come from stale indexes or manual changes after index generation. The cause is unknown. The reader therefore treats `.ppu` offsets as untrusted hints. Callers that resolve offsets must check bounds and verify the quote context in the paired `.uni`.

Localized `.uni` files often contain more total entries than the `.ppu` count because they keep English `e_` fallback entries. For example, Dutch `d_obj.uni` has 1,383 parsed entries (`d=696`, `e=687`) and `d_obj.ppu` has 696 records.

## 6. Other files under `data/lang/`

### 6.1 `*_credit.dat`

- ASCII text with CRLF line endings. Observed sizes are 1,843 to 1,919 bytes.
- English `e_credit.dat` has 175 lines. Rows use tab-separated columns.
- Observed row forms:

```text
team00	*
*		*
prd001	prd002
```

- A `*` token is a placeholder or spacer. Three-column rows contain blank spacers (`*\t\t*`). Two-column rows either name one credit entry that spans the width (`team00\t*`) or pair two entries (`prd001\tprd002`).
- English `e_credit.dat` has 186 non-`*` tokens. All 186 tokens exist as `e_<token>` keys in `e_credit.uni`. This file is a layout for the credit roll, not a text resource.
- The other languages use the same row structure. Parity with each `*_credit.uni` was not checked in detail.

### 6.2 `*_remap.dat`

- Present in Dutch, French, German, Italian, and Spanish directories. English has no remap file.
- Plain ASCII text with CRLF line endings. Each line contains two hexadecimal byte values separated by one space.
- Observed contents:

```text
dutch:   0x2E 0x19 / 0x32 0x2E / 0x24 0x20
french:  0x34 0x35 / 0x2E 0x19 / 0x32 0x2E / 0x0C 0x4A / 0x0D 0x4E
german:  0x24 0x1E / 0x0C 0x4A / 0x0D 0x4E
italian: 0x24 0x22 / 0x0C 0x4A / 0x0D 0x4E / 0x2E 0x19 / 0x32 0x2E
spanish: 0x0C 0x4A / 0x0D 0x4E / 0x2E 0x19 / 0x32 0x2E / 0x24 0x20
```

The meaning is unknown. The pairs do not have an explained relationship to the `.uni` encodings in these notes. This reader does not parse or use remap files, and the CLI `format_kind` does not route them to the language inspector.

### 6.3 `vssver.scc`

Binary file of 208 bytes in English and 224 bytes in other languages. It starts with `34 12 01 00`. It looks like version-control metadata (possibly Visual SourceSafe), but this is unconfirmed. The language reader does not parse it.

## 7. Reader implementation (`src/data/lang.rs`)

The module exports:

- `inspect_file(path) -> DataResult<FileSummary>` for `lang.dat`, `.uni`, and `.ppu`.
- `parse_lang_dat`, `parse_uni`, `parse_ppu` for byte slices.
- `load_lang_dat`, `load_uni`, `load_ppu` for file paths.
- Public structs `LangSelector`, `UniFile`, `UniEntry`, `PpuIndex`, and `PpuEntry`.
- Lookup helpers `UniFile::lookup`, `UniFile::lookup_suffix`, `UniFile::entry_at_offset`, and `PpuIndex::offset_of`.
- Summary builders `lang_selector_summary_lines`, `uni_summary_lines`, and `ppu_summary_lines`.

Summary format (one line per item, no file path):

- `lang.dat`: format, encoding, selector count, language name, key prefix.
- `.uni`: format, encoding, line count, entry count, prefix counts, comment lines, unkeyed lines, and up to three key/value samples.
- `.ppu`: format, encoding, raw FILETIME value, entry count, record size, sorted flag, duplicate key count, maximum offset, and up to three key/offset samples.

Validation and malformed-input handling:

- `lang.dat`: rejects empty input, non-UTF-8 input, missing prefix, non-letter or multi-letter prefix, extra fields, and multiple selector lines.
- `.uni`: rejects missing BOM, odd byte count, invalid UTF-16 surrogate data, and an unterminated quoted value. Reports unkeyed lines and comments without failing on headings or translator notes.
- `.ppu`: rejects truncated headers, size/count mismatches, keys without NUL terminators, empty keys, and non-printable key bytes. Accepts nonzero padding bytes at key `+7` and at `+20..+24`.

Validation run:

- `cargo test data::lang` passes 13 synthetic and malformed-input tests.
- `opensoulbringer inspect --data-root <game>/data --format lang` parses 115 of 115 files (1 `lang.dat`, 60 `.uni`, 54 `.ppu`) with 0 failures.

## 8. Open questions

- Does the game accept more than one line in `lang.dat`? The shipped file has one line.
- Does the game use the selector prefix as a literal key prefix, as a file prefix, or both? File names and `.uni` keys support both uses.
- What does the `.ppu` header timestamp mean? Values differ by language and file and are not checksums.
- What are the 8 zero bytes at record `+0x0C`? Are they reserved fields or unused pointers?
- Why do all non-English `.ppu` files contain `0xCDCDCDCD` at record `+0x14`, while English files contain other values? The current reader ignores this field.
- Does the engine read `.uni` directly at runtime, seek into it with `.ppu` offsets, or use both paths? The engine binary contains `hwdialog.uni`, but the read logic was not disassembled.
- How does the engine display CRLF inside multi-line `.uni` values? The reader preserves the stored line breaks.
- Why do `i_cinfo.ppu` and `i_obj.ppu` miss one key each, and why does `i_obj.ppu` contain 118 bad offsets? These files may be stale or hand-edited.
- What does `*_remap.dat` change? Is it a character, glyph, keyboard, or font map?
- Is `vssver.scc` version-control metadata that the game ignores?
- The findings cover the English resources in detail and check all five other languages for structure and counts. Per-key translation semantics were not reviewed.
