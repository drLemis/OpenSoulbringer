# Inventory and equipment implementation (Phase 4.5)

Status: Phase 4.5 is implemented in `src/inventory/` with synthetic tests in
`tests/inventory.rs` and ignored original-data tests in
`tests/inventory_real_data.rs`. No original game file was modified and the
original game was not launched.

References:

- `ghidra/notes/items.md` for `obj.dat` offsets, `iobjs.dat`, the 192-byte pool
  record, character fields, handler VAs, shops, and open gaps.
- `ghidra/notes/entities.md` for character pointers, object records, shop save
  fields, and item-related script handlers.
- `docs/notes/nwobj.md`, `docs/notes/save.md`, and
  `ghidra/notes/world-load.md` for placement chance/durability scaling and
  saved field conventions.

## Module layout

| File | Responsibility |
|---|---|
| `src/inventory/mod.rs` | Module exports and overview |
| `src/inventory/error.rs` | `InventoryError` typed errors |
| `src/inventory/obj.rs` | `obj.dat` definition parser, `ItemDef`, flags, masks, effects, `iobjs.dat`, `ItemDatabase` |
| `src/inventory/item.rs` | `ItemId`, `ItemInstance`, `ItemPool`, flag byte, snapshots, identify/examine helpers |
| `src/inventory/inventory.rs` | `Inventory` containers, stacking, deletion, splitting, `CharacterInventory`, snapshots |
| `src/inventory/equipment.rs` | Hand pointers, 19 equipment slots, mapping, ring bonuses, combat lookup |
| `src/inventory/gold.rs` | `gold_add`, `gold_sub`, `can_afford` |
| `src/inventory/shop.rs` | `Shop`, stock/restock/delete stock, `ISINSHOP`, value/factor accessors, price formulas |
| `src/inventory/trade.rs` | Deterministic shop stock/sell/repair/identify listing and buy/sell/repair/identify transactions for the shop UI |
| `src/inventory/commands.rs` | `CommandProcessor`, `CommandHost`, `MemoryHost`, `CommandOutcome`, tokenizer |

## Public API

### Definitions (`obj`)

- `ItemDatabase::load(root)`, `parse_obj_file`, `parse_obj_bytes`,
  `parse_obj_str`, `parse_obj_text`.
  - `root` can be the game root (`root/data/obj.dat`) or a data directory
    (`root/obj.dat`).
  - `load` also parses `iobjs.dat` and fills `ItemDef::model_index`.
  - Lookup: `find` / `resolve` (case-insensitive object ID), `find_ref`,
    `resolve_ref`, `get`, `require`, `defs(bucket)`, `bucket_counts`,
    `total_count`, `all_defs`, `gold_ref`, `is_gold_ref`, `models`,
    `attach_models`.
- `ItemDef` fields: `bucket`, `index`, `category`, `id`, `icon`, `model`,
  `identified_name_key`, `unidentified_name_key`, `class`,
  `identified_desc_key`, `unidentified_desc_key`, `durability`, `weight`,
  `value`, `max_stack`, `container_max_weight`, `capacity`, `body_slot`,
  `armor_subtype`, `ammo_class`, `unknown_t35`, `armor_rating`, `armor_coeff`,
  `charges`, `flags`, `masks`, `effect_lists_raw`, `effect_values`,
  `effect_counts`, `unknown_t121`, `unknown_t122`, `unknown_t126`,
  `unknown_t127`, `unknown_t128`, `model_index`, `line_number`, `token_count`,
  `raw_line`, `raw_tokens`, `anomaly`.
- Helpers: `DefRef`, `ItemCategory`, `ItemClass`, `BodySlotClass`, `AmmoKind`,
  `ItemFlags` (`is_container`, `is_auto_identified`, `weapon_subtype`, bit
  constants), `ItemDef::is_multiple`, `cursor_sound`, `def_ref`.
- `IobjsTable::parse_file` / `parse_bytes` / `parse_text`;
  `find_model_index` matches case-insensitively with or without `.ob`.

### Instances and pool (`item`)

- `ItemId` is a pool index; `save_index` / `from_save_index` map to the save
  `-1` null convention.
- `ItemInstance` mirrors the saved 192-byte record: `def_ref` (`+0x10` bucket
  and `+0x12` index), `type_byte`, `model_index`, `charges` (`+0x0C`),
  `durability` (`+0x0E`), `world_x`/`world_z`/`world_y` (`+0x00..+0x04`),
  `padding_06`, `cell_next` (`+0x14`), `name` (`+0x18`), `tag` (`+0x38`),
  `slot_index` (`+0x48`), `flags` (`+0x49`), `stack_count` (`+0x4A`),
  `capacity` (`+0xB0`), `children` (`+0x4C`), `raw_tail` (`+0xB1..+0xBF`).
- `ItemPool`: `create_from_def`, `create_by_id`, `create_from_def_with_count`,
  `create_by_id_with_count`, `allocate_clone_like`, `insert_instance`,
  `get`, `get_active`, `get_mut`, `get_slot_mut`, `mark_deleted`,
  `iter_active`, `slot`, `snapshot`, `put_slot`, `active_count`.
- Deleted slots keep their index with `type_byte = 0xFF` and are reused first
  by allocation, matching the original free-slot marker.
- `scale_durability` implements
  `int(percent * 0.01 * def+0x44)` with truncation and clamping.
- `ItemInstance::damage_durability_percent(n)` multiplies durability by
  `n * 0.01` and truncates, matching the documented shape of
  `DamageItemInBackpackWithID`.
- `ItemInstance::is_identified_effective(def, global_auto_identify)` implements
  the `0x66738E` rule (instance bit `0x02`, global flag, or definition bit
  `0x100000`). `examine_auto_flag` exposes the `0x102000` test.
- `is_item_examined`, `mark_definition_examined` implement the examined bit
  (`0x08`) checks/setter.

### Containers (`inventory`)

- `Inventory::new(capacity)`, `Inventory::backpack()` (25 slots), `slots`,
  `slot`, `capacity`, `len`, `is_full`, `free_slot_indices`.
- `add_item(pool, db, item_id)`:
  - merges into existing same-definition stacks when `max_stack > 1`;
  - copies identified bit `0x02` from the incoming stack;
  - splits remaining units into max-stack chunks, allocating extra stacks when
    needed;
  - places into the lowest free slot, falling back to a nested container when
    one remainder stack does not fit top-level slots;
  - returns `AddOutcome { placed, merged, incoming_deleted }` and leaves state
    unchanged on `InventoryFull`.
- `remove_at`, `remove_item`, `remove_item_recursive` clear the item slot index
  and validate slot bounds.
- `find_by_id` / `find_by_id_recursive`, `find_by_def_ref`, `find_container`.
- `count_item` / `count_item_recursive`.
- `delete_with_id(obj, None)` deletes all matches recursively; `Some(n)`
  removes up to `n` units across matching stacks and marks zeroed stacks
  deleted. Empty deletion clears cell-chain links.
- `split_stack(item, count)` reduces a top-level stack and places a new item in
  the lowest free slot; rejects invalid split counts and a full inventory.
- `total_weight` / `fits_weight`.
- `identify_with_id`, `mark_examined_by_id`.
- `snapshot` returns `InventorySnapshot` in slot order.
- `CharacterInventory { gold, backpack, equipment }`:
  `award_to_backpack` implements `0x542898` gold rules (item itself gold, plus
  direct gold children for the player), `identify_backpack_item`,
  `damage_backpack_item`, `consume_backpack_charge`.

### Equipment (`equipment`)

- `Equipment { held, equipped_mirror, left_hand, slots: [Option<ItemId>; 19] }`.
- `make_held`, `sync_equipped_mirror` (`0x583644`),
  `clear_equipped_mirror`, `set_left_hand`, `clear_left_hand`, `hand_or_left`
  (`arg == 12` returns `+0x178`, otherwise `+0x17C`).
- `equip`: maps T32 through `equipment_slots_for_body_slot`:
  ring -> 9/10, off-hand -> 4, gloves -> 7, boots -> 8, head -> 1, cloak -> 0,
  body -> 3, legs -> 5, arms -> 6. Unmapped T32 values (0, 3, 11+) return
  `NotEquippable`. Rings use the first free slot, then swap slot 9 when both
  ring slots are full.
- `unequip`, `unequip_item`, `set_equip_slot`, `clear_item_references`.
- `is_equipped` (`ISEQUIPED-`) scans equipment slots and `+0x178` only; held
  `+0x174`, left hand `+0x17C`, and the backpack are not checked.
- `bonuses` sums definition armor rating/coefficients and hardcoded ring
  bonuses. `combat_lookup` returns a `CombatEquipment` snapshot for combat/UI.
- `damage_item` applies durability damage to a pool item.
- `is_examined` delegates to the global pool predicate.

### Gold, shops, commands

- `gold_add`, `gold_sub`, `can_afford`.
- `Shop { id, field_20, field_22, buy_factor, sell_factor }` with
  `stock`, `stock_count`, `stock_pool_indices`, `restore_stock`,
  `stock_item`, `restock`, `del_stock`, `is_in_shop`, `base_value`,
  `price_factors`.
- `tokenize_command_line(line)` honors quoted names.
- `CommandProcessor { db, pool, host }`:
  `handle_command_line(line)`, `handle_command(tokens)`,
  `handle_predicate(predicate)`.
- `CommandHost` hooks character lookup/mutation, world grants/deletion/drop,
  world container lookup, `IdentifyObject`, map tag, and shop lookup/mutation.
  `MemoryHost` is an in-memory implementation for tests and standalone use.
- `handle_command` matches command names case-insensitively.

## Verified rules

- `obj.dat` retail counts: 310 records (206 type 1, 46 type 5, 58 type 6);
  all IDs unique case-insensitively; every record has 130 tokens except line
  202 with 129.
- Known fields, flags bits, one-hot T17 subtype, 4 x 20-bit mask ordering, and
  T126..T128 fields from `ghidra/notes/items.md`.
- Line 202 (`mscroll_firefly`): the actual missing token aligns at index 28
  (the max-stack field); inserting a zero there keeps weight 1, value 4,
  container max weight 1, capacity 25, masks, T121=10, T122=1, T126=5,
  T127=0.0, T128=1.0 aligned. The anomaly is recorded and the raw 129-token
  line is preserved.
- Item pool stride concept: slots stay indexed, `0xFF` type byte means free,
  and allocation reuses the first deleted slot.
- Stack merging only for `max_stack > 1`, identified-bit propagation, first
  free slot selection, slot index write at `+0x48`, and deletion marking
  `+0x10 = 0xFF`.
- `AwardOb` 4-arg form repeats 3-arg awards count times; each creation makes a
  separate 1-count instance that then merges in the backpack.
- Gold `Gold+` adds and `Gold-` subtracts with no observed clamp; `AFFORD-n` is
  unsigned `n <= gold` for the player.
- Ring/equipment slot mapping, `ISEQUIPED` scan scope, ring bonus table, and
  hand/mirror/left-hand separation.
- Shop stock instances use name `"err"`, tag `"new"`, identified bit `0x02`,
  stack count in `+0x4A`; stock capacity is 1000; `Stock` never merges;
  `DelStock` removes one first-match entry; `Restock` creates one entry with
  count `target - existing_entry_count` when `target > existing_entry_count`.
- Character bag child gold conversion and awarded gold deletion.

## Verified vs simplified/open

- `ItemDef::container_max_weight`: the research table lists a `u8` at `+0x51`,
  but real T30 tokens are 1, 500, and 1000 (for `sack` and `backpack`). The
  parser stores the full `u16` value instead of truncating.
- `Inventory::add_item` caps/splits stacks at `max_stack` and can split an
  incoming oversized stack into several slots. The note confirms merging for
  `max_stack > 1` but did not trace an over-cap clamp; splitting is a
  deliberate deterministic interpretation.
- `Inventory::add_item` merges only top-level matching stacks and uses nested
  containers as an overflow placement target. `0x5425C8` is described as a
  recursive add/search; exact recursive merge order was not traced.
- Weight is summed as `definition.weight * stack_count` for top-level items.
  Container max-weight enforcement was not traced; `fits_weight` is provided
  for callers that want an explicit limit.
- Removing an item sets `slot_index = 0`; the note says the helper clears the
  slot index but does not name the cleared byte value.
- Durability damage uses `n * 0.01` based on the note's likely constant
  `0x3694148`. The exact double was not read byte-for-byte.
- `Identify` updates matching player backpack items by setting identified bit
  `0x02`; the disassembly in the note showed `or cl, 0`, so the exact retail
  effect remains open.
- `ISEXAMINED-` accepts a matching pool item when either instance name or tag
  matches the current map tag and bit `0x08` is set, because the note uses
  "instance name" while the layout calls `+0x38` the source tag.
- `MakeHeld` writes `+0x174` only; `sync_equipped_mirror` is a separate call
  for `0x583644`.
- Shop buy/sell/repair/identify prices are implemented in `src/inventory/shop.rs`
  using the verified formulas: sell-to-shop factor `+0x24`, buy-from-shop and
  repair factor `+0x28`, identify `0.05` with minimum 1, and free `CRUC_SHOP`
  repairs. `src/inventory/trade.rs` implements deterministic stock/sell/repair/
  identify listing and transactions with conserved gold and items. The windowed
  Shop screen uses these transactions (`docs/notes/shop-ui.md`); `WillBuy`,
  haggle/reputation, quantity/confirm dialogs, and exact UI callback order remain
  open.
- `AwardObjToContainerInWorld` is not present in the retail script corpus.
  Its argument order here is
  `<objectId> <name> <count> <containerId> <containerName> [conditionPercent]`
  and it uses the host world-container hook.
- `DamageItemInBackpackWithID` searches top-level and nested backpack items
  (the note mentions finding a backpack item without specifying recursion).
- `LooseOb` clears equipment references to the dropped item in addition to
  removing it from the backpack and calling the host drop hook; reference
  clearing is a safety simplification.
- `DelStock` leaves the removed pool instance active (the note only describes
  shifting the stock array and decrementing the count).
- `GetOutHeldOb` is a no-op after character lookup, matching the noted build
  anomaly.
- Consumable use effects are open. Only charge decrement for wands
  (`T40 = 5`) and class cursor-sound IDs are implemented.
- P8.4.1 wires equipment into the live session: `EquipmentBonuses` now carries
  per-region armor stats (`head`, `body`, `arms`, `legs`; cloak covers all,
  gloves cover arms, boots cover legs), region-weighted effective defense and
  coefficients, and a held-weapon T128 bonus. `SessionCombatWorld` adds the
  region-weighted defense/coefficients to defense groups, and `+0x198` hits add
  the weapon T128 bonus (`round(T128 * 10)`) plus positive ring strength.
  These are deterministic approximations; the exact retail armor-field and
  T126..T128 consumers, per-hit-location selection, and slots 2/11..18 remain
  open. `GameSession::equip_item` sends weapon-category items to held/drawn
  pointers with `EQUIP_SLOT_HELD`; `unequip_item`, `drop_item`, and
  `examine_item` back the windowed inventory actions.

## Command mapping

| Script command / predicate | Handler / result |
|---|---|
| `AwardOb <char> <id> <name> [count]` | Creates count separate 100%-condition instances, applies `0x542898` gold/backpack rules |
| `AwardObjToContainerInBackpack <id> <name> <n> <char> <containerId> <containerName>` | Finds named container in character backpack and adds stack count via container rules |
| `AwardObjToContainerInWorld <id> <name> <n> <containerId> <containerName> [percent]` | Finds world container through host and adds stack count |
| `Gold+ <char> <n>` / `Gold- <char> <n>` | Wrapping add/sub on character gold |
| `DeleteObjectsInBackpackWithID` (case variants) `<char> <id> [n]` | Recursive delete all, or decrement/remove `n` units |
| `DeleteObjectInBackpackWithIDAndDebstr <char> <id> <text>` | Whole-stack recursive delete; debug string ignored |
| `DeleteObjectsInWorldWithID <id>` | Host world delete; `MemoryHost` marks deleted and renames to `Someone` |
| `DeleteObjectInWorldWithIDAndDebstr <id> <text>` | Same world delete; debug string ignored |
| `MakeHeld <char> <id>` | Finds backpack item and writes `+0x174` |
| `GetOutHeldOb <char>` | Character lookup only, returns `NoOp` anomaly |
| `LooseOb <char> <id>` | Removes backpack item, clears references, calls host drop hook |
| `SetObjInLeftHand <char> <id>` | Finds backpack item and writes `+0x17C` |
| `SetNoObjInLeftHand <char>` | Clears `+0x17C` |
| `Identify <id>` | Sets identified bit on matching player backpack items |
| `IdentifyObject <id>` | Host identifies matching map-tagged world item |
| `DamageItemInBackpackWithID <char> <id> <n>` | Multiplies durability by `n * 0.01` and truncates |
| `Stock <shop> <id> <n>` | Creates `"err"` stack count `n` with identified bit |
| `Restock <shop> <id> <n>` | Adds one entry with `n - existing_entry_count` when positive |
| `DelStock <shop> <id>` | Removes first matching stock entry |
| `ShopPanel <shop> <a> <b> <keeper> <mode>` | Records typed `ShopPanelState` request (`request_count + 1`) and updates an existing shop (`+0x24 = a / 100`, `+0x28 = b / 100`); a missing shop is tolerated |
| `AFFORD-<n>` | Player gold >= n |
| `ISEQUIPED-<char>-<id>` | Definition matches equipment slot or `+0x178` |
| `ISINSHOP-<shop>-<id>` | Shop stock has matching definition |
| `ISEXAMINED-<id>` | Pool item has def, examined bit `0x08`, and map-matching name/tag |

## Test results

`cargo test --test inventory`:

- 9 passed, 0 failed. Covers synthetic parser fields/flags/masks/effects/known
  129-token anomaly, `iobjs.dat` and `ModelIndex` attachment, stack merging and
  overflow splitting, capacity failures, nested placement, split/delete/find/
  count/weight, equipment mapping and swaps, hand/mirror/left-hand rules,
  ring/armor bonus aggregation, durability, gold/AFFORD, award and container
  commands, world deletion, identify/examine, charges, shop stock/restock/
  delstock/predicates, deterministic snapshots, deleted-slot reuse, and error
  cases.

`cargo test --test inventory_real_data -- --ignored` with
`SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`:

- 2 passed, 0 failed.
- `obj.dat`: 310 records, buckets 206 / 46 / 58, 310 unique case-insensitive
  IDs, line 202 `mscroll_firefly` parsed with anomaly and 129 raw tokens.
- `iobjs.dat`: 122 model entries; `apple.ob` index 49, `Scroll01.ob` index 96,
  `Scroll02.ob` index 41, `sack.ob` index 121.
- Specific retail records verified include `gold`, `sack`, `ring_str`, `knife`,
  `bow`, `apple`, `wand_fireball`, `ar_ltr_ft_soft`, `ar_ltr_am_vamb`,
  `ar_plt_hd_merc`, and `diingot`, plus script `AwardOb` item IDs.
- `ItemDatabase::load` attaches model indices (`apple` = 49,
  `mscroll_firefly` = 41).

## Integration remaining for Phase 4.7 / entity and session

1. Replace `MemoryHost` with an implementation over character/entity state;
   connect character lookup, player index, equipment pointers, and backpack
   containers to `crate::entity` / `crate::session` record fields.
2. Map `ItemPool` IDs and slot indices to save `I` records (`+0x00..+0xBF`),
   `IMID`, `P +0x100/+0x164/+0x174/+0x178/+0x17C/+0x180..+0x1C8`, and shop
   `+0x2C/+0xFCC` in the Phase 4.7 save adapter. Use `ItemPool::slots()`,
   `ItemInstance` raw fields, `Inventory::slots`, `Equipment` fields, and
   `Shop::stock_pool_indices` / `restore_stock`.
3. Route world placement and ground drops through `World`/`ObjectStore` so
   `ItemInstance` world coordinates, map tags, and cell-chain links stay in
   sync with `NWOBJ` and `world<cells>`.
4. Emit engine events for gold changes (`0xd0`/`0xd1`) and item deletion/UI
   notifications at the integration boundary; the module currently returns
   `CommandOutcome` / outcome records instead of emitting engine events.
5. Connect rendering/UI inventory screens to `ItemDef::icon`/`model`/
   `model_index`, `InventorySnapshot`, `Equipment::bonuses`, and
   `ItemSnapshot`; the original material/model display path is separate.
6. Resolve open combat/UI formulas: armor `+0x5C..+0x68` use, weapon T17
   subtype and charges in combat, armor/ring UI stat adjustments (`+0x2E`,
   `+0x32`), container weight enforcement, shop UI transaction flow
   (`WillBuy`/haggle), and consumable effects.
