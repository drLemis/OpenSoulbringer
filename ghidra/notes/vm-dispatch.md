# Script VM Dispatch Map (Phase 2.2)

Status: Ghidra 12.2 headless analysis and Capstone cross-check of
`E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(image base `0x400000`, `.text` RVA `0x1000` / raw `0x400`).
No original file was modified. Findings are observed in the executable unless
marked as a hypothesis.

Machine-readable map: `ghidra/notes/dispatch-map.tsv`.

## Summary

- The script action dispatch uses one linked list of seven handler-group
  functions. The registration routine is `0x5f3fc0`, and the list head is at
  offset `+0x20` of the script manager object at `[0x21f9b68]`.
- The compare helper is `0x6aa3d0`. It is a case-insensitive `strcmp` that
  returns `0` when the strings are equal.
- Dispatch flow: statement interpreter `0x619200` (`ProcessCmd`) handles control
  keywords and calls the command executor `0x5c9b24` at `0x61954c` for all other
  statements. `0x5c9b24` handles script-level built-ins, then walks the group
  list and calls each group until one group returns nonzero.
- Coverage: 265 of the 267 action commands in `docs/SCRIPT_LANG.md` map to a
  compare site and a handler block. Two commands are unmapped:
  `StartRecord` and `StopRecord`.
- `dispatch-map.tsv` has 421 rows: 396 group compare sites, 14 script-level
  built-ins, 9 control keywords in `ProcessCmd`, and 2 unmapped placeholders.

## Method and scripts used

- Imported the executable into a temporary Ghidra 12.2 project outside the
  repository and ran auto-analysis (291 s).
- Used a temporary Capstone/Python extractor (`extract.py` in the temporary
  project directory) to trace the mismatch path of each group and to record
  compare VA, string VA, and matched-path handler VA. Capstone disassembly was
  cross-checked against the Ghidra listing at sample sites.
- Used temporary Ghidra Java helper scripts (not stored in the repository):
  `DumpInfo.java` (function list, helper disassembly), `ListFuncs.java`,
  `FindWalker.java`, and `VerifyGroups.java` (created functions at the seven
  group entries, disassembled and spot-checked compare sites).
- No repository helper script was added. The temporary project and scripts are
  outside `E:\Code\OpenSoulbringer`.

## Function and address map

| VA | Role | Evidence |
|---|---|---|
| `0x5f3fc0` | Script subsystem init. Registers seven action groups with `0x5c3700` and condition predicates with `0x5c3810`. | Calls at `0x5f3fd4`, `0x5f3fe7`, `0x5f3ffa`, `0x5f400d`, `0x5f4020`, `0x5f4033`, `0x5f4657`. |
| `0x5c3700` | Allocates an 8-byte list node `{func_ptr, next}` and appends it to `[this + 0x20]`. | Called from `0x5f3fc0` (7 times), `0x5c3994`, and `0x5ca221`. |
| `0x5c3810` | Registers condition predicates by name and arity. Not an action dispatcher. | Called 43 times, mostly from `0x5f3fc0`. |
| `0x5c3980` / `0x5ca210` | Secondary registrations of groups `0x5beb90` and `0x5c4130` into other VM objects. They add no new action commands. | Raw calls to `0x5c3700` at `0x5c3994` and `0x5ca221`. |
| `0x619200` | `ProcessCmd`. Evaluates control-flow keywords and falls back to `0x5c9b24` at `0x61954c`. Error string: `ProcessCmd() - Command not recognised [Line ...` at `0x369e9e0`. | Compare sites `0x619243` through `0x61951e`; call to `0x5c9b24` at `0x61954c`. |
| `0x618fe0` | Command-list/block runner. Loops over statement nodes and calls `0x619200` at `0x619186`. | Call at `0x619186`; `RunSetup` path uses it via `0x5f3bd0`. |
| `0x5c9b24` | Script command executor. Builds the `words` array, handles script-level built-ins, and walks the group list. | Built-in compare chain `0x5c9b87`..`0x5c9d4b`; group walk at `0x5c9d60`..`0x5c9d94`. |
| `0x675054`..`0x67506a` | Allocates the 0x84-byte script manager object, stores it at `[0x21f9b68]`, runs constructor `0x60cfc0`, then calls `0x5f3fc0`. | Calls at `0x675054` and `0x67506a`. |

### Seven action handler groups

Registration order in `0x5f3fc0` is also the list order. `0x5c3700` appends to
the tail.

| Group | Entry VA | Compare sites | Main command families |
|---|---|---:|---|
| G1 | `0x5e9540` | 7 | Flags, variables, state (`Set`, `Add`, `AddTo`, `Remove`, `RemoveMany`, `ClearFlags`) |
| G2 | `0x5e9790` | 19 | Messages, message pump, puzzle FX, spider commands, hex compass |
| G3 | `0x5e9d30` | 47 | Characters, profiles, EP/HP, quest log, epilogue, credits |
| G4 | `0x5eb490` | 94 | Objects, doors, teleports, dialogue/choices, characters, doors, misc |
| G5 | `0x5f0990` | 12 | Camera commands (`CamCut`, `CamPan`, `FreeCam`, `NormalCam`, `CamNLock`, etc.) |
| G6 | `0x5beb90` | 171 | Weather, light radius, sound, damage, FX, props, shop stock, misc |
| G7 | `0x5c4130` | 46 | `MoveC*`, control mini-language, filters, `AddControl`/`PushControl`/`PopControl`, `SwitchOnSightOfPlayer` |

Group comparison counts exclude handler-internal argument checks. For example,
G7 contains nested compares for `notify`, `notifies`, `dontplay`, filter kinds,
and walk modes inside handler bodies. G6 and G7 also contain inlined handler
code after the compare chain.

## Compare helper semantics

`0x6aa3d0` has signature `int __cdecl cmp_ci(const char *a, const char *b)`.
Arguments are at `[ebp+8]` and `[ebp+0xc]`. The routine compares bytes one by
one with ASCII upper-casing (sub `0x41`, compare `0x1a`, conditional `0x20`).
It returns `0` when both strings are equal, and a nonzero value when they
differ. A second branch exists when `[0x367496c + 8]` is nonzero; that branch
uses `0x6b058e` per character and is still a case-insensitive comparison.

Consequences observed in the dispatch chains:

- Equality is tested as `test eax,eax; je handler` or
  `test eax,eax; jne next_compare`.
- The engine does not lowercase command tokens before dispatch. Command strings
  in `.data1` keep mixed case (for example `0x3697584` is `"PlaceC"`).
- The helper is used 2475 times across `.text`, so it is a shared string helper,
  not exclusive to dispatch.
- Duplicate string copies exist for separate compare sites with different
  argument counts (for example `Add` at `0x3696d50` and `0x3696d4c`, `Say` at
  `0x3697610` and `0x369760c`).

## Context and argument layout

### Script manager object

The global pointer `[0x21f9b68]` references the script manager. Its `+0x20` field
is the head of the action-group list. Each node has `+0` = group function
pointer and `+4` = next node and `+8` = saved value when allocated.

### Command token record passed to `0x5c9b24`

`0x5c9b24` is called with `ecx` = script/interpreter object (`this`) and two
stack arguments, and returns with `ret 8`:

```text
int __thiscall exec_command(this, CmdNode *cmd, int execute_flag)
```

Observed layout of `cmd` (the `[ebp+8]` argument):

- `cmd + 0x08`: token count (allocate count * 4 bytes for `words`).
- `cmd + 0x0c`: head of token linked list. A node has `+0` = string pointer,
  `+8` = next node. The first node string is the command name.
- `cmd + 0x04`: used in diagnostic text formatting (likely line number;
  hypothesis).

`0x5c9b24` copies token strings into a `words` array and passes that array to
each group:

```text
int __cdecl group(char **words, int count, int execute_flag)
```

- `words[0]` = command name.
- `words[1 .. count-1]` = argument strings, in source order.
- `count` includes the command word. Examples: `UpdateWeather` has count 1;
  `CueSnow a b` has count 3; `Set x 1` has count 3.
- `execute_flag` = side-effect guard. Examples: G1 checks `test edi,edi` at
  `0x5e9655`, G5 checks `test edi,edi` at `0x5f0b0e`, G6 checks `test ebp,ebp`
  at `0x5bebc7`, and G7 checks `[ebx+0x10]` at `0x5c42ab`. When the flag is
  zero, the handler still reports success but skips the action. The call from
  `0x61954c` passes `1`.

### Return values and unknown commands

- A group returns `1` after it matches and handles a command. It returns `0`
  when no compare in that group matched.
- `0x5c9b24` calls groups in list order at `0x5c9d84` (`call dword ptr [esi]`)
  and stops at the first nonzero return.
- If no group handles the command and `execute_flag` is nonzero, `0x5c9b24`
  sets bit 2 at `[this+0xc]` and calls the optional callback at `[this+0x18]`
  (`0x5c9dcb`..`0x5c9dde`). It returns `0` to `ProcessCmd`.
- `ProcessCmd` then takes its unrecognized-command path at `0x6195fa`.

### Handler VA convention in the TSV

`handler_va` is the entry of the matched handler block, not a later
implementation helper. It is one of:

- the target of `je`/`jz` on the comparison result (groups G1-G5, most of G7,
  and the final `je` cases in G6);
- the instruction after the `jne` mismatch branch when the compare skips on
  inequality (G6 and the main G7 chain).

Most handler blocks begin with their argument-count check, so `handler_va`
often points at that check.

## Dispatch chain patterns by group

- G1-G5 use a flat compare chain. Each compare expands to
  `cmp cmd, "Name"; je handler` and the fall-through continues to the next
  command. Handler blocks live after the chain.
- G6 uses `test eax,eax; jne next_compare; cmp esi, N; jne next_compare` where
  `esi` = token count and `ebp` = execute flag. Handlers are mostly inlined or
  jump to shared blocks at `0x5c27e4` and above. The last compare
  (`ShowMouse` at `0x5c27ca`) uses `je 0x5c332c`; its fall-through returns 0.
- G7 starts with `je`-style handlers for `MoveC_1tel`, `MoveC`, and `MoveCDir`
  (two compare sites each). The rest of G7 uses the `jne next` pattern with
  inlined handler code. The chain ends at `switchonscriptflag` (`0x5c7fc8`);
  mismatch falls through to `xor eax,eax` at `0x5c7fd8`.
- Duplicate compare sites usually encode accepted argument counts. Examples:
  G1 `Add` (2 sites), G3 `AddMacroEntry` / `AddMacroEntryLoop` (2 each),
  G4 `PlaceC`, `Say`, `GetChoice`, `Capture`, `Engage`, `Follow`,
  `Wander`, `WanderNotFar`, `UUComplete`, G5 `camcut`/`campan` (3 sites each),
  G6 `FX_BlueFire`, `FX_GreenFire`, `FX_YellowFire`, `PlaceBeehive`,
  G7 `AttackDemo`, `Capture`, `MoveC*`.

## Script-level built-ins in `0x5c9b24`

Before the group walk, `0x5c9b24` compares `words[0]` against these built-ins.
All rows are in the TSV.

| Command | Compare VA | String VA | Handler VA |
|---|---|---|---|
| `LoadScript` | `0x5c9b87` | `0x3695478` | `0x5ca170` |
| `UnloadScript` | `0x5c9bad` | `0x3695468` | `0x5ca0de` |
| `RunS` | `0x5c9bcd` | `0x3695460` | `0x5ca05b` |
| `TryToRunS` | `0x5c9bed` | `0x3695454` | `0x5c9fae` |
| `RunSetup` | `0x5c9c0d` | `0x3695448` | `0x5c9f47` |
| `LogOff` | `0x5c9c2d` | `0x3695440` | `0x5c9f22` |
| `LogOn` | `0x5c9c4d` | `0x3695438` | `0x5c9efd` |
| `pause` | `0x5c9c6d` | `0x3695430` | `0x5c9ed8` |
| `unpause` | `0x5c9c8d` | `0x3695428` | `0x5c9eb3` |
| `abort` | `0x5c9cad` | `0x3695420` | `0x5c9e8b` |
| `cancelabort` | `0x5c9ccd` | `0x3695414` | `0x5c9e63` |
| `stepmode` | `0x5c9ced` | `0x3695408` | `0x5c9de2` |
| `rem` | `0x5c9d0d` | `0x3695404` | `0x5c9d99` |
| `swbp` | `0x5c9d4b` | `0x36953f0` | `0x5c9dc4` |

`swbp` has an extra argument check: `0x5c9d2d` compares `words[1]` with `"//"`
at `0x36953f8` using `0x6a9660` before the command-name compare.

## Control keywords in `0x619200` (`ProcessCmd`)

Control keywords are not in the seven action groups. `ProcessCmd` compares the
keyword with `0x6aa3d0` before it dispatches an action command. Rows are in the
TSV.

| Keyword | Compare VA | String VA | Match block VA |
|---|---|---|---|
| `IF` | `0x619243` | `0x369eafc` | `0x619ba4` |
| `WHILE` | `0x619269` | `0x369eaf4` | `0x619a90` |
| `ENDIF` | `0x61928f` | `0x369eac8` | `0x61929f` |
| `ENDWHILE` | `0x61932e` | `0x369ea9c` | `0x61933a` |
| `ELSE` | `0x619397` | `0x369ea94` | `0x6193a7` |
| `SWITCH` | `0x619436` | `0x369ea8c` | `0x619750` |
| `CASE` | `0x61945c` | `0x369ea70` | `0x61948e` |
| `DEFAULT` | `0x61947e` | `0x369ea44` | `0x61948e` |
| `ENDSWITCH` | `0x61951e` | `0x369ea38` | `0x61952a` |

The same keyword strings appear again in nested scans of sibling statements
(for example `0x6193d0` `IF`, `0x619404` `ENDIF`, `0x6196d3` `ENDIF`,
`0x619914` `SWITCH`, `0x619944` `ENDSWITCH`, `0x619974` `CASE`,
`0x6199a4` `DEFAULT`, `0x619ad6` `WHILE`, `0x619b04` `ENDWHILE`). These scans
locate matching block ends and do not dispatch action commands.

`SETUP`, `VIG`, `END`, and `<<` are not dispatched through either compare chain.
They belong to the top-level file/block representation and parser layer
(hypothesis based on absence from both chains and on block-oriented processing
in `0x619200`/`0x618fe0`).

## Coverage and unmapped commands

- Action commands in `docs/SCRIPT_LANG.md`: 267.
- Mapped to a compare site and handler block: 265.
- Unmapped: 2.
  - `StartRecord`: no command string and no compare site found. A
    case-insensitive search for `record` in the executable found no match.
  - `StopRecord`: no command string and no compare site found.
- Likely cause: both commands are absent from the GOG-patched executable
  (hypothesis). No alternate spelling or dispatcher path was found. If a script
  executes either token, `0x5c9b24` returns 0 and `ProcessCmd` takes the
  unrecognized-command path.
- The TSV also includes 78 engine command names recognized by group compares
  that do not appear in the corpus catalogue (for example `AttachSFX*`,
  `NormalDamage`, `ClearMessage`, `Pause` variants, `SpiderBite`). Rows carry
  the note `not in corpus catalogue`.
- TSV rows: 396 group sites + 14 built-ins + 9 control keywords + 2 unmapped
  placeholders = 421 rows.

## Patterns for handler semantics

Observed patterns:

- Argument count is checked first in most handler blocks. Examples: G1 `Set`
  handler at `0x5e974a` checks count 3; G6 `SetWeather` requires count 9
  (8 arguments); `UpdateWeather` requires count 1. A matched command with the
  wrong count often continues to the next compare or returns to the next group.
- Numeric arguments are converted with `0x6a8e46` (atoi-like wrapper to
  `0x6a8dbb`). Examples: `Set` at `0x5e9766`, `AddTo` at `0x5e970c`,
  `Add` at `0x5e969e`. G5 also converts camera distances to floating point
  (`fild`/`fmul` with constants at `0x3697848` and `0x3697850`).
- String arguments are compared directly with `0x6aa3d0`. Examples:
  `PlayerControl` handler `0x5ec085` compares `words[1]` with `"on"`
  (`0x36971d4`) and `"off"` (`0x36971d8`); G7 handlers compare `notify`,
  `notifies`, `dontplay`, filter kinds, and walk modes inside their bodies.
- G1 state commands call shared store helpers from their handlers:
  - `Set` handler `0x5e974a` calls `0x6016d4` at `0x5e977c`.
  - `AddTo` handler `0x5e96ef` calls `0x4d9b14` at `0x5e9722`.
  - `Add` handler `0x5e9685` calls `0x4d9fc0` at `0x5e96b4`.
  - `Remove` handler `0x5e9669` calls `0x5f8234` at `0x5e967b`.
  - `RemoveMany` handler `0x5e964d` calls `0x5f8014` at `0x5e965f`.
  - `ClearFlags` handler `0x5e972c` calls `0x5f7f30` at `0x5e9740`.
  These mappings are observed calls inside the corresponding handler blocks.
  Their internal semantics are not verified here.
- `tcapture` and `tdcapture` share match block `0x5c5e57`. That block compares
  `words[0]` with `"tdcapture"` at `0x5c5e99` to choose the branch. This is the
  only shared handler block between multiple action compare sites in the TSV.
- Handler code returns success with `eax=1` after a matched/valid command,
  including the execute-flag-zero path. Some G6 handlers return through shared
  epilogues (`0x5c27e4`, `0x5c332c`); G7 handlers mostly return at
  `0x5c42??`-style epilogues or jump to shared epilogues at `0x5c9xxx`.

Hypotheses (not verified):

- `execute_flag=0` is a validation/dry-run mode. Its observed effect is to skip
  side effects while still reporting the command as handled.
- `CmdNode + 4` at `0x5c9b24` is a source line number used in diagnostics.
