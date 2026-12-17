# Script VM Implementation (Phase 2.3)

Status: Phase 2 VM core implemented. Evidence-based dispatch notes are in `ghidra/notes/vm-dispatch.md`; runtime findings are in `ghidra/notes/vm-runtime.md`.

## Modules

- `src/script/parser.rs` — tokenizer, parser, AST, diagnostics (P2.1).
- `src/script/commands.rs` — command-name registries generated from `ghidra/notes/dispatch-map.tsv` and the 69 scripts.
- `src/script/error.rs` — `VmError` with line and command context.
- `src/script/host.rs` — `ScriptHost` contract, `Value`, `HostCall`, and `MockHost`.
- `src/script/vm.rs` — `ScriptVM`, options, control-flow execution, state commands, built-in routing, and validation mode.

## Dispatch coverage

The Phase 2.2 dispatch analysis mapped 265 of 267 corpus action commands to compare sites and handler blocks. `StartRecord` and `StopRecord` have no string or compare site in the executable. The VM still recognizes them and forwards them to the host.

Command registries:

- 340 action commands: 338 commands in the seven original handler groups plus `StartRecord` and `StopRecord`.
- 267 action commands occur in the 69 shipped scripts.
- 14 script-level built-ins: `LoadScript`, `UnloadScript`, `RunS`, `TryToRunS`, `RunSetup`, `LogOff`, `LogOn`, `pause`, `unpause`, `abort`, `cancelabort`, `stepmode`, `rem`, `swbp`.
- 9 control keywords: `IF`, `WHILE`, `ENDIF`, `ENDWHILE`, `ELSE`, `SWITCH`, `CASE`, `DEFAULT`, `ENDSWITCH`.

## Execution model

- The VM owns script variables as case-insensitive names mapped to signed 16-bit values stored in `i64` cells. Missing variables read as zero in comparisons. `Set`, `Add`, `AddTo`, `Remove`, `RemoveMany`, and `ClearFlags` are handled inside the VM, matching the original `CFlags` operations.
- `Add <name>` inserts the flag with value 0 when absent. `Add <name> <value>` inserts with that value when absent and keeps an existing value. A bare variable atom in a condition tests entry presence, as the original default atom handler does. `Remove` deletes the entry. `AddTo` inserts a missing variable with the delta value.
- `IF`, `WHILE`, and `SWITCH` execute from the parser AST. `&&`, `||`, and `!` short-circuit. Comparisons use VM variables first, then the host's optional variable lookup. Other atoms test VM/host variable presence first, then call `ScriptHost::predicate`.
- `SWITCH RAND-n` calls `ScriptHost::random_below(n)` and validates that the result lies in `0..n`. `SWITCH Choice` calls `ScriptHost::last_choice()`. `SWITCH FLAG-var` reads a VM or host variable.
- `RunS` executes a registered VIG body synchronously when one exists. `TryToRunS` first evaluates the VIG condition and runs the body only when it is true. Unresolved targets call the host. `max_call_depth = 0` forwards every call to the host.
- `RunSetup` executes the registered SETUP body, or calls the host when none is registered or in validation mode.
- All other game-facing action commands call `ScriptHost::action(canonical_name, args)`. Phase 4's `GameSession` host will dispatch these names to the gameplay systems.
- Built-ins other than `RunS`, `TryToRunS`, `RunSetup`, and `rem` call the host with the canonical built-in name. `rem` is a no-op.
- Unknown commands return `VmError` with the source line and command name. Step limits, call-depth limits, argument errors, and host errors are explicit and never panic.

## Options

`VmOptions` controls `max_steps`, `max_loop_iterations`, and `max_call_depth`.

- Normal mode: 1,000,000 steps, 10,000 loop iterations, call depth 16.
- Validation mode: one loop-body iteration per loop and call depth 0. Loops stop after one iteration and mark `loops_truncated`. `RunS`/`TryToRunS` go to the mock host, so single-pass validation cannot recurse.

## Validation

The ignored integration test `tests/script_validation.rs` runs all 69 scripts through the Phase 2 VM with a fresh deterministic `MockHost`.

Observed result:

- 69 scripts parsed with 0 errors.
- 1,093 blocks executed (58 `SETUP` + 1,035 `VIG`).
- 245 distinct commands executed in the single-pass run.
- 13,123 host calls recorded.
- 22 corpus commands were not reached because they sit in branches that the deterministic mock did not take. Every one of the 267 corpus action commands is covered by the direct handler test in `tests/script_commands.rs`.
- 0 unknown commands.

The mock host returns `false` for predicates by default, 0 for random and choice values unless configured, and records every action call.

## Unverified semantics left for Phase 4

- Exact effects and argument validation of individual game-facing action commands are deferred to the real `GameSession` host.
- `RemoveMany` takes one word in the original; its helper `0x5f8014` matching rule is unverified. The VM currently removes flags whose names start with the argument.
- `LoadScript` / `UnloadScript` are forwarded to the host instead of mutating the VM's registered script table. `RunSetup` uses one registered SETUP body.
- VIG polling, timer reset, `Wait` blocking behavior, and same-depth `&&`/`||` precedence remain Phase 4 checks.
- Variable-name case sensitivity is treated as case-insensitive in the VM. The original has not been proven on that point.
- `execute_flag = 0` dry-run behavior observed in the original groups is not exposed in the Phase 2 VM API.
