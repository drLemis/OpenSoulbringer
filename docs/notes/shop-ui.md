# Shop, Trade, Repair, and Identify UI (#77)

Status: implemented, 2026-12-19. This note covers the script/conversation
`ShopPanel` entry, the original trade screen foundation, the shop pages, and
the deterministic transaction core. Remaining gaps are listed at the end.

## Files

| Path | Role |
|---|---|
| `src/app/screens.rs` | `ShopMode`, `ShopPage`, `ShopState`, `ShopScreenAction`, page actions, row listing, action-button specs, `shop_screen_view_from_session`, `sync_shop_state`, `perform_shop_action`, input mapping |
| `src/app/window.rs` | `poll_shop_panel_request` one-shot session take, `sync_shop_screen`, screen drawing dispatch, `ScreenOutcome::ShopAction` handling |
| `src/text/render.rs` | `TRADE_TILE_PAGES`, `compose_tiled_background`, `TextUiAssets::trade_background`, localizer and portrait loading |
| `src/text/screens.rs` | `SHOP_*` layout constants, `ShopScreenView`, `draw_shop_screen`, `resolve_shop_text` fallback labels, fallback background |
| `src/inventory/trade.rs` | Stock/sell/repair/identify listing, `buy`/`sell`/`repair`/`identify`, and exact-item `repair_item`/`identify_item` transactions |
| `src/inventory/shop.rs` | `Shop` factor fields and buy/sell/repair/identify price formulas |
| `src/session/host.rs` | `ShopPanel` command parsing, `ShopPanelState`, factor updates |
| `src/session/mod.rs` | `shop_buy`, `shop_sell`, `shop_repair`, `shop_identify`, exact-item `shop_repair_item`/`shop_identify_item` wrappers, and one-shot `take_shop_panel_request` |
| `tests/cases/core_data/shop_trade.rs` | Synthetic repair/identify transaction tests |
| `tests/cases/core_session/shop_panel.rs` | Synthetic session wrapper and `ShopPanel` state tests |
| `tests/cases/ui_text_cli/shop_ui.rs` | Synthetic UI flow, Give/Take, stack navigation, and fallback render tests |
| `tests/cases/real_data/shop_ui_real_data.rs` | Ignored real-data `eriv` shop flow and original trade background render test |

## Original trade screen foundation

### Background tiles

`TRADE_TILE_PAGES` in `src/text/render.rs` maps material slots `0x66..=0x6B`
to the six original tile pages:

| Material | File |
|---:|---|
| `0x66` | `trdtlu.b16` |
| `0x67` | `trdtmu.b16` |
| `0x68` | `trdtru.b16` |
| `0x69` | `trdblu.b16` |
| `0x6A` | `trdbmu.b16` |
| `0x6B` | `trdbru.b16` |

`compose_tiled_background` composes a 640 x 480 RGBA background from the six
256 x 256 tile pages. It uses the same measured vertex-anchored nearest
sampling and RGB565 quantization as the main-menu tile path. `TextUiAssets`
uploads the result once as `trade_background`. `TextUiAssets::release`
releases that texture with the other UI textures.

If any of the six files is absent, `compose_tiled_background` returns `None`.
A malformed file that exists returns a load error. When `trade_background` is
`None`, `draw_shop_screen` calls `draw_shop_fallback_background`. The fallback
fills `SCREEN_BG` and draws placeholder boxes for the portrait, all 25 grid
cells, four action bars, and the status bar. Synthetic fixtures without trade
tiles use this fallback.

### Layout zones

| Zone | Constant or function | Geometry |
|---|---|---|
| Keeper portrait | `SHOP_PORTRAIT_RECT` | `Rect::new(98.0, 96.0, 104.0, 104.0)` |
| Stock/sell grid | `shop_grid_cell_rect` | 5 columns x 5 rows, 25 visible rows, `x = 370 + col * 50`, `y = 64 + row * 51`, cell `46 x 47` |
| Action bars | `shop_action_button_rect` | Up to 4 bars below the portrait, `x = 94`, `y = 313 + index * 20.7`, bar `112 x 18` |
| Status/gold bar | `SHOP_STATUS_RECT` | `Rect::new(374.0, 381.0, 242.0, 17.0)`; left area shows status or title/page and right 58 px area shows `$ <gold>` |

`SHOP_SELECTED_FILL` and `SHOP_HOVER_FILL` are deterministic highlight fills.
Disabled rows use `SCREEN_TEXT_MUTED`. These fills and text placements are
approximations, not pixel parity.

### Fonts, localizer, and portrait

Grid rows, the status line, the title line, and the gold value use
`FontRole::Interface`. At widths below 1000 this resolves to `5pxy.fnt`; at
width 1000 or more it resolves to `16xy.fnt`. Action-bar labels use
`FontRole::MainMenu` (`magc.fnt`). Missing fonts draw no text for that role.

`assets.localizer.resolve` resolves row display names. Row display names come
from `ItemDef::identified_name_key`, with the object ID as fallback. The
localizer loads optional `e_panel.uni`, `e_stage1.uni`/`stage1.uni`,
`e_obj.uni`, and `e_qltext.uni` from `data/lang/english`. Unknown keys pass
through as literal text.

Shop action labels and status keys use `resolve_shop_text`. When the localizer
has no entry for a known shop key, the draw path uses an English fallback:

| Key | Fallback label or status |
|---|---|
| `e_pan161` | Buy Item |
| `e_pan162` | Sell Item |
| `e_pan163` | Identify Item |
| `e_pan164` | Exit |
| `e_pan165` | Repair |
| `e_pan168` | Recharge |
| `e_pan169` | Give |
| `e_pan170` | Take |
| `e_trad00` | Too heavy |
| `e_trad01` | You have insufficient funds |
| `e_trad02`, `e_trad03` | I do not buy that item |
| `e_trad04` | Container is not empty |
| `e_trad05` | You do not have enough space |
| `e_trad06`, `e_trad07` | The shop is full |

Other unknown keys pass through as literal text. Trade error statuses emitted
by the screen are `e_trad01` (insufficient gold), `e_trad02` (not in stock, not
in backpack, or insufficient items), `e_trad05` (backpack full), and `e_trad06`
(stock full). Success status lines are literal English text.

`ShopState::from_session` resolves `panel.keeper` through
`session.dialogue().profiles().portrait_for_character`. The lookup checks
direct character portrait overrides first, then the character's profile or
cinfo portrait filename. `draw_shop_screen` loads and caches the matching
texture from `data/ports` through `assets.portrait_texture`. When the portrait
is missing and the tile background is present, the screen draws a dark fill in
`SHOP_PORTRAIT_RECT`. The fallback background already draws a portrait box.

## Script entry and factor updates

`ShopPanel <shop> <a> <b> <keeper> <mode>` is the script and conversation
entry point. `src/session/host.rs` checks for exactly five arguments and
parses `a` and `b` as `i32` values. It stores:

- `ShopPanelState { shop, factor_a, factor_b, keeper, mode, active: true, request_count }`.
- `request_count` is the previous panel's `request_count + 1`, starting at 1.
- Legacy `UiPanelState { kind: "shoppanel", fields }` keeps the raw arguments.

If the named shop exists, `ShopPanel` updates two factors:

- `a / 100` (`factor_a as f32 * 0.01`) updates `shop.buy_factor` at `shop+0x24`, the sell-to-shop factor.
- `b / 100` (`factor_b as f32 * 0.01`) updates `shop.sell_factor` at `shop+0x28`, the buy-from-shop and repair factor.

The Rust field names `buy_factor` and `sell_factor` are historical names kept
for API and save compatibility. The offset semantics above are the formula
inputs. A missing shop is tolerated. The panel request is still recorded so
the window can show an empty or unavailable shop view.

Scripts reached from conversation choices issue `ShopPanel`, for example the
Hammer trade branches in `eriv`. The window does not open a shop from a manual
key or a world interaction. It observes the pending typed panel request in
session presentation state.

### Modes and pages

`ShopMode::from_panel_mode` matches mode names case-insensitively. Unknown
modes fall back to `BuySell`.

| Mode argument | `ShopMode` | Pages (initial page first) | Action buttons in order |
|---|---|---|---|
| `BUYSELL` | `BuySell` | `Buy`, `Sell` | Buy (`e_pan161`, digit 1), Sell (`e_pan162`, digit 2), Exit (`e_pan164`, digit 3) |
| `REPAIR` | `Repair` | `Repair` | Repair selected row (`e_pan165`, digit 1), Exit (`e_pan164`, digit 2) |
| `IDENTIFY` | `Identify` | `Identify` | Identify selected row (`e_pan163`, digit 1), Exit (`e_pan164`, digit 2) |
| `GIVETAKE` | `GiveTake` | `Take`, `Give` | Take (`e_pan170`, digit 1), Give (`e_pan169`, digit 2), Exit (`e_pan164`, digit 3) |

## Window request polling

`poll_shop_panel_request` runs after `session.tick()` in the window loop. It
takes a pending request once through the session `take_shop_panel_request`
method. There is no window-side `shop_panel_request_seen` field or request
count comparison.

If the app is not in game or any screen is open (for example a GameOver or
other modal), the taken request is discarded. A shop screen does not stack
over a modal. Otherwise the window:

1. Builds `ShopState` from the taken `ShopPanelState`.
2. Syncs the row count and clamps selection, hover, and scroll.
3. Pushes `Screen::Shop` on the screen stack.
4. Resets held input state after the screen opens.

The request is consumed once, so closing the shop does not reopen it and a
loaded save does not reopen an old shop. `enter_game` drains any pending shop
request. Map resets do not suppress a later `ShopPanel` request.

While any screen is open, `step_game_tick` returns early. This pauses
simulation ticks and held movement. Closing the shop removes the top screen,
resumes gameplay ticks on the next frame, and lets pending dialogue and script
execution continue from the session state. Exit-button closure in the window
also clears held keys, resets click movement, and refreshes pointer capture.

## Controls and action flow

### Keyboard and mouse

- `Up`/`Down`/`Left`/`Right` and `W`/`A`/`S`/`D` move the grid selection within the 5-column grid. Movement does not wrap across grid edges.
- `Tab` (`InputAction::PauseToggle` without a direction action) cycles pages in `BuySell` and `GiveTake`. A page change resets selection, hover, scroll, row count, and status. Single-page `Repair` and `Identify` ignore `Tab`.
- `Enter` or `NumpadEnter` (`Confirm`) or `Yes` activates the selected row when the page has at least one row.
- Digits `1` to `4` activate action-bar buttons in mode order. Digits above the mode's button count are ignored.
- Mouse movement hovers grid cells and action bars. A left click on a grid cell selects the row and runs its transaction immediately. A left click on an action bar switches page, runs the selected-row action, or exits.
- `Esc` or `Space` closes the screen through the panel-back shortcut. `Backspace` maps to `Back`, which also pops the shop screen. The Exit button returns close from `perform_shop_action`. Blank clicks do nothing.

### Pages

| Page | Row source | Activation |
|---|---|---|
| `Buy` | `list_stock` in stock-array order. Missing or deleted stock and unpriced entries are skipped. Rows show stock count and unit price. Rows are disabled when gold is below the unit price. | `session.shop_buy(&character, &shop_id, &object_id, 1)`; removes one stock unit, adds the item to the backpack, subtracts the total price, and shows `Bought ...` status. |
| `Take` | Same `list_stock` rows as `Buy`. Rows are disabled when gold is below the unit price. | Same `session.shop_buy(..., 1)` call, with `Took ...` status. This is the Give/Take approximation. |
| `Sell` | `list_sellable` over top-level backpack slots in slot order. Rows show stack count and per-instance sell price. | `session.shop_sell(&character, &shop_id, &object_id, 1)`; removes one unit, clears equipment-slot and held/mirror/left-hand references to sold items, creates one shop stock entry through `Shop::stock_item`, adds gold, and shows `Sold ...` status. |
| `Give` | Same `list_sellable` rows as `Sell`. | Same `session.shop_sell(..., 1)` call, with `Gave ...` status. Equipment and held references are cleared as on `Sell`. This is the Give/Take approximation. |
| `Repair` | `list_repairable` over top-level backpack slots in slot order. Skips items referenced by equipment slots, held (`+0x174`), equipped mirror (`+0x178`), or left hand (`+0x17C`). Uses clamped max durability (`def.durability.clamp(0, u16::MAX)`). Requires clamped max durability `> 0` and `instance.durability < clamped max durability`. Rows show `durability/max` and price. Rows are disabled when gold is below the repair price. | `session.shop_repair_item(&character, &shop_id, ItemId(pool_index))`; repairs the selected row's item instance, sets durability to the clamped max durability, and subtracts the repair price. Duplicate items target the exact selected row. |
| `Identify` | `list_identifiable` over top-level backpack slots in slot order. Skips containers, effectively identified items, and entries with price `<= 0`. Rows show stack count and price. Rows are disabled when gold is below the identify price. | `session.shop_identify_item(&character, &shop_id, ItemId(pool_index))`; marks the selected row's instance identified and subtracts the identify price. Duplicate items target the exact selected row. |

`perform_shop_row_action` always uses quantity 1. Buy, Take, Sell, and Give
call the object-ID wrappers (`shop_buy`, `shop_sell`). Repair and Identify call
`shop_repair_item` and `shop_identify_item` with the selected row's
`ItemId(pool_index)`. The session wrappers in `src/session/mod.rs` require an
explicit character name and look up the character and shop
case-insensitively (`shop_trade_context`). The windowed shop screen chooses the
player character name before calling them: `inventory_player_name` in
`src/app/screens.rs` uses `player_inventory_snapshot`, which prefers `P` and
otherwise falls back to the first character snapshot. The session wrapper
does not apply that `P`-first preference.

### Transaction rules

- Prices come from `src/inventory/shop.rs`. Buy uses `def.value * factor(+0x28)`. Sell uses the durability-scaled formula with `factor(+0x24)`. Repair uses `def.value * 0.5 * factor(+0x28) * missing_durability_fraction`. Identify uses `def.value * 0.05` with a minimum of 1. A zero factor yields price 0. A zero price clamp applies only when the factor is not zero. `CRUC_SHOP` repairs cost 0.
- Buy validates stock availability, buy price, gold, and backpack capacity before mutation. It removes stock units, adds the item stack to the backpack, and subtracts gold.
- Sell checks backpack count, stock capacity (`SHOP_STOCK_CAPACITY`, 1000 entries), and price before deletion. It removes the requested units recursively, clears equipment-slot and held/mirror/left-hand references to the sold items, creates the stock entry, and adds gold. Selling an equipped item leaves no dangling equipment or hand pointer.
- Repair validates the selected item, damage state against the clamped max durability, and gold before mutation. Worn, held, or equipped items are excluded from repair rows; a definition whose clamped max durability is 0 or whose instance is already at the clamped max is not repairable.
- Identify marks the selected row's top-level non-container instance identified. It does not mark every duplicate stack or every matching slot.
- Buy, Take, Repair, and Identify rows are disabled when the player's gold is below the row price. The draw path uses `SCREEN_TEXT_MUTED` for disabled rows.
- Failed actions leave gold, items, durability, stock, and identified flags unchanged in the covered error paths. The status line reports the error key or literal `TradeError` text.
- `Give` and `Take` reuse the Sell and Buy cores. They do not have a separate give/take transaction. Zero-price behavior depends on the shop factors set by the script or `ShopPanel` command. Stock, backpack, and gold checks still apply.

## Tests and real-data status

Focused synthetic tests:

- `tests/cases/ui_text_cli/shop_ui.rs` has 5 tests:
  - `shop_buy_sell_repair_identify_flow_and_errors`: Buy/Sell/Repair/Identify page flow and status text, repair exclusion of equipped items, single-instance identify, and errors for insufficient gold, full backpack, and invalid shop.
  - `shop_givetake_mode_moves_items_for_zero_gold_and_maps_buttons`: `GIVETAKE` page/button mapping and zero-gold Take/Give item and stock movement with `(0, 0)` factors.
  - `shop_screen_stack_navigation_clicks_and_exit_are_wired`: 5-column grid movement, page toggle and state reset, Confirm and digit actions, default key mapping, pointer hover/click, Back close, and Exit-button close.
  - `shop_duplicate_instance_row_selection_targets_selected_row`: duplicate damaged swords and unidentified rings act on the selected row instance only, and unaffordable Repair and Identify rows are marked disabled.
  - `shop_screen_view_and_fallback_background_render_deterministically`: synthetic view fields and deterministic 640 x 480 fallback rendering when trade tiles are absent.
- `tests/cases/core_data/shop_trade.rs` has 8 tests. They cover repair list/apply durability and gold updates, free `CRUC_SHOP` repair, exclusion of held/mirror/left-hand/equipment-slot items, insufficient-gold state preservation, identify listing and single-instance targeting, container/identified-item rejection, exact-instance `repair_item`/`identify_item` selection for duplicates, the clamped max-durability edge at `u16::MAX`, sell clearing equipment and held/mirror/left-hand references for sold items, and error display strings.
- `tests/cases/core_session/shop_panel.rs` has 4 tests. They cover `ShopPanel` state capture, `request_count` and factor updates (`a/100` at `+0x24`, `b/100` at `+0x28`), missing-shop tolerance, session shop wrappers and unknown character/shop errors, `take_shop_panel_request` one-shot consumption with `active = false` and no second take, a later request after another `ShopPanel`, request reset behavior after `load_map`, and exact-instance `shop_repair_item`/`shop_identify_item` wrappers.
- `tests/cases/core_data/inventory.rs` covers shop stock/restock/del-stock predicates and the buy/sell/repair/identify pricing formulas.

Focused shop test files: `tests/cases/ui_text_cli/shop_ui.rs` has 5 tests,
`tests/cases/core_data/shop_trade.rs` has 8 tests, and
`tests/cases/core_session/shop_panel.rs` has 4 tests.

Real-data status:

- `tests/cases/real_data/shop_ui_real_data.rs::real_shop_ui_trade_flow_and_trade_background_render` is ignored unless `SOULBRINGER_GAME_DIR` points at original data. It loads real `eriv`, executes `ShopPanel` for `HAMM_SHOP` in `BUYSELL` mode with factors `100` and `65`, and checks the factor updates. It performs real Buy, Sell, Repair, and Identify shop actions and checks gold, stock, backpack count, durability, identified flag, and status prefixes. It also loads the original trade assets, asserts `trade_background.is_some()`, and checks deterministic non-empty 640 x 480 rendering and texture release. This test passed with `SOULBRINGER_GAME_DIR` set.
- `tests/cases/real_data/session_fidelity_real_data.rs::original_eriv_combat_shop_dialogue_scenario` also runs against real `eriv` data. It finds the loaded `HAMM_SHOP` and checks that its stock sell price, `knife` buy price, repair price, and identify price resolve as positive or nonnegative values.

## Remaining gaps

- `WillBuy`, haggle/charisma checks, reputation gates, and price negotiation are not decoded or implemented.
- Exact original quantity selection and confirmation dialogs are not modeled. Each UI activation transacts 1 unit immediately.
- Give/Take remains a zero-price style approximation over the Buy/Sell core.
- The shop screen uses original `trd` tile art, local fonts, localizer keys, and `data/ports` portraits when present. Known shop action and trade status keys have English fallback labels when `e_panel.uni` lacks them. Exact highlight colors, grid text placement, item icon art, and other screen-specific strings remain approximate or literal.
- Replay screen summaries recognize `Screen::Shop`, but replay input does not yet execute shop transactions.
