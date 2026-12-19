# Dialogue System Notes (Phase 4.6)

Status: reverse-engineering survey of the shipped executable and data.
Sources: `SoulbringeVCnoeax.exe` (3,293,184 bytes, image base `0x400000`),
`data/script/*.s` (69 files), `docs/SCRIPT_LANG.md`,
`ghidra/notes/vm-dispatch.md`, `ghidra/notes/dispatch-map.tsv`,
`ghidra/notes/vm-runtime.md`, `docs/notes/lang.md`, `docs/notes/save.md`,
`docs/RENDERER_API.md`, `data/lang/**`, `data/wavs/vo/**`, `data/ports/**`,
and `data/save/save-1/s_script.sav`.

Method: Ghidra 12.2 headless against the existing analyzed temp project
(`vm-ghidra/sbvm`, program `SoulbringeVCnoeax.exe`), using the added helper
`ghidra/scripts/dialogue_Query.java`. No game file was modified and the
original game was not launched.

Labels: **Verified** = read directly from code/data; **Likely** = strong
inference from code shape or corpus; **Hypothesis/Open** = not proven.

---

## 1. Summary

- Dialogue is not a separate engine subsystem with start/end commands. It is
  ordinary script code (`VIG`/`SETUP` blocks) that calls blocking text/choice
  commands. There are **no** `StartDialog`, `EndDialog`, `Reply`, or `Talk`
  commands in the corpus or in the dispatch map. A conversation is entered by
  a VIG triggered from a posted message (`MSG-i<CHAR>`), then runs `Say` /
  `QuickSay` / `UnimportantSay`, optional choice loop, and effects inline.
- The script VM executes dialogue commands synchronously. `Say` and `GetChoice`
  block inside their handlers and pump the game loop via `FUN_005edbd4`.
  `QuickSay` starts a line without waiting; `UnimportantSay` is dropped when
  another line is already active; `UUSay` waits for the current line to end.
- Choice selection is a small fixed global state machine: choice result
  `0x0213f3d4` ("Choice"), choice count `0x0213f448`, 16 preallocated choice
  text objects at `0x0213f3f0`, declared indices byte array `0x0213f430`,
  selected row/result `0x02140478`, menu-active byte `0x0213f444`.
  `ResetChoice` sets `Choice=-1`; `SetChoiceToExit` sets `Choice=0`;
  `GetChoice` writes the selected declared index into `Choice`.
- `MENUEXIT` is not a stored flag: predicate `0x6756c0` returns true iff
  `[0x0213f3d4] == 0`. Thus `WHILE !MenuExit` loops while `Choice != 0`.
- Dialogue text is resolved by 6-character suffix key through the language
  dictionary loaded from `Stage1.uni` (and its `.ppu` cache). The quoted UTF-16
  value is extracted; `.uni` speaker labels before the quote are discarded by
  the runtime loader. Portraits are derived from an explicit portrait filename
  argument or from the first two characters of the line ID matched against the
  profile list; voice is played from `data/wavs/vo/<language>/` as
  `<lineid><part-letter>.wav` (`a`, then `b`, `c` for multi-part lines).
- Persistent dialogue progress lives in normal script flags/variables
  (`co_*`, `ce_*`, `gt_*`, `mj_*`, `f_*`, ...) in `s_script.sav`
  `FLAGS_START`. Active line text, speaking flag, choice list, and selection
  state are transient and are not saved.

---

## 2. Corpus and command set (verified)

Commands found in the corpus that touch dialogue:

| Command | Uses | Args / observed syntax | Handler VA(s) | Behavior |
|---|---:|---|---|---|
| `Say` | 1,072 | `<line-id> [portrait.bin]` | `0x5eda10` (1 arg, count 2), `0x5ed998` (2 args, count 3) | `0x5444ac(lineid, portrait_or_0, important=1)` then waits while `[0x0213f46c]` is nonzero; loops `FUN_005edbd4()`, checks `0x355910c` skip and abort bit (`0x689ba0`). |
| `QuickSay` | 198 | `<line-id> [portrait.bin]` | `0x5ed96d` (1 arg), `0x5ed941` (2 args) | Starts the line with important=1, returns immediately (no wait loop). |
| `UnimportantSay` | 5 | `<line-id> [portrait.bin]` | `0x5ed919` (1 arg), `0x5ed8f0` (2 args) | Starts line with important=0; `0x5444ac` returns without effect if already speaking; handler does not wait. |
| `UUSay` | 119 | no args | `0x5ed893` | If speaking flag is set, waits until it clears, pumping `0x5edbd4` and honoring skip/abort. If not speaking, returns immediately. |
| `ResetChoice` | 63 | no args | `0x5ec440` | `choice_result = -1`. |
| `SetChoiceToExit` | 17 | no args | `0x5ec420` | `choice_result = 0` (makes `MenuExit` true). |
| `ClearChoices` | 65 | no args | `0x5ec460` | `choice_count = 0`. |
| `AddChoice` | 395 | `<index> <text-id>` | `0x5ec480` | Parses index with `0x6a8e46`, calls `0x4d88b8`: localizes text into next choice text object, stores index byte, increments count. No explicit bounds check observed; 16 slots preallocated. |
| `GetChoice` | 65 | `<char-id> [portrait.bin]` | `0x5ec689` (1 arg), `0x5ec4af` (2 args) | Sets portrait slot, enables choice menu (`0x0213f444=1`), pumps `0x5edbd4` until selection or skip/abort, writes result to `0x0213f3d4`. Unknown char-id logs warning and writes 0. |
| `CachePortrait` | 144 | `<file.bin>` | `0x5c276b` (G6, count 2) | Calls portrait slot cache helper `0x54a5f4(words[1])`. |
| `ChangeProfilePortrait` | 5 | `<char-id> <file.bin>` | `0x5eb01e` | Calls `0x5f3ae4(profileList, charid, portrait)` to replace a profile's portrait filename. |
| `ChangeProfileToIdentified` | 75 | `<profile-id>` | `0x5eaf88` | `0x5f3a44(profileList, id, 1)`. |
| `ChangeProfileToNotDestiny` | 10 | `<profile-id>` | `0x5eafba` | `0x5f3a94(profileList, id, 0)`. |
| `PostMsg` | 144 | `<topic-id>` | `0x5ec350` | Appends `words[1]` into message queue entry `0x0213f474 + count*0x100`, increments `0x02140474`; no visible queue bound check (fixed 16 slots). |
| `ClearMessageQueue` | not in corpus | no args | `0x5ec2f0` | Clears message buffer via object at `0x035565cc`. |
| `Wait` | many | `<n>` | `0x5ec389` | Blocking time wait (deadline uses `0x3697690` multiplier and clock `0x00709bf0`), pumps `0x5edbd4`; used between timed dialogue lines. |
| `Widescreen` | many | `TRUE`/`FALSE` | `0x5ec271` | Sets global byte `0x0357dba4` to 1/0 and calls `0x4dc540` (widescreen/cinematic layout toggle). Scripts enable before conversation and restore after. |
| `PlayerControl` | small | `on`/`off` | `0x5ec085` | Sets player-control flag `0x006b84e8` to 1/0. |
| `FreezeC` / `UnFreezeC` | 186 / 185 | `<char-id>` | `0x5ed710` / `0x5ed6ea` | Call `0x5f7ad8(char, 1/0)` to freeze/unfreeze an actor during staged dialogue. |
| `UUComplete` | 504 | `<char-id> [timeout]` | `0x5ed0d7` (1 arg), `0x5ecee0` (2 args) | Blocking completion poll for a character's current control action (used after `Say`/before continuing script); timeout argument scales a wait deadline. |
| `UUCameraComplete` | 58 | no args | `0x5c10dd` (G6) | Waits for camera interpolation completion, pumping the game loop. |
| `Message` | 120 | `"text" [duration]` | `0x5e9d03` / `0x5e9ca6` (G2) | On-screen message, separate from dialogue lines. |

There is no `Reply`, `StartDialog`, `EndDialog`, `Talk`, or speaker-name command.

### 2.1 Canonical conversation pattern (verified in `ash.s:33-196`)

1. A VIG with condition `MSG-i<CHAR>` (for example `VIG TalkToAsh MSG-iASH`)
   fires when the interaction message is present.
2. Setup: camera commands (`freecam`, `camcut`, `campan`,
   `setcammoveconstant`), `UnDrawSwordRemember`, `Widescreen TRUE`,
   `Engage P <char>`, `LookAtTurn...`, `ChangeProfileToIdentified ...`.
3. Dialogue lines: `Say <line-id> [portrait.bin]` mixed with `Capture` /
   `PlaySFXPosid` / `Add` / `Set` / `AwardOb` effects. Multi-line sequences use
   successive `Say` calls, `QuickSay` for a line that overlaps timed script
   waits, and `UUSay` to wait for pending speech before continuing.
4. Choice loop (63-65 blocks in corpus):
   `ResetChoice` → `WHILE !MenuExit` → `ClearChoices` → conditional
   `AddChoice <index> <tx-id>` calls → `AddChoice 0 tx0003` (exit) →
   `GetChoice <char-id> [portrait.bin]` → `SWITCH Choice` with `CASE n`
   → optional `SetChoiceToExit` → `ENDSWITCH` → `ENDWHILE`.
   Some scripts use `IF !MENUEXIT` after `GetChoice` instead of `SWITCH`.
5. Teardown: `Widescreen FALSE`, camera restore, `PlayerControl on` if used.
   `AddChoice 0` + selecting it yields `Choice=0` so `!MenuExit` becomes false
   and the loop ends after `CASE 0` runs; `SetChoiceToExit` lets another branch
   end the loop explicitly.

Conditions/effects gating branches are ordinary script `IF` conditions on
`CFlags` (`co_*` topic flags, `ce_*` seen-conversation flags, `gt_*` state,
item/POS predicates, etc.) and ordinary effect commands inside `CASE` blocks.
Dialogue adds no separate condition/effect DSL.

### 2.2 Entry trigger in the engine (partly verified)

- Scripts reference `MSG-iASH`, `MSG-iBANE`, `MSG-iALLIS`, ... but never post
  those exact strings with `PostMsg`; therefore the engine's object/NPC
  interaction path posts the talk message. `0x0048e6a4` is the message-queue
  append helper used by the object-command dispatcher (`0x58a820`/`0x544d28`)
  when an interaction command runs (e.g. code path at `0x58a911` reads the
  current character name from `[0x0365ad2c + index*4]` and calls `0x48e6a4`).
- `MSG-` predicate handler `0x5f0e90` strips the literal `MSG-` prefix and
  compares each queued message case-insensitively against both `arg` and
  `arg+1` (`0x5f0f5e` and `0x5f0f75`). Thus `MSG-iASH` matches a queued message
  equal to `iASH` **or** `ASH`. Exact string queued by the interaction path for
  talk is an open point (likely the character name or `i<name>`).
- Predicate `MSG-` reads queue at `0x0213f474` with count `0x02140474`.
  `FUN_005468d0` consumes queued messages in `0x5edbd4`, dispatching prefixes
  `t_`, `m_`, `i_`, `p_`, `u_`, `o_`, `f_`, `r_`, `x_`, `b_`; teleport/map
  messages (`t_`, `m_`) are kept, others removed.

---

## 3. Dialogue state globals (verified unless noted)

| VA | Type | Meaning / evidence |
|---|---|---|
| `0x0213f3d4` | `i32` | `Choice` result. Written by `ResetChoice` (`-1`), `SetChoiceToExit` (`0`), `GetChoice` handlers, `0x4c8ab0`, and read by `0x6756c0` `MENUEXIT` and `0x5f3160` `CHOICE` switch handler. |
| `0x02140478` | `i32` | Selected choice value during an active menu. Initialized `-1` by GetChoice; set to `(char)(&0x0213f430)[row]` by click resolver `0x58def0`; read by GetChoice as result. |
| `0x0213f444` | `u8` | Choice menu active flag (GetChoice sets 1 while pumping, clears after; draw code checks it). |
| `0x0213f448` | `i32` | Choice count (`ClearChoices`/`0x54aa80` set 0; `AddChoice` increments; draw/click loops use it). |
| `0x0213f3f0` | `void*[16]` | Preallocated dialogue text objects for choices (created in `0x67f950` loop `0..15` with `0x5e0f20`). |
| `0x0213f430` | `u8[16]` | Declared choice index per displayed row (stored by `0x4d88b8`, read by `0x58def0`). |
| `0x0213f46c` | `u8` | Speaking/line-active flag. Set by `0x5444ac` and `0x54ab20`; cleared by `0x454e34` when line/audio completes; predicate `SPEAKING` (`0x5f1520`) returns it; `UUSay`/`Say` wait on it. |
| `0x0213f470` | `u32` | Special layout flag set when line ID starts with `Hx`/`hx`/`HX` (`0x5444ac`). Selects alternate text-box geometry and draw path (`0x629b24` vs `0x629894`). |
| `0x0213f44c` | `char[]` | Current line ID copied from `Say` (used to build next voice part filename and to redraw). |
| `0x006b84dc` | `char` | Current voice part letter, starts `'a'`; incremented to `b`, `c`, ... when a multi-part line continues (`0x454e34`). |
| `0x021404e8` | `i32` | Line-advance state (`0/1/2`) in `0x454e34` (handles click/input release to advance or finish text). |
| `0x021404e0` | `i32` | Current portrait/texture material slot: default `0x4E`; cached portraits use `0x6d..0x6f` from `0x54a5f4`. |
| `0x02140480` | `char[3][32]` | Portrait cache names (3 slots) in `0x54a5f4`. |
| `0x03575fbc` | `TextObject*` | Main dialogue text object (0x210 bytes) created via `0x5e0f20` in `0x67f950`; fields `+8` key string, `+4` UTF-16 text, `+0x200` text dictionary pointer, layout fields `+0x74`, `+0x94..+0xa0`, used by `0x683040`. |
| `0x03575f3c` | `i32` | Character/name list count for `[0x0365ad2c]`; GetChoice validates char-id against this list. |
| `0x0365ad2c` | `char*[]` | Character name list (used by GetChoice, UUChosen helper, UUComplete, interaction message path). |
| `0x035565c8` | `ProfileList*` | Profile list: entries hold short code at `+0x18`, portrait filename at `+0x1c` (used by `0x544b34`/`0x5444ac`). |
| `0x0213f474` | `char[16][256]` | Message queue buffer; count at `0x02140474`. |
| `0x0357dba4` | `u8` | Widescreen mode byte (Widescreen command; affects dialogue text-box geometry in `0x5444ac`). |
| `0x006b84e8` | `i32` | Player control enabled flag (`PlayerControl on/off`). |
| `0x03673708` / `0x0367370c` | `i32` | Screen width / height used for dialogue box and choice hit rectangles. |
| `0x0213f3c4`, `0x0213f3c8`, `0x006b84e4`, `0x006b84e0` | `i32` | Computed dialogue text-box top/pos/mode (set in `0x5444ac`, copied to text object by `0x683040`). |

---

## 4. Say / voice / text display pipeline

### 4.1 `FUN_005444ac` (core Say routine, `__fastcall`)

Inputs: `EAX` = line ID string (`as0001`), `EDX` = optional portrait filename
or 0, `ECX` = important flag (1 for Say/QuickSay, 0 for UnimportantSay).

Verified flow:

1. Early-out if `DAT_02b92004` (abort/skip UI flag) or `DAT_0355910c` (skip flag)
   is nonzero; if important==0 and `DAT_0213f46c` (already speaking) nonzero,
   return without changing state.
2. Copy line ID to `0x0213f44c`, set voice part letter `0x6b84dc='a'`.
   Build voice base string = line ID + letter (`as0001a`), call
   `FUN_0054b1b8` to play voice before displaying text.
3. If line ID starts with `Hx`, `hx`, or `HX`, set `0x0213f470=1`, else 0.
4. Resolve portrait material slot into `0x021404e0`:
   - Explicit portrait argument: look up character/object by string via
     `0x689a60`, find its profile portrait; if none use default `0x4E`; then
     `0x54a5f4(portrait)` selects/caches slot `0x6d..0x6f`.
   - No portrait argument: take first two chars of line ID, lowercase with
     `0x6b55b0`, walk profile list at `0x035565c8` matching entry `+0x18`;
     if matched use entry `+0x1c` portrait via `0x54a5f4`, otherwise default
     `0x4E`. (This is how `as0001` maps to Ash's portrait unless an explicit
     `portrait.bin` is passed.)
5. Compute dialogue box geometry from screen size and widescreen flag
   (`0x0357dba4`); store into text object fields and globals `0x0213f3c4`,
   `0x0213f3c8`, `0x006b84e4`, `0x006b84e0` (3 or 4 layout modes).
6. Call `FUN_005e1104(mainTextObject, lineID)` to load localized text, then
   `FUN_00683040()` to push layout to the text object, `FUN_004513c4()` to arm
   timing, and set `0x0213f46c=1`, `0x021404e8=0`.

### 4.2 Multi-part lines and completion

- `FUN_00454e34` is called from the game-loop pump `0x5edbd4` (xref at
  `0x5eea3e`. While `0x0213f46c` is set it tracks input/skip state
  (`0x021404e8`) and either advances to the next voice part or finishes the
  line.
- Advancing builds the next filename as current line ID + incremented letter
  (`0x006b84dc` -> `'b'`, `'c'`, ...), plays it with `FUN_0054b1b8`, re-arms
  timing (`0x4513c4`) and keeps speaking=1. When no more text/parts:
  `0x0213f46c=0`, `0x03575fb0=0`, resets letter to `'a'`.
- Voice playback `FUN_0054b1b8`: copies input (`lineid + letter`), appends
  literal `".wav"` (`0x0368b8b0`), fills request struct at `0x020081e0`
  (sets `0x02008308=4`) and calls sound routines `0x696900` / `0x697270`.
  Voice files exist under `data/wavs/vo/<language>/<lineid><letter>.wav`
  (e.g. `as0001a.wav`); per-language directories exist for dutch, english,
  french, german, italian, spanish. The exact path prefix is handled by the
  sound subsystem (path strings `wavs\vo\` at `0x036a91c3` and `paths.dat`
  near `0x036a91b0`). **Verified** file naming; **Likely** language directory
  selection uses the `lang.dat` language.
- `data/lang/english/english_wavs_stage1.uni` has 1,425 lines of
  `(as0001a.wav) "..."` mapping; no `.ppu` companion and no EXE string
  reference found for `wavs_stage`, so it appears to be tooling/transcript
  data rather than a runtime lookup table (**Likely**).

### 4.3 Localized text lookup

Runtime chain for a line/text ID:

1. `FUN_005e1104(textObject, key)` (`__thiscall`, textObject in ECX):
   - Stores the key string at textObject `+8`; clears cached UTF-16 at `+4`.
   - If textObject `+0x200` (text dictionary pointer) is nonzero, calls
     `FUN_00640d64(dict, outTextPtr, key)`.
   - On success writes UTF-16 text into `+4` and resets layout fields
     (`+0x74`, `+0x94..+0xa0 = -1/0`) via `0x621af4`.
   - On failure substitutes `"TEXT_ERROR - Script ID <key> not found"` (or
     `"TEXT_ERROR - No script object..."` / `"TEXT_ERROR - <key> has a blank
     text field"`); debug strings at `0x36964b0`..`0x36964f0`.
2. `FUN_00640d64(dict, out, key)`:
   - Dictionary object layout (from `0x640d64` and loader `0x618214`):
     `+4` open `.uni` file handle (lazily opened via `0x4551d8`),
     `+8` record array pointer, `+0x10` record count, `+0x14` sorted flag
     (nonzero => binary search; zero => linear search), `+0x18`? file name
     storage (param_1[6] in loader).
   - Each record is `0x18` bytes: `+0..+7` inline 6-character key suffix + NUL
     (plus padding byte), `+8` byte offset into the `.uni` file of the quoted
     UTF-16 value. This matches the on-disk `.ppu` record layout exactly.
   - Search compares the inline key against the requested key with
     case-insensitive `0x6aa3d0`; keys are the suffix without the language
     prefix (e.g. `as0001`, `tx0003`).
   - On hit, seeks/closes around `FUN_006a977a(file, offset, SEEK_SET)` and
     reads wide chars with `0x6a8b6b` until `"` (0x22) or flag bit `0x10` in
     the file object; copies the result into a new wide buffer returned to the
     caller.
3. Resource loading:
   - `0x67f950` (dialogue/UI init) creates dictionary object via
     `0x544070` at `0x035565e8`, calls `FUN_00681080("Stage1.uni")`, which
     invokes `0x618214` on the path storage. `0x618214` builds the path under
     `lang` using the language selector from `lang.dat` (reader `0x686c00`,
     parser `0x5e2f90` storing language directory `0x02b91d90` and one-letter
     prefix `0x01e786b8`), then:
     - Computes paired `.ppu` path by replacing the last 3 chars with `ppu`.
     - If `.ppu` exists and its first 8 bytes match the `.uni` file's
       `ftLastWriteTime`, reads the `.ppu` header (`+8 u32 count`) and its
       `count * 0x18` records directly into the dictionary (`param_1[5]=1`).
     - Otherwise parses the UTF-16 `.uni` file (BOM skip 2 bytes, scans for
       language prefix + `_` + 6-char key, skips to opening `"`, reads quoted
       UTF-16 value), builds records with value offsets, sorts them with
       merge sort `0x617d44`, and drops the temporary list.
   - `.uni` values contain `Speaker Label Vo: "text"`; the loader starts the
     stored value at the opening quote, so speaker labels before the quote are
     **not** stored in the runtime dictionary. Speaker identity for display is
     therefore carried by portrait/profile data and line-ID prefix, not by the
     quoted text value.
4. Other `<resource>.uni` files (`e_obj.uni`, `e_panel.uni`, `e_qltext.uni`,
   `e_cinfo.uni`, etc.) use the same format/index scheme for non-dialogue UI
   and object strings (`docs/notes/lang.md`); dialogue lines and choice text
   keys (`as*`, `ad*`, `Hx*`, `tx*`) resolve through `Stage1.uni`.

### 4.4 Portrait and font associations (verified pieces)

- Portrait filenames are `.bin` / `.b16` files under `data/ports/`
  (262 files; 64 KiB `.bin`, 128 KiB `.b16`). `FUN_0054a5f4` maintains 3
  cached portrait names (`0x02140480`, stride 0x20), strips the 4-char
  extension for comparison, fills an empty slot or reuses one, and returns
  material slot `0x6d`, `0x6e`, or `0x6f`. Default no-portrait slot is `0x4E`
  (`0x4E..0x51` are font/texture slots per `docs/RENDERER_API.md`).
- `FUN_00544b34` resolves a character name to a profile portrait string from
  the profile list, falling back to `"tpage78.bin"` (`0x368b328`).
- `0x67f950` loads dialogue fonts (`magc.fnt`, `hbut.fnt`, `5pxy/16xy.fnt`,
  `5pxb/16xb.fnt`, `5pxx/16xx.fnt`, `5pxr.fnt`, `numr.fnt`, `numg.fnt`,
  `16xB.fnt`, `cred.fnt`) and creates 16 choice text objects plus the main
  text object and text driver (`0x03575fbc`).
- `0x683040` applies computed text-box position/size/mode to the main text
  object and calls `0x67f840` (text layout/render setup). Dialogue text drawing
  itself goes through `0x629894` (normal layout) or `0x629b24` (Hx layout) via
  `0x54a590`, using renderer bucket 3 text/glyph quads.

---

## 5. Choice UI and selection details

- Init (`0x67f950`): allocates 16 choice text objects into `0x0213f3f0[0..15]`,
  initializes `0x0213f46c=0`; sets fonts and `magc/hbut` panel images.
- `AddChoice <index> <text-id>` (`0x5ec480` -> `0x4d88b8`):
  - Gets slot pointer `choiceObjects[count]`; if null logs
    `"No text driver."` and aborts via `0x68a2e0`.
  - Calls `0x5e1104(choiceObject, textID)` to localize.
  - Clears choice object fields `+0x64` and `+0x60` to 0; stores low byte of
    parsed index at `0x0213f430[count]`; count++.
  - Display order = order of `AddChoice` calls; selection value = declared
    index, not row position.
- `GetChoice <char-id> [portrait.bin]` (`0x5ec689` / `0x5ec4af`):
  - Resolves portrait slot: 2-arg version passes words[2] to `0x54a5f4`; 1-arg
    version calls `0x544b34(char-id)` then `0x54a5f4`. Sets `0x021404e0`.
  - Searches character name list `[0x0365ad2c]` for `char-id`
    (case-insensitive). Not found: logs `"warning, UUChosen() - no player with
    name %s found."` (`0x368b838`) and sets `Choice=0` (exit).
  - Resets `0x02140478=-1`; sets menu-active `0x0213f444=1`; loops
    `FUN_005edbd4()` until `0x02140478 != -1`, skip (`0x355910c`), or abort
    (`0x689ba0`). On skip/abort forces result 0. Clears menu-active and writes
    result into `0x0213f3d4` (`Choice`).
- `FUN_0054a8c0` is an alternate engine helper (`UUChosen(name, portrait?)`)
  with the same selection loop; called from `0x4c8ab0`. Useful as second
  reference for the selection state machine.
- **Choice list lifecycle:** selection (`0x58def0`), `GetChoice` return,
  `0x4c8ab0`/`0x54a8c0`, and talk-VIG completion do not clear the row count.
  `ClearChoices` (`0x5ec460`) sets `0x0213f448=0`; the only other observed
  write is `FUN_0054aa80` from the conversation-menu test helper (`0x4cd...`,
  strings `cmtstart`/`cmtnext`), which also resets `Choice=-1`. All 65 shipped
  `GetChoice` sites are inside `WHILE !MenuExit` loops that start with
  `ClearChoices` before rebuilding their rows. Rendering (`0x549e40`) draws
  rows only while `0x0213f444` is set; speaking lines without an active menu
  take the `0x54a590` line-only path. Therefore retained rows after a menu is
  closed are never displayed by the original engine, and scripts remove them
  explicitly on the next loop iteration.
- Rendering (`0x549e40`): when speaking and not in choice mode, draws the
  current line (`0x54a590`). When choice menu active, iterates rows, computes
  bounds with `0x549fc4`, and draws each choice object with state/color fields
  `+0x64` (values 10/0x14/0x1e) and `+0x60` (0x14 normal, 0x1e hovered, 10/0x14
  other) via `0x432094`.
- Input hit test (`0x58def0`): while menu active, checks pointer Y
  (`0x03559118`) against each row's precomputed bounds `[+0x30, +0x38]`; on hit
  sets `0x0213f440=1` and `0x02140478=(char)choiceIndex[row]`.
- Frame pump (`0x5edbd4`): game update/render loop with profiling tags
  (`AdPannel`, `fontnmouse`, `profile`, `X_EndScene`, etc.); called from
  dialogue wait loops (`Say`, `UUSay`, `GetChoice`, `Wait`, `UUComplete`,
  pause callback `0x5f0d00` with `EAX=2`). It processes message queue
  (`0x546870`, `0x5468d0`), draws dialogue panels/choices, and advances text
  lines via `0x454e34`.

---

## 6. Save and persistent state

- `s_script.sav` (112,050 bytes) top-level sections begin with
  `GREG_LOGIC_START` and end with `GREG_LOGIC_END`; markers include
  `FLAGS_START`/`FLAGS_END` (offset 124..2703), `CHAR_WOBJ_MAN`, `CHARSET`,
  `CHARINFO`, `CHAR_START/END`, `CHAR_PROF_*`, `CHAR_MACRO_*`,
  `QUESTLOG`, `HEX_STONE`, `HEXCOMPLIST`, `MESSAGEPUMP`,
  `CSWAPMODELLIST`, and `SCRIPT_START`/`SCRIPT_END` (offset 84887..85014).
- `FLAGS_START` payload: `u32 count` (128 in shipped save), then per entry
  `u16 name_len`, name bytes, NUL, `i16 value`. This is the saved `CFlags`
  table (verified format by byte inspection; corresponds to
  `CFlags::Add/Set` at `0x4d9fc0`/`0x6016d4`). All dialogue progress flags
  (`co_*`, `ce_*`, `gt_*`, `mj_*`, `f_*`, etc.) persist here. The shipped save
  contains `gd_*`, `gg_*`, `gt_*`, `hp_*`, `xp_*` entries, not active dialogue
  state.
- `SCRIPT_START` payload: `u16 count` (0x000B?), then per entry
  `u16 length` + filename bytes (`hcompass.s`, `xp.s`, `hexstns.s`,
  `common.s`, `demo.s`, `shops.s`, `doors.s`, `chars.s`, `macros.s`,
  `setup.s`, `eriv.s`). It records loaded script file names, not choice lists
  or active lines.
- No serialized choice list, `Choice`, speaking flag, current line, or
  portrait state exists in `s_script.sav` (no matching markers/values). Since
  `Say`/`GetChoice` block the script VM inside handlers, saving mid-dialogue
  is not designed for; **Hypothesis**: dialogue is only saved after a VIG/talk
  routine completes, with effects already written to `CFlags`.
- For a Rust headless dialogue test, persistent state must include all script
  flags/variables (CFlags) and loaded script file list; transient dialogue view
  state (current line ID/text, voice part letter, speaking, choice list/count,
  selection result, portrait slot, widescreen/control flags if not scripted)
  can live in the session/dialogue view and need not be saved, or should be
  reset/closed at save boundaries.

---

## 7. Minimum Rust model for a headless dialogue test

1. **State**
   - `flags: map<string, i16>` (all script flags/vars; case-insensitive names
     like `CFlags`).
   - `message_queue: VecDeque<String>` (256-byte strings, 16-slot semantics).
   - `choice_result: i32` initialized 0? Actually only initialized by
     `ResetChoice` (`-1`) / `SetChoiceToExit` (`0`) / `GetChoice`; default state
     in process is zeroed.
   - `choice_count: usize`, `choices: Vec<ChoiceRow { index: u8, text_id, text,
     bounds_y }>` (capacity 16, display order).
   - `speaking: bool`, `current_line: Option<LineState { id, key, text,
     portrait, part_letter, parts_done }>`.
   - `menu_active: bool`, `hover_row: Option<usize>`.
   - `widescreen: bool`, `player_control: bool`.
   - `dictionary: TextDictionary` over `Stage1.uni`/`.ppu` plus selected
     language from `lang.dat`.
2. **Text resolution**
   - Load `lang.dat` -> `(language_dir, prefix)`, build path to
     `Stage1.uni`/`.ppu` (case-insensitive file matching on Windows); read
     `.ppu` records when timestamp matches, else parse `.uni`; binary-search
     6-char case-insensitive suffix key; extract UTF-16 quoted value; fallback
     to error string on missing key.
   - Speaker/portrait lookup: explicit portrait arg wins; otherwise map first
     two chars of line ID through profile short-code list to portrait file,
     else default no-portrait slot; optional `Hx` special layout flag.
3. **Command semantics to implement**
   - `Say`: start line (important=1, even if speaking), set `speaking=true`,
     queue/emit voice request `<lineid>a.wav`; wait until line completes/skip
     (in a headless test, completion can be explicit `advance_line()` or
     immediate policy).
   - `QuickSay`: start line important=1, return immediately while speaking
     remains true.
   - `UnimportantSay`: if already speaking, no-op; else start part and return
     without waiting.
   - `UUSay`: if speaking, wait until complete/skip; else no-op.
   - `ResetChoice` -> `-1`; `SetChoiceToExit` -> `0`; `ClearChoices` -> count=0;
     `AddChoice index text_id` -> append localized row; `GetChoice char [port]`
     -> set menu active, wait for a selection; unknown char -> warning and
     `Choice=0`; selection writes declared index to `Choice`; skip/abort -> 0.
   - Predicates: `SPEAKING` -> `speaking`; `MENUEXIT` -> `Choice == 0`;
     `SWITCH Choice` -> `Choice`; `MSG-<x>` -> queue contains string equal to
     `<x>` or `<x>` without first character (case-insensitive); `MSG-i<CHAR>`
     is the entry trigger pattern.
   - Effects: `Set/Add/AddTo/Remove` on flags, `PostMsg`, `Widescreen`,
     `PlayerControl`, `FreezeC/UnFreezeC`, portrait/profile changes, plus normal
     script commands (`AwardEP`, `AwardOb`, `QLAdd`, `Capture`, etc.) executed
     as script actions.
4. **Headless test flow**
   - Load minimal scripts: a talk VIG `VIG TalkToTest MSG-iNPC` containing
     `Say ...`, `ResetChoice; WHILE !MenuExit; ClearChoices; AddChoice 1
     tx0001; AddChoice 0 tx0003; GetChoice NPC; SWITCH Choice; CASE 1; Add
     co_TOPIC; Say ...; SetChoiceToExit; CASE 0; Say bye; ENDSWITCH;
     ENDWHILE`.
   - Post message `iNPC` (or `NPC`), tick VIG polling; verify speaking line
     starts, text resolves from `Stage1.uni`/`.ppu`, portrait slot/profile
     resolved; advance line to clear `SPEAKING`; at `GetChoice`, present
     `[ChoiceRow(index=1,text=...), ChoiceRow(index=0,text="Leave")]`; feed
     selection 1 -> `Choice=1` executes effects and `SetChoiceToExit` sets
     `Choice=0`; `WHILE !MenuExit` ends; verify flags (`co_TOPIC`) persist.
   - Repeat with selection 0 -> takes `CASE 0`, loop ends via `MenuExit`.
   - Verify unknown `GetChoice` char -> `Choice=0`; missing text key -> error
     string; `UnimportantSay` while speaking is dropped; `QuickSay` does not
     block; `UUSay` blocks until line completes.

---

## 8. Verified vs hypothesis/open questions

**Verified**
- Command set and handler VAs above; absence of StartDialog/EndDialog/Reply.
- `Choice` global `0x0213f3d4`; `ResetChoice=-1`, `SetChoiceToExit=0`,
  `GetChoice` writes selected declared index; `MENUEXIT` true iff
  `Choice==0`; `CHOICE` switch returns `Choice`; `SPEAKING` reads
  `0x0213f46c`.
- 16 preallocated choice text objects; choice index byte array; count; menu
  active flag; mouse hit test; selection pump via `0x5edbd4`.
- `Say`/`QuickSay`/`UnimportantSay` differences and wait loops; `UUSay`
  waiting on speaking flag; multi-part letter suffix `a`/`b`/...; `.wav`
  naming.
- Text dictionary record layout (`0x18` bytes, inline key, value offset),
  `.ppu` timestamp check, `.uni` quoted-value extraction, binary search on
  suffix key, speaker prefix discarded.
- Portrait slots `0x4E` default and `0x6d..0x6f` cache, profile list lookup,
  portrait files under `data/ports`.
- `s_script.sav` FLAGS and SCRIPT_START layout; no active dialogue state.

**Hypotheses / open**
- Exact queued string for NPC talk interaction (`i<CHAR>` vs `<CHAR>` vs
  `i_<CHAR>`) and which engine UI action posts it (`0x48e6a4` caller path at
  `0x58a905` appears to use current character name; needs runtime trace).
- Exact path resolution for voice and portraits through `paths.dat` and
  language directory (file layout verified; string builder not fully traced).
- Whether >16 simultaneously active choices are reachable; no bounds check in
  `AddChoice` was observed, but 16 objects are preallocated.
- Keyboard/gamepad choice selection path; only mouse hit resolver `0x58def0`
  and menu loop were traced.
- Behavior of `GetChoice`/`Say` when aborted or skipped mid-line (speaking flag
  clearing sequence) and whether `Say` can replace an active line safely
  (important=1 path overwrites globals; likely intended for `QuickSay`).
- Exact speaker-name UI: `.uni` labels are not stored; no separate speaker
  text draw call was identified (portrait and text only is likely).
- `FUN_0054ab20` (centered text/voice/click wait) has no static xref; likely
  indirect UI callback.
- Persistence of transient dialogue state across saves: no serialization
  observed; confirm in original by attempting save during a `Say`/`GetChoice`
  prompt (not tested).
