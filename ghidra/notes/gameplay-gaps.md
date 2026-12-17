# P6.4 gameplay fidelity gaps

Status: reverse-engineering survey for the remaining Phase 6 P6.4 gaps in
`E:\Code\OpenSoulbringer`.

Inputs (read only):

- EXE: `E:\SteamLibrary\steamapps\common\Soulbringer\SoulbringeVCnoeax.exe`
  (image base `0x00400000`).
- AI DLL: `E:\SteamLibrary\steamapps\common\Soulbringer\data\ai.dll`
  (preferred base `0x10000000`).
- Data: `data\actions.dat`, `data\cinfo.dat`, `data\obj.dat`, `data\script\*.s`,
  `levels\**\pathfind.tyy`, `levels\**\pathfind.tyz`.
- Code: `src/ai/**`, `src/combat/**`, `src/inventory/**`, `src/dialogue/**`,
  `src/session/**` (read only; no Rust file was edited).

Method: existing analyzed Ghidra projects under the temporary folder, headless
Ghidra decompilation/disassembly (`entity_Query.java`), and read-only Python
`pefile`/`capstone` scans. No original file was modified, the original game was
not launched, and no commit was made.

Labels:

- **Confirmed**: read from instructions, data, or validated byte layouts.
- **Likely**: strong inference from the code path or data.
- **Open**: not traced far enough.

---

## 1. Prioritized gap register

Priority is by gameplay and deterministic-state impact. Effort is S (<1 day),
M (1-3 days), L (>3 days).

| Pri | Gap | Current Rust behavior | Original evidence | Effort |
|---|---|---|---|---|
| P0 | AI/moving-object iteration order | `AiEngine` updates actors in ascending `ActorId` (`BTreeMap`); snapshots positions before each inner substep. | `FUN_10038830` (`0x10038830`) **prepends** each node to a list (`*piVar1 = *list; *list = piVar1`). `FUN_1001a4b0` walks `map+0x3c` and `map+0x54` from the head. Newest spawned/inserted object updates first. **Confirmed**. | S-M |
| P0 | Consumable/item use effects are absent | `src/inventory` exposes data and charge decrement only; no action dispatch, no food/potion/bomb/scroll/wand/status effect. | `actions.dat` ids `0..81` are use actions. `FUN_0068f430` registers one callback per action in a `0x20`-byte descriptor table at `0x3669638` (callbacks at `+0x18`, populated by `FUN_00416044`). Callbacks consume one item via `0x4817e4` (or wand charge via `0x481604`) and apply effects. Full table in section 2.2. **Confirmed**. | M |
| P0 | Normal combat uses the debug `+0xc8` damage path | `GameSession` maps AI actor kind `4` to `apply_hit_c8` (base 50, weights `0/1/0`) and other kinds to `apply_hit_198` (base 30, `0.1/0.1/0.8`). | Engine callback `+0xc8` (`0x00530dc0`) has only 3 call sites in `ai.dll` (`0x1002d2b5`, `0x1002d2dc`, `0x1002d41d`), all inside `FUN_1002cfc0`, an AI debug/edit overlay using mouse position/angle cones and debug drawing (`engine+0x178`, `+0x1b8`). Normal collision `FUN_10018de0` calls only `+0x150`/`+0x198` (primary) or `+0x19c`/`+0x1a0` (secondary); `+0x150`, `+0x19c`, `+0x1a0` are stubs in this build, so the only live contact damage is `+0x198` (base 30). **Confirmed call sites; debug-overlay classification Likely**. | S-M |
| P0 | Shop pricing formula not implemented | `src/inventory/shop.rs` stores base value and factors; no price function. | Exact formulas in `0x0063cfe4` and `0x0063e910` with constants at `0x36a0f20..`. See section 2.3. **Confirmed**. | S |
| P0 | `AwardEP`/`ChangeXP` remain pending reward hooks | `CombatState` stores `RewardHook::AwardEp/ChangeXp`; session never mutates XP/level. | `AwardEP` adds the flag's `i16` value to player `char+0x34` (EP/XP), compares against threshold table `0x6b8410` indexed by level byte `char+0x38`, increments level and `DAT_006b84b4 += 6`. `ChangeXP` writes the flag value to matched cinfo profile `+0x4c`. See section 2.7. **Confirmed**. | S |
| P0 | Damage relation defaults to normal | `CombatWorld::damage_relation` defaults `-1`; session does not map cinfo profile token 8 (`+0x20`). | `FUN_00689aa0` returns cinfo profile `+0x20`; `0x0045e1ac` normalizes `-1` to `0` and returns immediately for relation `3`. Death animation selection also branches on relation. See section 2.4. **Confirmed**. | S-M |
| P1 | AI controller state machines are approximations | High-level approximation documented in `ai-implementation.md`; approach/wander/follow/attack do not match original fields, thresholds, and callbacks. | Exact vtables, fields, constants, and method roles in section 2.5. **Confirmed** for constructors/methods/constants; some field semantics **Likely**. | L |
| P1 | Collision geometry and layers are simplified | Attack bridge uses a 70-unit range check and target validity. | Original broad-phase AABB (`+0x34..+0x40`), exact overlap virtual `+0x50`, collision masks in moving-object flags `+0x58` (`0x800`, `0xb00`, `0x300`, `0x41`, `0x80`, `0x10`), group/owner `+0x2c`. See section 2.5.2. **Confirmed** dispatch; shape math per class **Open**. | M-L |
| P1 | `pathfind.tyy` middle and `pathfind.tyz` body unknown; fallback A* differs from original | Parser keeps header and opaque middle; navigation uses deterministic 4-connected A*/BFS. | Full file sizes/layout and loader formulas decoded in section 2.5.3; all 25+ sampled files match `20+4a+10b+48c+8WH` and `6E+8N`. **Confirmed** layout; search body **Likely**. | L |
| P1 | Attack action timing uses invented constants | `attack_windup_seconds=0.4`, cooldown 1.2/2.5, fixed range 70. | Actual attack controller objects, wrappers, engine callbacks, and cinfo ability entries are in section 2.1. Constants include 1200/2500 ms wrappers and random 1100; exact `actions.dat` column-to-window mapping remains partial. **Confirmed** structure; mapping **Open**. | L |
| P1 | Dialogue skip/abort, interrupt, and choice quirks are approximate | Dialogue module has `skip_speech`, `cancel_choice`, 16 choice rows, and keyboard helpers. | Original uses `0x0355910c` skip flag and `0x02b92004` abort flag with per-frame clear rules; `Say`/`QuickSay` overwrite active line unless abort/skip is set; choices are mouse-hit-tested only (no keyboard writer found). See section 2.6. **Confirmed**. | S |
| P1 | Death animation selection/RNG tails only partially mapped | Rust ports relation branches and codes 0..7 from `0x0045e1ac`; constants at `0x0367b760..` and helper `0x0045ff3c` not yet folded in. | `0x0045fe8c` gets actor kind -> `0x0045ff3c`; if `0x00689b20` is nonzero it returns code `4` with no RNG. Otherwise `_rand()` selects death/hurt branches using constants at `0x0367b760..0x0367b788`. **Confirmed** calls/constants; exact probabilities **Open**. | M |
| P2 | Container weight enforcement | `Inventory::fits_weight` exists as a helper; add path does not enforce weight. `ItemDef.container_max_weight` is parsed as `u16` though the original field is `u8`. | `FUN_005e5fc0` is the only reader of def `+0x51`; it has **no call sites** in the EXE, and `0x00542458`/`0x0067ce10` do not check weight. Original appears not to enforce container max weight. **Confirmed static; runtime confirmation Open**. | S |
| P2 | Surface categories `0..9` semantics | Surface category is carried but does not block or weight movement beyond `passable_at`. | `0x10003cc0` maps incoming category through table `0x1007c0e0 = [9,1,2,3,4,8,5,6,7,0]` and stores params separately. `0x10003f20` clears moving-object bit `0x2000` for special cells. Consumer rules remain **Open**. | M |
| P2 | Loot generation/chance and `actions.dat` remaining columns | Not implemented from `obj.dat`/placement chance. | `nwobj.dat` placement chance and `WillBuy` masks are not resolved in this pass. **Open**. | M |

---

## 2. Reversed original behavior

### 2.1 `actions.dat`, cinfo ability entries, and attack timing

#### 2.1.1 `actions.dat` record layout (Confirmed)

- Loader: `FUN_0040d8d0` (`0x0040d8d0`). Global object base `0x0365ea1c`
  (`0x0068f430` loads it with `MOV ECX,0x365ea1c`).
- Count at `0x03669600`; records start at `0x0365ea20`, stride `0x2c` (44
  bytes), maximum 1000. Retail file has **368 records**, IDs `0..81` contiguous
  then sparse up to `693`.
- File syntax: 368 lines, 26 whitespace tokens each, `START ... END`.
- Record fields relative to entry base (entry = `0x365ea20 + id_slot*0x2c`):

| Offset | Type | Source token | Meaning / evidence |
|---:|---|---|---|
| `+0x00` | `i32` | token 1 | Action/ability ID (unique, 0..693). Lookup loops compare this value (`0x00416044`, `0x0041a3d4`, `0x004e4d8d`). |
| `+0x04` | `char*` | token 2 | Object definition ID (`mace`, `apple`, `mscroll_banish`, ...) or null for `#`. Every non-`#` value exists in `obj.dat`. |
| `+0x08` | `char*` | token 4 | `adNNNN` string or null for `#` (64 distinct values, 305 are `ad0000`). |
| `+0x0c` | `i32` | token 5 | Numeric field (values 0, 15..250; 305 zeros). |
| `+0x10` | `u32` | tokens 6..13, 21..24 | Flags. Token bits map: token6 -> `0x02`, token7 -> `0x01`, token8 -> `0x04`, token9 -> `0x08`, token10 -> `0x10`, token11 -> `0x20`, token12 -> `0x40`, token13 -> `0x80`; token21 -> `0x100`, token22 -> `0x200`, token23 -> `0x400`, token24 -> `0x800`. `0x004e4d8d` tests `0x100/0x200/0x400/0x800`; `0x0041bd9c`/`0x0041c07c`/`0x0041c35c` test `0x04/0x08/0x20`. |
| `+0x14` | `u16` | token 14 | Weapon class: `dagger`->1, `M1H`->1, `M2H`->2, `MSL`->3, `F1H`->1, `#`/other->0. |
| `+0x16` | `u16` | token 15 | Small integer (0..22; mostly 1). |
| `+0x18` | `char*` | token 16 | Capture/animation string (`MOAL1`, `RNMECA1`, `MSP_LGT2`, ...) or null for `#`. |
| `+0x1c` | `i32` | token 17 | Integer parameter (0..715). |
| `+0x1e` | `u16` | token 18 | Small parameter (0,1,2,3,6,7,8,9). |
| `+0x20` | `i32` | token 19 | Integer parameter (0..9999). |
| `+0x24` | `char*` | token 3 | `actNNN` string (e.g., `act035`); localized by `FUN_0041a3d4` through text dictionary `0x00640d64`. |
| `+0x28` | `char*` | token 20 | Spell school/label (`Poos`, `Knives`, `Medicines`, `Storms`, ...) or null for `#`. |

- `FUN_00416044` consumes action fields: it registers the capture through AI
  callback `+0x228` using `token2`/`token16` defaults (`apple`/`MV16G1`) and
  parameters from `token15` (`+0x16`), `token17` (`+0x1c`), `token18` (`+0x1e`),
  `token19` (`+0x20`). It also locates the descriptive table entry at
  `0x3669638 + id*0x20`.
- Runtime action descriptor table `0x03669638`, stride `0x20`, `0x0068f430`
  registers callbacks for sequential IDs `0..411` (173 callback slots found;
  ids `0..81` are item-use actions, ids ~`258..322` overlap cinfo ability IDs).
  Observed entry fields: `+0x00` byte flags; `+0x06` byte definition bucket and
  `+0x08` `u16` definition index (used by `0x004817e4` to remove the consumed
  item); `+0x18` function pointer invoked at `0x00417298`, `0x0041802e`,
  `0x00418812`; `+0x1c` second callback invoked at `0x0045cb51`.

#### 2.1.2 cinfo ability entries and engine callbacks (Confirmed)

- `cinfo.dat` has 195 profiles. `FUN_00644650` parses each 131-token line into a
  `0x114`-byte profile; `FUN_00673820` loads the file into the linked list at
  `*0x035565c8` (next pointer at profile `+0x110`).
- Profile fields relevant to gameplay:

| Profile offset | Source token | Evidence / meaning |
|---:|---:|---|
| `+0x00` | 1 | Profile ID string (`Erev_Gargos2`, ...). |
| `+0x08` | 3 | Secondary string; used to match runtime character/template profile ID. |
| `+0x18` | 6 | Short code, lowercased (e.g., `os`, `nc`). |
| `+0x1c` | 7 | Portrait filename. |
| `+0x20` | 8 | Relation/team integer (`0`:149, `1`:40, `2`:3, `3`:1, `4`:1 profiles). Returned by `FUN_00689aa0`; relation `3` blocks damage. |
| `+0x34` | 14 | Integer flag read by `FUN_00689b20`; nonzero makes death helper `0x0045ff3c` return code `4` without RNG. |
| `+0x4c` | 19 | 4-byte field written by `ChangeXP` (see 2.7). |
| `+0x6c` | 27 | Model/action-set name (`M_EXECBLADE`, `M_CLUB`, ...); used by engine callbacks `0x00533db0`/`0x00533e70`/`0x00533f30` to look up animation/action nodes in table `0x0218375c`. |
| `+0x9c` | 48.. | Head of linked list of 9 ability slots, each a `0x1c`-byte node: `+0x00 i32 action_id`, `+0x04 char* type` (`Defensive`/`Offensive`), `+0x08/+0x0c/+0x10 f32`, `+0x14 char* trailing`, `+0x18 next`. |

- Cinfo ability action IDs all exist in `actions.dat` (verified for all 25
  distinct non-`-1` IDs; maximum 322).
- Engine callback `+0x17c` (`0x00533db0`) returns a profile model/action-set
  record field (`puVar3[2]`) found by `profile+0x6c`; `+0x180` (`0x00533e70`)
  is the companion query; `+0x184` (`0x00533f30`) returns node fields and flags
  from descriptor table `0x3669638`. `+0x188` (`0x005341f0`) returns the count of
  ability entries and `+0x18c` (`0x00534280`) fills 9 outputs per entry:
  localized action-id string, success flag, `type` string, three floats, and
  trailing string.
- All seven AI attack commands (`0x10004940`, `0x10004f50`, `0x10005480`,
  `0x100062e0`, `0x10005940`, `0x100067a0`, `0x10005e10`) use both callback
  groups. They build:
  - a capture/frame list object `0x2c` bytes, vtable `0x1007c534`
    (`+0x0c=0x1004ecf0` advances frame index using engine animation tests
    `+0x118`/`+0x138`, loops via `+0x28`; `+0x10=0x1000d3a0` checks
    `count <= current`; `+0x30=0x1002b550` belongs to wrapper below);
  - an ability/effect controller `0x20` bytes, vtable `0x1007c4d0`
    (`+0x10` = array of `0x24`-byte records, `+0x0c` count, `+0x14` timing
    array, `+0x18` string). Its update `0x1002bfb0` checks record
    `+0x14 + timestamp <= context time`, filters names `healing`/`offensive`/
    `defensive` (`0x10083760/68/74`), and calls engine callbacks `+0x128`,
    `+0x12c`, `+0x114`, `+0x118`. **Confirmed** structure; exact record field
    semantics **Likely**.
  - an outer cooldown/approach wrapper `0x20` bytes, vtable `0x1007c54c`
    (`+0x10=1200.0f`, `+0x14=2500.0f`, `+0x18=2500.0f`): `0x1002b550` compares
    actor distance to the stored destination cell; if no inner controller and
    distance `> 2500` it creates an Engage controller (`0x10020890`); if inner
    exists and distance `< 1200` it destroys it and sets the next time to
    `FUN_1005c5f0(1100.0) + 2500.0`. **Confirmed** constants and flow.
- `AttackDemo` (`0x10004940`) has a special actor-kind `2` branch that creates
  a Follow-based controller (`0x1007c5b0` + `0x1007c54c`) instead of the frame
  list.
- Remaining **Open**: exact mapping of `actions.dat` columns `token5`,
  `token15..token20`, and cinfo floats `500/5000/10`-style values to specific
  timed-node fields (`heal` rate, range, cooldown, duration) and to engine
  animation capture frames.

---

### 2.2 Item use effects (Confirmed callbacks; exact semantics per helper)

#### 2.2.1 Dispatch and consumption

- Action descriptor table `0x3669638` has a callback at `+0x18` for action IDs
  `0..81`. `0x0068f430` registers these in order; `FUN_00416044` fills each
  descriptor's consumed-item bucket (`+0x06` byte) and definition index
  (`+0x08` `u16`) from `token2`.
- `FUN_004817e4` removes **1** unit of that item from the acting character's
  backpack/container chain (item `+0x4a` count decrement; delete at zero).
- `FUN_00481604` is the wand variant used by wand actions `55..59` (decrements
  charges / consumes a wand charge).
- `FUN_004585a8(idx, amount)` adds `amount` HP to `char+0x2c`, clamped to max
  HP `char+0x2e`; it then checks terrain plane type at the character's position
  and may call `0x0045bc68`. `FUN_00458038(idx, amount)` is the mana analogue
  (foundation for `ptn_mana_*`, `herb_magic`, etc.).
- `FUN_00466bbc(idx, effectType /* edx=8 for most */, strength /* x87 ST0 */)`
  allocates one of 100 timed-effect slots (`0x03557a3c` counter, stride `0x34`
  at `0x03556608`); callers set `+0x30` tick handler, `+0x28` timer decrement
  (`0x004f3d40`), and `+0x18 = 100.0f` seconds (`0x42c80000`). Common tick
  handlers: `0x004f3150` (heal), `0x004f32e0` (mana), `0x004f2fc0` (damage/poison),
  `0x004f2ca0` (shield/magic), `0x004f2e30` (cure), `0x004f2b10` (haste/status).
- Callback signature observed from disassembly: `stdcall/cdecl` with
  `(charIndex, targetIndex, float arg)`; first stack word is character index
  (`[esp+8]` after prologue), used for backpack removal and player state.

#### 2.2.2 Verified item callback table (IDs 0..81)

| ID(s) | Item(s) | Callback / effect (Confirmed from calls and immediates) |
|---:|---|---|
| 0 | `apple` | `0x401050`: consume 1, heal HP **+20** (`edx=0x14`). |
| 1 | `bread` | `0x401070`: consume 1, heal HP **+35**. |
| 2 | `fish` | `0x401090`: consume 1, heal HP **+50**. |
| 3 | `chicken` | `0x4010b0`: consume 1, heal HP **+75**. |
| 4 | `ham` | `0x4010d0`: consume 1, heal HP **+100**. |
| 5 | `ale` | `0x4010f0`: `0x47e084` (drunk/booze state), consume 1, heal HP **+2**. |
| 6..9 | `ptn_heal_l/m/g/f` | `0x401120/1170/11f0/12a0`: create 1/2/3/4 timed heal effects (strength 0.5, 100 s, handler `0x4f3150`), consume 1, immediate heal **+65/+125/+225/+2250** HP. |
| 10..13 | `ptn_mana_l/m/g/f` | `0x401370/13c0/1440/14f0`: create 1/2/3/4 timed mana effects (strength 0.5, 100 s, handler `0x4f32e0`), consume 1, immediate mana **+75/+150/+250/+2500**. |
| 14 | `ptn_haste` | `0x4015c0`: adds or refreshes status string at `0x36760a0` in 32-slot global array `0x035559a4` (duration `0x447a0000 = 1000.0f`), timed effect, consume 1. |
| 15 | `ptn_strength` | `0x401720`: same status path with strength string (`0x36760d4` context), timed effect, consume 1. |
| 16 | `ptn_curing` | `0x401880`: scans active affliction array `0x02092f68` (count `0x020933e8`) and removes one entry for the character, timed effect, consume 1. |
| 17 | `ptn_nomana` | `0x4019b0`: timed effect, consume 1, `0x458038` with `-15` mana? (immediate `edx = 0xfffffff1`), then another consume path; treat as drain-related, verify exact intent. |
| 18 | `ptn_poison` | `0x401a10`: `_rand()` then `0x41ac00` with `edx=10` (apply random poison/damage), two timed effects (strength 0.5/50.0 data), consume 1. |
| 19 | `ptn_water` | `0x401b20`: heal +1 HP (`edx=1`), consume 1. |
| 20 | `ptn_trippy` | `0x401b40`: three timed effects (0.5), consume 1. |
| 21 | `ptn_booze` | `0x401be0`: `0x47e084` drunk state, consume 1. |
| 22..25 | `hurt_bomb`, `poison_bomb`, `explode_bomb`, `skeleton_bomb` | `0x401c00/1c30/1c60/1c90`: call bomb helpers `0x47e7dc/0x47e61c/0x47e45c/0x47e29c` then consume 1. Helpers take `(charIdx, targetIdx, float)` and spawn the bomb/effect. |
| 26 | `mshrm_sick` | `0x401cc0`: `0x4158c4` sickness effect, consume 1. |
| 27 | `mshrm_mana` | `0x401ce0`: timed effect, immediate **+20** mana, consume 1. |
| 28 | `mshrm_poison` | `0x401d30`: two timed effects, `0x41ac00` poison, consume 1. |
| 29 | `herb_nothing` | `0x401dd0`: consume 1 only. |
| 30 | `herb_heal` | `0x401de0`: heal **+20** HP, timed effect, consume 1. |
| 31 | `herb_cure` | `0x401e30`: timed effect + affliction removal (`0x02092f68`), consume 1. |
| 32..44 | keys (`tower_key`, `voc_key`, `fay_key`, `asm_key`, `alvaris_key`, `ashs_key`, `jakes_key`, `shadows_key`, `mines_key`, `allis_key`, `ravcar_key`, `dummyflute`, `crux_key`) | `0x401f60..0x4023e0`: door/key interaction helper `0x4814e8` + string check `nf_tdoor` (`0x3689620` logs); ids **36** and **43** callbacks are empty `ret` (`0x402120`, `0x4023d0`). |
| 45..54 | scrolls `mscroll_banish/fireball/firefly/haste/lgtning/passage/rage/rundead/shield/strength` | `0x402450..0x403980`: each calls a spell routine (`0x4073fc`, `0x5b696c`, `0x402540`, `0x406c7c`, `0x5bbcfc`, `0x40971c`, `0x406b0c`, `0x406f6c`, `0x406dec`, `0x40502c`), adds a 100 s timed effect, consumes 1. |
| 55..59 | wands `wand_fireball/shards/banish/lightning/RIP` | `0x4039d0..0x403b10`: timed effect, `0x481604` wand charge consume, spell routine (`0x5b696c`, `0x5bb5bc`, `0x4073fc`, `0x5bbcfc`, `0x40734c`). |
| 60..64 | `flute` variants | `0x403b60..0x403c00`: post message strings (`BFLUTE1`.. etc.) into message queue `0x0213f474`; no consume call in callback. |
| 65 | `talendrah` | `0x403c30`: timed effect, consume 1, `0x4d9fc0` (flag/script hook). |
| 66..67 | `mortan_scroll`, `bart_scroll` | `0x403ca0/0x403d00`: timed effect + post message strings `BMORTAN_TEL_SCROLL`/`BBART_SCROLL_ON_FAITHSTONE`; no direct consume (script/message likely). |
| 68 | `herb_bheal` | `0x403d60`: heal **+200** HP, three timed effects (0.5), two consume calls (`0x4817e4` twice). |
| 69 | `herb_hex` | `0x403e10`: two timed effects, **+15** mana and **+15** HP, consume 1. |
| 70 | `herb_poison` | `0x403ea0`: two timed effects, `0x41ac00` with strength 3960.0, consume 1. |
| 71..72 | `herb_nothing3/2` | `0x403f40/0x403f50`: consume 1 only. |
| 73 | `herb_str` | `0x403f60`: status/string helper `0x6aa3d0` (`edx=3` is the string helper argument), consume 1. |
| 74 | `herb_magic` | `0x404090`: timed effect, **+40** mana, consume 1. |
| 75 | `mshrm_mad` | `0x4041f0`: status helper `0x6aa3d0` + consume 1. |
| 76 | `mshrm_acid` | `0x404320`: `0x459448` (water/acid damage core) with `edx=50`, consume 1. |
| 77 | `mshrm_bigmana` | `0x404360`: timed effect, **+40** mana, `0x4158c4` sickness, consume 1. |
| 78..81 | `mshrm_dpoison`, `mshrm_trippy`, `mshrm_boom`, `mshrm_nothing` | Records exist in `actions.dat`; no callback registered in the parsed `0x0068f430` table (either no effect or handled by another path). **Open**. |

- `0x00466bbc` effect slot limit is 100; most combat/status item callbacks create
  the timed slot then consume item. The slot's tick handler decides HP/mana/
  damage/status; exact per-tick amount is in the handler and the stored strength
  float (often `0.5`), while immediate heals/mana are the `edx` values above.
- `0x004585a8` also performs a terrain plane-type check (`0x03343f82` plane
  type 0..9 against tile coordinates); exact purpose (water/swim/splash side
  effect) **Open**.

---

### 2.3 Shop pricing formulas (Confirmed)

Shop record (`0x0200f548`, stride `0xfd8`; count `0x0202f048`):

- `+0x00` ID string; `+0x20 u16`, `+0x22 u16` (unknown roles); `+0x24 f32`
  sell factor (default `0.6666667` = `0x3f2aaaab`), `+0x28 f32` buy factor
  (default `1.0` = `0x3f800000`); `+0x2c` stock pointer array; `+0xfcc i32`
  stock count.
- `ShopPanel <shop> <a> <b> <keeper> <mode>` (`0x005a8200`) converts `a`/`b`
  by double `0.01` constants (`0x03694080`, `0x03694088`), calls `0x5a83d8`
  (writes `shop+0x24`) and `0x5a8348` (writes `shop+0x28`). Mode strings map
  `BUYSELL` -> 2, `IDENTIFY` -> 3, `REPAIR` -> 4, `GIVETAKE` -> 6, default -> 2.
- Value getter `FUN_005e5f54` returns def `+0x4c` (`i32`). Base durability
  getter `0x00539564` returns def `+0x44`; base charges getter `0x00539654`
  returns def `+0x6c`.
- **Sell to shop** (`FUN_0063cfe4`, factor `F = shop+0x24`):
  - `V = value`, `D = base durability`, `d = item+0x0e current durability`.
  - If `D == 0`: `P = V * F`.
  - Else: `P = floor(V / 2) * (floor(d / D) + 1.0) * F`.
  - If `F == 0.0`: `P = 0.0`; else if `P < 1.0`: `P = 1.0`.
  - Return `trunc(P)` as integer. Constants: `0.0` at `0x36a0f30/34/40`,
    `1.0` at `0x36a0f38/3c`, double `1.0` at `0x36a0f48`.
- **Buy from shop** (`0x0063e910`, modes 2 and 7, factor `F = shop+0x28`):
  - `P = V * F`; if `F == 0.0` -> `0`; else clamp `P < 1.0` to `1.0`.
  - Same constants mirrored at `0x36a13c8..0x36a1414`.
- **Repair** (`0x0063e910`, modes 4 and `0xd`):
  - `P = V * 0.5 * F * ((D - d) / D)` (`0x36a142c = 0.5f`); clamp
    `P < 1.0` to `1.0`.
  - If `DAT_01e466b4 != 0` (shop is `CRUC_SHOP`, free repair) -> `P = 0.0`.
- **Identify** (`0x0063e910`, mode 3):
  - If item is not a container/backpack: `P = V * 0.05` (`0x36a1440`), clamp
    `P < 1.0` to `1.0`.
- **Charge/recharge-style** (`0x0063e910`, mode 5):
  - Uses `baseCharges - item+0x0c current charges` times `V * constant`
    (`0x36a1420`), clamp `< 1.0` to `1.0`, then checks gold.
- Shop bit mapping in `0x63de24`: `HAMM_SHOP=2`, `ALPH_SHOP=4`, `WILL_SHOP=8`,
  `EMMA_SHOP=0x10`, `ELRI_SHOP=0x20`, `BART_SHOP=0x40`, `CAND_SHOP=0x80`,
  `POWD_SHOP=0x100`, `CURT_SHOP=0x200`, `DELG_SHOP=0x400`, `CRUC_SHOP=0x800`
  (sets free-repair flag and reads `0x535ac4`), `HEXK_SHOP=0x1000`, etc.

---

### 2.4 Faction/relation rules (Confirmed / partly Open)

- **Damage relation**: `FUN_00689aa0` resolves the character's profile ID
  (`character/template +8`), scans cinfo profile list `*0x035565c8` by profile
  ID, and returns profile `+0x20` (data token 8). Missing character/profile or
  no match returns `-1`.
- `0x0045e1ac` sets `relation = -1` when global `0x035565c4 == 0`; otherwise
  calls `0x689aa0`. It normalizes `-1 -> 0`; if relation is `3`, it returns
  before HP change (total damage immunity). Relations `0..5` affect the death
  animation branch selection.
- `FUN_00689b20` similarly returns profile `+0x34` (data token 14). If nonzero,
  `0x0045ff3c` returns death code `4` without `_rand()` (special death path).
- **SetGoodBad**: handler `0x5e9d30` compares second token with `"good"`
  (`0x3698398`) and `"bad"` (`0x3698394`), then calls `0x673d20(charName,
  value)` with `1` or `0`. `0x673d20` looks up the character template entry by
  name in manager `[0x035565c4]` and writes `entry+0x18 = value`; then calls
  `0x615864`. This side/alignment field is distinct from cinfo profile `+0x20`;
  its runtime consumer (AI targeting/sight or script) was not fully traced.
  **Open**.
- Profile relation distribution: `0`:149, `1`:40, `2`:3, `3`:1, `4`:1. No
  profile has `5`.

---

### 2.5 AI controllers, collision, and pathfinding

#### 2.5.1 Controllers (Confirmed addresses/constants; exact decision branches Likely)

- **Actor update lists**: `FUN_10038830` prepends a 12-byte node
  (`next`, `prev`, payload at `+8`) to a list; `FUN_10038870` unlinks and caches
  up to 1000 nodes. `FUN_1001a4b0` walks `map+0x3c` (then `map+0x54`) from head
  to tail. Therefore object/actor processing order is **reverse insertion
  order**. `FUN_1001a4b0` pass order per inner substep:
  1. clear `item+0x48` for `map+0x54`;
  2. `FUN_100186e0` for `map+0x3c` (apply per-substep rates/push impulses;
     enqueues moving items into `map+0x54`);
  3. per-item passes on `map+0x54`: `10019550`, `1001ba60`, `100195b0`,
     vtable `+0x48`, `100197c0`, `10019860`, `1001ba00`, `1001a6a0`,
     `10018de0` (collision), `1001a0b0` (integrate), `10018c90`,
     `100197a0`, `10019640`.
- **Sphere constants**: selected actor/template speed factors `[0x1007d974] =
  2000.0f`, `[0x1007d978] = 2500.0f`; base controller `+0x38`/`+0x78` use
  `context+0x1c * factor`; constructor sets `+0x70 = 20.0f`; movement request
  constants `70.0f` (`0x42700000`), `120.0f` (`0x1007c4a0`), `256.0f`
  (`0x1007d568`), `0.0030676366` (`0x1007cf3c`), `0.5f` (`0x1007d2cc`),
  `0.0f` (`0x1007c470`).
- **Engage** (`0x10020890`, vtable `0x1007d9fc`, size `0xa0`):
  - Fields `+0x80` flag, `+0x84/+0x86` destination cell X/Y (clamped to
    `[0, mapWidth-1]` / `[0, mapHeight-1]`), `+0x88` path-failed/arrived flag,
    `+0x8c` wait flag, `+0x90/0x94` path distance/time, `+0x98` path helper.
  - `0x10020a40` path request builds destination from `+0x84/+0x86`; selects
    callback object vtable `0x1007cf58`/`0x1007cf60` from `+0x74`; calls direct
    segment test `FUN_1001b1b0`, then `FUN_10062030(..., margin=100.0, ...)` if
    needed; failure sets `+0x88=1`; success copies destination as
    `(cell_x<<6, cell_y<<6)`.
  - `+0x10 = 0x10020cf0`: `+0x88 != 0` -> clear and return `2` (complete);
    `+0x8c != 0` -> clear and return `1`; else base `0x100201f0`.
  - `+0x18 = 0x10020d30`: if helper empty request path (`0x10020a40`), then
    base advance `0x10020470`.
  - `+0x24 = 0x10020d60`: completion callback notifies controller `+0x20` or
    global `DAT_100a5d7c`/`DAT_1005a...`.
- **Wander** (`0x100210d0`, vtable `0x1007da70`, size `0x98`):
  - Fields `+0x74` restricted/WanderNotFar flag, `+0x80` done flag, `+0x84`
    wait flag, `+0x88` path length threshold, `+0x8c` total distance, `+0x90`
    path helper.
  - `0x10021220`: same direct/path test margin `100.0`; then loops up to
    **10** calls of `FUN_10062f50` / `FUN_10063520` to append path waypoints;
    sets `+0x8c = FUN_1004fd60(path)`; if `+0x8c > +0x78` (speed) sets
    `+0x88 = +0x78`; if no path points sets `+0x80=1` and frees helper.
  - `+0x10 = 0x100215c0` (`+0x80` clear -> return 2; `+0x84` clear -> return 1;
    else base), `+0x18 = 0x10021600` (refill then base `0x10020470`),
    `+0x24 = 0x10021640` completion.
- **Follow** (`0x10022fa0`, vtable `0x1007dbd4`, size `0x50`):
  - `0x10023b00` computes squared distance to target; flag `+0x48` selects
    threshold `562500.0` (750^2, normal) or `1000000.0` (1000^2, `+0x48 != 0`);
    within radius sets `+0x48=1` and drops path/approach controller, otherwise
    calls `0x10023590`. `AI+0x144` (`0x10008090`) passes distance `500.0f`.
- **Attack** (`0x1007c54c` wrapper around `0x1007c4d0` ability controller and
  `0x1007c534` capture list, as in 2.1.2):
  - Constants `1200.0f` range/approach threshold, `2500.0f` timers, `1100.0f`
    random cooldown add; `0x10004940`/`0x10004f50`/`0x10005480` install attack
    controllers for actor kinds; `MeleeAttack`-style variants use subclasses
    `0x1007c6f0`/`0x1007c708` (`0x1004e8b0` picks nearest target within
    `FUN_10056bb0(..., 2500.0)` and stores target name in controller `+0x1c`
    via `FUN_10027750`).
  - `AttackDemoIfProvoked`/sight wrappers in EXE: `0x5cb120` (`WanderButAttackOnSight`)
    installs Wander (`AI+0x188`), pops it (`AI+0x1cc`), installs `AttackDemo2`
    (`AI+0x128`), pops it, then wraps with `AI+0x174` (`0x10006c60`, filter
    controller vtable `0x1007c720`). `0x5cafa0` adds rectangle wrapper
    `AI+0x1b8` with args `(0x43af0000=350.0, 0x452f0000=2800.0)`; `0x5cac20`
    uses `AI+0x1b4`/`+0x17c` guard wrapper and rectangle
    `(350.0, 0x45750000=3920.0)`/`0x4575a000=3938.0`; `0x5cae30`
    (`WanderButAttackIfProvoked`) uses `AI+0x1b4` and `AI+0x1cc` stack juggling.
- **Busy guard** `AI+0xb4` (`0x100046e0`): `if (actor[0x114] == 0) return
  actor[0]; return (actor[0x98] == 0);` (exact field meanings **Open**; Rust
  currently uses a boolean `busy_guard`).
- **Guard/wrapper fields**: `AI+0x1cc` pops `actor+0x130`; `AI+0x1d0` pushes
  raw; `AI+0x17c` (`0x10006d90`) installs 8-byte guard controller vtable
  `0x1007c870`; `AI+0x174` (`0x10006c60`) installs 16-byte filter/condition
  controller vtable `0x1007c720`; `AI+0x1b8` (`0x10006ef0`) wraps controller
  in rectangle bounds (`+0xc/+0xe` u16 origin, `+0x10/+0x14` width/height).
- **Damage/death hooks**: `AI+0xa4` (`0x10006e50`) calls current controller
  vtable `+0x34` and resets target string to `"nobody"`. `AI+0xa8`
  (`0x1000a780`) clears controllers (`actor+0x130/+0x12c/+0x134`) unless actor
  kind `+0x13c == 4`, then sets `+0x120=1`, `+0x124=code`.
- **Sight/LOS/provocation**: wrappers are installed (above), but the actual
  visibility predicate inside filter controller `0x1007c720` / engine callback
  `+0x174` was not fully traced. **Open**.

#### 2.5.2 Collision geometry and callback dispatch (Confirmed)

- `FUN_1001a4b0` second substep runs `FUN_1001a6a0` (AABB broad-phase against
  `map+0x34` static body) then `FUN_10018de0` (collision response), then
  `FUN_1001a0b0` (integrate/move), then `FUN_10018c90` (cell overlap query).
- Moving object virtual methods used by collision:
  - `+0x34/+0x38/+0x3c/+0x40` return four bounding extents (used as X/Y
    min/max in broad-phase and converted `>>6` to cell coords for spatial hash
    `_DAT_100a5cac..b8`).
  - `+0x50` is the exact overlap test, called after AABB
    (`10018870`, `10018780`, `10018960`) with the other shape and `0`.
  - `+0x4c` is called around narrow-phase tests (lock/unlock or shape state).
  - `+0x48` is the per-substep virtual update hook.
- Collision filtering masks from moving-object `uint32 flags = item+0x58` and
  `item+0x2c` group/owner:
  - skip if same owner/group (`other+0x2c == self+0x2c` when nonzero) or
    `other == self`;
  - skip if `other flags & 0x800` or `self flags & 0xb00` or `other flags &
    0x300`;
  - skip if `(other flags low byte & 0x41) == 0x41` and `self & 0x80`, or
    vice versa;
  - `+0x10` bit on `item+0x58` controls facing/turn limiter (`1001ba00`).
  - `FUN_1001a6a0` uses the same tests and, on overlap against `map+0x34`,
    sets `item+0x50/+0x54 = 1`; on no overlap calls `+0x4c` and
    `FUN_10040dc0` to refresh spatial-hash membership.
- `FUN_10018de0` dispatch:
  - `param_1[1] == 0` (secondary shape): callback `+0x19c` or `+0x1a0` (both
    stubs in EXE).
  - `param_1[1] != 0` (primary shape): callback `+0x150` (stub) or `+0x198`
    (`0x005344b0`, live base-30 contact damage).
- `+0x198` (`0x005344b0`) maps collision argument to character index from
  table `0x03537640` (stride `0x18`; first `i16` is owner index), sets
  `DAT_03557b1c=1`, and calls `0x0045ac40` with base `30` and weights
  `0.1/0.1/0.8`.
- `+0xc8` (`0x00530dc0`) is called only from AI debug/edit UI `0x1002cfc0`
  (mouse click near actor, radius/cone test; calls `engine+0x178` debug text /
  `+0x1b8` debug marker). It queries actor kind `+0x13c`: kind 4 -> base `50`
  weights `0.0/1.0/0.0`; kind 2 -> `HR`/`EF` name-prefix FX branch. **Do not
  use this path for normal melee.**
- The `FUN_1001b1b0` direct-segment query builds a `0xd8`-byte ray shape and
  tests it against moving collision objects (callback `0x1001b500` etc.), used
  by Engage/Wander path requests before fallback grid search.

#### 2.5.3 `pathfind.tyy` / `pathfind.tyz` layout (Confirmed)

Sampled 116 files under `levels/`; every sampled size matches these formulas.

**`pathfind.tyy`** (map data, loaded by `0x10031260`):

```
u32 a, b, c, W, H                      // 20-byte header -> map+4..map+0x14
byte[b][10]                             // map+0x24, decoded by FUN_10036180(...,0x43,...)
byte[c][0x30]                           // map+0x2c, 48-byte cell/graph records
u32[a]                                  // map+0x18, count a
u32 field0[W*H]                         // first pass over all cells
u32 field1[W*H]                         // second pass over all cells (cell stride 0x14)
```

- Total size formula: `20 + 4*a + 10*b + 48*c + 8*W*H`.
- Verified examples:
  - `altomb4`: `a=1230,b=318,c=155,W=127,H=127`, size `144592`.
  - `ash`: `a=1041,b=409,c=339,W=127,H=127`, size `153578`.
  - `barrowin`: `a=1772,b=908,c=476,W=255,H=127`, size `298116`.
- Header fields `W,H` equal level dimensions minus 1 in observed files; loader
  loops `map+0x10 * map+0x14 = W*H` cells (8 bytes read per cell, in two
  transposed passes). The `0x14`-byte runtime cell record has only its first
  two dwords filled by this loader; remaining fields are zero/runtime state.
- `map+0x24` 10-byte records are decoded by `FUN_10036180` with constant `0x43`
  into 16-byte records at `map+0x28` (edge/cell metadata). `map+0x2c` 48-byte
  records are fed into the nav graph through `FUN_100333b0`/`FUN_100333e0`.
- `map+0x18` is an `a`-entry `u32` array (likely world markers/portals; role
  **Open**).

**`pathfind.tyz`** (navigation search tables, loaded by `0x10033bd0`):

```
u32 N                                   // nav+0x74 (number of graph nodes)
u32 E                                   // nav+0x7c (number of edges)
u16 neighbors[E]                        // nav+0x68
u32 weights[E]                          // nav+0x70
u16 table[4*N - 4]                      // nav+0x6c (2*N-2 pairs / 4x(N-1) index table)
```

- Total size formula: `8 + 2*E + 4*E + 2*(4*N - 4) = 6*E + 8*N`.
- Verified: `altomb4` `N=1061,E=4824` -> `37432`; `ash` `N=593,E=9664` ->
  `62728`; `barrowin` `N=600,E=5336` -> `36816`.
- `FUN_10033680` is the fallback builder. It iterates graph nodes and tests
  neighbor relations via `FUN_10037f80` (orientation codes `1`/`2`/directions)
  and `FUN_10032e60` (edge validity), appending `(neighbor u16, weight u32)`
  pairs into `nav+0x1a/+0x1c`, and builds the four section boundaries in
  `nav+0x1b` (the `4*N-4` u16 table).
- `nav+0x54` = node count `N`; `nav+0x74` = loaded `N`; `nav+0x78` copy of
  `nav+0x60`; `nav+0x7c` = loaded `E`.
- `nav` object is `0x94` bytes (`FUN_10032fa0` with `3000` grid constants),
  built at `map+0x38`; file path selection uses flag
  `context[0x1c] & 4`. `temppathfind.*` is used when `DAT_10085ad0 != 0`.

**Search algorithm**:

- `FUN_10062030` clips the search window to `W/H` using current/target cells
  from `map+0x28` (`coord >> 6`) and margin `param_6` (callers pass `100.0` or
  query radius), then calls `FUN_10060980`. Return `0` = path found, nonzero =
  failure (controller code sets `path_failed` / advances completion).
- `FUN_10060980` is a deterministic waypoint/visibility search over cell
  segments: it builds candidate segment arrays from the nav/collision cell
  lists (`DAT_100b8550`, `DAT_100b8478`), uses `FUN_1005ba50` (segment
  orientation/intersection classification returning `0..4`) and
  `FUN_1005e900`/`FUN_10064920` (cell traversal / segment emission), keeps a
  linked work list at `DAT_100b8478`, branches copies on intersection state
  `4`, and returns a next waypoint cell via `*param_3/*param_4` minimizing
  distance. **Confirmed** functions/queues/constant; exact tie-breaks and
  whether this is a specialized funnel/A* variant **Likely**.
- `FUN_10062f50` + `FUN_10033210`/`FUN_10033510` perform per-node edge/neighbor
  selection for the follow-up path loop (up to 10 waypoints per Wander refill).

#### 2.5.4 Surface categories (partly Open)

- `0x10003cc0` receives `(x, y, category, paramA, paramB)` and maps category
  `0..9` through `0x1007c0e0 = [9,1,2,3,4,8,5,6,7,0]`; values `>= 10` map to
  `0`. Mapped value is stored at `map+0x60[cell]`; params are stored at
  `map+0x64`/`map+0x68` arrays.
- `0x10003f20` (second pass for `invis != 0`, `hcoll != 0`, or slope tiles with
  plane offset `< 350`) clears bit `0x2000` on moving objects attached to the
  cell (releases collision/special state).
- `FUN_004585a8` in the EXE switches on `.spt` plane type (`0..9`) with
  per-type threshold checks when using food/heal callbacks; this is likely the
  EXE-side counterpart of the same surface category table. Exact semantics of
  each category (walk cost/block/LOS/water) remain **Open**.

---

### 2.6 Dialogue interrupt, skip, and choice rules (Confirmed)

- **Line start** `FUN_005444ac(lineId, portrait, important)`:
  1. If abort flag `DAT_02b92004 != 0` -> return (no state change).
  2. If skip flag `DAT_0355910c != 0` -> return (no state change).
  3. If `important == 0` (`UnimportantSay`) and speaking flag `DAT_0213f46c != 0`
     -> return (drop line).
  4. Otherwise overwrite current line ID (`0x0213f44c`), reset voice part
     letter `0x006b84dc = 'a'`, play voice `<lineId>a.wav` (`0x54b1b8`), set
     portrait slot (`0x021404e0`; cached slots `0x6d..0x6f`, default `0x4e`),
     compute layout, localize text (`0x5e1104`), apply layout (`0x683040`), arm
     timing (`0x4513c4`), set `DAT_0213f46c = 1` and line-advance state
     `0x021404e8 = 0`.
  - `Say` (important=1) always overwrites/restarts active speech; `QuickSay`
    does the same and returns immediately; `UnimportantSay` never interrupts;
    `UUSay` only waits while speaking.
- **Advance / multi-part lines** `FUN_00454e34`:
  - If speaking flag is 0: resets voice letter `'a'`, speaking=0, returns.
  - Detects release/click edges (`DAT_03559120 & 0x80` mouse button or key
    table `DAT_03673b28`; special mode `DAT_006b8118 == 3` uses both) and sets
    line-advance state `0x021404e8` to 1 then 2.
  - On advance (state 2 or explicit argument): if text object `+0x74 < 0`
    (line finished?) calls `0x606034`; else calls `0x621af4`, increments voice
    part letter (`'a'` -> `'b'` -> ...), plays next part, re-arms timing and
    keeps speaking=1. When no further text/parts: calls `0x67f910`, resets
    letter `'a'`, clears speaking flag and `0x03575fb0`.
- **Skip flag `0x0355910c`**:
  - Set in `0x58d900` when input key at index `0x0202f55f` is held: sets bit
    `0x10` in `[0x021f9b68+0xc]` and `DAT_0355910c = 1`.
  - Cleared in `0x58d900` and `0x58caa0` when mode byte `DAT_035767e4 == 0`,
    also clearing bit `0x10` in `[0x021f9b68+0xc]`.
- **Abort flag `0x02b92004`**:
  - Set in `0x58d900` when mode `DAT_035767e4 != 0`, input key at index
    `0x0202f560` is held, and choice menu active flag `0x0213f444 == 0`: it
    sets speaking flag `0x0213f46c = 0` and `DAT_02b92004 = 1`.
  - Cleared on entry to `0x54a8c0`/`GetChoice` and when `DAT_035767e4 == 0`
    (in `0x58d900`). `Say` waits break when `0x689ba0` (abort/skip query)
    returns nonzero; `GetChoice`/`0x54a8c0` force choice result `0` on
    skip/abort.
- **Choices**:
  - Arrays: count `0x0213f448`, 16 preallocated text objects
    `0x0213f3f0[16]`, declared index bytes `0x0213f430[16]`, result
    `0x0213f3d4`, selected value `0x02140478`, menu active `0x0213f444`.
  - `AddChoice` (`0x5ec480` -> `0x4d88b8`) stores next row and increments count
    with **no bounds check** (16 slots); >16 rows would overflow static arrays.
  - `GetChoice` sets `0x02140478 = -1`, menu active=1, pumps until selected/skip/
    abort; skip/abort -> `0`. Unknown char ID logs warning and returns 0.
  - Mouse hit test `0x58def0`: for each row checks global cursor Y `0x03559118`
    against row bounds `textObj+0x30..+0x38`, then writes declared index byte
    to `0x02140478`.
  - Searches found **no keyboard navigation writer** for `0x02140478`; only
    `0x58def0` (mouse) and alternate `0x54a8c0` wait loop. Keyboard choice
    navigation in Rust is therefore a QoL/extension unless another input path
    maps keys to mouse click coordinates. **Likely mouse-only**.
- `MENUEXIT` predicate is simply `Choice == 0` (`0x0213f3d4`).
- Dialogue state is transient; no serialization in `s_script.sav` (confirmed in
  prior notes).

---

### 2.7 `AwardEP` / `ChangeXP` storage (Confirmed)

- **`AwardEP <flag-key>`**:
  - Handler `0x5eb2c5` in G3 calls `0x005f69d4`.
  - `0x005f69d4`: if player index `DAT_006b80dc != -1`, calls
    `FUN_0060bc14(flagKey)` to check the flag exists in the CFlags map, then
    `FUN_004d9c84(flagKey)` to read its `i16` value, then `FUN_005177e4()`.
  - `0x005177e4` adds the value to **player `char+0x34`** (`i32` EP/XP field),
    calls `FUN_0041fcfc`, then checks level byte **`char+0x38`** against
    threshold table `0x006b8410` (41 entries, levels `0..40`):
    ```
    [0, 75, 150, 250, 400, 600, 1000, 1500, 2000, 2500, 3000, 4000,
     5000, 6000, 7500, 9000, 11000, 13000, 15000, 17000, 20000, 25000,
     30000, 35000, 40000, 45000, 50000, 55000, 60000, 65000, 75000,
     85000, 95000, 110000, 130000, 150000, 170000, 190000, 210000,
     230000, 250000]
    ```
    For `level > 40`, threshold adds `1,000,000` per level above 40
    (loop from `level` down to `41`). While `EP >= threshold`, it increments
    `char+0x38`, adds `6` to global `DAT_006b84b4` (likely skill/stat points),
    runs optional message/achievement/quest completion checks (`DAT_006b80e8`,
    `CompleteQuest` VIG, etc.), and repeats.
- **`ChangeXP <target-profile> <flag-key>`**:
  - Handler `0x5eaf08` takes token1 in EAX and token2 in EDX and calls
    `0x005f8d58`.
  - `0x5f8d58` scans cinfo profile list `*0x035565c8` for profile ID equal to
    target name; if found and `FUN_0060bc14(flagKey)` succeeds, it reads the
    flag `i16` via `FUN_004d9c84` and writes it to **profile `+0x4c`** (index
    `0x13`; same field parsed from cinfo token 19). The exact runtime use of
    profile `+0x4c` (stat/XP copy when spawning from profile) is **Open**.
- No automatic XP/award/drop code was found in damage core `0x45e1ac`; rewards
  remain script-driven (`AwardEP`/`ChangeXP`/`AwardOb` in VIGs).

---

### 2.8 Container weight rule (Confirmed static)

- `obj.dat` def `+0x51` (token T30) is a `u8`; getter `0x005e5fc0` returns it.
- Search of all EXE `.text` found only `0x5e5fc0` (and its internal data read
  at `0x5e6002`) accessing def field `+0x51`; **no call sites** to
  `0x5e5fc0` or the field were found. Container add functions `0x00542458`
  (stack merge/nested container) and `0x0067ce10` (free slot insert) do not
  test weight; `AwardObjToContainerInBackpack` handler `0x539d0c` inserts
  directly.
- Conclusion: the original build does not enforce container max weight when
  inserting items. Rust should not add an enforcement rule to `add_item`
  (keeping `fits_weight` as an optional query helper is harmless). Verify at
  runtime before deleting the note entry.

---

## 3. Recommended P6.4 sub-waves and tests

### Wave 0 - S-size fidelity fixes (1-2 days)

1. **EP/XP mutation** (`AwardEP`, `ChangeXP`): implement `char+0x34` add,
   level byte `+0x38`, threshold table + `1,000,000/level` above 40, `+6`
   `DAT_006b84b4` equivalent; profile `+0x4c` write for `ChangeXP`.
   Tests: fixed flag table with thresholds at 74/75, 149/150, 249/250, level
   40->41 cost `250000`, level 41->42 cost `1,250,000`, multi-level jump,
   `ChangeXP` writes profile `+0x4c` only for matching profile + flag.
2. **Shop pricing**: add optional price model/UI hook with exact sell/buy/
   repair/identify formulas and truncation; do not change `Shop` state.
   Tests: synthetic value/durability/factor edge cases (`F=0`, `F=1`,
   `P<1`, damaged item `d<D`, full durability, `CRUC_SHOP` free repair),
   original-data ignored test against `shops.s` stock values.
3. **Remove normal-combat `+0xc8` mapping**: route live melee through
   `+0x198` only; keep `+0xc8` as debug/test-only helper. Tests: normal attack
   with actor kind 4 produces base-30 weights `0.1/0.1/0.8`; debug helper
   remains callable in unit tests.
4. **Damage relation mapping**: parse cinfo profile `+0x20` per character
   profile; relation 3 blocks damage before HP change; default missing = 0.
   Tests: relation 3 target HP unchanged and no RNG consumed; relation 0
   normal; `-1` normalizes to 0.
5. **Container weight decision**: keep no enforcement; change
   `container_max_weight` parse width to `u8` if strict parity matters. Test:
   adding over def `+0x51` weight succeeds, matching original.
6. **Dialogue flags/ordering**: model `skip` and `abort` flags with original
   entry/early-out clearing; document mouse-only choices (keyboard remains QoL).
   Tests: `QuickSay` replaces active line and resets voice part to `a`;
   `UnimportantSay` dropped while speaking; `Say` blocked by abort/skip;
   `GetChoice` result 0 on skip/abort; 17th `AddChoice` overflow/saturation
   behavior defined from parity (original overflows static array; keep safe
   error or cap at 16 in Rust and document).

### Wave 1 - Combat collision and attack data (M, ~3-5 days)

1. Implement collision-proxy geometry model: bounding extents
   `+0x34..+0x40`, broad-phase AABB, narrow-phase `+0x50` hook, flag masks
   `+0x58` (`0x800`, `0xb00`, `0x300`, `0x41`, `0x80`, `0x10`), group `+0x2c`;
   primary/secondary callback slot. Route live hits to `+0x198` base 30.
   Tests: two moving shapes with overlapping AABB but non-overlapping shape
   (no hit), same group skip, mask 0x800/0xb00/0x300 skip, primary hit produces
   one damage event, RNG sequence matches `0x45ce20`.
2. Implement attack timing data from `actions.dat` + cinfo:
   - parse all 368 records with exact 44-byte layout and flags; expose
     descriptor table fields (`item bucket/index`, callback slots);
   - map cinfo 9 ability entries and `attack` controller timing: 1200 ms
     approach threshold, 2500 ms timers, `FUN_1005c5f0(1100)+2500` next
     attack, frame-list advance via engine animation checks; remove fixed
     0.4 s windup once parity mapping is complete (interim: keep configurable
     and test against recorded constants).
   Tests: original `actions.dat` parser fixture (368 records, IDs, flags),
   `AttackDemo` wrapper enters approach >2500, attacks <1200, next attack time
   in `[2500, 3600]`, multi-part capture list loops.
3. Death animation tail: incorporate `0x45ff3c` special code `4` (profile
   `+0x34` flag via `0x689b20`) and constants `0x0367b760..`; verify RNG call
   count per branch with `MsVcRand`.

### Wave 2 - AI controllers and update order (L, ~5-7 days)

1. Reverse iteration to **newest-first** (prepend list semantics) for AI actors
   and moving/collision proxies; keep snapshots at substep boundary. Test:
   spawn A/B/C same tick, update order recorded `C,B,A`; positions after one
   substep match sequential original order.
2. Implement Engage/Wander/Follow/attack wrappers with exact fields/constants:
   path request margin 100, arrival 70/120, 10-waypoint Wander refill, path
   failure flag, Follow 750/1000 squared thresholds, attack 1200/2500/1100,
   rectangle wrapper bounds, guard/filter wrappers (`0x1007c870`,
   `0x1007c720`, `0x1007c54c`). Tests: deterministic fixed dt paths with and
   without obstacles; busy-guard rejection; `WanderButAttackOnSight` stack
   order matches EXE sequence (`Wander`, pop, `AttackDemo2`, pop, filter wrap).
3. Sight/LOS/provocation: finish reversing `0x1007c720` visibility check and
   `INCOMBAT` helper field; add tests for facing cone/range and provoked flag.

### Wave 3 - Pathfinding data and graph (L, ~5-7 days)

1. Fully parse `pathfind.tyy` sections and `pathfind.tyz` tables with size
   validation; decode `map+0x24` 10-byte records via `0x10036180` and `map+0x2c`
   48-byte records; build nav graph (`0x10033210`/`0x10033680`).
   Tests: parse all 116 original level files with exact size formula, node/edge
   counts (`altomb4` N=1061/E=4824, `ash` N=593/E=9664); round-trip `.tyz`.
2. Replace fallback A* on original graph with `0x10062030`/`0x10060980`
   waypoint search (window clamp, margin, segment intersection codes 0..4,
   worklist copy on branch 4, distance tie-break) and direct-segment query
   `0x1001b1b0`; keep fallback for maps without files.
3. Decode surface category remap table and per-category rules; test path costs
   and LOS on synthetic maps plus `eriv`.

### Wave 4 - Remaining items/status/loot (M-L, ~3-5 days)

1. Implement all item-use callbacks 0..77 as data-driven action handlers:
   timed effects (`0x466bbc`, up to 100 slots, 100 s, handler types heal/mana/
   poison/status/curse), immediate HP/mana heals, status arrays
   (`0x35559a4` max 32, `0x2092f68` afflictions), bombs (`0x47e7dc` etc),
   scroll/wand spells and charge consume, flute message events, key/door hooks.
   Tests per row in section 2.2; original `actions.dat` fixture + synthetic
   item consumption; assert stack/charge counts and status timers.
2. Reverse remaining `0x004585a8` terrain-plane effect and `0x41ac00` poison
   helper, `0x4158c4` sickness; add deterministic regeneration/poison tick tests.
3. Loot generation/chance and `WillBuy`/shop masks: trace `nwobj.dat` chance
   consumer and object drop code; test synthetic container/chest loot with
   seeded RNG.

---

## 4. Open questions

1. **`actions.dat` semantics**: exact meaning of columns `token5`,
   `token15`, `token16`, `token17`, `token18`, `token19`, `token20` and
   descriptor table fields beyond item bucket/index and callback pointers.
   Which columns drive attack windup/active/recovery windows versus animation
   captures and AI effect nodes? Table `0x0218375c` (model/action-set records)
   loader and field layout were not decoded.
2. **`+0xc8` debug path scope**: `0x1002cfc0` looks like the AI debug/editor
   overlay, but could an AI console command (`0x1000e970`) invoke it in normal
   gameplay? Confirm whether `+0xc8` is reachable without debug UI.
3. **Collision shape math**: virtual `+0x50` implementations per moving-object
   class (actor AABB vs weapon sweep vs projectile/circle), and meaning of
   collision flag bits `0x10/0x41/0x80/0x300/0xb00/0x800`, group `+0x2c`.
4. **Grid scale**: path/controller code converts coordinates with `>>6` and
   writes cells with `<<6`, while world cells are documented as 256 units
   (shift 8). Confirm the physical unit of nav grid cells and whether
   `pathfind.tyy` header `W,H` (`level-1`) indexes vertices or cells.
5. **Pathfinding algorithm naming/ties**: `0x10060980` uses segment
   intersection list copying (`FUN_1005ba50`) and cell traversal
   (`FUN_10064920`); confirm whether this is visibility-graph/funnel smoothing
   or an A* variant, exact queue priority and tie-break rules, and `.tyz`
   field meanings (`neighbors[]`, `weights[]`, `table[4N-4]`).
6. **Surface categories 0..9**: mapped value table `0x1007c0e0` is confirmed,
   but how each mapped category affects passability, movement cost, LOS, and
   water/terrain interaction (EXE `0x004585a8` plane-type switch) is not fully
   traced.
7. **AI sight/LOS/provocation/filters**: exact visibility predicate in filter
   controller `0x1007c720`, `GiveSightOfPlayerTo`/`SwitchOnSightOfPlayer`
   state fields, source of `provoked`, `INCOMBAT` helper field, sequence/filter
   wrapper ids, and `AI+0xb4` busy guard fields (`actor+0x114`, `actor+0x98`).
8. **Dialogue**: exact key codes/input table indices for skip/abort
   (`0x0202f55f/560`), whether any keyboard-to-choice mapping exists in the
   original, behavior of `Say` during abort/skip mid-wait, and transient
   dialogue state on save during a blocked `Say`/`GetChoice`.
9. **Shop/loot**: `WillBuy` masks (no call sites found in prior pass), shop
   field `+0x20/+0x22` roles, container/steal/repair special cases; loot
   chance and drop generation path in `nwobj.dat`/world object creation.
10. **Character stats/armor/weapon flags**: how item armor fields
    `+0x5c/+0x60..+0x68` and weapon subtype bits `0x4000..0x80000` are consumed
    into runtime defense groups `+0x3c..+0x78` or weapon damage; `ChangeXP`
    profile `+0x4c` runtime meaning; exact `+0x46945c`/`+0x4693fc` side effects
    and `FUN_0045ff3c` death code probabilities.
11. **Entity/main-loop order**: per-entity order inside `0x5EDBD4` and exact
    ordering of script, dialogue, AI, combat, entity, and timer passes in
    `0x58A100`/`0x58A820`/`0x58AC70`; `0x10038830` prepend proves AI/moving
    list order, but full cross-system tick order and timer interaction remain
    to be matched to `GameSession::tick`.

---

## 5. P6.4 wave 0 implementation status

Status: wave 0 core fixes implemented and documented in
`docs/notes/gameplay-fidelity.md` (no commit made; original game not launched).

Implemented:

- **Update order**: AI actor update list is newest-first/reverse insertion
  (`actor_update_order` prepend, `last_update_order`), and `EntityStore::tick`
  visits characters/objects newest-first while snapshots/save records keep
  ascending ID. Spawn order maps to descending ID in normal play.
- **Combat contact**: normal AI attack/contact always uses callback `+0x198`
  (base 30, weights `0.1/0.1/0.8`), including actor kind `4`; `+0xc8` remains
  an explicit debug-overlay/test API only.
- **Damage relation + SetGoodBad**: cinfo token 8 is parsed into profile
  `+0x20`, session relation `3` blocks damage before HP/RNG and `-1` normalizes
  to `0`; `SetGoodBad` writes template `+0x18` (`1` good / `0` bad) separately
  from the damage relation.
- **EP/XP**: `AwardEP` adds flag `i16` to player `char+0x34`, level byte is
  `char+0x38` low byte, thresholds use `0x6b8410` (41 entries) plus
  `1,000,000/level` above 40, and `DAT_006b84b4`-equivalent `skill_points`
  gains 6 per level; `ChangeXP` writes matched cinfo profile `+0x4c` only.
- **Shop pricing**: exact sell (`0x63cfe4`), buy/repair/identify (`0x63e910`)
  formulas with durability ratios, `+0x24`/`+0x28` factors, `CRUC_SHOP` free
  repair, 5% identify, zero-factor and minimum-1 clamps.
- **Pathfind parsers**: complete exact-length `.tyy` (`20+4a+10b+48c+8WH`) and
  `.tyz` (`6E+8N`) parsing with sections, counts, records/grids, and clear
  errors; fallback nav unchanged; ignored test parses all 58 maps.
- **Container weight**: no weight enforcement on insert; `fits_weight` stays a
  query helper; container max weight remains the retail `u16` parse.
- **Dialogue**: skip/abort flags with mode-0 clear and mode-nonzero set rules;
  `Say`/`QuickSay` overwrite unless blocked and reset voice part to `a`;
  `UnimportantSay` drops while speaking; `GetChoice`/menu skip/abort force
  `Choice = 0`; mouse-only default selection; 17th `AddChoice` returns safe
  `ChoiceListFull` without mutation.
- **Item-use effects (partial)**: action IDs `0..=81` mapping and verified
  specs (HP/mana, timed effect counts/strength/status, bombs/spells/statuses,
  consume units/charge) in `inventory/item_use.rs`, plus
  `CharacterInventory::use_backpack_item` and `GameSession::use_item`
  immediate HP/mana effects/logging. Timed slot ticks, bomb/spell callbacks,
  message/key hooks and poison/sickness semantics remain next sub-wave.

Tests: all default `cargo test --lib --tests` passed and the relevant
`SOULBRINGER_GAME_DIR` ignored suites passed (`ai_nav` all 58 pathfind files,
`session_fidelity` `eriv` scenario + byte-identical `save-1` resave,
`session_ai_combat`, `session_real_data`, `inventory_real_data`,
`dialogue_real_data`, `save_original_data`, `session_closure_real_data`).
Remaining P6.4 work: full item-use effects, AI controller state machines,
original pathfinding algorithm/graph search, attack action timing mapping,
collision geometry, death animation tail, and cross-system tick order.

---

## 6. P6.4 wave 1 implementation status

Status: wave 1 implemented and documented in
`docs/notes/gameplay-fidelity-wave1.md` (no commit made; original game not
launched).

Implemented:

- **`actions.dat` parser** (`src/inventory/actions.rs`): 26-token `START ... END`
  records, maximum 1000, verified field/token/flag/weapon mapping, opaque
  `raw_tokens` preservation, typed errors for malformed/truncated records.
  Ignored real-data test parses the retail file: 368 records, 82 item-use
  records, 182 weapon actions, IDs `0..=693`.
- **Full item-use runtime** (`src/inventory/item_effects.rs` +
  `src/session/**`): 100 timed slots with one-second deterministic ticks
  (heal/mana fractional accumulation), 32-slot statuses (`ptn_haste`/
  `ptn_strength` 1000 s), afflictions (poison damage ticks, sickness ticks,
  cure, drunk), bombs (fuse/area damage + poison), scroll/wand spell events
  and charges, status buffs, flute/scroll messages, key/door hooks, and
  `talendrah` script hook. Integrated into `GameSession::use_item`, `tick`
  (step 4b), `GameSnapshot::item_effects`, and `SessionEvent::ItemEffect`.
  Per-handler amounts, bomb radii/fuse, and spell projectiles remain documented
  approximations.
- **Attack timing**: verified wrapper constants exported
  (`1200/2500/2500 ms`, random jitter `1100 ms` => `[2500, 3600)` next-attack
  range), `AttackTiming::wrapper`/cooldown-roll helpers,
  `CombatState::issue_attack_with_wrapper_roll`, and
  `ActionRecord::attack_timing`. Default window/cooldown kept at `1200/2500`
  because per-action column mapping is still open.
- **Death animation tail**: cinfo profile `+0x34` `special_death_flag` added to
  `CombatWorld` and session adapter; `select_death_animation_code_with_flag`
  returns code `4` without RNG; `subtract_hp` uses it.
- **Collision masks/geometry** (`src/ai/collision.rs`): AABB broad phase,
  box/circle narrow phase, confirmed filter masks (`0x800`, `0xb00`, `0x300`,
  `0x41`/`0x80` pair, group/ID skip, `0x10` limiter), and callback dispatch
  slots (`PrimaryContact198`/`PrimaryStub150`/`SecondaryStub19C`/`1A0`).
- **AI controller/busy-guard fields**: Engage path margin/destination cell/
  flags/path distance, Wander refill/limit/distance fields, Follow 750^2/1000^2
  squared thresholds, exact `AI+0xb4` busy-guard formula and preserved
  `0x114`/`0x98` fields.

Tests/results:

- Default `cargo test --lib --tests`: 605 passed, 0 failed, 56 ignored.
- Ignored with `SOULBRINGER_GAME_DIR`: `ai_nav`, `dialogue_real_data`,
  `inventory_real_data`, `inventory_wave1_real_data`, `save_original_data`,
  `session_ai_combat`, `session_closure_p1_real_data`,
  `session_closure_real_data`, `session_fidelity`, `session_real_data`:
  24 passed, 0 failed (includes `save-1` byte-identical resave).

Remaining P6.4 gaps: exact timed-effect handler math and terrain-plane side
effects; exact bomb/spell world callbacks; per-action `actions.dat`/cinfo
attack timing mapping; per-class collision narrow-phase and live/stub selection;
death animation probability constants; full AI controller decision branches/
sight/rectangle/filter wrappers; original pathfinding search and surface rules;
loot generation/chance and remaining action columns; cross-system tick order.
