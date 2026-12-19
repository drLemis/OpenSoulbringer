# Magic, Spellbooks, Statuses, and World Effects (#76)

Status: implemented, 2026-12-19. This note covers the spell catalog, session
spellbook state, casting, status consumers, timed damage routing, the magic
book sidebar, the vanilla spell screen, and the deterministic approximations.
Remaining gaps are listed at the end.

## Files

| Path | Role |
|---|---|
| `src/inventory/spell.rs` | `SpellSchool` (13 schools), `SpellElement` (5 elements), `SpellEffect`, `ActionRecord::spell_school/is_named_spell/spell_name_key/description_key/spell_element/spell_effect`, `spells_for_school`, `named_spells`, `spell_by_id`, `item_spell_effect` |
| `src/inventory/actions.rs` | `actions.dat` token mapping used by spells: cost token 5, requirement token 19, capture token 16, school token 20 |
| `src/inventory/item_effects.rs` | Timed status/affliction runtime, scroll/wand `SpellCast` events, status spell names |
| `src/session/magic.rs` | `SpellbookState`, `Seculorum`, `SpellPanelEntry`, `SpellCastError`, `SpellCastOutcome`, `is_undead_character`, `STATUS_ATTACK_BONUS`, `STATUS_DEFENSE_BONUS`, `SPELL_AREA_RADIUS_WORLD_UNITS`, attunement, learning, panel requests, casting, world effects, Seculorum resistance |
| `src/session/mod.rs` | Re-exports magic types, stores per-character magic state, applies scroll/wand world effects after item-use events, consumes statuses in player movement |
| `src/session/ai_combat.rs` | Timed damage and bomb damage through `apply_session_normal_damage`, status defense/attack bonuses, combat event drain and death handling |
| `src/session/action_combo.rs` | Magic book sidebar category by exact school book object id, school spell rows, casting through `cast_spell`, legacy object-bound fallback |
| `src/session/host.rs` | `SpellPanel` command parsing into `SpellPanelState` |
| `src/session/persistence.rs`, `src/session/snapshot.rs` | Magic sidecar load/save, legacy player flag sync, snapshot magic exposure |
| `src/save/live_state.rs` | Optional `magic: BTreeMap<String, SpellbookState>` sidecar field and strict validation |
| `src/app/screens.rs` | `SpellState`, `SpellScreenAction`, `sync_spell_state`, `spell_screen_view_from_session`, `perform_spell_action`, input and pointer handling |
| `src/app/window.rs` | `poll_spell_panel_request_into_stack`, one-shot request lifecycle, draw and action dispatch, `sync_spell_screen` |
| `src/text/spell_screen.rs` | Original `spel` tile screen, `SPELLEX.BIN` examine sprite, geometry, fallback panel, status line localization |
| `src/text/render.rs` | Lazy `TileBackground::Spell` from six `spel*.bin` palette pages, optional `SPELLEX.BIN` texture, localizer loads optional `e_objact.uni` |
| `src/render3d/hud.rs`, `src/app/terrain.rs` | HUD status/affliction line, sidebar labels localized through `e_objact.uni`, player status/affliction exposure |
| `src/text/mod.rs` | Re-exports spell screen views, geometry, and draw helpers |
| `tests/cases/core_data/spell_catalog.rs` | 5 synthetic catalog, element, effect, and scroll/wand label tests |
| `tests/cases/core_session/session_magic.rs` | 8 synthetic session spell, status, Seculorum, panel, and pipeline tests |
| `tests/cases/core_session/save_live_state.rs` | Magic sidecar, legacy sidecar, validation, and player-only flag sync tests |
| `tests/cases/core_session/session_item_effects.rs` | Timed damage, poison, bomb, and spell item-use tests |
| `tests/cases/core_session/action_combos.rs` | Magic book sidebar test |
| `tests/cases/ui_text_cli/spell_ui.rs` | 7 synthetic spell screen, state, request lifecycle, status localization, scroll, and slow-click tests |
| `tests/cases/real_data/magic_real_data.rs` | 5 ignored real-data catalog, panel/cast, scroll/wand, lethal timed damage, and Seculorum tests |
| `tests/cases/real_data/spell_ui_real_data.rs` | 1 ignored real-data `spel`/`SPELLEX` screen, request, cast, and HUD test |
| `tests/cases/real_data/tile_backgrounds_real_data.rs` | Ignored real-data journal/spell tile and `SPELLEX` render, cache, and release test |
| `tests/cases/real_data/inventory_effects_real_data.rs` | 2 ignored real-data item-use and effect tests |

## Spell catalog: exact and approximate parts

### Exact catalog shape and keys

- `SpellSchool::ALL` has 13 schools in alphabetical order: `Arrows`,
  `Breaths`, `Cloaks`, `Corpses`, `Dreams`, `Fears`, `Glyphs`, `Knives`,
  `Manipulations`, `Medicines`, `Stones`, `Storms`, and `Trinkets`.
- Retail `actions.dat` contains 63 named spells. Eleven schools carry 5
  records each. `Cloaks` and `Corpses` carry 4 each.
- Nine `Poos` records in the same ID range are excluded. They have cost `0`,
  label `ad0000`, no capture token, and no spell name.
- `ActionRecord::is_named_spell()` requires no object binding, a recognized
  school, a capture token, a nonzero resource cost, and an `actNNN` or
  `e_actNNN` label.
- School data uses exact verified names and keys:
  - book object ID: `<school>_book` in lowercase
  - rune object ID: `<school>_rune`
  - title key: `e_txsp01` through `e_txsp13`
  - attunement flag: `f_ATTUNED_<SCHOOL>`, except `Fears`, which uses
    `f_ATTUNED_SHADOWS`
- Spell keys are exact:
  - `actNNN` maps to `e_actNNN`. Existing `e_*` labels are preserved.
  - Description token `adNNNN` maps to `e_adNNNN`. `#` and empty keys return
    `None`.
  - Cost is token 5 (`param_5`) clamped to `u16`.
  - Requirement is token 19 (`param_19`). `9999` or a negative value means
    disabled. The check compares against Magic (stat 9) for nonzero-cost
    spells and Combat (stat 8) for zero-cost records.
  - Execution mode is token 18 (`param_18` low byte).
  - Capture token is 16.
  - School is token 20 (`spell_label`), case-insensitive.

### Approximate parts

- Element assignments are exact for the 11 manual spells where the manual
  lists an element:
  `e_act044` Fire, `e_act078` Earth, `e_act027` Spirit, `e_act051` Air,
  `e_act077` Water, `e_act121` Spirit, `e_act119` Spirit, `e_act042` Spirit.
  `e_act093` Poison Blade, `e_act046` Firefly, and `e_act054` Fools Gold have
  no manual element and return `None`.
- A few other elements are approximate inferences from retail names or
  descriptions. Multi-element and balance-dependent spells remain `None`.
- `SpellEffect` has nine clean-room variants: `Damage`, `Heal`, `Status`,
  `Cure`, `Light`, `Detect`, `Teleport`, `Banish`, and `Utility`.
- Every numeric amount, radius, duration, strength, and status name in the
  named spell effect table and in `item_spell_effect` is a deterministic
  clean-room approximation. The retail damage, healing, and status formulas
  are not decoded. Do not treat these values as retail coefficients.
- `item_spell_effect(label)` maps all 12 distinct scroll/wand `spec.spell`
  labels case-insensitively. `lgtning` aliases `lightning`. Unknown labels
  return `SpellEffect::Utility(label)`.
- Scroll and wand casts emit `SpellCast` with source `scroll` or `wand`.
  Scrolls consume one stack unit. Wands consume one charge and remain in the
  inventory. Empty wands report `applied = false` and emit no effects. Scroll
  and wand casts do not change Seculorum.

## Learned spells, attunement, and persistence

`SpellbookState` stores:

- `attuned_schools: BTreeSet<SpellSchool>`
- `learned_spells: BTreeSet<i32>`
- `seculorum: Seculorum`

The state is keyed per character in `s_live.json` under `LiveState.magic`.
Empty state is omitted from serialization. Older sidecars without `magic`
load with default empty state. `LiveState::validate` checks:

- at most 13 attuned schools
- at most 10,000 learned spells and no negative action IDs
- each Seculorum element within `±MAX_SECULORUM_BIAS` (`±10000`)
- Seculorum zero-sum balance

`GameSession` load validation also requires magic state character names to
exist in `s_main.sav`. Invalid persisted magic state returns a corrupt sidecar
error before mutation.

Runtime rules:

- `attune_school(character, school)` requires the character entity to exist.
  It adds the school and all named spells of that school to learned spells.
- `learn_spell(character, action_id)` requires a named spell, an existing
  character, attunement to the school, and the record requirement. The exact
  teacher and dialogue flow is not decoded, so this call approximates the
  teacher requirement with attunement plus the requirement stat.
- `sync_attuned_schools_from_flags("P")` inspects `f_ATTUNED_*` player flags
  and adds the corresponding schools and named spells to the player. The
  flags are global player flags, so calls for non-player characters do
  nothing. Loading a legacy save calls this only for `P` and never teaches
  NPCs or allies.
- A cached presence bitmask avoids a school walk on every tick. `set_spellbook`
  and `load_map`/load paths clear the cache as needed.
- `set_spellbook` normalizes Seculorum input with `Seculorum::normalized`
  (clamp each element to bounds, then balance the residual through Earth,
  Air, Water, Spirit, and Fire). It updates live resistance for the Seculorum
  delta, removes empty entries, and clears the flag-sync cache.
- `sense_seculorum` returns `Some(Seculorum)` only when the character has
  attunement, a learned spell, or the `f_SECULORUM` lore flag. This is an
  approximation, not the exact Hex-training gate.
- Mana remains `Character.secondary[0]` in the native `s_main.sav` records.
  The Magic stat and elemental resistance floats also persist in existing
  native save fields. The sidecar adds the learned/attuned/Seculorum state.

## Spell panel request and entries

The script `SpellPanel [school] [args...]` command stores a typed
`SpellPanelState { school, fields, active: true, request_count }`. It accepts
0 to 4 arguments. `take_spell_panel_request()` clones the request and sets
`active = false`, preserving `request_count`. A second take returns `None`.

`poll_spell_panel_request_into_stack(session, in_game, screens)` consumes the
request in the window. It opens `Screen::Spell` only when the session is in
game and no screen is open. Otherwise it discards the request, matching the
shop panel lifecycle.

`spell_panel_entries(character, school)` returns sorted rows with
`action_id`, `name_key`, `description_key`, `element`, `mana_cost`,
`magic_requirement`, `learned`, `enabled`, and `target`. A row is learned
when the school is attuned or the spell id is in learned spells. A row is
enabled when learned and `ActionRecord::usable_with` passes against Combat,
Magic, and current mana.

## Casting and validation

`GameSession::cast_spell(character, action_id, target)` validates everything
before mana, events, HP, or Seculorum change:

1. Named spell record exists.
2. Caster character exists and is alive.
3. Spell is learned or its school is attuned.
4. Requirement stat passes, including the disabled sentinel check.
5. Current mana covers the exact record cost.
6. `ActionRecord::usable_with` passes.
7. Target planning succeeds for the effect type.

Failure returns `SpellCastError`:
`UnknownSpell`, `NotLearned`, `NoCharacter`, `InsufficientMana { cost, available }`,
`RequirementNotMet { required, actual }`, `TargetRequired`,
`TargetNotFound(name)`, `TargetDead(name)`, or `InvalidTarget(name)`.

On success:

- Mana decreases by the exact record cost with saturating clamp.
- The learned spell id stays in the learned set.
- A `SpellCast` item-effect event is recorded and queued with source
  `"spell"`.
- `SpellCastOutcome` returns action id, raw spell label, `name_key`, school,
  mana cost, mana before/after, target, and deterministic effect text.
- The world effect resolves as described below.
- A named cast whose effect has a known element adjusts Seculorum for that
  element by `+1` and shifts matching resistance.

The spell UI `perform_spell_action` casts the selected panel entry with an
empty target. On success it sets the status line to `Cast <name> ...` with
mana before/after and effect text. On error it sets `Spell failed: <error>`
and clears the localized-name fields. Insufficient mana reports cost and
available mana through the error text.

## World effects

Target selection:

- Damage and Banish use the explicit target when supplied. Otherwise they
  use the current combat target when living, non-owner, and eligible.
  Otherwise they choose the nearest living non-owner by squared fixed-point
  position distance, with `CharacterId` as the deterministic tie-break.
- Heal, Status, and Cure default to self when no target is supplied. An
  explicit target may be self and must be living.
- Teleport, Light, Detect, and Utility accept an optional explicit target.
- A player caster never targets `P` itself. A non-player caster can select or
  auto-target `P`.

Effect resolution:

| Effect | Behavior |
|---|---|
| `Damage` | Primary target, then optional area targets. Uses `CombatState::apply_elemental_damage` when the effect has an element and `apply_normal_damage` otherwise. Drains combat events, runs death handling, and mirrors AI state. |
| Area radius | A positive clean-room radius converts to raw 24.8 fixed-point units at `SPELL_AREA_RADIUS_WORLD_UNITS = 256.0` per radius unit. Hits living characters within that distance of the primary target in ascending `CharacterId` order. Excludes the caster and the primary duplicate. `undead_only` filters primary and area targets. |
| `Heal` | Adds the amount and clamps to `0..=max_hp`. Reports healed HP and final HP. |
| `Status` | Applies through `ItemEffectRuntime::apply_status` with clamped duration in milliseconds and queues an item-effect event. Non-finite strength becomes `0.0`; non-positive duration uses the default timed duration. |
| `Cure` | Reuses the `ptn_curing` item-use callback (action spec `16`) with timed status slot allocation suppressed and `cures_affliction = true`. |
| `Teleport` | With a target: moves the caster to the living target's tile only when an active map exists and `walkable_for_actor_at` accepts the tile. Uses the target tile height. Missing map or blocked tile records a marker and reports no movement. Targetless Teleport (`mscroll_passage`) does not move the caster and records a `no_destination` marker. |
| `Banish` | Resolves a target and applies `undead_only` eligibility. Destroys the eligible target through normal damage equal to remaining HP, using the shared combat/death pipeline. Ineligible or missing targets fail before mutation. |
| `Light`, `Detect`, `Utility` | Record deterministic effect markers in `presentation.effects` and return descriptive outcome text. `Light` and `Detect` have no decoded world visual. Utility text such as `speak_with_dead` and `fools_gold` is recorded only. |

`is_undead_character` is a conservative token rule over `script_id`,
`profile`, and `actor_model.profile_name`. Tokens are `undead`, `skeleton`,
`skel`, `zombie`, `vampire`, `wraith`, `lich`, `ghost`, `ghoul`, `mummy`,
`revenant`, and `spectre`. This matches retail names such as `Rundead_Skel1`,
`undead_zombie_bow`, `VampireMale`, and `ElsbethGhost`, but it is not an
extracted engine flag.

Effect markers are bounded in `presentation.effects` (512 entries). Scroll
and wand world effects run after the item-use `SpellCast` event. If planning
or resolution fails, the item consumption and `SpellCast` event remain and a
`spell_no_effect` marker records the error. Scroll and wand effect calls use
`adjust_seculorum = false`.

## Seculorum and resistance

`Seculorum` has five `i16` fields: `fire`, `earth`, `air`, `water`, and
`spirit`. Balanced state is all zeros. `is_balanced()` requires a zero sum.

`Seculorum::adjust(element, delta)`:

- Clamps the adjusted element to `±MAX_SECULORUM_BIAS` (`±10000`).
- Preserves the clamped requested shift on that element.
- Distributes the negated change evenly across the other four elements in
  `SpellElement::ALL` order, with deterministic remainder distribution.
- Absorbs any clamping residual through the other elements.

Each named spellbook cast with a known element applies
`SPELL_SECULORUM_SHIFT = 1`. Scroll and wand casts do not apply it.

Resistance mapping is a documented approximation:

- `profile_floats[20..25]` order is Fire, Spirit, Air, Earth, Water.
- Each Seculorum bias point shifts the matching float by
  `RESISTANCE_PER_SECULORUM = 0.01`.
- The shifted value clamps to `[-1.0, 1.0]`.
- The shift uses the Seculorum delta from old to new state on cast and on
  `set_spellbook`.

This rule is deterministic and testable, not an extracted retail formula.

## Status consumers

Active statuses and afflictions are exposed through the session and HUD:

- `active_statuses(character)`, `status_strength(character, name)`, and
  `active_afflictions(character)` read the live item-effect runtime.
- HUD state fills `statuses` from the player's active statuses and
  `afflictions` from the player's active afflictions.
- The HUD draws a compact `Status: <names>` line at
  `HUD_STATUS_LINE_RECT = Rect::new(8.0, 6.0, 320.0, 14.0)` through the
  existing interface text helper when either list is non-empty. Status names
  come first, then afflictions.
- Status expiration continues through the existing timed-effect tick.

Gameplay consumers use documented approximation constants in
`src/session/magic.rs`:

- `STATUS_ATTACK_BONUS`: `strength +2`, `herb_str +1`, `rage +4`,
  `slow -2`.
- `STATUS_DEFENSE_BONUS`: `shield +4`, `minor_shield +2`,
  `elemental_shield +2`, `stone_skin +3`, `weaken -2`.

`src/session/ai_combat.rs` adds the active status defense bonus to each
defense profile group and adds the active status attack bonus to player and AI
attack damage. Movement handling uses `status_move_multiplier` and
`movement_tick_delayed`:

- `haste` (multiplier `1.5`) attempts one extra step in the same direction
  when the first step succeeds and the next tile is walkable.
- `slow` (multiplier `0.5`) skips player movement on odd session ticks.
- Click-to-move treats a slow-delayed tick as `ClickMoveStep::Delayed`, so
  `advance_click_destination` keeps the destination and run flag. A blocked
  step clears both.
- With no haste or slow status, movement keeps the original single-step
  behavior.

## Timed damage and bombs

`tick_item_effects` in `src/session/ai_combat.rs` handles timed damage slots
(poison, sickness, and damage slots) and bomb detonations:

- Timed damage calls `apply_session_normal_damage` instead of writing HP
  directly.
- Bomb area damage also calls `apply_session_normal_damage`.
- These calls route through `CombatState::apply_normal_damage`, emit
  `CombatEvent::DamageApplied`, drain combat events, run death handling
  (death animation, player zero-HP death pending, HUD defeat, GameOver path),
  and mirror AI alive state.
- Poison bomb affliction is applied only when the target is still alive after
  detonation.
- Heal and mana timed actions keep their existing direct behavior.
- Deterministic RNG order is preserved.

## Magic book sidebar

- A backpack item is a magic book only when its definition id exactly equals
  a `SpellSchool::book_object_id` (`<school>_book`). The old broad `book` or
  `tome` substring match is removed.
- The sidebar category is `SidebarCategory::MagicBooks`.
- A real book lists `spells_for_school(school)` rows built from
  `spell_panel_entries`. Each row carries the localized name key
  (`e_actNNN`), school spell action id, markers, and enabled state.
- HUD action labels resolve through the optional HUD localizer, which loads
  `e_objact.uni`.
- Activating a spell row casts through `cast_spell("P", action_id, None)`.
- A legacy synthetic fixture with action records bound directly to the book
  object id keeps the record-driven fallback path.

## Vanilla spell screen

`TileBackground::Spell` lazily composes six 8-bit palette `spel*.bin` pages
through `RPG.PAL`:

| Material | File |
|---:|---|
| `0x66` | `speltlu.bin` |
| `0x67` | `speltmu.bin` |
| `0x68` | `speltru.bin` |
| `0x69` | `spelblu.bin` |
| `0x6A` | `spelbmu.bin` |
| `0x6B` | `spelbru.bin` |

The optional `SPELLEX.BIN` 256 x 256 sheet loads lazily through the same
palette. It is drawn in the top-right detail area at
`SPELL_EXAMINE_RECT = Rect::new(452.0, 72.0, 64.0, 64.0)`. The drawn cell is
the top-left 64 x 64 cell (`UV 0..0.25`), an approximate mapping. Both
textures cache hits and misses and release with `TextUiAssets::release`.

Geometry in `src/text/spell_screen.rs` (640 x 480 canvas):

| Zone | Constant | Geometry |
|---|---|---|
| Clean content field | `SPELL_CONTENT_RECT` | `Rect::new(105.0, 57.0, 429.0, 320.0)` |
| Title | `SPELL_TITLE_RECT` | `Rect::new(112.0, 8.0, 336.0, 26.0)` |
| Subtitle | `SPELL_SUBTITLE_RECT` | `Rect::new(112.0, 30.0, 400.0, 16.0)` |
| Back label | `SPELL_BACK_RECT` | `Rect::new(536.0, 12.0, 64.0, 24.0)`; click closes |
| List column | `SPELL_LIST_RECT` | `Rect::new(114.0, 68.0, 144.0, 300.0)` |
| Visible rows | `spell_row_rect(index)` | `x = 114`, `y = 68 + index * 48`, `144 x 42`; 5 visible rows |
| Detail pane | `SPELL_DETAIL_RECT` | `Rect::new(268.0, 68.0, 256.0, 302.0)` |
| Examine sprite | `SPELL_EXAMINE_RECT` | `Rect::new(452.0, 72.0, 64.0, 64.0)` |
| Selected name | `SPELL_DETAIL_NAME_RECT` | `Rect::new(276.0, 74.0, 166.0, 24.0)` |
| Element line | `SPELL_ELEMENT_RECT` | `Rect::new(276.0, 102.0, 166.0, 18.0)` |
| Target line | `SPELL_TARGET_RECT` | `Rect::new(276.0, 120.0, 166.0, 18.0)` |
| Description label | `SPELL_DESCRIPTION_LABEL_RECT` | `Rect::new(276.0, 144.0, 240.0, 16.0)` |
| Description body | `SPELL_DESCRIPTION_RECT` | `Rect::new(276.0, 162.0, 240.0, 120.0)` |
| Cost line | `SPELL_COST_RECT` | `Rect::new(276.0, 286.0, 240.0, 18.0)` |
| Cast status | `SPELL_STATUS_RECT` | `Rect::new(276.0, 310.0, 240.0, 32.0)` |
| Footer | `SPELL_FOOTER_RECT` | `Rect::new(112.0, 388.0, 416.0, 16.0)` |

Localization keys and literal fallbacks:

- Book title: `e_txspNN`, fallback school label.
- Spell name: `e_actNNN`, fallback raw label.
- Description: `e_adNNNN`.
- Element label: `e_pan191` (fallback `Element`), value from
  `e_pan095`..`e_pan099` (Fire, Spirit, Air, Earth, Water).
- Target label: `e_pan192` (fallback `Target`).
- Description label: `e_pan193` (fallback `Description`).
- Back: `e_pan167` (fallback `Back`).
- Status line: `resolved_spell_status_line` replaces the raw cast label in
  the status line with the localized name when the localizer has the
  `SpellCastOutcome.name_key`. Otherwise it keeps the raw fallback.

Controls and flow:

- `Up`/`Down` cycle selection and scroll a 5-row visible window.
- `Enter`/`NumpadEnter` or `Yes` casts the selected spell when rows exist.
- Digits `1` to `5` select a visible row.
- The header Back label or `Back`/`Esc` closes the screen.
- Pointer hover and click select a row. A row click requests a cast.
- `SpellState` clamps selection, hover, and scroll on sync. View rows and
  enabled flags recompute from the session on every view call, so mana changes
  reflect immediately.
- An unknown non-empty school shows `Unknown spell school '<label>'`. An
  empty school label falls back to the first attuned school, or shows
  `No spell school selected` when none exists.
- `perform_spell_action` updates the status line but does not close the
  screen.
- When `spel` tiles are absent, `draw_spell_screen` draws the clean dark/gold
  fallback panel and the same view data.

## Tests

Synthetic:

- `tests/cases/core_data/spell_catalog.rs` (5 tests): school and element
  helpers, named spell detection and keys, manual/approximate element
  mapping, deterministic effect table, and all 12 scroll/wand labels.
- `tests/cases/core_session/session_magic.rs` (8 tests):
  - `spell_cast_damage_heal_status_drains_mana_and_emits_events`
  - `spell_failures_leave_mana_hp_and_events_unchanged`
  - `attune_sync_learn_panel_and_spell_panel_request_one_shot`
  - `statuses_are_consumed_by_movement_hud_combat_and_expire`
  - `scroll_wand_world_effects_and_poison_bomb_lethal_pipeline`
  - `set_spellbook_normalizes_and_sense_uses_lore_flag`
  - `area_damage_undead_filter_banish_and_teleport_world_effects`
  - `non_player_caster_can_target_player_explicitly_and_automatically`
- `tests/cases/core_session/save_live_state.rs` (2 magic-related tests):
  sidecar round trip with legacy compatibility and invalid unbalanced
  Seculorum rejection, and player-only `f_ATTUNED_*` sync.
- `tests/cases/core_session/session_item_effects.rs` (3 tests): timed
  effects, afflictions and cures, bombs/spells/wands/messages/hooks, updated
  for the combat pipeline.
- `tests/cases/core_session/action_combos.rs`:
  `magic_book_sidebar_uses_school_spells_and_casts_through_cast_spell`.
- `tests/cases/ui_text_cli/spell_ui.rs` (7 tests): fallback view and render,
  navigation/confirm/pointer/back, one-shot request and UI cast,
  status localization and fallback, five-row scrolling, slow-status click
  destination preservation, and panel request polling lifecycle.

Ignored real-data:

- `tests/cases/real_data/magic_real_data.rs` (5 tests):
  - catalog 63 named spells and school counts, 9 `Poos` exclusions,
    localized `e_actNNN` and `e_adNNNN` keys
  - real `SpellPanel` and Fire Bolt/Minor Heal cast flow with errors and
    ownership checks
  - scroll/wand world effects, statuses, consumption, and no Seculorum shift
  - lethal bomb and poison combat events, death, and defeat path
  - Seculorum balance, resistance shift, and sense gating
- `tests/cases/real_data/spell_ui_real_data.rs`: real `spel` tiles and
  `SPELLEX.BIN`, one-shot request, UI cast path, session-derived HUD values,
  and localized status.
- `tests/cases/real_data/tile_backgrounds_real_data.rs`: journal and spell
  tile composition, `SPELLEX.BIN`, caching, and texture release.
- `tests/cases/real_data/inventory_effects_real_data.rs` (2 tests): real
  item use and real food/potion/scroll/wand scenario.

## Known gaps and approximations

- All spell, scroll, and wand numeric amounts, durations, radii, status
  bonuses, and Seculorum shift and resistance values are clean-room
  approximations, not extracted retail formulas.
- Area damage resolves one primary center and a radius in raw units. There
  is no projectile travel, collision shape, or multi-center area model.
- Undead detection uses the token heuristic. It is not an engine flag.
- Targetless Teleport and passage spells do not move the caster. Teleport
  only moves to a living target's walkable tile on the active map.
- Light, Detect, and Utility effects record markers and text only. They have
  no decoded world visual or gameplay effect.
- Banish uses the normal death pipeline with damage equal to remaining HP.
- Teacher and learning requirements are approximated by attunement plus the
  requirement stat. The exact teacher flow is open.
- Seculorum sensing uses attunement, a learned spell, or `f_SECULORUM`
  instead of the exact Hex-training gate.
- `SPELLEX.BIN` cell selection is approximate. Spell icon mapping and
  highlight pixel parity are open.
- The spell screen lists the requested school only. Exact original school
  book tabs and navigation are simplified.
- Spellbook casts from the sidebar and spell screen draw no separate
  projectile or impact visuals.
- Non-player automatic target selection uses the deterministic nearest
  living non-owner rule.
- The `journal-open`-style original capture campaign has not verified a
  `spell-open` frame checkpoint. Spell screen pixel parity remains open.
- Timed damage uses flat normal damage through the shared pipeline. Exact
  original poison, sickness, and bomb formulas remain open.
