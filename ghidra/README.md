# Ghidra Workspace

This area stores repeatable Ghidra scripts and analysis notes for the original binaries.

## Notes

- `notes/vm-dispatch.md` — script VM command dispatch map, group handlers, calling convention, and coverage.
- `notes/dispatch-map.tsv` — machine-readable command -> compare site -> handler address table.
- `notes/vm-runtime.md` — loader, parser, predicate evaluator, `CFlags`, execution engine, VIG polling, and timers.
- `notes/renderer-dll.md` — `D3d7Lib.dll` internals, ABI, game call sites, and open questions.
- `notes/renderer-exports.tsv` — all 76 renderer exports with signature summary, D3D7 behavior, and engine mapping.

## Scripts

- `scripts/dispatch_extract.py` — Capstone Python helper used to trace the command compare chains. It expects the original `SoulbringeVCnoeax.exe` at the path recorded in the script and needs the `capstone` Python package.
- `scripts/SbQuery.java` — Ghidra headless query helper for xrefs, disassembly, and decompilation of selected functions.
- `scripts/DumpInfo.java`, `FindWalker.java`, `ListFuncs.java`, `VerifyGroups.java` — small Ghidra Java helpers used during the dispatch survey.
- `scripts/renderer_Dump.java`, `renderer_Pick.java`, `renderer_GameScan.java`, `renderer_GameCalls.java`, `renderer_GameVtbl.java` — Ghidra helpers used for the renderer DLL export analysis and game EXE call-site scan.

Ghidra 12.2 at `C:\Users\Lemis\AppData\Local\Programs\ghidra_12.2_PUBLIC` was used with temporary projects outside the repository. Original binaries stay in the local game installation. Do not commit decompiled listings that include large portions of original code.
