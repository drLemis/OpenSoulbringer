# Script Runtime Notes (Phase 2.2)

Status: Phase 2.2 runtime survey. Ghidra headless analysis of
`E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
(image base `0x400000`, PE32 x86, VC6, 2000-04-20).

Method:

- The Ghidra project lives outside the repo at
  `C:\Users\Lemis\AppData\Local\Temp\opencode\sb_ghidra` (project `SB`).
- The binary has no symbol table and no export table. Member names quoted
  as `LoadScript()` or `CScripts::Load()` come from diagnostic strings in
  the binary. Other labels are descriptive names assigned in this note.
- All addresses are virtual addresses (image base included).
- Ghidra 12.2 headless does not run Python scripts without PyGhidra. A
  temporary Java query script outside the repo (`temp\opencode\sb_scripts\
  SbQuery.java`) produced the decompiled functions and xrefs used here.
  The repo contains no helper script for this survey.
- Evidence labels: **Confirmed** (read directly from code/data),
  **Likely** (strong inference from code shape), **Hypothesis** (open).

## 1. Executive summary

- The script engine is a single `CScripts` object. Its pointer is the global
  `DAT_021f9b68`. The constructor allocates `0x84` bytes. **Confirmed**
- `CScripts` holds a linked list of script blocks (`SETUP` and `VIG`), a
  call-frame stack, a control-flow frame stack, a flags word, evaluator
  registration tables, and a command handler list. There is no bytecode.
- The loader parses each script file into heap command/token structures.
  Execution walks command nodes in a flat linked list and finds matching
  `ELSE`, `ENDIF`, `ENDWHILE`, `CASE`, `DEFAULT`, and `ENDSWITCH` nodes by
  forward scanning.
- Condition expressions are stored as token lists. The evaluator reduces
  them with bracket depth and calls predicate handler function pointers.
- `VIG` blocks are polled in a per-tick loop. Timer atoms are global
  one-tick flags set by the same tick function before polling.
- `Wait` is a blocking busy-wait. It repeatedly calls the game update
  routine `FUN_005edbd4`. It does not use a scheduler or continuation.
- Simple commands go to `FUN_005c9b24`. That function handles engine-control
  commands and then calls the registered command-group handlers in order.

## 2. Global anchors

### 2.1 Key globals

| VA | Role | Evidence |
|---|---|---|
| `0x021f9b68` | `CScripts*` singleton | **Confirmed** |
| `0x01e4ef78` | `CFlags*` global variable/flag store | **Confirmed** |
| `0x034fa720` | engine state word; bit `0x20` disables script tick and setup | **Confirmed** |
| `0x0355910c` | wait/skip flag used by `Wait` and set by input code | **Confirmed** |
| `0x03575f44` | flag set to 1 while `Wait` pumps the game | **Confirmed** |
| `0x00709bf0` | global double clock used by `Wait` | **Confirmed** (xrefs) |
| `0x03697690` | double constant `0.0015`; `Wait` multiplier | **Confirmed** (bytes) |
| `0x006b8518` | `ONESEC` flag | **Confirmed** |
| `0x006b86f0` | `HALFSEC` flag | **Confirmed** |
| `0x006b86ec` | `TENTHSEC` flag | **Confirmed** |
| `0x006b8524` | `TENSEC` flag | **Confirmed** |
| `0x006b8520` | `FIVESEC` flag | **Confirmed** |
| `0x006b86e8` | `ONEMIN` flag | **Confirmed** |
| `0x0213f3d4` | dialogue-choice exit state used by `MENUEXIT` handler | **Confirmed** |
| `0x0213f474` | `PostMsg` message buffer base | **Confirmed** (handler code) |
| `0x02140474` | `PostMsg` message count/index | **Confirmed** (handler code) |
| `0x01e4cfd8..0x01e4cfec` | elapsed-millisecond counters for timer atoms | **Confirmed** |
| `0x01e4cff0` | last `timeGetTime()` sample for timer tick | **Confirmed** |

### 2.2 Diagnostic strings

| VA | Text |
|---|---|
| `0x369aae8` | `CScripts::Load() - No header found - Skipping...` |
| `0x369ab1c` | `CScripts::Load() - No footer found - Possible loading error` |
| `0x369ab70` / `0x369ab58` | `SCRIPT_START` / `SCRIPT_END` |
| `0x369ab9c` | `LoadAllScripts() - CD into data\\` (then `script` at `0x369abc0`) |
| `0x369ac5c` | `LoadScript() - Wrong number of args [` |
| `0x369ace8` | `LoadScript() - END found, no active script [Line ` |
| `0x369ad30` | `LoadScript() - Command not inside SETUP or VIG [Line ` |
| `0x369add4` | `LoadScript() - Grammer error found during CheckGrammer() Line=` |
| `0x369ae6c` | `LoadScript() - Bracket error found during MarkUp() Line=` |
| `0x369aefc` | `LoadScript() - Syntax error found during ParseOperators() Line=` |
| `0x369af9c` | `LoadScript() - Error opening script file ` |
| `0x3697d7c` | `RunSetup() - No setup script found` |
| `0x369eb88` | `CScripts::GetEvalPtr() - Invalid Evalution type ` |
| `0x369ecc0` | `CScripts::CheckEvalFunction() - Invalid Evalution type ` |
| `0x36aa3f8` | `CScripts::CheckIntFunction() - Invalid Evalution type ` |
| `0x369cd84` | `CScripts::SaveScript() - Could not save script` |
| `0x369abfc` / `0x369ac00` / `0x369ac04` / `0x369ac08` | `..`, `.s`, `*`, `script` |
| `0x36861cc` / `0x36861c8` | `script`, `..` (used by LoadScript helper) |

The script directory is `script` relative to the `data` working directory.
`LoadAllScripts` changes into `script`, finds `*.s`, loads each file, then
changes back to `..`. **Confirmed** (`0x603720`).

## 3. Context layout: `CScripts` (`0x84` bytes)

Constructor: `FUN_0060cfc0` (`ECX` = object). Allocation and global store:
`FUN_00674ff0` at `0x675028..0x67506a`; it allocates `0x84`, calls the
constructor, stores `DAT_021f9b68`, and calls `FUN_005f3fc0` to register
evaluator handlers. **Confirmed**

| Offset | Type | Meaning | Evidence |
|---|---|---|---|
| `0x00` | `CScriptBlock*` | head of script block list | **Confirmed** |
| `0x04` | `void*` | 4-byte control-stack holder; `*(dword*)` is top item | **Confirmed** |
| `0x08` | `CCallFrame*` | head of active call-frame stack | **Confirmed** |
| `0x0c` | `uint32` | engine flags word; initial value `0x28` | **Confirmed** |
| `0x10` | function ptr | default atom handler `0x675690` (variable lookup) | **Confirmed** |
| `0x14` | function ptr | pause callback `0x5f0d00`; calls `0x5edbd4` with `EAX=2` | **Confirmed** |
| `0x18` | function ptr | helper `0x5f3030`; role likely default switch error path | **Hypothesis** |
| `0x1c` | `CEvalNode*` | predicate/operator handler table head | **Confirmed** |
| `0x20` | `CCmdGroup*` | command group handler list head | **Confirmed** |
| `0x24` | `CEvalNode*` | switch-expression handler table head | **Confirmed** |
| `0x28` | embedded object | C++ iostream-like object (`0x5c` bytes), built by `FUN_006a6f69(this+0x28, 1)`, used by `SaveScript` | **Likely** |

### 3.1 Flags word (`CScripts+0x0c`)

| Bit | Meaning | Evidence |
|---|---|---|
| `0x01` | script block is executing | **Confirmed** (`0x618fe0`, `0x6750b0`) |
| `0x02` | paused | **Confirmed** (`pause`/`unpause`, `0x5c9b24`) |
| `0x04` | single-command stepping mode | **Confirmed** (`stepmode on/off`) |
| `0x08` | LogOn state; initial value is set | **Confirmed** (`LogOn`/`LogOff`) |
| `0x10` | skip-wait flag related to clear of `0x0355910c` | **Confirmed** (`0x58d900`, `0x618fe0`) |
| `0x100` | abort requested | **Confirmed** (`abort`/`cancelabort`) |

### 3.2 Call frame (`0x0c` bytes)

Allocated by `FUN_00618fe0` at `0x618fe0`:

| Offset | Meaning |
|---|---|
| `+0x00` | current `CSCommand*` for this frame |
| `+0x04` | `CScriptBlock*` being executed |
| `+0x08` | previous frame pointer |

`CScripts+0x08` points to the active frame. **Confirmed** (`0x618fe0`,
`0x6750b0`).

### 3.3 Control-flow stack items (`0x10` bytes)

Allocated by `FUN_0061d120` on the object at `CScripts+0x04`.
Frames are pushed on `IF` and `WHILE` entry and popped at their closers.

| Offset | Meaning |
|---|---|
| `+0x00` | kind: `1` = IF frame, `2` = WHILE frame |
| `+0x04` | zero in observed pushes |
| `+0x08` | `WHILE` command pointer for kinds `2` |
| `+0x0c` | next item |

Creation helper: `FUN_0061d210`. **Confirmed** (`0x619200`, `0x61d120`).

### 3.4 Handler table nodes

Both `CScripts+0x1c` and `CScripts+0x24` use `0x10`-byte nodes created by
`FUN_005c3810` and `FUN_005f3c30`:

| Offset | Meaning |
|---|---|
| `+0x00` | copied name string |
| `+0x04` | match kind: `0` = substring/contains, `1` = prefix, `2` = reserved exact (no registrations seen), `3` = exact |
| `+0x08` | handler function pointer |
| `+0x0c` | next node |

Kind mapping is **Confirmed** from `0x61a2d4`, `0x619200`, and `0x61b9f0`.
Exact matching calls `0x6aa3d0` (case-insensitive ASCII/wide compare).
Prefix and substring matching call `0x6a9660` (`strstr`, case-sensitive).

## 4. Script block and command layouts

### 4.1 Script block (`0x1c` bytes)

Created by `FUN_0061d5d0`; populated by `FUN_00604fd0`:

| Offset | Meaning | Evidence |
|---|---|---|
| `+0x00` | `char*` source script filename | **Confirmed** (`0x596d04`, `0x5c9b24`, `0x60d4e0`) |
| `+0x04` | type: `2` = SETUP, `3` = VIG | **Confirmed** |
| `+0x08` | `char*` block name (`VIG` name; SETUP name is empty/null) | **Confirmed** |
| `+0x0c` | `CSCommand*` first command of body | **Confirmed** (`0x618fe0`, `0x619200`) |
| `+0x10` | condition expression object pointer; `0` = folded constant FALSE | **Confirmed** |
| `+0x14` | next block pointer | **Confirmed** |
| `+0x18` | executor checks this field for zero before running; nonzero stops frame | **Confirmed** read, writer open |

`FUN_00604fd0` searches the block list by type and by name (case-insensitive)
before creating a node. If a match exists, it calls `FUN_0061d450` to clear
the old body and name, then reuses the node. **Likely** consequence: the
last loaded definition of a `VIG` name replaces an earlier definition, even
from another file. Duplicate-name resolution is therefore load-order
dependent, and the list holds at most one block per (type, name).

### 4.2 Command / expression node (`0x1c` bytes)

Created by `FUN_00604fa0`; used for statement nodes and expression objects:

| Offset | Meaning | Evidence |
|---|---|---|
| `+0x00` | owner or source pointer (not used by interpreter path) | **Open** |
| `+0x04` | source line number | **Confirmed** (`0x619200`, error text) |
| `+0x08` | token count | **Confirmed** |
| `+0x0c` | `CScriptToken*` token list head | **Confirmed** |
| `+0x10` | `uint16` expression metadata (max bracket depth) | **Confirmed** (`0x61a2d4`) |
| `+0x14` | `uint32` folded constant / cached condition value; `0` = evaluate fresh | **Likely** |
| `+0x18` | next statement pointer in the block body | **Confirmed** (`0x619200`) |

Statement token list includes the command name as token 0. Argument count
checks in handlers compare the token count including the command token.
For example, `RunSetup` has token count `1`; `LoadScript file.s` has `2`;
`Set var value` has `3`. **Confirmed** (`0x5c9b24`, `0x5e9540`).

### 4.3 Token node (`0x10` bytes)

Created by `FUN_0061b970`, appended by `FUN_0061aad0`:

| Offset | Meaning |
|---|---|
| `+0x00` | copied text string |
| `+0x04` | `uint16` bracket depth for expression tokens; `0` for plain command tokens |
| `+0x06` | `uint16` token type |
| `+0x08` | next token pointer |
| `+0x0c` | handler function pointer for type `7` |

Token type values (**Confirmed** from `0x61a2d4` and string table at
`0x369eafc..0x369eb2c`):

| Value | Meaning |
|---|---|
| `0` | atom / variable / `FALSE` |
| `1` | `TRUE` |
| `2` | `(` |
| `3` | `)` |
| `4` | `||` (OR) |
| `5` | `&&` (AND) |
| `6` | `!` (NOT) |
| `7` | function call: predicate, comparison, timer, state word, or default variable handler |

### 4.4 Expression object (`0x1c` bytes)

For `VIG` conditions the parser builds a separate object with
`FUN_00604fa0`, fills it with tokens via `FUN_0061aad0`, and stores it at
`block+0x10`. Layout matches section 4.2 for offsets `+0x04..+0x14`.
`FUN_00604b50` validates the expression and sets result code at `+0x14`.
Error codes: `2` syntax, `3` bracket, `4` grammar, `5` no expression.
**Confirmed** (`0x603840`, `0x604b50`, `0x604fd0`).

## 5. Loader and parser

### 5.1 Loader functions

| VA | Role | Callers / notes |
|---|---|---|
| `0x603720` | `LoadAllScripts()` | `chdir("script")`, `FindFirstFileA("*.s")`, calls `0x603840` per file, `chdir("..")` |
| `0x603840` | `LoadScript()` parser | called by `0x603720`, `0x4d9ec4`, `0x602db4` |
| `0x4d9ec4` | LoadScript wrapper | `chdir("script")`, calls `0x603840`, `chdir("..")`; called by command handler and `0x596d04` |
| `0x603720` | startup/all-script load | diagnostic at `0x369ab9c` |
| `0x602db4` | `CScripts::Load()` save-game section | reads `SCRIPT_START` block, calls `0x603840` for each saved file name |
| `0x60d4e0` | `CScripts::SaveScript()` | serializes blocks: `SETUP`, `VIG name cond`, bodies, `END` |
| `0x60d270` | save-all helper | enumerates scripts and calls `0x60d4e0` |
| `0x5f46b0` | wrapper for save | calls `FUN_0060d4e0(a, b, 0)` |
| `0x596d04` | level load hook | builds `level` + extension string (`0x36903b8`), calls `0x4d9ec4(...,1)`, then `0x5f46e0()` |

### 5.2 `0x603840` parse flow

1. Opens the named file via `FUN_006a91ef`; failure logs "Error opening
   script file". **Confirmed**
2. Reads physical lines until CR (`0x0d`) into a 4096-byte buffer.
   It increments a line counter per line. **Confirmed**
3. Calls `FUN_00604650(line, &count, &token_array)`. This tokenizer splits
   on whitespace (`char <= ' '`) and supports double-quoted tokens.
   **Confirmed**
4. Calls `FUN_00604930(first_token)`. Result: `2` = SETUP, `3` = VIG,
   `1` = END, `0` = normal statement or comment. Comparison uses
   case-insensitive `0x6aa3d0`. **Confirmed**
5. Tracks the active block in `local_35c`:
   - `SETUP` (token count 1, kind 2) creates/gets a type-2 block.
   - `VIG` (kind 3) uses token 1 as name. Tokens 2.. become a condition
     expression object. Then it creates/gets a type-3 block.
   - `END` closes the active block and clears `local_35c`.
   - Nested `SETUP`/`VIG` and stray `END` log errors.
   - Statements outside a block log "Command not inside SETUP or VIG".
6. Normal statements inside a block: allocates a command node with
   `FUN_006049b0` (append to block body list), copies each token string into
   token nodes with `FUN_0061aad0`, then calls `FUN_00604b50` to validate
   the token grammar before the next line. **Confirmed** by call graph.
   This path applies to `IF`, `WHILE`, and ordinary statement lines.
7. At end of file, closes the file and clears flags bit `0x80` on
   `CScripts+0x0c`.

### 5.3 Expression parsing helpers

| VA | Role |
|---|---|
| `0x604650` | line tokenizer with simple quote handling |
| `0x61aad0` | append copied token node to token list |
| `0x61b970` | token node constructor |
| `0x61a670` | `ParseOperators`: re-splits each raw token on `&&`, `||`, `!`, `(`, `)`, spaces |
| `0x61a2d4` | `MarkUp`: sets token types, bracket depths, and handler pointers |
| `0x604dd4` | removes `( atom )` and `( ! atom )` bracket groups and decrements depth |
| `0x604b50` | `CheckGrammer`: calls ParseOperators, MarkUp, bracket cleanup, and grammar-matrix checks |
| `0x61ada0` | expression validation/constant folding; evaluates predicate calls at load time only for constant expressions (likely) |
| `0x61ac40` | `CScripts::GetEvalPtr` predicate lookup |
| `0x61b9f0` | switch-expression lookup in `CScripts+0x24` |
| `0x61bb90` | `CScripts::CheckEvalFunction` |

Grammar validation uses static matrices at `0x6b8724`, `0x6b8744`, and
`0x6b8844`. **Confirmed** addresses in `0x604b50`.

## 6. Evaluation of conditions and predicates

### 6.1 Initialization of handlers: `0x5f3fc0`

This function is called once from `FUN_00674ff0`. It calls:

- `FUN_005c3700` to register command group handlers at `CScripts+0x20`.
- `FUN_005c3810` to register predicate handlers at `CScripts+0x1c`.
- `FUN_005f3c30` to register switch-expression handlers at `CScripts+0x24`.
- Sets `CScripts+0x10 = 0x675690`, `CScripts+0x14 = 0x5f0d00`,
  `CScripts+0x18 = 0x5f3030`.
- Calls `FUN_005c3984` for UI predicates (`ISPLAYING-`, `ISINVISIBLE-`,
  `ISEQUIPED-`, `ISEXAMINED-`, `HASCRUCIBUSREPAIREDSOMETHING`).

### 6.2 Registered predicates and state words (`CScripts+0x1c`)

| Name | Kind | Handler VA |
|---|---:|---|
| `POS-` | 1 | `0x5f0d20` |
| `MSG-` | 1 | `0x5f0e90` |
| `CC-` | 1 | `0x5f1060` |
| `INAREA-` | 1 | `0x5f1140` |
| `FLYING-` | 1 | `0x5f12b0` |
| `ISDEAD-` | 1 | `0x5f1370` |
| `ONESEC` | 3 | `0x5f1440` |
| `HALFSEC` | 3 | `0x5f1460` |
| `TENTHSEC` | 3 | `0x5f1480` |
| `TENSEC` | 3 | `0x5f14a0` |
| `FIVESEC` | 3 | `0x5f14c0` |
| `ONEMIN` | 3 | `0x5f14e0` |
| `MENUEXIT` | 3 | `0x6756c0` |
| `CREDITSPAUSED` | 3 | `0x5f1500` |
| `SPEAKING` | 3 | `0x5f1520` |
| `CREDITSSKIP` | 3 | `0x5f1540` |
| `=` | 0 | `0x5f1590` |
| `>` | 0 | `0x5f16d0` |
| `<` | 0 | `0x5f1810` |
| `DOORSTILL-` | 1 | `0x5f1950` |
| `AFFORD-` | 1 | `0x5f1a10` |
| `ONMAP-` | 1 | `0x5f1af0` |
| `GOTORE-` | 1 | `0x5f1bc0` |
| `OBJINAREA-` | 1 | `0x5f1ca0` |
| `CARTINAREA-` | 1 | `0x5f1f30` |
| `CARTXPASTPOSID-` | 1 | `0x5f2090` |
| `CARTYPASTPOSID-` | 1 | `0x5f21f0` |
| `THISLEVEL-` | 1 | `0x5f2350` |
| `LANG-` | 1 | `0x5f2430` |
| `DOOROPEN-` | 1 | `0x5f2500` |
| `DOORCLOSED-` | 1 | `0x5f25c0` |
| `DISTFROM-` | 1 | `0x5f2680` |
| `DAMAGED-` | 1 | `0x5f2940` |
| `INCOMBAT-` | 1 | `0x5f2a00` |
| `EPCHANGED` | 3 | `0x5f2ac0` |
| `HPLESSTHAN-` | 1 | `0x5f2af0` |
| `HSACTIVE-` | 1 | `0x5f2cb0` |
| `ISINSHOP-` | 1 | `0x5f2dc0` |
| `ISPLAYING-` | 1 | `0x5c3350` |
| `ISINVISIBLE-` | 1 | `0x5c3410` |
| `ISEQUIPED-` | 1 | `0x5c34d0` |
| `ISEXAMINED-` | 1 | `0x5c3620` |
| `HASCRUCIBUSREPAIREDSOMETHING` | 3 | `0x5c36e0` |

The `ISPLAYING-`..`HASCRUCIBUSREPAIREDSOMETHING` rows come from
`FUN_005c3984` (called by `0x5f3fc0`). All other rows come from the main
registration block in `0x5f3fc0`.

Extra predicate handlers exist in the same code region, but no
registration site was found for them:

| Name | Handler candidate VA | Notes |
|---|---|---|
| `LOCKED-` | `0x5f3d80` | strips 7-char prefix, calls `0x5f7754` |
| `CANBEHIT-` | `0x5f3e40` | strips 9-char prefix, calls `0x5f77f4` |
| `ISFROZEN-` | `0x5f3f00` | strips prefix, likely same pattern |

They are not in the `CScripts+0x1c` list built by `0x5f3fc0`. Their
registration path or table is an open question.

### 6.3 Registered switch handlers (`CScripts+0x24`)

| Name | Kind | Handler VA | Behavior |
|---|---:|---|---|
| `RAND-` | 1 | `0x5f3050` | strips 5-char prefix, parses `n`, returns `rand()*n/RAND_MAX` style value (0..n-1) |
| `CHOICE` | 3 | `0x5f3160` | returns last dialogue choice value |
| `FLAG-` | 1 | `0x5f3180` | strips `FLAG-`, reads signed 16-bit variable value via `0x535ac4` |

### 6.4 Boolean evaluator: `FUN_00602ff4`

Signature: `uint EvalCondition(CScriptObject* expr, uint ctx)`. It returns
`1` for true, `0` for false, or `5` for missing expression. Callers pass
`ctx = 0` in all observed cases. **Confirmed** callers: `0x58ac70`,
`0x5f483c`, `0x5c9b24`, `0x619200`, `0x517680`.

Algorithm:

- If `expr+0x14` is nonzero, return it immediately (folded constant).
- Start at `expr+0x0c` token list. If token 0 is `IF` or `WHILE`, skip it.
- Walk tokens by recursion through `FUN_006032f4`.
- Token type `7` calls `handler(token_text, ctx)`.
- Token type `0`/`1` yields its numeric value.
- Type `4` (`||`) short-circuits when left is nonzero; type `5` (`&&`)
  short-circuits when left is zero.
- Type `6` (`!`) negates the next value.
- `token+4` holds bracket depth and drives reduction order.
- Predicate handler ABI: `int __cdecl handler(char* text, uint ctx)`.
  Most handlers return `1` immediately when `ctx != 0`; production callers
  pass `0`. **Confirmed** from timer and default handlers.

Open detail: both `&&` and `||` can share the same bracket depth. No
operator-precedence table was found. Same-depth reduction order therefore
needs a targeted trace before claiming `&&` binds tighter than `||`.

### 6.5 Default atom handler: `0x675690`

If a raw token matches no registered predicate or operator, `0x61a2d4`
gives it type `7` with handler `CScripts+0x10` (`0x675690`). That handler
calls `FUN_0060bc14(CFlags, text)`. This function binary-searches the
`CFlags` array by name and returns `1` when the entry exists and `0` when it
is absent. **Confirmed**

Important consequence: a bare variable token in a condition tests entry
**existence**, not the stored numeric value. Use `=`/`<`/`>` or
`SWITCH FLAG-...` to read the numeric value. **Confirmed** from `0x675690`
and `0x60bc14`.

## 7. Variable and flag store (`CFlags` at `0x01e4ef78`)

Layout (**Confirmed** from `0x4d9fc0`, `0x5f8234`, `0x6016d4`, `0x60bc14`):

| Offset | Type | Meaning |
|---|---|---|
| `0x0000..0x1f3c` | `Entry*[2000]` | sorted array of flags/variables |
| `0x1f40` | `int` | entry count |

Entry (`8` bytes, created by `0x61f530`): `+0` `char*` name, `+4` signed
16-bit value, `+6` padding. Names are sorted by case-insensitive compare
`0x6aa3d0`. Capacity is 2000; the code logs a warning above 1800.

| Function | VA | Role |
|---|---|---|
| `CFlags::Exists` | `0x60bc14` | binary search; returns 1 if name exists |
| `CFlags::Set` | `0x6016d4` | find name; update word at `+4`, or insert with value |
| `CFlags::Add` | `0x4d9fc0` | insert sorted; no-op if exists; warns when full |
| `CFlags::AddTo` | `0x4d9b14` | find name; add delta to word at `+4`, or insert |
| `CFlags::Remove` | `0x5f8234` | find name, free entry, shift array |
| `CFlags::ClearFlags` | `0x5f7f30` | free all entries and set count to 0 |
| value lookup | `0x4d9c84` via `0x535ac4` | read signed 16-bit value by name |
| string to int | `0x6a8e46` | integer parser (`atoi`-like) |

Command handler `0x5e9540` (state commands):

- `Set <name> <int>`: token count 3; calls `CFlags::Set`. **Confirmed**
- `Add <name>`: token count 2; calls `CFlags::Add(name, 0)`. The entry
  value is 0, but its presence makes bare-variable conditions true.
  **Confirmed**
- `Add <name> <int>`: token count 3; calls `CFlags::Add(name, value)`.
  There are two adjacent `Add` strings at `0x3696d4c` and `0x3696d50`;
  the handler tests both. **Confirmed**
- `AddTo <name> <delta>`: token count 3; calls `CFlags::AddTo`.
  **Confirmed**
- `Remove <name>`: token count 2; calls `CFlags::Remove`. **Confirmed**
- `RemoveMany`: token count 2; calls `FUN_005f8014`. **Confirmed**
- `ClearFlags`: token count 1; calls `CFlags::ClearFlags`. **Confirmed**

Comparison operators (`0x5f1590` `=`, `0x5f16d0` `>`, `0x5f1810` `<`)
split the raw token at the operator, look up the left name in `CFlags`,
read its signed 16-bit value, parse the right side with `0x6a8e46`, and
compare. **Confirmed** for `=`; `>`/`<` are symmetric by code shape.
`FLAG-` in `SWITCH` uses the same value lookup.

## 8. Execution engine

### 8.1 Block runner: `FUN_00618fe0(this, block)`

Signature: `void __thiscall RunBlock(CScripts* this, CScriptBlock* block)`.
**Confirmed**

1. Allocates a `0x0c` call frame. Sets `frame->cur = block->body` (`+0x0c`),
   `frame->block = block`, `frame->prev = this->frames`. Pushes onto
   `CScripts+0x08`.
2. Loops while `cur != 0`:
   - Sets flags bit `0x01`.
   - If `block+0x18 == 0` and flags bit `0x100` is clear:
     - If not paused (`flags & 2 == 0`): calls `FUN_00619200(this, cur)`
       and stores its return in `frame->cur`.
     - For a `VIG` block (`block->type == 3`), if stepping mode bit `0x04`
       is set, it sets pause bit `0x02`.
     - If paused: calls callback `[CScripts+0x14]` (`0x5f0d00`) and repeats.
   - Else clears `frame->cur` (stops frame).
   - If abort bit `0x100` is set, clears `frame->cur`.
3. Clears flags bit `0x01`, pops and frees the frame.

There is no instruction-level yield. A handler that wants to wait either
blocks inside itself (for example `Wait`) or sets the pause bit, which
makes the engine pump `0x5f0d00`.

### 8.2 Single-step interpreter: `FUN_00619200(this, cmd)`

Signature: `int __thiscall StepCommand(CScripts* this, CSCommand* cmd)`.
Returns the next command pointer, or `0` to end the frame. **Confirmed**

Control keywords are compared on the first token (case-insensitive):

- **`IF`**: evaluates the condition via `0x602ff4(cmd, 0)`.
  - Result 1: pushes a kind-1 control stack item (or skips dependent on
    stack state) and continues to the next statement.
  - Otherwise: scans forward for the matching `ELSE` or `ENDIF` (tracking
    nested `IF`/`ENDIF`) and jumps to the command after the chosen marker.
- **`ELSE`** encountered by normal flow: checks the top control item; if it
  is kind 1, pops it and scans forward to the matching `ENDIF`, then jumps
  past it.
- **`ENDIF`**: pops a kind-1 item if present, then advances.
- **`WHILE`**: evaluates condition. If result 1, pushes kind-2 item
  holding the `WHILE` command pointer. If result 0, scans to matching
  `ENDWHILE` and continues after it.
- **`ENDWHILE`**: reads the top control item. If kind 2, pops it and jumps
  back to the stored `WHILE` command. Otherwise advances past `ENDWHILE`.
- **`SWITCH`**: evaluates the switch expression via the `CScripts+0x24`
  handler table. It scans forward for a `CASE` whose integer equals the
  value, or for `DEFAULT`. If found, it sets the current command to that
  label node; if none matches, it skips to after `ENDSWITCH`.
- **`CASE` / `DEFAULT`** reached during normal execution: scans forward to
  matching `ENDSWITCH` (skipping nested switches). This implies cases do
  not fall through. **Likely**
- **`ENDSWITCH`**: advances to the next command.
- All other commands: calls `FUN_005c9b24(this, cmd, 1)`. If it returns 0,
  the step function writes an error message and advances (or treats it as
  unrecognized).

Nested block matching is done by counting command names in the flat list.
No jump table or precomputed branch targets are stored. **Confirmed**

### 8.3 Command dispatch entry: `FUN_005c9b24`

Signature:
`int __thiscall Dispatch(CScripts* this, CSCommand* cmd, int execute)`.

- Caller: `0x619200` at `0x61954c` with `ECX = CScripts`, arguments
  `(cmd, 1)`.
- It allocates a temporary `char* argv[token_count]` from the command
  token list (including command name at index 0).
- Built-in engine commands checked first:
  `LoadScript`, `UnloadScript`, `RunS`, `TryToRunS`, `RunSetup`, `LogOff`,
  `LogOn`, `pause`, `unpause`, `abort`, `cancelabort`, `stepmode`, plus
  debug/time controls `swbp`, `rem`, `off`, and step/format checks.
- If no built-in matches, it walks the handler list at `CScripts+0x20`.
  Each handler has signature:
  `int __cdecl Handler(char** argv, int token_count, int execute)`.
  The first handler that returns nonzero handles the command.
- Returns `1` when handled, `0` when unhandled.

Registered command group handlers, in tried order (from `0x5f3fc0`):

| Order | VA | Known command family |
|---:|---|---|
| 1 | `0x5e9540` | `Set`, `Add`, `AddTo`, `Remove`, `RemoveMany`, `ClearFlags` |
| 2 | `0x5e9790` | unparsed group |
| 3 | `0x5e9d30` | unparsed group |
| 4 | `0x5eb490` | `Wait`, `GetChoice`, `PostMsg`, `SetChoiceToExit`, `MSG-`-related |
| 5 | `0x5f0990` | camera commands (`CamCut`, `CamPan`, `FreeCam`, etc.) |
| 6 | `0x5beb90` | unparsed group |
| 7 | `0x5c4130` | character/control commands, includes `WaitUntilDamaged` string |

All handlers check token count and compare command names with
case-insensitive `0x6aa3d0`. **Confirmed**

### 8.4 `RunS`, `TryToRunS`, `RunSetup`, `LoadScript`, `UnloadScript`

All are implemented inside `0x5c9b24`:

- **`LoadScript <file>`**: requires token count 2. Calls
  `FUN_004d9ec4(file, 1)`; that changes into `script`, calls parser
  `0x603840`, and changes back.
- **`UnloadScript <file>`**: requires token count 2. Walks the block list,
  removes every block whose `block+0x00` source filename matches
  `<file>` (case-insensitive), frees the nodes.
- **`RunS <name>`**: requires token count 2. Walks blocks; selects the
  first block with `type == 3` and matching name (case-insensitive). Calls
  `FUN_00618fe0(block)` directly. Condition is not evaluated.
- **`TryToRunS <name>`**: same lookup, but first evaluates
  `block+0x10` condition with `0x602ff4`. Runs the block only when the
  result is `1`. If `block+0x10 == 0`, it does nothing.
- **`RunSetup`**: requires token count 1. Finds the first block with
  `type == 2` and runs it.

### 8.5 `FUN_005f46e0` setup runner

No arguments. Checks `DAT_034fa720 & 0x20`; returns immediately when set.
Otherwise:

1. Finds the first block with `type == 2` (SETUP) and runs it.
2. Finds VIG `EnteringMap` and runs it.
3. Finds VIG `TempSetup` and runs it.
4. If a name is missing, formats a diagnostic (`A type VIG...`).

Callers: `0x596d04` (level load) and `0x4c8ab0` (load/save logic).
The same `EnteringMap` then `TempSetup` sequence appears inline in map
init `0x598190`. **Confirmed**

### 8.6 `FUN_005f483c` condition-gated VIG call

Signature appears to be `(bool force, int type, ...)` with block name in a
register or stack slot; Ghidra did not recover the full signature. Behavior:

- Walks block list for matching name and `block->type == type` (3 for VIG).
- If `force != 0`, runs `FUN_00618fe0(block)`.
- Else evaluates `block+0x10` with `0x602ff4`; runs only when result == 1.
- If `block+0x10 == 0`, does nothing.

Callers: `0x535af0` (checks a string starts with `g_`, then calls this)
and `0x62fe14` (object-name hooks for `contract` and `flutescroll`).
Similar name-lookup logic also exists inline in `0x517680`.

## 9. VIG polling tick and timers: `FUN_0058ac70`

Called from `0x58a100`. It runs only when `DAT_034fa720 & 0x20 == 0`.
**Confirmed**

1. Calls `timeGetTime()`, computes milliseconds since last tick
   (`DAT_01e4cff0`), clamps negative deltas to 0.
2. Adds the delta to six independent counters and sets one flag when each
   threshold is exceeded:
   - `DAT_01e4cfdc > 500` -> `HALFSEC` (`0x6b86f0`), reset counter.
   - `DAT_01e4cfd8 > 100` -> `TENTHSEC` (`0x6b86ec`), reset counter.
   - `DAT_01e4cfe0 > 1000` -> `ONESEC` (`0x6b8518`), reset counter.
   - `DAT_01e4cfe8 > 10000` -> `TENSEC` (`0x6b8524`), reset counter.
   - `DAT_01e4cfe4 > 5000` -> `FIVESEC` (`0x6b8520`), reset counter.
   - `DAT_01e4cfec > 60000` -> `ONEMIN` (`0x6b86e8`), reset counter.
3. If `CScripts` is not paused (`flags & 2 == 0`), walks all blocks from
   `CScripts+0x00`:
   - For each block with `type == 3`, nonzero `block+0x10`, and
     `EvalCondition(block+0x10, 0) == 1`, calls `FUN_00618fe0(block)`.
   - Blocks run inline and to completion before the scan continues.
4. Calls `FUN_005edbd4()`.
5. Clears all six timer flags to 0.

Consequences (**Confirmed**):

- Timer atoms are true only during the poll pass of the tick in which the
  threshold elapsed. All VIGs polled in that tick see the same timer flag.
- There is no per-VIG timer phase or reset-on-failed-conjunction. Each VIG
  condition is simply re-evaluated each tick.
- Timer flags are global, not per script.

`FUN_005edbd4` is a large game update routine with profiling tags such as
`Script` at `0x3697758`. `Wait` calls it in a loop. `0x5f0d00` calls it as
well with `EAX=2` when the script is paused.

### 9.1 `Wait` command (in `0x5eb490`, xref at `0x5ebf75`)

- Requires token count 2 (`Wait <n>`).
- Parses `n` with `0x6a8e46`.
- Computes `deadline = _DAT_00709bf0 + n * 0.0015` as a double.
- Loops while `now < deadline`, `DAT_0355910c == 0`, and
  `FUN_00689ba0() == 0`.
- Each iteration sets `DAT_03575f44 = 1`, calls `FUN_005edbd4()`, then
  clears `DAT_03575f44`.
- `DAT_0355910c` is a skip flag set by input handling (`0x58d900`), which
  also toggles `CScripts` flags bit `0x10`.

This is a blocking busy-wait that pumps the game loop. It does not yield a
continuation. **Confirmed** for handler logic.

## 10. Messages and choices (partial)

- `PostMsg <id>` in `0x5eb490` copies the message string into the buffer at
  `DAT_0213f474 + DAT_02140474 * 0x100`. **Confirmed** (handler code).
- `GetChoice`, `SetChoiceToExit`, and `SetChoiceToExit`-related state live
  in the same handler group. `SetChoiceToExit` clears `DAT_0213f3d4`.
  **Confirmed**
- `MENUEXIT` handler `0x6756c0`: when `ctx != 0`, returns 1; otherwise
  returns 0 if `DAT_0213f3d4 != 0`, else returns 1. **Confirmed**
- `CHOICE` switch handler `0x5f3160` returns the current choice value.
  **Confirmed** by registration; body not fully traced.

## 11. Open questions

1. **Command mapping**: per-command handlers and semantics belong to the
   Phase 2.3 dispatch map. This note only identifies the entry
   `0x5c9b24`, the handler list order, and the command ABI.
2. **Prefix predicate case sensitivity**: exact names use case-insensitive
   `0x6aa3d0`. Prefix and substring handlers use `strstr` (`0x6a9660`),
   which is case-sensitive in this binary. Confirm with a lowercase
   predicate test or corpus case-folding rule.
3. **`&&` vs `||` precedence**: `token+4` stores only bracket depth. No
   precedence table was found. Verify same-depth left-to-right reduction.
4. **`SWITCH` fallthrough**: code path suggests each case stops at the
   next `CASE`/`DEFAULT`/`ENDSWITCH`. Confirm with a runtime test or a
   focused decompile of the case-scan loop.
5. **`block+0x18` writer**: the block runner checks this field for zero.
   The writer and exact meaning (disabled/unloaded flag?) are unknown.
6. **CScripts fields `+0x18` and `+0x28..0x80`**: `+0x18` holds `0x5f3030`
   with unknown call sites. `+0x28` is an embedded iostream-like object
   used by `SaveScript`.
7. **`Wait` time unit**: multiplier `0.0015` is confirmed. The unit and
   update rule of `_DAT_00709bf0` are not fully traced.
8. **`Wait` skip predicate**: `FUN_00689ba0` is not identified yet.
9. **Script arguments**: no general argument list or `GetArg` command was
   found. Commands receive only their own token strings. Confirm no hidden
   argument mechanism exists when mapping commands.
10. **Predicate handler ABI**: `ctx != 0` returns `1` for many handlers.
    All observed callers pass `0`. The purpose of `ctx` is open.
11. **Sub-handler semantics**: handlers for individual predicates
    (`0x5f0d20`..`0x5f2dc0`) were registered but not individually traced.
12. **`FUN_00598190` vs `FUN_005f46e0`**: both run `EnteringMap` and
    `TempSetup`. Determine which path runs at map load and which runs at
    level-script load.
