# Ghidra Workspace

This area stores repeatable Ghidra scripts and analysis notes for the original binaries. No original binaries, decompiled listings with large portions of original code, or game data are committed. All analysis reads the local installation read-only and uses temporary Ghidra projects outside the repository.

## Notes

### Renderer and text/UI

- `notes/renderer-dll.md` - `D3d7Lib.dll` internals, ABI, game call sites, and open questions.
- `notes/renderer-exports.tsv` - all 76 renderer exports with signature summary, D3D7 behavior, and engine mapping.
- `notes/text-ui.md` - fonts, HUD, menu layout, and text/UI rendering evidence.

### Script VM, world, entities, gameplay

- `notes/vm-dispatch.md` - script VM command dispatch map, group handlers, calling convention, and coverage.
- `notes/dispatch-map.tsv` - machine-readable command -> compare site -> handler address table.
- `notes/vm-runtime.md` - loader, parser, predicate evaluator, `CFlags`, execution engine, VIG polling, and timers.
- `notes/world-load.md` - world/map loading, coordinates, height formula, terrain path, and player start.
- `notes/entities.md` - entity system: live objects, save mapping, and script handlers.
- `notes/items.md` - items, inventory, equipment, shops, and item script handlers.
- `notes/dialogue.md` - dialogue system, profiles, voice parts, and state model.
- `notes/ai-combat.md` - AI state machine, controllers, navigation, combat, and hooks.
- `notes/audio-bink.md` - audio tables, playback, cutscenes, Bink flow, and main loop.
- `notes/save-serialization.md` - save/load serialization for `s_main.sav`, `s_script.sav`, `s_ai.sav`, and `save.dat`.
- `notes/gameplay-gaps.md` - remaining Phase 6 P6.4 gameplay fidelity gaps and evidence.

## Scripts

Python helpers (read-only; no game launch):

- `scripts/dispatch_extract.py` - Capstone Python helper used to trace the VM command compare chains. Expects the original `SoulbringeVCnoeax.exe` at the path recorded in the script and needs the `capstone` package.
- `scripts/script_audit_corpus.py` - P6.2 script closure audit. Reads `data/script/*.s`, `maps.dat`, and `nwobj.dat`; compares corpus command/predicate use with session dispatch and emits JSON.
- `scripts/render_parity_probe.py` - P6.3 render-parity probe for camera constants, save camera reads, projection samples, and optional region diffs (`--regions`). Needs `pefile`; Pillow/numpy for regions.

Ghidra Java helpers (headless):

- `scripts/SbQuery.java` - general query helper for xrefs, disassembly, and decompilation of selected functions.
- `scripts/DumpInfo.java`, `FindWalker.java`, `ListFuncs.java`, `VerifyGroups.java` - small helpers used during the VM dispatch survey.
- `scripts/renderer_Dump.java`, `renderer_Pick.java`, `renderer_GameScan.java`, `renderer_GameCalls.java`, `renderer_GameVtbl.java` - renderer DLL export analysis and game EXE call-site/vtable scanning.
- `scripts/world_load_Query.java` - Phase 4.1 world/map loader query commands.
- `scripts/entity_Query.java` - Phase 4.2 entity-system query commands.
- `scripts/dialogue_Query.java` - Phase 4.6 dialogue research queries.
- `scripts/ai_combat_Scan.java` - Phase 4.3/4.4 AI and combat scan/decompile commands.
- `scripts/audio_Query.java` - Phase 5.3 audio/cutscene/performance survey queries.
- `scripts/text_ui_Query.java` - Phase 5.1 text/UI queries.

Ghidra 12.2 at `C:\Users\Lemis\AppData\Local\Programs\ghidra_12.2_PUBLIC` was used with temporary projects outside the repository. Original binaries stay in the local game installation. Do not commit decompiled listings that include large portions of original code.
