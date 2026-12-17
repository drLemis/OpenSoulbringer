# `NWOBJ.DAT` — object placement list

Status: Phase 1.3 finding. Parser: `src/data/nwobj.rs`.

Source file: `E:\SteamLibrary\steamapps\common\Soulbringer\data\nwobj.dat`
(34,113 bytes). No original files were modified and the original game was not
launched for this analysis.

## Verdict on the Phase 0 hypotheses

| Hypothesis | Verdict | Evidence |
|---|---|---|
| Object IDs cross-reference script entity names | Partially confirmed, narrower than stated | IDs are item/world-object IDs, not character entity names. 43 of 710 distinct IDs (top-level and contained rows) occur as exact tokens in script files. All 16 `Reveal` calls name a `(type, id)` pair present in the list, for example `Reveal mscroll_banish libhide1` (`newhex.s:325`) matches line 46. Scripts also use object IDs with `DeleteObjectsInWorldWithID`, `DeleteObjectsInBackpackWithID`, `POS-P-<id>`, and `AwardOb`. Most IDs (667) do not occur in any script. |
| Float32 coordinate triples | Rejected | The file is CRLF-terminated ASCII text, not binary. Positions are two decimal integer fields (`x`, `y`) with no third coordinate. Observed ranges: `x` 694..64105, `y` 729..63636. |
| Map indices | Rejected as numeric indices | The map field is a case-insensitive level-name string. All 50 distinct case-insensitive names have a matching `data\script\<name>.s` file and an entry in `maps.dat`. Examples: `tpalace`, `jake`, `diamond`, `newhex`. |

## Physical format and encoding

- Pure 7-bit ASCII. No BOM, no NUL, no bytes above `0x7F`, no control bytes
  other than tab, CR, and LF.
- CRLF line endings only: 717 `CRLF` terminators (all logical lines end with
  `CRLF`, including the final line). No bare CR and no bare LF.
- 717 logical lines: 1 header line, 611 top-level object lines, 103 contained
  item lines, and 2 blank lines (lines 446 and 512).
- Line 512 is blank inside the contained-item list of `melsack` (parent line
  503). Blank lines do not end a container.
- Indentation marks contained items. The file mixes two forms:
  - 20 contained lines start with a tab.
  - 83 contained lines start with spaces.
  - Top-level object lines never start with whitespace.
- Maximum line length is 69 bytes. Fields are separated by spaces and tabs.

## Record layout

```text
Line 1 (header):
  <declared_count>

Top-level object line (no leading whitespace):
  <item_type> <id> <map> <count> <x> <y> <field6> <field7> <contents_count> <chance>

Contained item line (leading space or tab, belongs to most recent top-level object):
  <item_type> <id> <count> <chance>
```

All numeric fields are unsigned decimal integers.

### Field table

| Position | Name | Confirmed? | Content and observed values |
|---:|---|---|---|
| 1 | `item_type` | Confirmed as object/item type name | 167 distinct names across all rows (150 on top-level rows). All 167 occur as whitespace-delimited tokens in `obj.dat` (311 lines). Examples: `gold`, `sack`, `gem`, `mscroll_banish`, `anvilhorath`. |
| 2 | `id` | Identifier, confirmed in part | Used as object identity. 43 distinct IDs are referenced as exact tokens by scripts. Duplicate `(type, id)` pairs exist (`pick dipick1` on lines 80–82). |
| 3 | `map` | Confirmed | Level/map name. 51 exact-case spellings, 50 case-insensitive names: `extras` (20 objects) and `EXTRAS` (3 objects) are the same name in a case-insensitive lookup. All 50 names occur in `maps.dat` and each has a matching `.s` file. `maps.dat` has 58 entries; the 8 entries absent from `NWOBJ.DAT` are `faith1`, `misc1`, `msewer`, `manorext`, `shadow1`, `shdock`, `lilith`, and `wsoul`. |
| 4 | `count` | Structure confirmed, meaning likely | Top-level quantity/stack value, range 1..75 (25 distinct values, 526 records have value 1). |
| 5 | `x` | Coordinate-like, units unknown | Nonnegative integer, range 694..64105 (582 distinct values). |
| 6 | `y` | Coordinate-like, units unknown | Nonnegative integer, range 729..63636 (585 distinct values). |
| 7 | `field6` | Unknown | 0 in 598 records. Nonzero values: 150 (2), 155 (2), 200 (2), and single records with 160, 182, 210, 220, 300, 350, 360. These look like degree-like angles, but the game's use is not verified. |
| 8 | `field7` | Unknown | Binary flag, only 0 or 1. 0 appears in 104 top-level records, 1 in 507. All 16 script `Reveal` targets have value 0, which suggests an initially hidden or inactive state, but many non-revealed objects also have 0 and several script-referenced IDs have 1. |
| 9 | `contents_count` | Confirmed | Number of following indented contained-item lines. For all 35 objects with a nonzero value, this equals the actual child count exactly. Values: 0 (576 objects), 1 (1), 2 (12), 3 (18), 4 (2), 5 (1), 11 (1). Total contained rows: 103. |
| 10 | `chance` | Value confirmed, meaning unconfirmed | Range 10..100 (11 distinct values). 559 of 611 top-level records use 100. Likely a percentage or spawn chance, but not verified against the executable. |
| child 1 | `item_type` | Confirmed with `obj.dat` token match | Contained item type name. |
| child 2 | `id` | Identifier | Contained item ID. Some IDs are referenced by scripts (for example `corpses_book`, `manipulations_book`, `breaths_rune`, `storms_book`). |
| child 3 | `count` | Structure confirmed, meaning likely | Contained item quantity, range 1..112 (gold stacks are the largest values). |
| child 4 | `chance` | Value confirmed, meaning unconfirmed | Range 10..100. Observed values: 100 (95 rows), 90 (5), 10 (2), 80 (1). |

### Header count discrepancy

The header value is `609`. The file contains 611 top-level records. Two facts
are exact:

- 611 top-level records exist.
- 609 distinct exact-case `(item_type, id)` pairs exist among those 611
  records, because `pick dipick1` appears three times on lines 80–82 (two
  extra placements of the same `(type, id)` pair).

The header may count distinct `(type, id)` pairs, or it may be a stale count
from before the two extra `pick dipick1` lines were added. These two
explanations cannot be separated from the file alone. The parser stores the
header value and does not reject this mismatch.

## Map grouping in file order

Top-level records are grouped by map in this first-appearance order:

`tpalace`, `extras`, `altomb4`, `guild`, `talen`, `newhex`, `shadow`,
`diamond`, `stemptop`, `jake`, `market`, `southsq`, `faith`, `eriv`, `rainbow`,
`dune`, `well`, `shadpass`, `newshad`, `efens`, `monex`, `constep`, `barrowin`,
`barrowex`, `revcamp`, `ravint1`, `ravcar`, `rockpass`, `obelisk`, `emoors`,
`voc1`, `nforest`, `market1`, `thard`, `emerald`, `manorint`, `blands`,
`blood`, `stemple`, `tert1`, `ash`, `moon`, `tortoise`, `dhex1`, `dhex2`,
`gthor`, `hadesrim`, `mires2`, `mine`, `wsoul1`.

Whether this order controls world load order is not confirmed.

## Sample decoded records and cross-references

Line numbers are 1-based physical lines in `nwobj.dat`.

```text
2: gem tiger1 tpalace 2 14069 29191 0 0 0 100
```

- `tpalace` has `tpalace.s`; `maps.dat` has `TP tpalace tpal.map TP_TD`.
- `gem` occurs in `obj.dat`.

```text
3: sack crate1 tpalace 1 17881 21524 200 0 3 100
4:     ptn_booze tpal9 1 100
5:     ptn_heal_f tpal10 1 100
6:     ptn_mana_f tpal11 1 100
```

- `contents_count = 3` matches the three indented lines.
- `field6 = 200` is one of the 13 nonzero `field6` values.

```text
46: mscroll_banish libhide1 newhex 2 12526 18629 0 0 0 100
```

- `newhex.s:325`: `Reveal mscroll_banish	libhide1`.
- `field7 = 0` for all 16 `Reveal` targets.

```text
80: pick dipick1 diamond 1 21366 30568 0 1 0 70
81: pick dipick1 diamond 1 21361 30830 0 1 0 60
82: pick dipick1 diamond 1 2747 30420 0 1 0 50
```

- Same `(item_type, id)` with three different positions and chance values.
- Explains the 611-record versus 609 distinct-pair count.

```text
503: sack4 melsack EXTRAS 1 8113 27804 0 0 11 100
504:     s_arrow melas 3 100
...
511:     ar_chn_hd_fay melhod 1 90
512: (blank line)
513:   ar_chn_bd_fay melchn 1 90
...
515:     manipulations_book manipulations_book 1 100
```

- Shows uppercase `EXTRAS`, mixed 3-space and 4-space indentation, and a blank
  line inside an 11-item container.
- `manipulations_book` also occurs in scripts, for example `demo.s:1425`.

```text
543: anvilhorath anvilhorath barrowin 1 36325 14022 0 1 0 100
```

- `barrowin.s:266` tests `POS-P-anvilhorath`.
- Related file `swobj.dat` (58 bytes) contains one text row:
  `anvilhorath anvilofhorath 36320 14017 0 1 BarrowIn NH AP`.
  That row has nearby coordinates (36320/14017 versus 36325/14022), the same
  type name, and a map name with different case. It corroborates the
  coordinate fields and the level-name field, but it uses a different layout.

## Parser behavior and public API

`src/data/nwobj.rs` exports:

- `inspect_file(path: &Path) -> DataResult<FileSummary>` — required Phase 1
  summary contract. Lines contain no path.
- `parse_file(path: &Path) -> DataResult<NwObjFile>` — parse one file from disk.
- `parse_bytes(path: &Path, bytes: &[u8]) -> DataResult<NwObjFile>` — parse
  bytes and attach `path` only to errors.
- `NwObjFile`, `WorldObject`, `ContainerItem` — public records for Phase 4
  world loading.
- `NwObjFile::record_count`, `contained_item_count`,
  `object_counts_by_map`, and `objects_on_map` — map and count helpers.
  `objects_on_map` matches names case-insensitively.

Strict checks:

- Rejects non-ASCII bytes and control bytes other than tab, CR, and LF.
- Rejects stray CR characters.
- Requires a one-integer header.
- Requires exactly 10 fields per top-level object and 4 fields per contained
  item.
- Rejects non-decimal or overflowing integers with a line number.
- Rejects a contained item with no preceding top-level object.
- Rejects a mismatch between `contents_count` and the actual contained-item
  count, including truncation at end of file.
- Blank lines are skipped without clearing the active container parent.

Summary output reports header count, top-level record count, contained-item
count, distinct `(item_type, id)` pair count, map-spelling counts, per-map
object and contained-item counts, and sample decoded records from the first
three objects.

## Open questions

1. **Header meaning:** Is `609` a count of unique `(type, id)` pairs, or a
   stale record count? The value cannot distinguish these cases.
2. **`field6`:** What does the 0..360 value mean? A facing angle in degrees
   is plausible, but no script or map data confirms it.
3. **`field7`:** What does the 0/1 flag change? It correlates with all
   `Reveal` targets having 0, but it is not limited to hidden objects.
4. **Coordinate units:** `x` and `y` are 2D integers. The scale, origin, and
   conversion to world units or map tiles are unknown. No height or `z` value
   exists in this file.
5. **Chance field:** Is the 10..100 value a spawn probability, a percentage,
   or another weight? Its effect on container contents is also unconfirmed.
6. **Case variants:** `extras` and `EXTRAS` appear in this file. The engine
   likely resolves map names case-insensitively, but this is not verified
   against the executable.
7. **Duplicate IDs:** Are duplicate placements such as `pick dipick1` valid
   for any object, or only for this entry?
8. **Record order:** Is map grouping order significant for loading, or is it
   only editor organization?

## Confidence summary

- Text format, CRLF encoding, header and record grammar, and child-count
  equality: high confidence. The strict parser accepts all 715 data records
  and rejects synthetic malformed and truncated inputs.
- `item_type` cross-reference to `obj.dat`: high confidence (167/167 names
  match tokens in `obj.dat`).
- Map names as level identifiers: high confidence (50/50 case-insensitive
  names match both `.s` files and `maps.dat`).
- Script cross-reference for object IDs: high confidence for the 43 matched IDs
  and the 16 `Reveal` pairs. It is partial coverage, not a mapping for every
  record.
- Meaning of `count`, `chance`, coordinates, and the two unknown flags: low to
  medium confidence; the parser uses neutral field names and preserves raw
  values.
