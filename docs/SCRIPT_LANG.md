# Soulbringer Script Language Reference (Phase 1.1)

Status: authoritative Phase 1 script language reference. It is based on a
byte-exact survey of all `*.s` files under
`E:\SteamLibrary\steamapps\common\Soulbringer\data\script`.
No original game files were modified.

Purpose: this is the self-contained reference for the Phase 1 tokenizer and
parser, and the complete command checklist for the Phase 2 script VM. Phase 2.2
verifies runtime semantics against `SoulbringeVC.exe`.

Method: all 69 files were found, read, and tokenized. Counts are exact for this
installation. **Observed** material (tokens, syntax, block structure, argument
counts, command names, literals, and example lines) comes directly from the script
corpus. **Engine behavior and command semantics** are inferred from command
names, argument forms, and surrounding scripts; they remain unverified until
Phase 2.2 confirms them against `SoulbringeVC.exe`.

---

## Parser-Facing Summary

This is the compact implementation checklist. Details and examples follow in
sections 1-5; the complete first-token command checklist is in section 6, and the
per-file inventory is in Appendix A.

### Evidence labels

- **Observed:** directly visible in the 69 `*.s` files (byte layout, token forms,
  counts, line structure, block nesting, argument positions, command spellings,
  and literal forms).
- **Inferred:** deduced from command names, argument shapes, and surrounding
  scripts, but not proven by the executable.
- **Unverified (Phase 2.2):** needs confirmation or disassembly in
  `SoulbringeVC.exe`. Unless a statement is explicitly marked as an observed
  corpus fact, runtime behavior belongs in this category.

### Tokenization and line model

- All non-empty files are 7-bit ASCII with CRLF line endings; `mirespit.s` is
  empty. There is one statement per physical line, no line continuations, and no
  token after a block keyword such as `ELSE`, `ENDIF`, `END`, `SETUP`, or
  `DEFAULT`. Leading and trailing spaces/tabs are ignored. Blank lines are
  ignored.
- Whole-line `//` comments are ignored. No trailing `//` comments occur in the
  corpus, and `/* ... */` is not a block-comment form. Legacy whole-line
  `<< ... >>` lines and `REM ...` lines are comment-like directives.
- A statement line is whitespace-tokenized into `word argument*`; the first token
  is the command or block keyword. Command names, block keywords, literal words,
  and `VIG` call targets match case-insensitively in the corpus: 341 original
  spellings collapse to 281 case-folded first-token names, and 47 names have more
  than one case spelling. Confirm engine lookup behavior in Phase 2.2.
- On statement lines, arguments are unquoted words or double-quoted strings.
  Quoted strings stay on one line, may contain spaces and ordinary punctuation,
  and have no observed escape sequences. Do not split punctuation inside an
  argument word (`voc!_bar`, hyphenated IDs, `IG_78#.WAV`).
- On expression lines (`IF`, `WHILE`, and the condition tail of `VIG`), treat
  `(`, `)`, `!`, `&&`, `||`, `=`, `<`, and `>` as expression delimiters while
  preserving hyphens and dots inside identifiers. Keywords and words are
  case-insensitive. No arithmetic or string expressions exist.

### Observed top-level and statement grammar

```text
file             := ( setup-block | vig-block )* EOF
setup-block      := SETUP statement* END
vig-block        := VIG name expression statement* END
statement        := simple-statement
                  | IF expression statement* ( ELSE statement* )? ENDIF
                  | WHILE expression statement* ENDWHILE
                  | SWITCH switch-expr ( CASE integer statement* )*
                                        ( DEFAULT statement* )? ENDSWITCH
simple-statement := word argument*        (one line; arguments whitespace-separated)
switch-expr      := 'RAND-' integer | 'Choice' | 'FLAG-' word
```

Case-insensitive matching is the working rule for keywords, command names,
words, and literals (corpus-derived; confirm runtime folding in Phase 2.2).
`SETUP` takes no arguments, occurs at most once per file (58 files have one; 11
do not), and is closed by `END`. `VIG <Name> <condition...>` has one name followed
by a boolean condition spread across the rest of the line; there are 1,035 blocks
and 918 distinct exact-case names, with 36 names repeated across files. `END`
closes only `SETUP` or `VIG`. Call sites show that a `VIG ... FALSE` block (358
blocks) is invoked with `RunS` or `TryToRunS` rather than polled; no active
`VIG ... TRUE` exists.

Inside `SETUP`/`VIG` bodies, blocks are `IF`/`ELSE`/`ENDIF` (no `ELSEIF`),
`WHILE`/`ENDWHILE`, and `SWITCH`/`CASE`/`DEFAULT`/`ENDSWITCH` (no `BREAK`
keyword; labels are non-negative integers; empty consecutive `CASE` labels
occur). All blocks balance in every file. `SWITCH` expressions use only
`RAND-<n>`, `Choice`/`CHOICE`, and `FLAG-<var>`.

Commands with embedded subcommands (`AddControl`, `SwitchOnSightOfPlayer`,
`Filter`, `AddFilter`, `Capture`, `TDCapture`) consume a variable tail of tokens.
The parser needs the arity tables in section 3.4. Conditions appear only on `IF`,
`WHILE`, and `VIG` header lines; the predicate and timer vocabulary is in section
4.

### Verification boundary

- **Observed in the corpus:** all file contents and counts, lexical forms,
  command names and case spellings, argument-count variants, line structure, and
  block balance described in this document.
- **Unverified until Phase 2.2 (`SoulbringeVC.exe`):** execution semantics of
  every command; `VIG` polling, timer, and reset behavior; `RunS` vs
  `TryToRunS`; cross-file duplicate `VIG` resolution; `SWITCH` fallthrough;
  variable, flag, and character/object ID case rules and storage; expression
  precedence; `Wait` and UI yielding; command/keyword case folding at runtime;
  string escaping; and trailing-comment acceptance. Section 8 is the complete
  verification queue, and section 6 labels every command's inferred semantics for
  handler verification.

---

## 1. Corpus Summary

| Metric | Value |
|---|---:|
| Script files | 69 |
| Total bytes | 1,030,794 |
| Location | `data\script\` only (no `*.s` files elsewhere in the install) |
| Total logical lines | 42,354 |
| Blank lines | 8,654 |
| Whole-line `//` comments | 4,426 |
| Legacy `<< ... >>` lines | 4 |
| Code lines (including 4 `REM` lines) | 29,270 |
| Executable code lines | 29,266 |
| Files with `SETUP` block | 58 (one `SETUP` each) |
| Files without `SETUP` block | 11 |
| `VIG` blocks | 1,035 |
| Distinct `VIG` names (exact case) | 918 |
| Names with duplicate `VIG` definitions | 36 |
| Distinct first-token names (case-folded) | 281 |
| - Control keywords | 12 |
| - Comment-like directives (`<<`, `REM`) | 2 |
| - Action commands | 267 |
| Distinct original command spellings | 341 |
| Commands with more than one spelling | 47 |
| Distinct integer literals / occurrences | 706 / 6,830 |
| Distinct string literals / occurrences | 66 / 341 |

Files without a `SETUP` block:
`chars.s`, `common.s`, `demo.s`, `doors.s`, `hcompass.s`, `hexstns.s`,
`macros.s`, `mirespit.s`, `setup.s`, `shops.s`, `xp.s`.

`mirespit.s` is empty (0 bytes, 0 lines). `setup.s` has a `VIG` block but no
`SETUP` block. The other nine files are command or data tables with `VIG` blocks
only, or (for `macros.s`, `xp.s`, `shops.s`, `doors.s`, `hcompass.s`, `hexstns.s`)
one or more `VIG ... FALSE` setup routines.

File loading path: `eriv.s` (level start) calls `LoadScript setup.s` and
`RunS InitialSetup`. `setup.s` calls `LoadScript` for `macros.s`, `chars.s`,
`doors.s`, `shops.s`, `demo.s`, `common.s`, `hexstns.s`, `xp.s`, and
`hcompass.s`. `setup.s` lines 12-48 are the canonical load order.

---

## 2. Lexical Structure

### 2.1 Encoding, line endings, and whitespace

- **Encoding:** every file is pure 7-bit ASCII. No BOM, no NUL, no bytes above
  127. UTF-8/ASCII decoding is safe and lossless.
- **Line endings:** 68 files use CRLF (`\r\n`) only. `mirespit.s` has no line
  ending because it is empty. No lone CR or lone LF was found.
- **Whitespace:** space and tab separate tokens. Tabs appear on 27,194 lines and
  are used for indentation. Indentation is cosmetic and not significant:
  top-level commands sometimes start at column 0 (for example `camcut`,
  `freecam`, `setcammovenormal`). Leading and trailing whitespace is ignored.
  Trailing whitespace exists on 799 lines. Maximum line length is 277 bytes.
- **Line model:** one statement per physical line. No line continuations were
  found. No line contains two statements. No line has a token after a block
  keyword (`ELSE`, `ENDIF`, `END`, `SETUP`, `DEFAULT`, and similar).
- **Blank lines:** ignored.

### 2.2 Comments

- **Primary comment:** `//` to end of line. `//` appears only as a whole-line
  comment: 0 lines have code before `//`. Comments include header banners
  (`////...`), separator lines, prose comments, translated dialogue text, and
  commented-out commands.
- **No trailing comments:** the corpus contains no `x = 1 // note` pattern.
  A parser still has to decide whether to accept them.
- **No C block comments:** substrings matching `/*` occur only inside banner
  comments such as `///***///RunS T_UnFreezeAll` (`diamond.s:1012`). They are
  not block comment delimiters.
- **Legacy `<< ... >>` lines:** 4 occurrences, each a whole line with both
  delimiters on the same line:
  - `guild.s:280: << PlaySFXPerson ?bloodkin?scream?.wav CAP_BK_1 >>`
  - `guild.s:281: << PlaySFXPerson ?bloodkin?scream?.wav CAP_BK_2 >>`
  - `thard.s:653: << *** needs camera work *** >>`
  - `wsoul.s:153: << PLAY FINAL CAPTURE & FANCY SPECIAL EFFECT >>`
  `?` occurs only inside these lines, likely as a legacy path placeholder.
  Treat `<< ... >>` as an obsolete comment or disabled-line form.
- **`REM` lines:** 4 occurrences, whole line only:
  - `diamond.s:837: REM *** MINE CART TRIGGER LOGIC ***`
  - `eriv.s:942: REM *** Interactions ***`
  - `market1.s:391: REM *** Vignette Variables ***`
  - `nforest.s:751: REM *** Raal attempts mind control ***`
  Treat `REM` as a legacy comment directive.

### 2.3 Case sensitivity

The corpus treats command keywords, command names, block keywords, and literal
words as case-insensitive (inferred from the evidence below; confirm runtime
lookup in Phase 2.2). Evidence:

- 47 commands appear in more than one case spelling; 341 original spellings
  collapse to 281 case-folded names. Examples: `PlaceC`/`placec`,
  `SwapModel`/`swapmodel`, `Say`/`say`, `Wait`/`wait`, `camcut`/`CamCut`/`Camcut`/`CAMCUT`,
  `Widescreen`/`WideScreen`/`widescreen`.
- Lowercase block keywords occur in active code: `else` (`faith1.s:763`),
  `case` (`faith1.s:1054`), `endwhile` (`jake.s:205`), `while` (`jake.s:203`).
- Literal words vary in case: `TRUE`/`false`/`true`/`false` for `Widescreen`;
  `On`/`Off`/`on`/`off` for `PlayerControl`; `run`/`RUN` and `walk`/`WALK` for
  `SetWalkType`; `good`/`bad` lowercase for `SetGoodBad`; `OneMin` vs `ONEMIN`.
- `RunS` targets match `VIG` names case-insensitively in the corpus: `RunS
  CartEffects` calls `VIG CARTEFFECTS` (`diamond.s:1281` vs `diamond.s:1303`);
  `RunS Epi` calls `VIG epi`; `RunS NewOrdersA_Squad` calls
  `VIG NewOrdersA_SQUAD`. `RunS` and `Runs` both occur.
- Variable and flag identifier case sensitivity is **unverified**. No two
  state-command variable names differ only by case. Character IDs likely match
  case-insensitively (`P` and `p` both occur as player references), but this
  needs engine confirmation.

### 2.4 Identifiers and words

- Ordinary identifiers use ASCII letters, digits, underscore `_`, hyphen `-`,
  and period `.`. Observed punctuation exceptions include `#` inside sound
  filenames such as `IG_78#.WAV` and `!` inside `voc!_bar`. Typical forms:
  `gt_PLACED_ALVARIS`, `cM_LOOK_AROUND_SCARED1`, `pASH_EXIT`, `FS_HEXSTONE`,
  `IG_218xx.WAV`, `MUSIC03.WAV`, `setup.s`.
- Hyphen is part of ordinary names, file names, command names, and predicate
  forms: `Gold-`, `MoveC_1tel`, `p5_P`, `INAREA-P-NEAR_TOMB`,
  `SetUpDoors-Intro`. A hyphen is also the prefix of a negative integer
  (`-100`). Context separates the two uses.
- `!` is normally the negation operator, but it also occurs inside an
  argument identifier: `voc!_bar` in `doors.s:30` and `doors.s:115`. A lexer
  must not split `voc!_bar` as `voc` + `!` + `_bar`.
- `+` occurs only in the command name `Gold+`. `#` occurs only inside
  filenames or string literals (`IG_78#.WAV`, `"Pigeon Wings #1.wav"`).
  Apostrophe `'` occurs only inside double-quoted strings
  (`"Let's go to work..."`, `"Powder's metal"`). Single quotes are not string
  delimiters.
- `.` occurs in file-resource names (`.wav`, `.bin`, `.s`) and names with dots
  in string/numeric contexts. No decimal numbers were found.
- Command names use PascalCase, lowercase `fx_...`/`epi...` families, and a few
  token names with symbols (`Gold+`, `Gold-`). One command name is 87
  characters: `FX_SkornDiesInAShowerOfGoreAndMulitcolouredSpiritsAndHisSoulIsSuckedInToTheHeartForever`.

### 2.5 Numbers

- Decimal integers only. No hexadecimal (`0x`), no floating point, no exponent.
- Optional leading minus. Three negative literals occur:
  `blands.s:531: Set xp_BK_BONUS -100`,
  `common.s:2092: AddTo gg_BELL_RINGS -1`,
  `gthor.s:141: AddTo hp_GARGOMON -10`.
- Range: -100 to 58,774. 706 distinct integer values, 6,830 occurrences.
  Most frequent values: `1` (862), `0` (833), `2` (478), `3` (379), `5` (368),
  `4` (240), `1000` (235), `10` (213), `500` (130), `30` (130), `100` (120).
- Coordinates and time values are plain integers (for example `Wait 1500`,
  `AddBigFire 8718 28603`, `FX_Torch 12160 18304 1175`).
- Strings such as `IG_218xx.WAV` and character IDs with digits are
  identifiers, not numbers.

### 2.6 String literals

- Delimited by double quotes `"..."`. All 341 occurrences stay on one line.
- No escape sequences were observed. A quoted string cannot contain `"`.
- Strings may contain spaces, apostrophes, `#`, `!`, `-`, and ordinary
  punctuation: `"Crypt-key"`, `"Pigeon Wings #1.wav"`, `"Let's go to work..."`,
  `"Powder's metal"`.
- 66 distinct strings. Most frequent: `"Do not report bugs after running demo
  commands"` (109), `"potion"` (64), `"freebie"` (33), `"seeingcard"` (16),
  `"BOOK"` (14), `"Pigeon Wings #1.wav"` (11), `"Pigeon Wings #2.wav"` (11).
- Strings occur as command arguments, mainly for `Message`, `AwardOb`, and
  `AwardObjToContainerInBackpack`.
- Filenames, IDs, texture/portrait names, and sound files are unquoted
  identifiers. Quotes are not interchangeable with unquoted words.

### 2.7 Operators and punctuation

Only these expression operators appear in active code:

| Token | Meaning | Occurrences / notes |
|---|---|---|
| `&&` | logical AND | 1,231 tokens |
| `\|\|` | logical OR | 297 tokens |
| `!` | logical NOT | prefix on an atom; attached form `!gt_X` or `!(...)` |
| `(` `)` | grouping | 162 each; attached to atoms (`(TENSEC`, `ID))`) |
| `=` | equality comparison | attached form `ID=N`; not assignment (`Set` is a command) |
| `<` | less-than | attached form `ID<N` |
| `>` | greater-than | attached form `ID>N` |

Missing operators: `>=`, `<=`, `!=`, `==`, `+`, `-`, `*`, `/`, `%`, `,`, `;`,
`{}`, `[]`, `:` do not occur in active code. No arithmetic expressions exist.
`|` occurs only as `||`. A lone `&` occurs only inside a legacy `<< ... >>`
line (`wsoul.s:153`).

Because operators bind tightly to atoms in the source (`!mj_DEFEAT_LIGHTSTEALER`,
`(TENSEC || (FIVESEC && gt_CHOPPY_WIND))`, `gt_P1=1`, `gg_FX_CHIMERA_DEATH<4`),
the tokenizer must treat `(`, `)`, `!`, `&&`, `||`, `=`, `<`, `>` as expression
delimiters inside condition lines, while preserving hyphens and dots inside
identifiers.

### 2.8 Comments embedded in condition lines

None. Conditions always fit on one line. Parentheses balance on every line:
0 lines have unbalanced parentheses. Block nesting also balances in all 69
files: every `SETUP`/`VIG`/`IF`/`WHILE`/`SWITCH` matches its closer, with no
crossing or dangling blocks.

---

## 3. Syntax and Control Flow

### 3.1 Top-level structure

A script file is a sequence of top-level blocks:

```text
( SETUP  statement* END | VIG Name condition-tokens* statement* END )*
```

- `SETUP`: 0 arguments; 58 blocks in 58 files; at most one per file. It runs
  when the script is loaded.
- `VIG <Name> <condition...>`: the first argument is the vignette name. All
  tokens after the name form a boolean condition. 1,035 blocks; 918 distinct
  names. `END` closes the current `SETUP` or `VIG` block: 1,093 `END` tokens =
  58 `SETUP` + 1,035 `VIG`.
- `VIG` argument counts range from 2 (name + one-word condition such as
  `FALSE`) to 22 (long compound condition). The count changes with the number
  of condition tokens, not with a fixed parameter list.
- Example headers:
  - `altomb4.s:5: SETUP`
  - `altomb4.s:25: VIG TempSetup FALSE`
  - `altomb4.s:40: VIG AwardBloodMaster ONESEC && !mj_FOUND_BLOODMASTER && INAREA-P-NEAR_TOMB && ISDEAD-RR_GARD_G_1 && ISDEAD-RR_GARD_G_2`
  - `barrowin.s:65: VIG BarrowBoysAttack !gd_BARROW_BOYS_UNITE && (INAREA-P-barrow_boys3 || gd_BARROW_BOYS_ATTACK)`
  - `common.s:486: VIG WeatherControl (TENSEC || (FIVESEC && gt_CHOPPY_WIND)) && gd_WEATHER_TYPE`

### 3.2 `VIG` conditions and callable routines

- **`FALSE` condition:** 358 `VIG` blocks use `FALSE`. They never fire by
  polling. They are invoked by `RunS <Name>` (372 calls) or `TryToRunS <Name>`
  (6 calls). `VIG SetupCombatMacros FALSE` in `macros.s:6` is a typical routine.
- **No active `VIG ... TRUE`:** only a commented example exists (`common.s:6`).
- **Timer tokens:** `ONEMIN`, `TENSEC`, `FIVESEC`, `HALFSEC`, `ONESEC`,
  `TENTHSEC`. They appear inside the condition expression, alone or in
  combinations:
  - `VIG TempSetup FALSE` (`altomb4.s:25`)
  - `VIG TrapTests TENTHSEC && gt_ALVARIS_TRAP_TIMER` (`altomb4.s:152`)
  - `VIG MonitorPuzzleManifest FIVESEC && gg_P1=1 && gg_P2=1 && gg_P3=1 && gg_P4=1` (`barrowin.s:620`)
  - `VIG WeatherControl (TENSEC || (FIVESEC && gt_CHOPPY_WIND)) && gd_WEATHER_TYPE` (`common.s:486`)
  Probable meaning: the timer atom is true when its interval elapses. The exact
  scheduling and whether the interval resets on a failed conjunction are
  unverified.
- **Event/topic conditions:** `MSG-iTOPIC` (311), `POS-P-object` (124),
  `INAREA-char-area` (208), and other predicates listed in section 4.
- **Call target resolution:** `RunS`/`TryToRunS` names match `VIG` names
  case-insensitively. Five call sites reference `DR_GENERIC_FAIL`
  (`faith.s:1528`, `msewer.s:144`, `nforest.s:722`, `nforest.s:997`,
  `wsoul1.s:502`), but no `VIG DR_GENERIC_FAIL` exists in the corpus. Treat this
  as a missing script routine or external engine routine.
- **Duplicate names:** 36 names have multiple definitions. `TempSetup` is
  defined in 58 files (once per file with `SETUP`); `FlyBy` in 14; `FlyBy2` in
  5; `RaalNoise1`/`RaalNoise2` in 4 each; `TeleAppear`,
  `TalkToBaneInCombat`, `TalkToBKInCombat1`, `TalkToBKInCombat2` in 3 each.
  Name resolution across loaded files is an open question (probably per-level
  or last-loaded scope).

### 3.3 Statements and blocks

```text
statement := word argument*             (one per line; arguments whitespace-separated)
IF expression
    statement*
[ELSE
    statement*]
ENDIF

WHILE expression
    statement*
ENDWHILE

SWITCH switch-expression
    (CASE integer statement*)*
    [DEFAULT statement*]
ENDSWITCH
```

- **`IF`/`ELSE`/`ENDIF`:** 1,708 `IF`, 612 `ELSE`, 1,708 `ENDIF`. No `ELSEIF`.
  Examples:
  - `altomb4.s:7: IF !gt_PLACED_ALVARIS`
  - `ash.s:12: ELSE`
  - `blands.s:412: IF LANG-French || LANG-Dutch || LANG-German`
  - `efens.s:385: WHILE (INAREA-BANE_GUARD1-NEAR_FIGHT && !ISDEAD-BANE_GUARD1) || (INAREA-BANE_GUARD2-NEAR_FIGHT && !ISDEAD-BANE_GUARD2) || ...` (15 tokens)
- **`WHILE`/`ENDWHILE`:** 95 each. Used for dialogue choice loops
  (`ash.s:62: WHILE !MenuExit`) and credit waits
  (`wsoul.s:317: WHILE !CREDITSPAUSED && !CREDITSSKIP`). Loop body evaluation
  and yield rules are unverified; dialogue loops call `GetChoice` inside.
- **`SWITCH`/`CASE`/`DEFAULT`/`ENDSWITCH`:** 343 `SWITCH`, 1,426 `CASE`, 16
  `DEFAULT`, 343 `ENDSWITCH`. All `CASE` labels are non-negative integers
  (0..100 observed). There is no `BREAK` command. Consecutive empty `CASE`
  labels occur 73 times:
  - `faith.s:1432-1441` has `CASE 0` and `CASE 1` with statements and empty
    `CASE 2`..`CASE 5`.
  - `constep.s:70-80` has a nested `SWITCH RAND-3` with a commented-out case
    body. Likely each case breaks automatically at the next `CASE`/`DEFAULT`/
    `ENDSWITCH`, but this is unverified.
- **`SWITCH` expressions (343 total):**
  - `RAND-<n>`: 263 uses; `<n>` values 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 16,
    20, 21, 100. In observed blocks `RAND-6` has `CASE 0`..`CASE 5`, so the
    range is 0..n-1. Example `demo.s:1070: SWITCH RAND-6`.
  - `Choice` / `CHOICE`: 66 uses. Reads the dialogue choice result from
    `GetChoice`. Example `ash.s:79: SWITCH Choice`.
  - `FLAG-<var>`: 14 uses. Switches on an integer flag/variable.
    Example `altomb4.s:154: SWITCH FLAG-gt_ALVARIS_TRAP_TIMER`.
  - No other `SWITCH` expression forms occur.
- **Dialogue loop pattern:** `ash.s:61-196` shows the canonical structure:
  `ResetChoice` → `WHILE !MenuExit` → `ClearChoices` → conditional `AddChoice`
  calls → `AddChoice 0 tx0003` (exit) → `GetChoice ASH` → `SWITCH Choice` →
  `CASE 1/2/0` → optionally `SetChoiceToExit` → `ENDSWITCH` → `ENDWHILE`.

### 3.4 Embedded control and filter mini-languages

Some commands take another command name plus that command's arguments. The
token count of the outer statement therefore changes with the nested command.

- `AddControl <char-id> <action-command> [args...]` (1,470 uses). Observed
  embedded commands: `Capture` (742), `MoveCDir` (130), `DelayControl` (112),
  `MoveC` (99), `MeleeAttackBLands` (70), `AttackDemo2` (61), `LookAtTurn` (44),
  `MeleeAttack` (41), `LookAtTurnFollow` (28), `EngagePoint` (26), `Filter` (25),
  `TDCapture` (25), `SetScriptFlagControl` (23), `Engage` (15),
  `StaticMeleeAttackBLands` (9), `SynchronizeWith` (6), `Wander` (4),
  `PopControl` (3), `FILTER` (1, lowercase), `RestrictedWanderButAttackOnSight`
  (1), `MoveC_1tel` (1), `LookAt` (1), `WanderNotFar` (1),
  `WanderInRectangle` (1), `LookAtFollow` (1).
- `SwitchOnSightOfPlayer <char-id> <action-command> [args...]` (328 uses).
  Embedded commands: `AttackDemo2` (217), `LookAtTurnFollow` (33),
  `RunAwayFrom` (19), `SetScriptFlagControl` (16), `AttackDemo` (16),
  `MeleeAttackBLands` (14), `PopControl` (10), `SpiderAttack` (2),
  `LookAtFollow` (1).
- Commands that occur **only** as embedded commands and never at statement
  start: `SetScriptFlagControl <flag>` (39 total),
  `RunAwayFrom <target>` (19), `PopControl` (no args, 13), `SpiderAttack`
  (no args, 2), `SynchronizeWith <char-id>` (6).
- `Filter <char-id> <filter-kind> [kind-args...] <action-command> [args...]`
  (58 uses, argument counts 3, 4, 5, 6). Examples:
  - `blands.s:490: Filter P Timeout 10 Engage BANE 500`
  - `efens.s:72: Filter THARD_VAN_11 Timeout 10 MoveC pVAN_11`
  - `monex.s:214: Filter MON_BAD_1 CompletesOnDamaged Wander`
  - `nforest.s:882: Filter NF_BRIG_3 FailCompletes LookAtTurn P`
  - `wsoul1.s:39: Filter WELL_RAAL_1 CompletesOnDamaged WanderNotFar 3 5`
- `AddFilter <char-id> <filter-kind> [args...]` (141 uses, argument counts 2,
  3, 5):
  - `FilterToStart` (33; `hexstns.s:60: AddFilter P FilterToStart`)
  - `DontGoFarFrom <n> <n> <pos-id>` (44, `diamond.s:124: AddFilter DI_DK_1 DontGoFarFrom 6000 9000 pDI_DK_1`)
  - `KeepPositionD <pos-id>` (29, `diamond.s:305: AddFilter SLAVER_BEAST_1 KeepPositionD pSLAVER_BEAST_1_START`)
  - `CompletesOnDamaged` (23, `diamond.s:539: AddFilter DI_MINER_1 CompletesOnDamaged`)
  - `Timeout <n>` (11, `blands.s:936: AddFilter BANE Timeout 25`)
  - `CompletesOnSightOfPlayer` (1, `eriv.s:59: AddFilter ER_BRIG_2 CompletesOnSightOfPlayer`)
  - `FailCompletes` occurs only in the inline `Filter` form (4 uses).
- `Capture <char-id> <anim-id>` (497 uses), plus notification forms:
  - `jake.s:434: Capture P cM_OBJ_FROM_BKPK_2H_TABLE_PLACE notify 550 DropCasket`
    (pattern: `Capture char anim notify <ms> <script>`)
  - `blands.s:994: Capture BANE cM_HEWING_STONE Notifies 3 245 BaneStrikesDoor 500 BaneStrikesDoor 800 BaneBreaksDoor`
    (pattern: `Capture char anim Notifies <count> <ms> <script> ...`)
- `TDCapture` has two forms:
  - 6 args: `faith.s:822: TDCapture FEST_FARMER_1 cF_V16_DANCE_AROUND_POINT1 pDANCE151 100 9 dontplay`
  - 13 args: `eriv.s:611: TDCapture P cM_RING_BELL2 pRING_BELL 120 9 notifies 3 150 AllisBellRing 190 AllisBellRing 230 AllisBellRing`
  Observed syntax shape: `TDCapture <char> <anim> <pos-id> <n> <n> (dontplay | notify <ms> <script> | notifies <count> <ms> <script> ...)`.

---

## 4. Expressions and Condition Vocabulary

### 4.1 Boolean expression grammar (observed)

```text
expression := term ( ('&&' | '||') term )*
term       := '!'? primary
primary    := '(' expression ')'
            | comparison
            | predicate
            | variable
            | state-word
            | timer
            | 'FALSE'
comparison := variable ('=' | '<' | '>') integer
predicate  := WORD ('-' argument)+       (* arity is predicate-specific; args may contain '-' *)
variable   := [A-Za-z_][A-Za-z0-9_.-]*
```

- Precedence and associativity of `&&` vs `||` are **unverified**. Parentheses
  are used wherever grouping matters. Treat `&&` as higher precedence than
  `||` unless disassembly proves otherwise.
- Comparison binds to a variable atom (`gt_P1=1`, `gg_FX_CHIMERA_DEATH<4`,
  `f_CRUCIBUS_POWER>10`). One odd form is `thard.s:601: IF !gt_PIN_BUSINESS=1`;
  precedence of `!` versus `=` is unclear (likely `!(gt_PIN_BUSINESS=1)`).
- There are no arithmetic or string expressions in conditions.
- Conditions appear on `IF`, `WHILE`, and `VIG` header lines only. No other
  statements evaluate expressions.

### 4.2 Built-in condition predicates and state words

Counts include all uses in `IF`, `WHILE`, and `VIG` conditions.

| Form | Uses | Inferred meaning (verify in Phase 2.2) | Example |
|---|---:|---|---|
| `ISDEAD-<char>` | 474 | Character is dead | `altomb4.s:40: ISDEAD-RR_GARD_G_1` |
| `MSG-<id>` | 311 | Topic/message `<id>` was posted or received (compare `PostMsg <id>`) | `altomb4.s:114: MSG-iDISARM` |
| `INAREA-<char>-<area>` | 208 | Character is in named area | `altomb4.s:40: INAREA-P-NEAR_TOMB` |
| `POS-<char>-<object>` | 124 | Character has/occupies named object or position | `altomb4.s:128: POS-P-alvaris_key` |
| `DAMAGED-<char>` | 102 | Character was damaged (since last clear?) | `dhex2.s:58: DAMAGED-SKORN` |
| `ISINSHOP-<shop>-<item>` | 85 | Item is in shop stock/state | `eriv.s:208: ISINSHOP-HAMM_SHOP-diingot` |
| `ONMAP-<char>` | 83 | Character is on the current map | `barrowin.s:95: ONMAP-PUZZLE_DUDE_1` |
| `INCOMBAT-<char>` | 71 | Character is in combat | `constep.s:69: INCOMBAT-AMBUSH_EVIL_1` |
| `THISLEVEL-<level>` | 54 | Current script/level ID matches | `common.s:47: THISLEVEL-altomb4` |
| `CC-<char>` | 39 | Character is under player/script control or close? (unverified) | `ash.s:208: CC-ASH` |
| `DISTFROM-<a>-<b>-<n>` | 38 | Distance from `<a>` to `<b>` is within threshold `<n>` | `blood.s:509: !DISTFROM-P-LAEN-10` |
| `LANG-<language>` | 32 | Game language is `<language>` (`French`, `Dutch`, `German` observed) | `blands.s:412: LANG-French` |
| `HSACTIVE-<stone>` | 16 | Hex stone `<stone>` is active | `hexstns.s:63: !HSACTIVE-FAITH` |
| `OBJINAREA-<object>-<area>` | 11 | Object is in named area | `stemptop.s:540: OBJINAREA-mace-TRAP_A_CTRL` |
| `SPEAKING` | 10 | A character/dialogue is currently speaking | `lilith.s:377: WHILE SPEAKING` |
| `ISEQUIPED-<char>-<item>` | 6 | Character has item equipped (spelling `ISEQUIPED` is exact) | `faith.s:578: ISEQUIPED-P-ar_ltr_cl_brig` |
| `HPLESSTHAN-<char>-<var>` | 5 | Character HP is less than value in `<var>` | `blood.s:675: HPLESSTHAN-LIGHTSTEALER-hp_LIGHTSTEALER` |
| `CARTINAREA-<id>-<area>` | 4 | Mine cart `<id>` is in area | `diamond.s:997: CARTINAREA-0-stone_smash` |
| `FLYING-<dove>` | 3 | Dove is flying | `emoors.s:456: !FLYING-DOVE` |
| `DOORSTILL-<door>` | 3 | Door is still/closed? (unverified) | `emoors.s:491: DOORSTILL-dOBELISK` |
| `EPCHANGED` | 2 | EP changed flag | `newhex.s:514: EPCHANGED` |
| `AFFORD-<n>` | 2 | Player can afford amount `<n>` | `nforest.s:407: AFFORD-1` |
| `GOTORE-<n>` | 1 | "Go to record"? numeric check (unverified) | `mine.s:530: GOTORE-100` |
| `Choice`, `CHOICE` | 66 (48/18) | Dialogue choice result (also used in `SWITCH`) | `ash.s:79: SWITCH Choice` |
| `MenuExit`, `MENUEXIT` | 61 (60/1) | Dialogue choice loop exit flag | `ash.s:62: WHILE !MenuExit` |
| `CREDITSPAUSED`, `CREDITSSKIP` | 1 each | Epilogue credit control states | `wsoul.s:317: WHILE !CREDITSPAUSED && !CREDITSSKIP` |

Naming warning: predicate arguments can themselves contain hyphens.
`market1.s:531: IF INAREA-P-behind-bar` contains 4 hyphen-separated parts but
means `INAREA` with character `P` and area `behind-bar`. A parser needs a
known-argument-count rule or split-from-left plus "rest is one name" rule per
predicate.

### 4.3 Timer tokens in `VIG` conditions

| Token | Occurrences | Inferred meaning (verify in Phase 2.2) |
|---|---:|---|
| `ONEMIN` / `OneMin` | 5 | one-minute poll tick |
| `TENSEC` | 31 | ten-second poll tick |
| `FIVESEC` | 100 | five-second poll tick |
| `HALFSEC` | 32 | half-second poll tick |
| `ONESEC` | 137 | one-second poll tick |
| `TENTHSEC` | 4 | tenth-second poll tick |
| `FALSE` | 358 | never auto-fire; callable routine |

`FALSE` is a constant. No active `TRUE` was found. Timer tokens can be combined
with `&&`, `||`, and parentheses, as shown in `common.s:486`.

### 4.4 `SWITCH` value forms

| Form | Uses | Inferred meaning (verify in Phase 2.2) |
|---|---:|---|
| `RAND-<n>` | 263 | uniform integer 0..n-1 (inferred from `CASE 0..n-1` blocks) |
| `Choice` / `CHOICE` | 66 | last dialogue choice index from `GetChoice` |
| `FLAG-<var>` | 14 | current integer value of variable `<var>` |

---

## 5. Variables, Flags, and Value Forms

### 5.1 Variable/flag prefixes

Counts below come from identifiers used directly after `Add`, `Remove`, `Set`,
`AddTo`, and `AwardEP`; each call is counted once per occurrence.

| Prefix | Uses in state commands | Inferred role (verify in Phase 2.2) | Examples |
|---|---:|---|---|
| `gt_` | 1,060 | level/temporary global flags and counters | `gt_PLACED_ALVARIS`, `gt_ALVARIS_TRAP_TIMER`, `gt_MINE_TIMEOUT` |
| `gd_` | 424 | level setup / one-shot story flags | `gd_SETUP_CHARACTER_LIST`, `gd_WEATHER_TYPE`, `gd_RUN_STARTUP` |
| `xp_` | 278 | experience-award values, configured by `Set` in `xp.s` | `xp_FOUND_BLOODMASTER`, `xp_HEXSTONE_FAITH` |
| `gg_` | 197 | puzzle/global counters and generic flags | `gg_P1`, `gg_FX_Cycle`, `gg_BELL_RINGS`, `gg_INITIAL_SETUP` |
| `co_` | 98 | conversation/dialogue topic flags | `co_THEGUILD`, `co_ASH`, `co_LORDCRUX`, `co_THEHEX` |
| `mj_` | 86 | major plot/journal progression flags | `mj_DEFEAT_LIGHTSTEALER`, `mj_FREED_FARMERS`, `mj_BEEN_TO_HEX` |
| `f_` | 81 | story/character flags | `f_CRUX_DEAD`, `f_ANDRUS_DEAD`, `f_REMOVED_DOVE` |
| `ce_` | 55 | conversation/event memory flags | `ce_ASH`, `ce_ANDRUS`, `ce_RAAL` |
| `DEMO_` | 18 | demo/debug state flags | `DEMO_BLANDS_2`, `DEMO_BLOOD_A`, `DEMO_GTHOR` |
| `hp_` | 8 | character/object HP variables used as comparison values | `hp_GARGOMON`, `hp_LIGHTSTEALER` |
| `gk_` | 1 | single special flag | `gk_BARTSEENCASKET` (faith1.s) |

Other identifier families seen in arguments and predicates (not state flags):
- Character IDs: `P` (player, also `p`), `ASH`, `ALLIS`, `BANE`, `BARTH`,
  `RR_GARD_G_1`, `BLAND_EVIL_03`, `SLAVER_BEAST_1`, `U`-prefixed and
  area-prefixed IDs.
- Position IDs: `p`-prefixed (`pASH_EXIT`, `pALVARIS_BY_TOMB`, `pP_START`,
  `pDI_DK_1`), teleport IDs (`BI_MAIN_IN`, `BD_TOWER_IN`, `DI_ENTRANCE`),
  `FS_HEXSTONE`.
- Animation capture IDs: `cM_` (`cM_POINT`, `cM_HEWING_STONE`, `cM_GUARD_STAND1`)
  and `cF_` (`cF_V16_DANCE_AROUND_POINT1`).
- Object IDs: lowercase words (`bloodmaster`, `ashs_key`, `casket`,
  `smelly_orb`, `diingot`, `ar_ltr_cl_brig`).
- Sound/music IDs: `*.WAV`/`*.wav`, sometimes `xx` placeholders
  (`IG_218xx.WAV`). Music names include `MUSIC03.WAV`, `rpg25.wav`.
- Dialogue line IDs: lowercase letter+digits (`as0001`, `xx0004`, `ha003a`,
  `vw0002`), quest IDs `qlNNN`, `qltNNN`, `qlbNNN`, message/prompt IDs
  `t_...`, `m_...`, `tx....`, profile IDs `Scitizen_Ash`, `mbloodkin_renya`.

### 5.2 Flag and variable operations

- **Boolean flags:** `Add <flag>` sets true; `Remove <flag>` clears. Most flags
  are tested directly by name in conditions (`IF !gt_PLACED_ALVARIS`).
  `ClearFlags` is a global/demo clear (106 uses in `demo.s`).
- **Integer variables:** `Set <var> <int>` assigns; `AddTo <var> <int>` adds a
  signed delta. Examples:
  - `altomb4.s:20: Set gt_ALVARIS_TRAP_TIMER 1`
  - `barrowin.s:603: AddTo gg_FX_Cycle 1`
  - `common.s:2092: AddTo gg_BELL_RINGS -1`
  - `xp.s:14-78`: `Set xp_* <int>` defines award amounts (values 5..1500).
- **Comparison values:** `=`, `<`, `>` compare variables with integers:
  `gg_P1=1`, `gt_BLOODLAND_PROGRESS<20`, `gg_FX_Cycle>4`,
  `gg_FX_CHIMERA_DEATH<4`.
- **Mode words:** `TRUE`/`FALSE` for `Widescreen`; `On`/`Off` for
  `PlayerControl`; `run`/`walk` for walk type; `good`/`bad` for `SetGoodBad`;
  `BUYSELL`/`IDENTIFY`/`REPAIR`/`GIVETAKE` for `ShopPanel`; `mcap` optional
  third argument for `PlaceC`; `dontplay` in `TDCapture`; `notify`/`Notifies`
  notification clauses.
- **Anomalous `Add`:** `eriv.s:904: Add gt_HAA401 HAMMER.BIN` is the only
  two-argument `Add`. All other 1,202 uses have one argument. Possibly a
  script typo or an undocumented name argument.

### 5.3 Experience and quest data

- `xp.s` defines xp_* values with `Set xp_<EVENT> <points>`. `AwardEP <xp_var>`
  grants the configured value; `ChangeXP <char-id> <xp_var>` is a one-off
  (`dhex2.s:114`).
- Quest log triplets: `QLAdd qlNNN qltNNN qlbNNN` (quest ID, title ID, body
  ID); `QLAddScroll` (same arguments, scroll origin flag); `QLRemove qlNNN`
  (marks the entry completed in place); `QLDelete qlNNN` (unlinks the entry).
  Entry state is `field_a` (`1` active, `0` completed) and the origin flag is
  `field_b` (`0` for `QLAdd`, `1` for `QLAddScroll`).

---

## 6. Command Catalogue

Conventions: the catalogue has 281 rows: 12 control keywords, 2 comment-like
directives (`<<`, `REM`), and 267 action commands. Every case-folded first-token
name observed in the 69 files appears exactly once. Command names are shown in
their most frequent original spelling; other case spellings appear in
parentheses and map to the same case-insensitive name (47 rows list variants).
"Uses" is the exact count across all 69 files. "Arg count variants" lists
`argument-count:uses` from whitespace tokenization. "Observed syntax" records
argument slots and forms seen in the corpus. "Inferred semantics" is deduced
from command names, arguments, and surrounding scripts; it is not
engine-verified and requires Phase 2.2 confirmation against `SoulbringeVC.exe`
(section 8 tracks the open points). Examples are real `file:line: text`
citations; long lines are truncated after the relevant tokens.

### Structure and control flow (14 names)

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `<<` | 4 | 4:2, 6:1, 8:1 | <arbitrary text> >> | Legacy comment-like line form. 4 occurrences; each line starts with << and ends with >>. Text inside is not tokenized as code by this survey. Likely old comment delimiter or disabled-line marker (unverified). | `guild.s:280: << PlaySFXPerson ?bloodkin?scream?.wav CAP_BK_1 >>`; `thard.s:653: << *** needs camera work *** >>` |
| `CASE` (variants: CASE, case) | 1426 | 1:1426 | <integer> | Case label inside SWITCH. All observed labels are non-negative integers; labels may be empty and consecutive. | `altomb4.s:155: CASE 1` |
| `DEFAULT` | 16 | 0:16 | (no arguments) | Optional default label inside SWITCH (16 uses). Always appears after CASE labels. | `diamond.s:675: DEFAULT` |
| `ELSE` (variants: ELSE, else) | 612 | 0:612 | (no arguments) | Alternative branch of the innermost IF block. | `ash.s:12: ELSE` |
| `END` | 1093 | 0:1093 | (no arguments) | Closes the nearest SETUP or VIG block (1093 uses = 58 SETUP + 1035 VIG). | `altomb4.s:23: END` |
| `ENDIF` | 1708 | 0:1708 | (no arguments) | Closes IF. | `altomb4.s:21: ENDIF` |
| `ENDSWITCH` | 343 | 0:343 | (no arguments) | Closes SWITCH. | `altomb4.s:295: ENDSWITCH` |
| `ENDWHILE` (variants: ENDWHILE, endwhile) | 95 | 0:95 | (no arguments) | Closes WHILE. | `ash.s:196: ENDWHILE` |
| `IF` | 1708 | 1:1417, 3:183, 5:76, 7:12, 9:1, 11:16, 15:2, 25:1 | <boolean-expression> | Conditional block opener. Expression is the rest of the line. Closed by ENDIF; optional ELSE section. No ELSEIF keyword exists. | `altomb4.s:7: IF !gt_PLACED_ALVARIS`; `altomb4.s:157: IF INAREA-P-TRAP_01 && !ISDEAD-P` |
| `REM` | 4 | 3:1, 4:1, 6:2 | <arbitrary text> | Legacy REM comment line. 4 occurrences, whole line only. Likely ignored like a comment. | `eriv.s:942: REM *** Interactions ***`; `market1.s:391: REM				*** Vignette Variables ***` |
| `SETUP` | 58 | 0:58 | (no arguments) | Block opener. Defines the file's setup body; runs when the script is loaded. Closed by END. Appears 58 times in 58 files. | `altomb4.s:5: SETUP` |
| `SWITCH` | 343 | 1:343 | <switch-expression> | Multi-way branch opener. Observed expressions are Choice, FLAG-<var>, and RAND-<n>. Closed by ENDSWITCH. | `altomb4.s:154: SWITCH FLAG-gt_ALVARIS_TRAP_TIMER` |
| `VIG` | 1035 | 2:618, 4:124, 6:130, 8:83, 10:36, 12:20, 14:13, 16:7, 18:2, 20:1, 22:1 | <Name> <condition...> | Block opener for a vignette or callable routine. Name is the first argument; all remaining tokens on the line form a boolean condition. Condition FALSE means the body is not polled and is called with RunS or TryToRunS. Other conditions are timer or event predicates. | `altomb4.s:25: VIG TempSetup FALSE`; `altomb4.s:114: VIG DisableTraps MSG-iDISARM && gt_ALVARIS_TRAP_TIMER` |
| `WHILE` (variants: WHILE, while) | 95 | 1:93, 3:1, 15:1 | <boolean-expression> | Loop block opener. Condition is the rest of the line. Closed by ENDWHILE. Used for dialogue choice loops and credit/waits. | `ash.s:62: WHILE !MenuExit`; `wsoul.s:317: WHILE !CREDITSPAUSED && !CREDITSSKIP` |

### Flow, state, and script orchestration

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `Add` | 1203 | 1:1202, 2:1 | <flag> [extra] | Set a named boolean flag (1 occurrence has a second argument: eriv.s:904 Add gt_HAA401 HAMMER.BIN; meaning unverified, possibly a typo). | `altomb4.s:8: Add gt_PLACED_ALVARIS`; `eriv.s:904: Add gt_HAA401 HAMMER.BIN` |
| `AddTo` | 141 | 2:141 | <variable> <integer> | Add an integer delta to a numeric variable. Negative deltas are used (e.g. -1, -10). | `barrowin.s:603: AddTo gg_FX_Cycle 1` |
| `ChangeXP` | 1 | 2:1 | <character-or-id> <xp-var> | Change experience related to a character using an xp_* variable (single use, dhex2.s:114). | `dhex2.s:114: ChangeXP Mdemon_Tamaran xp_D2_TAMARAN` |
| `ClearFlags` | 106 | 0:106 | (no arguments) | Clear flags (all script flags or demo flags). Used heavily in demo.s. Exact scope unverified. | `demo.s:31: ClearFlags` |
| `gameover` | 2 | 0:2 | (no arguments) | Trigger game over sequence; used in newhex.s:147 and wsoul.s:362. | `newhex.s:147: gameover` |
| `LoadScript` | 10 | 1:10 | <filename.s> | Load another script file from the script directory. setup.s loads macros, chars, doors, shops, demo, common, hexstns, xp, and hcompass. | `eriv.s:11: LoadScript	setup.s` |
| `PleaseSteveDontMessWithTheLightingAfterThisVignette` | 4 | 0:4 | (no arguments) | Joke-named no-argument helper. Appears where lighting/camera control is restored; exact engine behavior unverified (likely restores lighting/camera after vignette). | `common.s:426: PleaseSteveDontMessWithTheLightingAfterThisVignette` |
| `RememberEP` | 1 | 0:1 | (no arguments) | Epilogue-related: remember current EP state (unverified; used in newhex.s:687 near UUSay). | `newhex.s:687: RememberEP` |
| `Remove` (variants: Remove, remove) | 454 | 1:454 | <flag> | Clear a named boolean flag or generic flag. | `altomb4.s:134: Remove gt_ALVARIS_TRAP_TIMER` |
| `RunS` (variants: RunS, Runs) | 372 | 1:372 | <vignette-name> | Invoke the body of a named VIG block immediately. Case-insensitive command spelling (RunS/Runs). 164 distinct target names; 1 target DR_GENERIC_FAIL has no visible VIG definition. | `ash.s:185: RunS Ash_Scarpers` |
| `Set` (variants: Set, set) | 354 | 2:354 | <variable> <integer> | Assign an integer value to a named variable. Observed values are integers; xp.s uses Set to configure xp_* award values. | `altomb4.s:20: Set gt_ALVARIS_TRAP_TIMER 1` |
| `TryToRunS` | 6 | 1:6 | <vignette-name> | Attempt to invoke a named VIG block; likely runs only if not already active/completed. Exact gating unverified. | `newhex.s:458: TryToRunS CrucibusAnvilReady` |

### Characters, models, animations

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AddCharacter` | 897 | 2:897 | <char-id> <profile/type-id> | Register a named character with a profile/model type. 897 uses, almost all in chars.s. Examples: P P, K1 Tmonster_Kraken. | `chars.s:25: AddCharacter		P			P` |
| `AggressiveSpider` | 9 | 1:9 | <char-id> | Make a spider character aggressive. | `hadesrim.s:12: AggressiveSpider	HR_SPIDER_1` |
| `AttackDemo` | 10 | 1:8, 2:2 | <char-id> [target-id] | Play an attack demo/action for a character, optional target (argc 1 or 2). | `emoors.s:946: AttackDemo A_SQUAD_GUARD`; `emoors.s:814: AttackDemo WM_BRIG_1 P` |
| `AttackDemo2` | 153 | 1:153 | <char-id> | Play attack demo variant 2 for a character. | `ash.s:173: AttackDemo2 FOS_ASSN_M` |
| `CanBeHit` | 2 | 1:2 | <char-id> | Allow a character to be hit (likely re-enables targeting/damage). | `efens.s:593: CanBeHit P` |
| `CannotBeHit` | 3 | 1:3 | <char-id> | Prevent a character from being hit. | `efens.s:588: CannotBeHit P` |
| `ClearCharList` | 1 | 0:1 | (no arguments) | Reset the character registration list; called once in chars.s:18 before AddCharacter blocks. | `chars.s:18: ClearCharList` |
| `ClearDamaged` | 20 | 1:20 | <char-id> | Clear the damaged flag/state of a character. | `dhex2.s:10: ClearDamaged SKORN` |
| `FreezeC` | 186 | 1:186 | <char-id> | Freeze a character in place. | `barrowin.s:12: FreezeC HORATH` |
| `HealCharacter` | 2 | 1:2 | <char-id> | Heal a character (e.g. HealCharacter P). | `moon.s:1237: HealCharacter P` |
| `KillC` | 325 | 1:325 | <char-id> | Kill a character. | `altomb4.s:79: KillC ALVARIS` |
| `MakeInvisible` | 11 | 1:11 | <char-id> | Make a character invisible. | `hadesrim.s:98: MakeInvisible BKSTAT_1` |
| `MakeVisible` | 1 | 1:1 | <char-id> | Make a character visible. | `talen.s:165: MakeVisible P` |
| `MeleeAttack` | 40 | 1:40 | <char-id> | Make a character perform a melee attack. | `blood.s:636: MeleeAttack BANE` |
| `MeleeAttackBLands` | 59 | 1:59 | <char-id> | Bloodlands-specific melee attack action for a character. | `blands.s:279: MeleeAttackBLands BLAND_EVIL_03` |
| `MoveC` | 204 | 2:181, 3:23 | <char-id> <pos-id> [run] | Move a character to a named position, optionally with walk type run. | `altomb4.s:86: MoveC P pALVARIS_BY_TOMB`; `ash.s:180: MoveC ASH pASH_EXIT run` |
| `MoveC_1tel` (variants: MoveC_1Tel, MoveC_1tel) | 37 | 3:27, 4:10 | <char-id> <target/teleport-id> <pos-id> [run] | Teleport-like move: character, target/portal identifier, destination position, optional run. 3 or 4 arguments. Exact difference from MoveC unverified. | `barrowin.s:158: MoveC_1tel TALOS BI_MAIN_IN pTALOS_LEAVE`; `blood.s:510: MoveC_1Tel P		BD_TOWER_IN p5_P run` |
| `MoveCDir` | 298 | 2:292, 3:6 | <char-id> <pos-id> [run] | Move a character directly to a named position, optionally with run. | `altomb4.s:122: MoveCDir P pP_BY_PLINTH`; `dhex2.s:65: MoveCDir SKORN pSKORN2 run` |
| `PlaceC` (variants: PlaceC, placec) | 1554 | 2:1540, 3:14 | <char-id> <pos-id> [mcap] | Place or respawn a character at a named position. Optional third argument mcap in 14 uses (e.g. PlaceC HORATH pHORATH_BODY mcap). | `altomb4.s:10: PlaceC		RR_GARD_G_1 pG1`; `barrowin.s:11: PlaceC  HORATH          pHORATH_BODY mcap` |
| `RemoveC` | 358 | 1:358 | <char-id> | Remove a character from the world. | `barrowex.s:53: RemoveC TALOS` |
| `ResetStats` | 88 | 1:88 | <char-id> | Reset a character's stats to initial values. | `barrowin.s:691: ResetStats PUZZLE_DUDE_1` |
| `SequenceLoops` | 84 | 1:84 | <char-id> | Set the character's animation/action sequence to loop. | `barrowex.s:12: SequenceLoops           BX_REV_SOLDIER_1` |
| `SequenceRandomlySelects` | 225 | 1:225 | <char-id> | Set the character's animation/action sequence to select randomly. | `barrowin.s:28: SequenceRandomlySelects   BARROW_UNDEAD_1` |
| `SetCharSet` (variants: SetCharSet, setcharset) | 234 | 2:234 | <script-or-map> <charset-id> | Associate a script/map key with a character-set identifier (234 calls, mostly in chars.s). | `chars.s:1144: SetCharSet	altomb4	A41` |
| `SetGoodBad` | 75 | 1:6, 2:69 | <char-id> [good\|bad] | Set alignment/team side. Two-arg form uses good or bad (case-insensitive values observed); one-arg form (6 uses) defaults to some side, unverified which. | `thard.s:90: SetGoodBad			THARD_GUARD_1`; `faith.s:1360: SetGoodBad BARTH bad` |
| `SetHP` | 88 | 2:88 | <char-id> <integer> | Set a character's hit points. | `altomb4.s:11: SetHP		RR_GARD_G_1 250` |
| `SetMCap` | 21 | 4:21 | <char-id> <mocap-id> <integer> <freeze\|run> | Configure motion capture override for a character (chars.s only). | `chars.s:1110: SetMCap		SB_SKEL_1		cM_RISE_LIKE_ZOMBIE3	1	run` |
| `SetPCModel` | 5 | 1:5 | <model-id> | Set the player character model (e.g. PCstage1, PCstage5). | `eriv.s:21: SetPCModel				PCstage1` |
| `SetWalkType` | 55 | 2:55 | <char-id> <run\|walk> | Set default walk/run mode. Values run/walk observed in upper and lower case. | `blands.s:847: SetWalkType BANE walk` |
| `StaticMeleeAttackBLands` | 14 | 1:14 | <char-id> | Static (stationary) Bloodlands melee attack for a character. | `blands.s:286: StaticMeleeAttackBLands BLAND_EVIL_07` |
| `StealAllPlayersEquipmentAndPlaceAt` | 1 | 1:1 | <pos-id> | Strip all equipment from the player and place it at a position/object (lilith.s:24). | `lilith.s:24: StealAllPlayersEquipmentAndPlaceAt pEQUIP` |
| `StopC` | 67 | 1:67 | <char-id> | Stop the character's current action/movement. | `barrowin.s:91: StopC   P` |
| `swapmodel` (variants: SwapModel, swapmodel) | 374 | 2:374 | <char-id> <model-id> | Swap the model of an existing character/object (374 uses; e.g. swapmodel will charon, SwapModel HAMMER Hammer5). | `common.s:1279: swapmodel will     charon` |
| `UnFreezeC` (variants: UnFreezeC, UnfreezeC) | 185 | 1:185 | <char-id> | Unfreeze a frozen character. | `barrowin.s:202: UnFreezeC BARROW_SKEL_1` |
| `WaitUntilDamaged` | 1 | 1:1 | <char-id> | Yield/wait until the given character is damaged (eriv.s:58). | `eriv.s:58: WaitUntilDamaged		ER_BRIG_2` |

### AI, movement, combat, controls

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AddControl` | 1470 | 2:189, 3:995, 4:158, 5:14, 6:91, 7:16, 8:6, 9:1 | <char-id> <action-command> [args...] | Attach/queue a scripted action from the embedded control command vocabulary (see section 3.4) to a character. 1470 uses; argc varies with nested command. | `altomb4.s:13: AddControl	RR_GARD_G_1 AttackDemo2`; `ash.s:45: AddControl P LookAtTurn ASH` |
| `AddFilter` | 141 | 2:57, 3:40, 5:44 | <char-id> <filter-kind> [args...] | Add a filter condition to a character. Kinds: DontGoFarFrom, FilterToStart, KeepPositionD, CompletesOnDamaged, Timeout, CompletesOnSightOfPlayer. | `diamond.s:539: AddFilter   DI_MINER_1	CompletesOnDamaged`; `blands.s:936: AddFilter BANE Timeout 25` |
| `Capture` | 502 | 2:497, 5:1, 10:4 | <char-id> <anim-id> [notify <ms> <script> \| Notifies <count> <ms> <script> ...] | Play a captured animation on a character, optionally firing named script notifications at millisecond offsets (5-arg notify form or 10-arg Notifies form; e.g. jake.s:434, blands.s:994). | `altomb4.s:130: Capture P cM_POINT`; `jake.s:434: Capture P cM_OBJ_FROM_BKPK_2H_TABLE_PLACE notify 550 DropCasket` |
| `DelayControl` | 23 | 3:23 | <char-id> <integer> <integer> | Delay a character's control processing by numeric parameters (exact units unverified). | `blands.s:294: DelayControl BANE 2 0` |
| `DrawSword` | 1 | 1:1 | <char-id> | Make a character draw its sword. | `lilith.s:383: DrawSword LILITH` |
| `DrawSwordRemember` | 10 | 0:10 | (no arguments) | Draw sword and remember the previous state for later restore. | `altomb4.s:145: DrawSwordRemember` |
| `Engage` | 82 | 2:2, 3:80 | <char-id> <target-id> [priority-or-range] | Direct a character to engage a target, optional numeric parameter (2-arg form also exists). | `newhex.s:223: Engage P HEX_KEEPER`; `ash.s:44: Engage P ASH 300` |
| `EngageAndFace` | 125 | 2:123, 3:2 | <char-id> <target-id> [integer] | Engage and face a target, optional numeric argument. | `constep.s:166: EngageAndFace   P   ALLIS`; `faith.s:1095: EngageAndFace ELRIC P 600` |
| `EngagePoint` | 148 | 3:148 | <char-id> <pos-id> <integer> | Engage toward a named point with a numeric parameter (e.g. 500). | `altomb4.s:12: EngagePoint	RR_GARD_G_1 pALVARIS_BY_TOMB 500` |
| `Face` | 7 | 2:7 | <char-id> <target-id> | Face one character toward another. | `manorext.s:108: Face P LAEN` |
| `Filter` | 58 | 3:12, 4:8, 5:19, 6:19 | <char-id> <filter-kind> [kind-args...] <action-command> [args...] | Inline filter+action. Examples: Filter P Timeout 10 Engage BANE 500; Filter NF_BRIG_3 FailCompletes LookAtTurn P. Argument count 3..6. | `monex.s:214: Filter		MON_BAD_1 CompletesOnDamaged Wander`; `blands.s:732: Filter BLAND_EVIL_15 Timeout 20 AttackDemo2` |
| `Follow` | 9 | 2:9 | <char-id> <target-id> | Make a character follow a target. | `manorext.s:151: Follow LAEN P` |
| `LookAt` | 19 | 2:19 | <char-id> <target-id> | Make one character look at another. | `market1.s:212: LookAt			BARTH	WILL` |
| `LookAtFollow` | 5 | 2:5 | <char-id> <target-id> | Look at and follow a target. | `market1.s:330: LookAtFollow	WILL	LAEN` |
| `LookAtTurn` (variants: LookATTurn, LookAtTurn, LookatTurn) | 158 | 2:158 | <char-id> <target-id-or-pos> | Turn to look at a target/position. | `altomb4.s:60: LookAtTurn ALVARIS P` |
| `LookAtTurnFollow` (variants: LookATTurnFollow, LookAtTurnFollow) | 79 | 2:79 | <char-id> <target-id> | Turn to look at and follow a target. | `ash.s:46: LookAtTurnFollow ASH P` |
| `PushControl` | 9 | 1:9 | <char-id> | Push the character's current control state, saved for later PopControl. | `emoors.s:394: PushControl				WM_BRIG_HUNT_3` |
| `RestrictedWanderButAttackOnSight` | 129 | 1:129 | <char-id> | Wander within restricted area but attack on sight. | `barrowex.s:25: RestrictedWanderButAttackOnSight  BX_REV_SOLDIER_2` |
| `SwitchOnSightOfPlayer` (variants: SwitchOnSightOfPLayer, SwitchOnSightOfPlayer) | 328 | 2:259, 3:69 | <char-id> <action-command> [args...] | Replace the character's action when it sees the player, using embedded control command vocabulary (e.g. AttackDemo2, LookAtTurnFollow P, RunAwayFrom P, SetScriptFlagControl flag). | `barrowex.s:13: SwitchOnSightOfPlayer   BX_REV_SOLDIER_1        AttackDemo2`; `barrowin.s:29: SwitchOnSightOfPlayer   BARROW_UNDEAD_1 SetScriptFlagControl    gd_BARROW_BOYS_ATTACK` |
| `TDCapture` | 12 | 6:8, 13:4 | <char-id> <anim-id> <pos-id> <n> <n> [dontplay \| notify <ms> <script> \| notifies <count> <ms> <script> ...] | Timed/positioned capture animation; 6-arg form ends with dontplay (faith.s:822-829), 13-arg form adds notify/notifies list (eriv.s:611). | `faith.s:822: TDCapture FEST_FARMER_1 cF_V16_DANCE_AROUND_POINT1 pDANCE151 100 9 dontplay`; `eriv.s:611: TDCapture       P cM_RING_BELL2   pRING_BELL 120 9 notifies 3 150 AllisBellRing 190 AllisBellRing 230 AllisBellRing` |
| `UnDrawSword` | 2 | 1:2 | <char-id> | Make a character put away its sword. | `faith.s:39: UnDrawSword BARTH` |
| `UnDrawSwordRemember` | 55 | 0:55 | (no arguments) | Put sword away and remember state. | `altomb4.s:117: UnDrawSwordRemember` |
| `UUCameraComplete` | 58 | 0:58 | (no arguments) | Signal that a camera action is complete (58 uses). | `barrowin.s:395: UUCameraComplete` |
| `UUComplete` (variants: UUComplete, UUcomplete) | 504 | 1:501, 2:3 | <char-id> [integer] | Complete/release a character's action/use state; optional integer (e.g. UUComplete BANE 100). 504 uses. | `altomb4.s:88: UUComplete P`; `blands.s:198: UUComplete BANE 100` |
| `Wander` | 162 | 1:162 | <char-id> | Set a character to wander. | `dhex1.s:68: Wander DHEX_EVIL_01` |
| `WanderInRectangle` | 5 | 3:5 | <char-id> <pos-a> <pos-b> | Wander within rectangle defined by two named corners. | `revcamp.s:54: WanderInRectangle PIT_BEAST_1 pPITC1 pPITC2` |
| `WanderNotFar` | 104 | 1:20, 3:84 | <char-id> [min max] | Set a character to wander near its start, with optional 1-arg form or 3-arg form with two numeric limits (e.g. 3 6). | `market.s:56: WanderNotFar THARD_MAD_MER_4`; `dune.s:23: WanderNotFar MIND_SLAYER_2 3 6` |

### Dialogue, choices, messages, profiles

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AddChoice` (variants: AddChoice, Addchoice) | 395 | 2:395 | <choice-index> <text-id> | Add a selectable dialogue option. Text ID is a dialogue string key (tx....). Index 0 is used for the exit option (e.g. AddChoice 0 tx0003). | `ash.s:67: AddChoice 1 tx0097` |
| `CachePortrait` | 144 | 1:144 | <filename.bin> | Preload/cache a portrait file (e.g. PC1.BIN, SKELETON.BIN). | `altomb4.s:33: CachePortrait SKELETON.BIN` |
| `ChangeProfilePortrait` | 5 | 2:5 | <char-id> <filename.bin> | Change a character's portrait filename. | `eriv.s:22: ChangeProfilePortrait P	PC1.BIN` |
| `ChangeProfileToIdentified` | 75 | 1:75 | <profile-id> | Switch a character's profile to an identified named profile (e.g. Scitizen_Ash). | `altomb4.s:59: ChangeProfileToIdentified Sbloodkin_Alvaris` |
| `ChangeProfileToNotDestiny` | 10 | 1:10 | <profile-id> | Switch a character profile to a not-destiny variant (e.g. mbloodkin_renya). | `blood.s:659: ChangeProfileToNotDestiny bbloodkin_bane` |
| `ClearChoices` | 65 | 0:65 | (no arguments) | Clear the current choice list. | `ash.s:63: ClearChoices` |
| `GetChoice` | 65 | 1:57, 2:8 | <char-id> [portrait.bin] | Display choices and wait for/select player choice; optional portrait filename. Result is consumed by SWITCH Choice. | `ash.s:77: GetChoice ASH`; `faith.s:1496: GetChoice BARTH BARTH5.BIN` |
| `GiveSightOfPlayerTo` | 141 | 1:141 | <char-id> | Give a character the ability to see/know the player (AI sight trigger). | `barrowin.s:281: GiveSightOfPlayerTo	BARROW_GARG_1` |
| `HideTeleportNames` | 1 | 0:1 | (no arguments) | Hide teleport destination names. | `faith.s:1039: HideTeleportNames` |
| `Message` (variants: Message, message) | 120 | 1:2, 2:118 | <"text"> [duration] | Show debug/on-screen message with quoted string, optional numeric duration (seconds?). One-arg form omits duration (2 uses). | `common.s:1265: Message "IF YOU CAN READ THIS THEN THERE ARE NO PROBLEMS LOADING ANY OF THE CHARACTER SETS"`; `blands.s:160: Message "These characters could be anywhere after that last battle..." 10` |
| `MessagePumpLongGreen` | 3 | 1:3 | <integer> | Message-pump/status display with numeric argument (e.g. 223). Semantics unverified. | `moon.s:1236: MessagePumpLongGreen 223` |
| `MessagesOff` | 58 | 0:58 | (no arguments) | Disable debug messages. | `common.s:2052: MessagesOff` |
| `MessagesOn` | 58 | 0:58 | (no arguments) | Enable debug messages. | `common.s:2057: MessagesOn` |
| `PostMsg` (variants: PostMSG, PostMsg) | 144 | 1:144 | <topic-id> | Post a message/topic event (e.g. t_RA_ALVARIS); conditions can test MSG-<id>. | `altomb4.s:106: PostMsg t_RA_ALVARIS` |
| `QuickSay` | 198 | 1:130, 2:68 | <line-id> [portrait.bin] | Speak a dialogue line without full camera/pause treatment (inferred quick variant). 198 uses. | `ash.s:124: QuickSay as0009`; `barrowin.s:114: QuickSay os0007 GARGSHMN.BIN` |
| `ResetChoice` | 63 | 0:63 | (no arguments) | Reset choice/MenuExit state before a choice loop (e.g. ash.s:61). | `ash.s:61: ResetChoice` |
| `Say` (variants: Say, say) | 1072 | 1:677, 2:395 | <line-id> [portrait.bin] | Speak a dialogue line by sound/text ID, optional portrait cache filename. 1 or 2 args; 1072 uses. | `altomb4.s:58: Say al0001`; `barrowin.s:184: Say os0017 GARGSHMN.BIN` |
| `SetChoiceToExit` | 17 | 0:17 | (no arguments) | Mark dialogue choice loop to exit (sets MenuExit, observed inside SWITCH branches). | `ash.s:188: SetChoiceToExit` |
| `ShowTeleportNames` | 1 | 0:1 | (no arguments) | Show teleport destination names. | `newhex.s:166: ShowTeleportNames` |
| `UnimportantSay` | 5 | 2:5 | <line-id> <portrait.bin> | Speak an unimportant/background dialogue line with portrait filename (5 uses in common.s). | `common.s:1125: UnimportantSay koeg03 SKORNDMN.BIN` |
| `UUSay` (variants: UUSay, UUsay) | 119 | 0:119 | (no arguments) | Likely signal UI/dialogue display completion or update after Say; 119 uses, no arguments, often follows Say sequences. Semantics unverified. | `ash.s:154: UUSay` |

### Inventory, economy, quests, keys

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `ActivateHexStone` | 35 | 1:35 | <name> | Activate a hex stone by name. | `hexstns.s:64: ActivateHexStone        FAITH` |
| `AddDoorKey` | 11 | 2:11 | <door-id> <key-object-id> | Associate a door with a key object (doors.s). | `doors.s:13: AddDoorKey	dallis			allis_key` |
| `AddHexStone` | 15 | 6:15 | <name> <element> <integer> <integer> <sound-or-id> <position-id> | Define a hex stone location (hexstns.s): name, element, two coordinates, ID, position. | `hexstns.s:8: AddHexStone     FAITH       earth       278 404 hs0001  FS_HEXSTONE` |
| `AwardEP` | 154 | 1:154 | <xp-variable> | Award experience points using an xp_* variable configured by Set in xp.s. | `altomb4.s:93: AwardEP xp_FOUND_BLOODMASTER` |
| `AwardOb` | 188 | 3:179, 4:9 | <char-id> <object-id> <"name"> [integer] | Award an object to a character/player with display name string; optional count/amount in 4-arg form (e.g. 20). | `altomb4.s:95: AwardOb P bloodmaster "hammer"`; `demo.s:1834: AwardOb P bolt "freebie" 20` |
| `AwardObjToContainerInBackpack` | 12 | 6:12 | <object-id> <"name"> <integer> <char-id> <container-id> <"container-name"> | Place an object in a container inside a character's backpack (6 args; demo.s only). | `demo.s:1807: AwardObjToContainerInBackpack ptn_mana_g "freebie" 1 P sack "freebag"` |
| `DeleteObjectsInBackpackWithID` (variants: DeleteObjectsInBackPackWithID, DeleteObjectsInBackpackWithID, DeleteObjectsinBackpackWithID) | 68 | 2:58, 3:10 | <char-id> <object-id> [integer] | Delete objects with the given ID from a character's backpack; optional count in 3-arg form (e.g. 1). | `altomb4.s:132: DeleteObjectsInBackPackWithID P alvaris_key`; `extras.s:76: DeleteObjectsInBackpackWithID P stake 1` |
| `DeleteObjectsInWorldWithID` | 8 | 1:8 | <object-id> | Delete objects with given ID from the world. | `blood.s:792: DeleteObjectsInWorldWithID bloodmaster` |
| `DelStock` (variants: DELSTOCK, DelStock) | 105 | 2:105 | <shop-id> <object-id> | Delete an item from a shop's stock. | `demo.s:1722: DelStock ELRI_SHOP	cloaks_book` |
| `DestroyHexCompass` | 5 | 1:5 | <position-id> | Remove/destroy a Hex Compass marker. | `barrowin.s:271: DestroyHexCompass pANVIL_SPOT` |
| `DoHexStone` | 15 | 1:15 | <name> | Perform hex stone travel/ritual action by name. | `hexstns.s:75: DoHexStone		FAITH` |
| `GainMP` | 15 | 2:15 | <char-id> <integer> | Increase magic points for a character. | `hexstns.s:67: GainMP P 1000` |
| `Gold+` | 13 | 2:13 | <char-id> <integer> | Add gold to a character/player. | `demo.s:1841: Gold+ P 1500` |
| `Gold-` | 3 | 2:3 | <char-id> <integer> | Subtract gold from a character/player. | `eriv.s:454: Gold-			P	1` |
| `HexCompass` | 131 | 1:131 | <position-id> | Register a Hex Compass destination marker (hcompass.s; 131 uses). | `hcompass.s:8: HexCompass FS_HEXSTONE` |
| `Identify` | 1 | 1:1 | <object-id> | Mark an object as identified (tortoise.s:822). | `tortoise.s:822: Identify smelly_orb` |
| `IdentifyObject` | 1 | 1:1 | <object-id> | Identify an object (nforest.s:580). Likely variant of Identify; difference unverified. | `nforest.s:580: IdentifyObject trinkets_book` |
| `Lock` | 34 | 1:34 | <char-or-object-id> | Lock a character/object interaction (diamond.s:375). | `diamond.s:375: Lock        BRAN` |
| `LooseOb` | 2 | 2:2 | <char-id> <object-id> | Make a character drop/loose an object. | `hadesrim.s:454: LooseOb NECRONOM ar_ltr_cl_ghst` |
| `MakeHeld` | 3 | 2:3 | <char-id> <object-id> | Put an object in a character's hand. | `faith.s:189: MakeHeld RENYA broadsword` |
| `QLAdd` | 101 | 3:101 | <quest-id> <quest-title-id> <quest-body-id> | Add a quest log entry, or update the same id in place; sets active state `field_a = 1` and origin `field_b = 0`. `QLAddScroll` uses the same arguments with `field_b = 1`. | `ash.s:131: QLAdd ql023 qlt023 qlb023` |
| `QLDelete` | 5 | 1:5 | <quest-id> | Unlink and remove a quest log entry from the list. | `faith.s:78: QLDelete ql007` |
| `QLRemove` (variants: QLRemove, QLremove) | 60 | 1:60 | <quest-id> | Mark a quest log entry completed in place (`field_a = 0`); the entry stays in the list with order, title, body, and `field_b` preserved. | `ash.s:93: QLRemove ql024` |
| `ReStock` | 4 | 3:4 | <shop-id> <object-id> <integer> | Restock an item quantity in a shop (4 uses). | `eriv.s:816: ReStock	HAMM_SHOP sl_arrow 10` |
| `Reveal` | 16 | 2:16 | <object-id> <container-or-target> | Reveal/hide? an object interaction (e.g. Reveal casket casket). Exact direction unverified. | `jake.s:241: Reveal casket casket` |
| `SetNoObjInLeftHand` | 2 | 1:2 | <char-id> | Remove any object from a character's left hand. | `faith.s:38: SetNoObjInLeftHand BARTH` |
| `SetObjInLeftHand` | 5 | 2:5 | <char-id> <object-id> | Attach an object to a character's left hand. | `demo.s:1778: SetObjInLeftHand HAMMER hammer` |
| `ShopPanel` (variants: SHOPPANEL, ShopPanel) | 47 | 5:47 | <shop-id> <integer> <integer> <keeper-id> <mode> | Open/configure shop UI. Observed modes: BUYSELL, IDENTIFY, REPAIR, GIVETAKE. Numeric args appear to be buy/sell modifiers (see shops.s comments). | `eriv.s:1063: ShopPanel	HAMM_SHOP	100		65		HAMMER			BUYSELL` |
| `SpellPanel` | 14 | 1:14 | <panel/category-id> | Open the spell screen for the named school (e.g. TRINKETS, STORMS). The session records a one-shot `SpellPanelState` request. | `newhex.s:965: SpellPanel TRINKETS` |
| `Stock` | 265 | 3:265 | <shop-id> <object-id> <integer> | Add stock quantity of an item to a shop. | `demo.s:1771: Stock	HEXK_SHOP corpses_rune 1` |
| `SwapObj` | 34 | 2:34 | <object-a> <object-b> | Swap/switch map object representations (newhex.s:30 SwapObj e_hades easel2). | `newhex.s:30: SwapObj e_hades easel2` |
| `Unlock` | 23 | 1:23 | <char-or-object-id> | Unlock a character/object (diamond.s:1029). | `diamond.s:1029: Unlock	BRAN` |

### Doors, teleport, weather, light, camera, debug toggles

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AddBigFire` | 63 | 2:63 | <x> <y> | Place a large fire effect at coordinate pair (integers). | `ash.s:25: AddBigFire 8718 28603` |
| `CamCentre` | 1 | 1:1 | <target> | Center camera on target (eriv.s:541). | `eriv.s:541: CamCentre		P` |
| `camcut` (variants: CAMCUT, CamCut, Camcut, camcut) | 218 | 1:210, 2:8 | <target> [integer] | Cut camera to target; optional integer parameter in 8 uses (e.g. camcut BANE 45, camcut p 220). | `altomb4.s:46: camcut cam3`; `blands.s:172: camcut BANE 45` |
| `camnlock` (variants: CamNLock, camnlock) | 19 | 1:19 | <integer> | Lock camera with numeric parameter (e.g. 90, 20). | `altomb4.s:119: CamNLock 90` |
| `campan` (variants: CAMPAN, CamPan, Campan, campan) | 134 | 1:134 | <target> | Pan camera toward a named target/position. | `altomb4.s:47: campan cam2` |
| `CueHail` | 1 | 2:1 | <integer> <integer> | Trigger hail cue with two integers (usually 0 0). | `common.s:473: CueHail     0   0` |
| `CueMist` | 17 | 2:17 | <integer> <integer> | Trigger mist cue with two integers. | `common.s:475: CueMist     0   0` |
| `CueRain` | 17 | 2:17 | <integer> <integer> | Trigger rain cue with two integers (e.g. 0 5). | `common.s:472: CueRain     0   0` |
| `CueSand` | 2 | 2:2 | <integer> <integer> | Trigger sand cue with two integers. | `common.s:476: CueSand     0   0` |
| `CueSnow` | 19 | 2:19 | <integer> <integer> | Trigger snow cue with two integers. | `common.s:474: CueSnow     0   0` |
| `CueWind` | 160 | 3:160 | <integer> <integer> <integer> | Trigger wind cue with three integers. | `common.s:664: CueWind 0	0	5` |
| `DisableTeleport` | 36 | 1:36 | <teleport-id> | Disable a named teleport. | `barrowin.s:48: DisableTeleport BI_ANVIL` |
| `EnableMover` | 1 | 1:1 | <mover-id> | Enable a mover (door/platform) by ID (barrowin.s:213). | `barrowin.s:213: EnableMover BI_MAIN_IN` |
| `EnableTeleport` | 6 | 1:6 | <teleport-id> | Enable a named teleport. | `dhex2.s:158: EnableTeleport D2_RW` |
| `Fade` | 7 | 2:7 | <integer> <integer> | Fade screen with level and time/step parameters (e.g. Fade 100 3). | `common.s:14: Fade 100 3` |
| `FreeCam` (variants: FREECAM, FreeCam, Freecam, freecam) | 54 | 0:54 | (no arguments) | Enter free camera mode (debug/cinematic). | `altomb4.s:44: freecam` |
| `IDoorClosed` (variants: IDoorClosed, IdoorClosed) | 86 | 1:86 | <door-id> | Close an interior door. | `blands.s:1040: IDoorClosed dBLOOD` |
| `IDoorLocked` (variants: IDoorLocked, IdoorLocked) | 85 | 1:85 | <door-id> | Lock an interior door. | `blood.s:69: IDoorLocked dBLOOD_TOWER` |
| `IDoorOpen` (variants: IDoorOpen, IdoorOpen) | 70 | 1:70 | <door-id> | Open an interior door. | `ash.s:146: IDoorOpen dash_1` |
| `NormalCam` (variants: NormalCam, normalcam) | 32 | 0:32 | (no arguments) | Return to normal camera mode. | `altomb4.s:103: normalcam` |
| `PalFade` | 1 | 1:1 | <color> | Palette fade; observed once with BLACK (demo.s:865). | `demo.s:865: PalFade BLACK` |
| `PhotoOff` | 19 | 0:19 | (no arguments) | Debug/photo mode off. | `barrowin.s:410: PhotoOff` |
| `PhotoOn` | 19 | 0:19 | (no arguments) | Debug/photo mode on (paired with PhotoOff). | `barrowin.s:390: PhotoOn` |
| `RDoorClosed` (variants: RDoorClosed, RdoorClosed) | 4 | 1:4 | <door-id> | Close an R door. | `blood.s:594: RDoorClosed dBLOOD_TOWER` |
| `RDoorLocked` | 4 | 1:4 | <door-id> | Lock an R door. | `barrowin.s:170: RDoorLocked dGARGOS` |
| `RDoorOpen` (variants: RDoorOpen, RdoorOpen) | 18 | 1:18 | <door-id> | Open a rotating/room door (naming inferred from R prefix; state commands observed). | `barrowin.s:214: RDoorOpen dGARGOS` |
| `RestoreInsideLightRadius` | 3 | 1:3 | <integer> | Restore inside light radius setting. | `faith.s:801: RestoreInsideLightRadius 0` |
| `RestoreOutsideLightRadius` | 3 | 1:3 | <integer> | Restore outside light radius setting. | `faith.s:802: RestoreOutsideLightRadius 0` |
| `SamplesOff` | 11 | 0:11 | (no arguments) | Disable audio sample playback. | `barrowin.s:629: SamplesOff` |
| `SamplesOn` | 11 | 0:11 | (no arguments) | Enable audio sample playback (debug toggle). | `barrowin.s:631: SamplesOn` |
| `SetCamMoveConstant` (variants: SETCAMMOVECONSTANT, SetCamMoveConstant, setcammoveconstant) | 79 | 0:1, 1:78 | [integer] | Set camera movement constant; optional integer (1-15 observed) or no argument once (wsoul.s:136). | `wsoul.s:136: setcammoveconstant`; `altomb4.s:45: setcammoveconstant 1` |
| `setcammovenormal` (variants: SetCamMoveNormal, setCammovenormal, setcammovenormal) | 46 | 0:39, 1:7 | [integer] | Reset camera movement to normal; optional integer override in 7 uses. | `altomb4.s:104: setcammovenormal`; `jake.s:217: SetCamMoveNormal 1` |
| `SetDoorSpeed` (variants: SetDoorSpeed, setdoorspeed) | 9 | 2:9 | <door-id> <integer> | Set speed of a specific door. | `barrowin.s:54: SetDoorSpeed dGargos 600` |
| `SetDoorSpeedAll` | 1 | 1:1 | <integer> | Set speed for all doors (doors.s:37). | `doors.s:37: SetDoorSpeedAll 300` |
| `SetInsideLightRadius` | 4 | 2:4 | <integer> <integer> | Set inside light radius parameters (e.g. 512 0, 1536 5). | `demo.s:1403: SetInsideLightRadius 512 0` |
| `SetLiquid` | 19 | 4:19 | <name> <integer> <integer> <integer> | Configure liquid surface: target name (ALL, WATER, newlava, etc.) + 3 integers. | `altomb4.s:29: SetLiquid ALL 1250 20 10` |
| `SetOutsideLightRadius` | 4 | 2:4 | <integer> <integer> | Set outside light radius parameters. | `demo.s:1404: SetOutsideLightRadius 1024 0` |
| `SetWaterAnimSpeed` | 5 | 1:5 | <integer> | Set water animation speed (mostly 0). | `altomb4.s:31: SetWaterAnimSpeed 0` |
| `SetWaterType` | 12 | 1:12 | <integer> | Set water type by integer (mostly 0). | `altomb4.s:30: SetWaterType 0` |
| `SetWeather` | 29 | 8:29 | <n> <n> <n> <n> <n> <n> <n> <n> | Configure weather with 8 integer parameters; almost all active calls are 0 0 0 0 0 0 0 0. | `altomb4.s:27: SetWeather  0 0 0 0 0 0 0 0` |
| `StartRecord` | 10 | 0:10 | (no arguments) | Start recording (debug/demo capture). | `blands.s:199: StartRecord` |
| `StopRecord` | 10 | 0:10 | (no arguments) | Stop recording. | `blands.s:443: StopRecord` |
| `UpdateWeather` | 1 | 0:1 | (no arguments) | Apply/update current weather state (common.s:479). | `common.s:479: UpdateWeather` |
| `UUDoorStill` (variants: UUDoorStill, UUdoorStill) | 8 | 1:8 | <door-id> | Mark/keep a door still for update/use (UUDoorStill). Semantics unverified. | `blood.s:563: UUDoorStill cof_1` |
| `UUFade` | 7 | 0:7 | (no arguments) | Signal UI/update fade completion (paired with Fade). | `common.s:15: UUFade` |
| `Widescreen` (variants: WideScreen, Widescreen, widescreen) | 532 | 1:532 | <TRUE\|FALSE> | Enable/disable widescreen cinematic bars. Case-insensitive boolean values observed. | `altomb4.s:42: Widescreen TRUE` |

### Visual effects

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `FX_BlueFire` | 5 | 1:4, 2:1 | <pos-id> or <x> <y> | Blue fire effect at a character/position ID or coordinate pair. | `barrowin.s:770: FX_BlueFire P`; `barrowin.s:1044: FX_BlueFire 24814 3790` |
| `FX_BlueFireGlow` | 14 | 1:14 | <pos-id> | Blue fire glow light effect at position ID. | `lilith.s:97: FX_BlueFireGlow pBLUE` |
| `FX_BombExplodes` | 2 | 1:2 | <pos-id> | Bomb explosion effect at position ID. | `diamond.s:1288: FX_BombExplodes pBLAST_DOOR` |
| `FX_BurnPerson` | 57 | 1:57 | <char-id> | Burn effect on a character. | `altomb4.s:158: FX_BurnPerson P` |
| `FX_Carran_head_appears` | 1 | 1:1 | <pos-id> | Special scripted effect: Carran head appears at position ID (jake.s). | `jake.s:437: FX_Carran_head_appears pCARRAN` |
| `FX_carran_head_explodes` | 1 | 1:1 | <pos-id> | Special scripted effect: Carran head explodes at position ID (jake.s). | `jake.s:445: FX_carran_head_explodes pCARRAN` |
| `FX_CircEffect` | 4 | 3:4 | <x> <y> <integer> | Circular effect at coordinate pair with third numeric parameter. | `barrowin.s:273: FX_CircEffect	36296	17850	300` |
| `FX_DustSnow` | 1 | 1:1 | <char-id> | Dust/snow puffs on a character. | `market1.s:362: FX_DustSnow		LAEN` |
| `FX_GreenFire` | 109 | 1:87, 2:22 | <char-id> or <x> <y> | Green fire effect at character or coordinate pair. | `altomb4.s:52: FX_GreenFire ALVARIS`; `misc1.s:26: FX_GreenFire        8917 3187` |
| `FX_HexStake` | 5 | 1:5 | <char-or-pos-id> | Hex stake effect on target. | `extras.s:73: FX_HexStake HS_KALDARATH` |
| `FX_HexStone` | 2 | 1:2 | <pos-id> | Hex stone visual effect at position. | `diamond.s:736: FX_HexStone pSLAVER_STONE` |
| `FX_Invisible` | 27 | 1:27 | <char-id> | Make character visually invisible (FX-level). | `altomb4.s:99: FX_Invisible P` |
| `FX_Lava` | 26 | 2:26 | <name> <integer> | Lava effect/frame on named target with numeric parameter. | `barrowin.s:980: FX_Lava a 321` |
| `FX_LockDoor` | 4 | 1:4 | <pos-id> | Lock-door effect at position ID. | `barrowin.s:172: FX_LockDoor pDOOR_TRAP` |
| `FX_Obelisk` | 1 | 1:1 | <pos-id> | Obelisk effect at position ID. | `obelisk.s:82: FX_Obelisk pEFFECT` |
| `FX_PrettyOrb` | 1 | 0:1 | (no arguments) | Pretty orb effect (tortoise.s). | `tortoise.s:687: FX_PrettyOrb` |
| `FX_PuzzleBurn` | 56 | 1:56 | <piece-id> | Barrown puzzle piece burn effect. | `barrowin.s:534: FX_PuzzleBurn p1A` |
| `FX_PuzzleFreeze` | 52 | 1:52 | <piece-id> | Barrown puzzle piece freeze effect. | `barrowin.s:539: FX_PuzzleFreeze p1A` |
| `FX_PuzzleManifest` | 44 | 1:44 | <piece-id> | Barrown puzzle piece manifest effect. | `barrowin.s:529: FX_PuzzleManifest p1A` |
| `FX_RainBeetles` | 1 | 0:1 | (no arguments) | Rain beetles effect (well.s:222). | `well.s:222: FX_RainBeetles` |
| `FX_RedFireGlow` | 10 | 1:10 | <pos-id> | Red fire glow at position ID. | `dhex2.s:38: FX_RedFireGlow D2_RW` |
| `FX_RevSpiritToPerson` | 6 | 3:6 | <char-id> <target-id> <integer> | Spirit transfer/revive effect from character to person with numeric parameter. | `hadesrim.s:633: FX_RevSpiritToPerson NECRONOM P 3` |
| `FX_RevSpiritToPosid` | 1 | 3:1 | <char-id> <pos-id> <integer> | Spirit transfer effect to position ID with numeric parameter. | `barrowin.s:1055: FX_RevSpiritToPosid GARGOS BI_MAIN_IN 0` |
| `FX_SkornDiesInAShowerOfGoreAndMulitcolouredSpiritsAndHisSoulIsSuckedInToTheHeartForever` | 1 | 1:1 | <char-id> | Unique joke-named cutscene effect for Skorn (87 characters, longest command token). | `wsoul.s:93: FX_SkornDiesInAShowerOfGoreAndMulitcolouredSpiritsAndHisSoulIsSuckedInToTheHeartForever SKORN` |
| `FX_SmellyOrb` | 1 | 0:1 | (no arguments) | Smelly orb effect (tortoise.s). | `tortoise.s:698: FX_SmellyOrb` |
| `FX_Sprinkle` | 44 | 1:44 | <char-id> | Sprinkle particle effect on character. | `blood.s:585: FX_Sprinkle LIGHTSTEALER` |
| `FX_Teleport` | 5 | 1:5 | <char-id> | Teleport visual effect on character. | `efens.s:591: FX_Teleport P` |
| `FX_Torch` | 176 | 3:176 | <x> <y> <z?> | Place torch effect at three integer coordinates (176 uses). | `dhex1.s:47: FX_Torch	12160 18304 1175` |
| `FX_UpgradeSword` | 3 | 0:2, 1:1 | [char-id] | Upgrade sword effect; 0 or 1 argument (LILITH). | `well.s:437: FX_UpgradeSword`; `lilith.s:387: FX_UpgradeSword LILITH` |
| `FX_Visible` | 10 | 1:10 | <char-id> | Make character visible again (FX-level). | `barrowin.s:630: FX_Visible PUZZLE_DUDE_1` |
| `FX_WaterFountain` | 1 | 3:1 | <x> <y> <integer> | Water fountain effect at coordinates + third integer. | `tpalace.s:39: FX_WaterFountain 15106 27936 2250` |
| `FX_WellOfSouls` | 2 | 1:2 | <pos-id> | Well of souls visual effect at position. | `talen.s:125: FX_WellOfSouls pVAULT` |
| `FX_WhiteFireGlow` | 30 | 1:30 | <pos-id> | White fire glow effect at position ID. | `altomb4.s:82: FX_WhiteFireGlow pALVARIS_BY_TOMB` |
| `FX_YellowFire` | 29 | 1:5, 2:24 | <char-id> or <x> <y> | Yellow fire effect at character or coordinate pair. | `efens.s:599: FX_YellowFire WITCH`; `barrowin.s:1040: FX_YellowFire 24814 3790` |

### Audio

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AttachLoopSFXArea` | 9 | 3:9 | <file.wav> <integer> <area-id> | Attach a looping ambient SFX to an area with numeric parameter. | `emoors.s:299: AttachLoopSFXArea ig_253.wav 50 fire1` |
| `playloopedmusic` (variants: PlayLoopedMusic, Playloopedmusic, playloopedmusic) | 12 | 1:12 | <file.wav> | Play music file looped. | `blands.s:139: playloopedmusic rpg23.wav` |
| `PlayLoopSFXArea` | 1 | 2:1 | <file.wav> <area-id> | Play looping SFX at area. | `diamond.s:729: PlayLoopSFXArea ig_77.wav slaver_stone` |
| `PlayLoopSFXPerson` | 1 | 2:1 | <file.wav> <char-id> | Play looping SFX attached to person. | `guild.s:57: PlayLoopSFXPerson ig_177.wav P` |
| `PlayLoopSFXPosid` | 1 | 2:1 | <file.wav> <pos-id> | Play looping SFX at position ID. | `faith.s:1144: PlayLoopSFXPosid IG_195.WAV pFAITH_STONE` |
| `PlayMusic` (variants: PlayMusic, Playmusic, playmusic) | 42 | 1:42 | <file.wav> | Play music file (e.g. MUSIC03.WAV, rpg25.wav). | `altomb4.s:49: PlayMusic MUSIC03.WAV` |
| `PlaySFX` | 23 | 1:23 | <file.wav> | Play a sound effect without position/character. | `common.s:2079: PlaySFX		hex-stone-activation.wav` |
| `PlaySFXPerson` | 287 | 2:287 | <file.wav> <char-id> | Play a sound effect attached to a character. | `altomb4.s:133: PlaySFXPerson IG_218xx.WAV P` |
| `PlaySFXPosid` | 53 | 2:53 | <file.wav> <pos-id> | Play a sound effect at a named position. | `ash.s:144: PlaySFXPosid IG_135.WAV pASS_F_START` |
| `StopSFX` | 5 | 1:5 | <file.wav-or-id> | Stop a sound effect by filename (e.g. StopSFX ig_77.wav). | `diamond.s:1026: StopSFX ig_77.wav` |

### World props and special objects

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `CircleDove` | 1 | 3:1 | <char-id> <pos-id> <integer> | Make dove circle around position ID with radius/parameter. | `obelisk.s:19: CircleDove  DOVE    pDOVE_HEX_SITE_ENTRANCE    256` |
| `DoCartEffects` | 1 | 0:1 | (no arguments) | Update mine cart effects (diamond.s:1305). | `diamond.s:1305: DoCartEffects` |
| `FreeMinerEffect` | 8 | 1:8 | <char-id> | Remove/free miner effect for a named miner (diamond.s). | `diamond.s:1052: FreeMinerEffect BRAN` |
| `MinerEffect` | 8 | 1:8 | <char-id> | Add/update miner slave effect for a named miner (diamond.s). | `diamond.s:1308: MinerEffect BRAN` |
| `MoveCart` | 16 | 2:16 | <cart-id> <direction-letter> | Move a mine cart by numeric cart ID and direction letter (s, w observed). | `demo.s:234: MoveCart 1 s` |
| `MoveDove` | 12 | 2:12 | <char-id> <pos-id> | Move dove character to position ID. | `emoors.s:495: MoveDove DOVE pDOVE_VANISH` |
| `PlaceBeehive` | 1 | 2:1 | <pos-id> <integer> | Place a beehive at position ID with numeric parameter (voc1.s:113). | `voc1.s:113: PlaceBeehive pHIVE1 300` |
| `PlaceBFlys` | 5 | 2:5 | <x> <y> | Place b-flies/butterflies at coordinate pair. | `tortoise.s:56: PlaceBFlys 30250 21850` |
| `PlaceDove` | 3 | 2:3 | <char-id> <pos-id> | Place a dove character at position ID. | `emoors.s:242: PlaceDove DOVE pDOVE_START` |
| `PlaceFFlys` | 2 | 2:2 | <x> <y> | Place f-flies/fireflies at coordinate pair. | `faith.s:254: PlaceFFlys 13696 24500` |
| `PlaceFrog` | 20 | 1:20 | <pos-id> | Place a frog at position ID. | `efens.s:10: PlaceFrog pEXIT` |
| `PlaceKraken` | 8 | 2:8 | <char-id> <pos-id> | Place a kraken character at position ID. | `dune.s:10: PlaceKraken K1 pKRAKEN1` |
| `RemoveDove` | 6 | 1:6 | <char-id> | Remove dove character. | `emoors.s:236: RemoveDove DOVE` |
| `SlaverStoneEffect` | 1 | 0:1 | (no arguments) | Update slaver stone effect (diamond.s:1307). | `diamond.s:1307: SlaverStoneEffect` |

### Damage

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AirDamage` | 1 | 2:1 | <char-id> <integer> | Apply air damage amount to a character. | `wsoul.s:171: AirDamage P 50` |
| `EarthDamage` | 2 | 2:2 | <char-id> <integer> | Apply earth damage amount to a character. | `stemptop.s:592: EarthDamage P 135` |
| `FireDamage` | 38 | 2:38 | <char-id> <integer> | Apply fire damage amount to a character. | `altomb4.s:159: FireDamage P 50` |
| `FireDamageNA` | 20 | 2:20 | <char-id> <integer> | Apply fire damage variant NA (meaning of NA unverified; possibly no animation/attribution). | `hadesrim.s:377: FireDamageNA BKSTAT_1 250` |
| `NormalDamageNA` | 26 | 2:26 | <char-id> <integer> | Apply normal damage variant NA. | `blood.s:154: NormalDamageNA BLOOD_VAMP_x7 30` |
| `SpiritDamage` | 2 | 2:2 | <char-id> <integer> | Apply spirit damage amount to a character. | `stemptop.s:543: SpiritDamage P 20` |
| `WaterDamage` | 6 | 2:6 | <char-id> <integer> | Apply water damage amount to a character. | `barrowin.s:771: WaterDamage P 50` |
| `WaterDamageNA` | 1 | 2:1 | <char-id> <integer> | Apply water damage variant NA. | `gthor.s:267: WaterDamageNA ASHATAR 200` |

### Epilogue and credits

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `creditsreset` | 1 | 0:1 | (no arguments) | Reset epilogue credits. | `wsoul.s:337: creditsreset` |
| `creditsunpause` | 1 | 0:1 | (no arguments) | Unpause epilogue credits. | `wsoul.s:309: creditsunpause` |
| `EpiAlignLeft` | 1 | 0:1 | (no arguments) | Set epilogue text alignment left. | `wsoul.s:280: EpiAlignLeft` |
| `EpiAlignRight` | 1 | 0:1 | (no arguments) | Set epilogue text alignment right. | `wsoul.s:270: EpiAlignRight` |
| `epihideleft` | 6 | 0:6 | (no arguments) | Hide epilogue left image. | `wsoul.s:233: epihideleft` |
| `epihideright` | 6 | 0:6 | (no arguments) | Hide epilogue right image. | `wsoul.s:234: epihideright` |
| `epiloadleft` | 5 | 1:5 | <filename> | Load epilogue left-side image/resource (e.g. hammer.bin, will). | `wsoul.s:219: epiloadleft hammer.bin` |
| `epiloadright` | 5 | 1:5 | <filename> | Load epilogue right-side image/resource. | `wsoul.s:220: epiloadright hammer5.bin` |
| `EpiNextPortLeft` | 1 | 0:1 | (no arguments) | Advance to next epilogue portrait on left. | `wsoul.s:323: EpiNextPortLeft` |
| `EpiNextPortRight` | 1 | 0:1 | (no arguments) | Advance to next epilogue portrait on right. | `wsoul.s:326: EpiNextPortRight` |
| `EpiResetMouseClick` | 1 | 0:1 | (no arguments) | Reset epilogue mouse click state. | `wsoul.s:313: EpiResetMouseClick` |
| `epishowleft` | 5 | 0:5 | (no arguments) | Show loaded epilogue left image. | `wsoul.s:221: epishowleft` |
| `epishowright` | 5 | 0:5 | (no arguments) | Show loaded epilogue right image. | `wsoul.s:222: epishowright` |
| `epitext` | 8 | 1:8 | <text-id> | Show epilogue text entry (e.g. eplog2). | `wsoul.s:224: epitext eplog2` |
| `EpiTextHide` | 1 | 0:1 | (no arguments) | Hide epilogue text. | `wsoul.s:355: EpiTextHide` |
| `HideMouse` | 1 | 0:1 | (no arguments) | Hide mouse cursor. | `wsoul.s:310: HideMouse` |
| `sglcredit` | 3 | 3:3 | <position> <integer> <text-id> | Show single scrolling credit line (e.g. sglcredit centre 4000 gamovr). | `newhex.s:142: sglcredit centre 4000 gamovr` |
| `SglCreditClear` | 1 | 0:1 | (no arguments) | Clear single credit line. | `wsoul.s:356: SglCreditClear` |
| `ShowMouse` | 1 | 0:1 | (no arguments) | Show mouse cursor. | `wsoul.s:358: ShowMouse` |
| `UUEpi` (variants: UUEpi, UUepi) | 6 | 0:6 | (no arguments) | Signal epilogue update/complete (paired with epilogue commands). | `wsoul.s:228: UUepi` |

### Miscellaneous / one-off commands

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `AddMacroEntry` | 92 | 2:92 | <macro-id> <integer> | Add a combat macro entry mapping macro name to animation/action ID (macros.s). | `macros.s:27: AddMacroEntry		M_SHORTSWORD		587` |
| `AddMacroEntryLoop` | 48 | 2:48 | <macro-id> <integer> | Add a looping combat macro entry (macros.s). | `macros.s:26: AddMacroEntryLoop	M_SHORTSWORD		586` |
| `DoAction` | 4 | 3:4 | <integer> <char-id> <char-id> | Perform an action by numeric ID involving two characters (e.g. DoAction 332 BARTH RENYA). Semantics unverified. | `faith.s:1399: DoAction 332 BARTH RENYA` |
| `PlayChopCapture` | 1 | 1:1 | <char-id> | Play a chop capture animation for character (lilith.s:386). | `lilith.s:386: PlayChopCapture LILITH` |
| `PlayerControl` (variants: PlayerControl, Playercontrol) | 12 | 1:12 | <On\|Off> | Enable/disable player input control (values On/Off, case-insensitive). | `common.s:427: PlayerControl Off` |
| `Wait` (variants: Wait, wait) | 546 | 1:546 | <milliseconds> | Pause/wait for N milliseconds (e.g. Wait 1500, wait 300). 546 uses; case-insensitive. | `altomb4.s:53: Wait 1500` |

### Debug logging

| Command | Uses | Arg count variants | Observed syntax | Inferred semantics (verify in Phase 2.2) | Example |
|---|---:|---|---|---|---|
| `logoff` (variants: LogOff, logoff) | 10 | 0:10 | (no arguments) | Debug log off (no args). | `barrowin.s:522: logoff` |
| `logon` (variants: LogOn, logon) | 10 | 0:10 | (no arguments) | Debug log on (no args). | `barrowin.s:614: logon` |


---

## 7. Anomalies, Legacy Forms, and Inconsistencies

1. **Mixed-case command vocabulary:** 47 commands have multiple case spellings.
   A grammar must make all keywords and command names case-insensitive.
2. **Duplicate `VIG` names:** 36 names repeat. `TempSetup` appears in all 58
   files that have a `SETUP` block. Cross-file resolution semantics remain
   unverified.
3. **Unresolved `RunS` target:** `DR_GENERIC_FAIL` is called from 5 sites but no
   `VIG DR_GENERIC_FAIL` exists in the corpus.
4. **Mixed-case command spellings preserved in data:** `SwitchOnSightOfPLayer`
   (7 uses, `stemptop.s:42`), `DeleteObjectsInBackPackWithID`,
   `DeleteObjectsinBackpackWithID`, `IdoorClosed`, `UnfreezeC`, `RdoorClosed`,
   `LookatTurn`, `SETCAMMOVECONSTANT`, `setcammovenormal`, `Playloopedmusic`.
   These differ from the canonical spelling only by letter case; Phase 2.2 must
   confirm that command lookup folds them.
5. **Symbols in command tokens:** `Gold+` and `Gold-`. Do not lex them as
   arithmetic.
6. **Embedded identifiers with punctuation:** `voc!_bar` uses `!` inside an ID
   (`doors.s:30`, `doors.s:115`).
7. **Hyphen ambiguity in predicate arguments:** `INAREA-P-behind-bar`
   (`market1.s:531`) has a hyphen inside the area name. Similar risk exists for
   character/object names with hyphens.
8. **`IF !var=1` precedence:** `thard.s:601: IF !gt_PIN_BUSINESS=1` is the only
   negated comparison without parentheses. Confirm whether it means
   `!(gt_PIN_BUSINESS=1)`.
9. **`Add` with two arguments:** `eriv.s:904: Add gt_HAA401 HAMMER.BIN`.
10. **Legacy comment forms:** 4 `<< ... >>` lines and 4 `REM` lines. `?` occurs
    only inside the `guild.s:280-281` legacy lines.
11. **Empty script:** `mirespit.s` is 0 bytes.
12. **`Filter` grammar ambiguity:** `Filter <char> <kind...> <command...>`
    shares one token stream between kind arguments and command arguments.
    The parser needs a table of kind arities and command arities.
13. **`WanderNotFar` argument polymorphism:** 1 argument in 20 uses, 3
    arguments in 84 uses. `SetCamMoveConstant` accepts 0 or 1, and
    `SetCamMoveNormal` accepts 0 or 1.
14. **`Message` without duration:** 2 uses have one argument
    (`common.s:1265`, `common.s:2042`), 118 have two.
15. **`SetGoodBad` one-argument form:** 6 uses omit the good/bad word.
16. **`FX_UpgradeSword` optional argument:** 2 uses have no argument, 1 has
    `LILITH`.
17. **`IF` as a condition keyword vs `if` case:** `IF` always appears uppercase
    in `IF` blocks, while `while`, `else`, `case`, `endwhile` appear lowercase
    in a few scripts. Do not rely on capitalization to find blocks.
18. **Case-insensitive message/condition tokens:** `OneMin` vs `ONEMIN`;
    `MenuExit`/`MENUEXIT`; `Choice`/`CHOICE`.

---

## 8. Open Questions and Unverified Semantics (Phase 2.2 Verification Queue)

Every item below requires confirmation against `SoulbringeVC.exe` in Phase 2.2
before the parser or VM treats it as engine behavior. The corpus facts that
motivate each question appear in sections 2-7.

1. **`VIG` polling model:** When exactly do `VIG` conditions run? Are timer
   tokens latched per vignette, global ticks, or reset on failure? Does
   `ONESEC` mean "one second since last check" or "once per second"?
2. **`RunS` vs `TryToRunS`:** Does `TryToRunS` skip active/completed
   vignettes? Does `RunS` re-enter a running vignette or run it synchronously?
3. **`END`/execution flow:** Does code after a `VIG` body continue? Is there
   an implicit return at `END`? How do `Wait` and cinematic commands yield
   (coroutine vs event flags)?
4. **Duplicate `VIG` name scope:** Are vignette names global across all loaded
   scripts, per-file, or per-level? Why do 58 files define `TempSetup`?
5. **`SWITCH` fallthrough:** No `BREAK` command exists. The empty case bodies
   suggest implicit break, but this is not proven.
6. **`SWITCH Choice` vs `Choice` type:** Is `Choice` an integer variable?
   What sets `MenuExit` when the player selects option 0? (`SetChoiceToExit`
   exists, but its exact effect on `MenuExit` is unverified.)
7. **`Add` with two arguments:** Meaning of `Add gt_HAA401 HAMMER.BIN`.
8. **`ClearFlags` scope:** Does it clear all script flags, only demo/temp
   flags, or only `gt_`/`gd_` flags?
9. **`RememberEP`, `EPCHANGED`, `GOTORE`, `AFFORD`, `CC`, `DOORSTILL`:** Exact
   engine meanings are inferred only from names and nearby code.
10. **Damage commands with `NA` suffix:** `FireDamageNA`, `NormalDamageNA`,
    `WaterDamageNA`. Does `NA` mean "no animation", "no attribution", or
    "non-player"?
11. **`MoveC` vs `MoveCDir` vs `MoveC_1tel`:** Difference in pathing,
    teleport behavior, and the meaning of the extra `<target/teleport-id>`
    argument in `MoveC_1tel`.
12. **`Reveal` argument order and direction:** `Reveal casket casket` and
    `Reveal mscroll_banish libhide1` — which argument is object and which is
    target/source?
13. **`Identify` vs `IdentifyObject`:** Both are single-use and take an object
    ID; difference is unverified.
14. **`QLRemove` vs `QLDelete`:** Resolved in the session implementation:
    `QLRemove` marks the entry completed in place (`field_a = 0`) and
    `QLDelete` unlinks it. Pre-#81 saves that stored `field_a = 0` for active
    entries have no safe automatic migration.
15. **`TDCapture` numeric fields:** `120 9` and `100 9` — likely frame/time and
    loop/flags, but exact slots are unverified.
16. **`AddChoice` index domain:** Observed indices 0..N; index 0 is exit.
    Whether non-zero indices are arbitrary IDs or ordered is unverified.
17. **`Say`/`QuickSay`/`UnimportantSay` timing:** Whether `Say` blocks script
    flow until audio ends; how `UUSay`/`UUComplete`/`Wait` interact.
18. **`Fade`, `PalFade`, `Widescreen`, `PhotoOn/Off`, `SamplesOn/Off`,
    `logon/logoff`, `StartRecord`/`StopRecord`:** Likely debug/cinematic state
    toggles; exact engine effects are unverified.
19. **Character/object ID case rules:** Likely case-insensitive; no
    case-collision test was possible without the executable.
20. **`INAREA` and other predicate argument splitting:** Confirm whether
    hyphenated area/object names are legal in all slots.
21. **Expression precedence:** Confirm `&&` over `||` and `!` over `=`.
22. **String escapes and quoting:** No escapes observed; engine behavior for
    embedded quotes/backslashes is unverified.
23. **Trailing comments:** None exist in the corpus; decide whether the parser
    should accept them.
24. **Case-insensitive lookup at runtime:** The corpus uses mixed-case command,
   block-keyword, literal-word, and `VIG`-name spellings, and 341 original
   command spellings collapse to 281 case-folded names. Confirm that
   `SoulbringeVC.exe` folds command names, block keywords, literal words, and
   `VIG` call targets case-insensitively.

---

## Appendix A: Per-File Inventory

All 69 script files are listed below. `VIG` count is the number of `VIG` blocks
in the file. `SETUP` column reflects an actual `SETUP` statement. Totals:
1,030,794 bytes, 42,354 lines, 1,035 `VIG` blocks, 58 files with `SETUP`, and 11
files without `SETUP`.

| File | Bytes | Lines | VIG blocks | Has SETUP |
|---|---:|---:|---:|---|
| `altomb4.s` | 6895 | 298 | 4 | yes |
| `ash.s` | 4563 | 218 | 3 | yes |
| `barrowex.s` | 2230 | 64 | 1 | yes |
| `barrowin.s` | 23401 | 1087 | 36 | yes |
| `blands.s` | 26935 | 1045 | 27 | yes |
| `blood.s` | 17307 | 816 | 23 | yes |
| `chars.s` | 48447 | 1205 | 3 | no |
| `common.s` | 45883 | 2116 | 23 | no |
| `constep.s` | 5970 | 256 | 8 | yes |
| `demo.s` | 42394 | 1848 | 112 | no |
| `dhex1.s` | 3146 | 132 | 4 | yes |
| `dhex2.s` | 3545 | 163 | 7 | yes |
| `diamond.s` | 51085 | 1598 | 58 | yes |
| `doors.s` | 7650 | 387 | 3 | no |
| `dune.s` | 3134 | 142 | 4 | yes |
| `efens.s` | 16602 | 670 | 14 | yes |
| `emerald.s` | 1568 | 65 | 2 | yes |
| `emoors.s` | 54548 | 1960 | 51 | yes |
| `eriv.s` | 31084 | 1318 | 24 | yes |
| `extras.s` | 1848 | 96 | 4 | yes |
| `faith.s` | 39786 | 1655 | 34 | yes |
| `faith1.s` | 23556 | 1194 | 9 | yes |
| `gthor.s` | 7156 | 369 | 6 | yes |
| `guild.s` | 8732 | 356 | 12 | yes |
| `hadesrim.s` | 15429 | 641 | 21 | yes |
| `hcompass.s` | 3530 | 153 | 1 | no |
| `hexstns.s` | 18791 | 655 | 34 | no |
| `jake.s` | 13212 | 625 | 9 | yes |
| `lilith.s` | 10404 | 548 | 21 | yes |
| `macros.s` | 5463 | 216 | 1 | no |
| `manorext.s` | 8064 | 350 | 18 | yes |
| `manorint.s` | 11965 | 560 | 12 | yes |
| `market.s` | 8366 | 359 | 18 | yes |
| `market1.s` | 29271 | 1480 | 15 | yes |
| `mine.s` | 18694 | 768 | 27 | yes |
| `mires2.s` | 8525 | 315 | 21 | yes |
| `mirespit.s` | 0 | 0 | 0 | no |
| `misc1.s` | 1763 | 58 | 2 | yes |
| `monex.s` | 6533 | 274 | 7 | yes |
| `moon.s` | 34087 | 1242 | 17 | yes |
| `msewer.s` | 2867 | 149 | 4 | yes |
| `newhex.s` | 35866 | 1512 | 25 | yes |
| `newshad.s` | 6806 | 279 | 13 | yes |
| `nforest.s` | 21228 | 1002 | 21 | yes |
| `obelisk.s` | 2309 | 103 | 5 | yes |
| `rainbow.s` | 8825 | 342 | 10 | yes |
| `ravcar.s` | 46539 | 1548 | 35 | yes |
| `ravint1.s` | 9258 | 345 | 7 | yes |
| `revcamp.s` | 9596 | 408 | 7 | yes |
| `rockpass.s` | 8968 | 354 | 6 | yes |
| `setup.s` | 1192 | 61 | 1 | no |
| `shadow.s` | 3063 | 149 | 3 | yes |
| `shadow1.s` | 15071 | 749 | 9 | yes |
| `shadpass.s` | 7680 | 309 | 13 | yes |
| `shdock.s` | 11224 | 493 | 15 | yes |
| `shops.s` | 6928 | 244 | 1 | no |
| `southsq.s` | 17054 | 829 | 13 | yes |
| `stemple.s` | 5936 | 290 | 10 | yes |
| `stemptop.s` | 19302 | 745 | 10 | yes |
| `talen.s` | 27014 | 908 | 13 | yes |
| `tert1.s` | 835 | 38 | 2 | yes |
| `thard.s` | 15867 | 793 | 20 | yes |
| `tortoise.s` | 18378 | 864 | 27 | yes |
| `tpalace.s` | 5748 | 253 | 9 | yes |
| `voc1.s` | 5416 | 127 | 2 | yes |
| `well.s` | 13896 | 669 | 16 | yes |
| `wsoul.s` | 5751 | 365 | 5 | yes |
| `wsoul1.s` | 20889 | 900 | 36 | yes |
| `xp.s` | 5726 | 224 | 1 | no |
