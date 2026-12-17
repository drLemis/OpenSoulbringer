# Data Formats

Status: Phase 0 skeleton. The validated format reference arrives in Phase 1.

Phase 1 documents each format with binary layout, offsets, types, sizes, cross-references, endianness, compression quirks, and unresolved fields. The `opensoulbringer inspect` subcommand validates each parser against real files.

Planned sections:

- Script language (`.s`) — also covered in `docs/SCRIPT_LANG.md`.
- B16 textures (`.b16`).
- Object placement (`NWOBJ.DAT`).
- Save files (`s_main.sav`).
- Localization (`lang.dat`).
- Bink video (`.bk`).
- Format validation command and summary contract.

Phase 0 reference leads live in `docs/reference/`.
