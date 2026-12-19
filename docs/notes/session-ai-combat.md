# Session AI and combat integration (Phase 5)

Status: implemented in `src/session/**`, `tests/session_ai_combat.rs`, and one
derive-only change in `src/combat/state.rs` (`CombatEvent: Eq`). `GameSession`
now owns one `AiEngine`, one `CombatState`, and the deterministic bridge
between them. No original game file was modified and the original game was not
launched.

References:

- `docs/notes/session-implementation.md` — base `GameSession` ownership, host
  dispatch, tick loop, save mapping.
- `docs/notes/ai-implementation.md` — AI engine, controllers, navigation,
  script handler, snapshots.
- `docs/notes/combat-implementation.md` — damage formulas, `CombatWorld`,
  `CombatState`, events, rewards.
- `ghidra/notes/ai-combat.md`, `ghidra/notes/entities.md`,
  `ghidra/notes/world-load.md`.

## 1. Ownership and files

| File | Change |
|---|---|
| `src/session/ai_combat.rs` | New module: `AiMapSource for WorldMap`, named-position `ScriptWorld`, `SessionCombatWorld`, entity/actor sync, AI/combat command dispatch, tick phases, event/reward collection, snapshot bridge helpers |
| `src/session/mod.rs` | Added `ai`, `combat`, `combat_rng`, actor link map, attack/combat event logs, pending rewards; accessors; reordered `tick()`; map/load reset hooks |
| `src/session/host.rs` | AI/combat command dispatch before session/dialogue/entity handlers; combat/AI predicate routing; entity result AI sync; removed the old 2-argument `AwardEP` placeholder |
| `src/session/snapshot.rs` | Added `ai: AiSnapshot`, `combat: CombatSnapshot`, `ai_combat: AiCombatBridgeSnapshot` to `GameSnapshot`; transient normalization in `persistent_snapshot()` |
| `src/session/events.rs` | Added `SessionEvent::Combat(CombatEvent)` and `SessionEvent::Warning(String)` |
| `src/session/error.rs` | Added `SessionError::Ai(String)` and `SessionError::Combat(String)` |
| `src/session/persistence.rs` | Reset AI/combat on load, spawn AI actors from loaded characters, expose opaque `s_ai.sav` body through `save_passthrough` |
| `src/combat/state.rs` | Derived `Eq` on `CombatEvent` so `SessionEvent` remains `Eq` |
| `tests/session_ai_combat.rs` | 8 synthetic tests + 2 ignored original-data tests |

`GameSession` additions:

```text
ai: AiEngine                         (seed = config.seed; nav rebuilt per map)
combat: CombatState                  (one per session/level)
combat_rng: MsVcRand                 (seed = config.seed as u32)
ai_actor_for_character: BTreeMap<CharacterId, ActorId>
ai_attack_log: Vec<ai::AttackRequest>          (bounded 64, snapshot)
pending_rewards: Vec<combat::RewardHook>       (drained on demand)
combat_event_log: Vec<combat::CombatEvent>     (bounded 128, snapshot)
```

Public accessors: `ai()`, `ai_mut()`, `combat()`, `combat_mut()`,
`combat_rng_state()`, `pending_rewards()`, `take_pending_rewards()`,
`recent_combat_events()`.

## 2. Map source and actor bridge

### `AiMapSource for WorldMap`

`src/session/ai_combat.rs` implements `ai::AiMapSource` directly for
`WorldMap`:

- `width`/`height` → `WorldMap::width`/`height`.
- `surface_at(x, y)` → `WorldMap::surface_at(x, y)` mapped to
  `AiSurface::new(category, param_a, param_b)`. `WorldMap::surface_at` already
  folds `invis.dat`, `hcoll.dat`, and `.spt` plane data.
- `passable_at(x, y)` → `WorldMap::walkable(x, y)` (`hcoll == 0`).

`AiEngine::from_map_source` builds the fallback `NavGrid` on every map load and
on save load. The AI map seed is `config.seed`.

### Entity ↔ AI actor mapping

`CharacterRef(character_id.0)` identifies the entity character. The session
maps `CharacterId -> ActorId` in `ai_actor_for_character`. `sync_ai_from_entities`
runs on map load, save load, before each AI/combat script command, before each
tick's AI phase, and before predicate evaluation:

- Adds a missing actor for every live `Character` (player and NPC). Spawn fields
  come from `CharacterSpawn` / `Character`: `script_name = script_id`, position,
  facing, walk mode, alive (`!is_dead()`), frozen, can_be_hit, locked, flags,
  and `damaged = unknown_a8 & 1`.
- Removes actors whose character no longer exists (despawn mirror), clearing AI
  targets pointing at them via `AiEngine::remove_actor`.
- Copies entity position/facing/ai flags/walk mode/alive/damaged/target mapping
  into existing actors.
- Actor kind defaults to `ActorKind::NORMAL` (`0`); tests can set another kind
  through `ai_mut()` (kind is not overwritten by sync).

`mirror_ai_to_entities` runs after each tick's AI/attack phase, after AI/combat
script commands, and after combat ticks. It copies actor position (rounded to
`u16` fixed units, preserving Z), facing, frozen, can_be_hit, locked, walk
mode (preserving entity `Default` when the actor is at its AI-default `Walk`),
damaged bit, target character mapping, behavior label
(`Idle/Engage/Wander/Follow/Scripted`), and active move/engage-point target
back to the character. Combat statistics (HP, max HP, damage bit, gold) remain
entity-owned.

### Entity command hooks

`handle_entity_action` calls `sync_ai_after_entity_result` after each successful
command:

- `PlaceC` (new or moved), `Healed`, flag changes (`FreezeC`, `CanBeHit`,
  `Lock`, ...), and `SetWalkType` call `sync_ai_from_entities`, so placement,
  teleport, and flags reach the AI actor immediately.
- `SetHP` to zero calls `AiEngine::notify_death(actor, 0)` after syncing.
- `StopC` clears AI controllers, target, and velocity.
- `RemoveC` / `KillC` remove the linked AI actor.
- `FreezeC` / `UnFreezeC` (routed through dialogue) also sync the character's AI
  flags immediately.

## 3. Script routing

`dispatch_action_strings` tries `dispatch_ai_combat_action` before the existing
session match. Commands already owned by the dialogue, entity, or inventory
layers are excluded from upfront AI routing to avoid double execution; their
side effects are mirrored after those handlers run.

### Action commands

| Command group | Route | Notes |
|---|---|---|
| `Engage`, `EngageAndFace`, `EngagePoint`, `Wander`, `WanderNotFar`, `WanderInRectangle`, `WanderButAttackOnSight`, `WanderButAttackIfProvoked`, `RestrictedWanderButAttackOnSight`, `RestrictedWanderButAttackIfProvoked`, `BrigandControl6`, `Follow`, `MoveC`, `MoveCDir`, `Face`, `LookAt*` | AI engine | Named positions resolve `spos.dat` then `tele.dat` and use the named point center. |
| `AttackDemo`, `AttackDemo2`, `AttackDemoIfProvoked`, `StaticAttack`, `MeleeAttack`, `StaticMeleeAttack`, `MeleeAttackBlands`, `StaticMeleeAttackBlands` | AI engine (attack controller) | All seven combat attack command names are intercepted by the AI route, so script attacks always install an AI attack controller and reach combat through the attack-request bridge. |
| `AwardEP`, `ChangeXP`, `ClearDamaged`, `NormalDamage`/`NormalDamageNA`, `FireDamage`/`EarthDamage`/`WaterDamage`/`AirDamage`/`SpiritDamage` + `NA` variants, `SubtractHP`, `Attack*` not handled by AI (none) | `CombatState::handle_command` through `SessionCombatWorld` | `AwardEP` is now the combat 1-argument flag-key form used by the shipped scripts. |
| `FreezeC`, `UnFreezeC` | Dialogue handler | Existing dialogue handler sets `character.ai.frozen`; session then syncs the AI actor. |
| `StopC`, `SetWalkType`, `CanBeHit`, `CannotBeHit`, `Lock`, `UnLock` | Entity handler | Entity result updates `character.ai`; session syncs the actor and applies `StopC` controller clearing. |
| `AddControl` | AI engine if subcommand applies, else session control-hook fallback | Supported subcommands (`EngagePoint`, `AttackDemo2`, `MoveC`, ...) schedule an AI controller. Unsupported wrapper subcommands (`Filter`, `Capture`, `DelayControl`, ...) fall back to the existing recorded control hook so original `eriv` SETUP still records no script errors. |
| `AddFilter`, `WaitUntilDamaged`, other existing session hooks | Existing session hook handlers | Kept before/alongside AI/combat routing to preserve original script behavior. `SwitchOnSightOfPlayer <char> <AttackStyle>` now installs the matching AI attack controller targeting the player when sight fires. |
| Other known AI commands with explicit reasons (`Capture`, `SpiderAttack`, `RunAwayFrom`, `MoveC_1tel`, `SequenceRandomlySelects`, `Filter`, ...) | AI engine returns `AiError::UnsupportedCommand` → `SessionError::Ai` | Recorded as `ScriptErrorRecord` during script execution; direct calls return `SessionError::Ai`. |
| `PlayMusic` and other non-AI/non-combat unimplemented actions | Existing `SessionError::UnsupportedCommand` | Unchanged. |

AI command rejections (`CommandOutcome::Rejected(BusyGuard/ActorDead)`) return
`SessionError::Ai("... rejected: ...")`, so busy guard / dead actor rejections
are explicit errors through the host.

### Predicates

| Predicate | Route | Behavior |
|---|---|---|
| `DAMAGED-<char>` | Combat predicate via `CombatWorld` | `Character::unknown_a8` bit 0; missing char → false. |
| `ISDEAD-<char>` | Combat predicate via `CombatWorld` | `hp < 1`; missing char → true. |
| `INCOMBAT-<char>` | Combat predicate via `CombatWorld` | Combat slot busy or AI `actor.in_combat()` (provoked or Attack/Engage controller). |
| `LOCKED-<char>`, `CANBEHIT-<char>`, `ISFROZEN-<char>` | AI predicate via `AiEngine::handle_script_predicate` | Reads actor flags, kept in sync with entity `character.ai`; missing actor → false. |
| Existing entity/inventory/timer/dialogue predicates | Unchanged | Except `ISDEAD-`, which now routes through combat with identical semantics. |

## 4. Combat world adapter

`SessionCombatWorld` implements `combat::CombatWorld` over `&mut EntityStore`
and `&mut AiEngine`:

| Trait method | Mapping |
|---|---|
| `resolve_name` / `contains` | Character script ID lookup; `CombatantId = CharacterId::0`. |
| `hp` / `max_hp` / `set_hp` | `Character::hp` / `max_hp` / `Character::set_hp`; also updates actor `alive = hp > 0`. |
| `damage_flags` / `set_damaged` | `Character::unknown_a8 & 0xff`; `set_damaged` changes only bit 0 and updates actor `damaged`. |
| `is_player` | `script_id == "P"`. |
| `defense_profile` | Level `+0x24` ← `stats[6] as i16`. Mode 0 stat `+0x3c` ← `unknown_3c as i16`; modes 1..3 stats `+0x4e/+0x5e/+0x6e` ← high 16 bits of `profile_floats[3]/[7]/[11]` bit patterns; factors ← `profile_floats[0..3]`, `[4..7]`, `[8..11]`, `[12..15]`. |
| `elemental_resistance` | Fire/Spirit/Air/Earth/Water `+0x90..+0xa0` ← `profile_floats[20..25]`. |
| `actor_kind` | Linked AI actor `kind.0` (default `0`; tests can set `4` for contact `+0xc8`). |
| `ai_busy` | Linked AI actor `busy_guard` (`AI+0xb4`). |
| `clear_controller` | Clears AI controllers unless the active controller is an AI `Attack` controller (the AI attack controller stays authoritative while combat records the slot). |
| `notify_damaged` / `notify_death_animation` | `AiEngine::notify_damaged` / `notify_death`. |
| `in_combat` | Linked actor `in_combat()`. |
| `lookup_flag` | VM variables by lowercase key, truncated to `i16`. |
| `on_damaged_cleared` | Clears actor `damaged`. |
| Defaults | `damage_relation = -1`, `death_animation_style = 0`, `player_respawn_on_zero = false`, `generic_death_on_player_zero = false`; `on_award_ep`/`on_change_xp` leave reward hooks pending for the session event stream. |

## 5. Attack command flow

1. Script command (`AttackDemo`, `AttackDemo2`, `AttackDemoIfProvoked`,
   `StaticAttack`, `MeleeAttack`, `StaticMeleeAttack`, `MeleeAttackBlands`,
   `StaticMeleeAttackBlands`) is routed to `AiEngine::handle_script_command`,
   which installs/replaces the actor's `Attack` controller.
2. `GameSession::tick_ai_phase` calls `ai.tick(0.1)` (100 ms). At windup
   completion the AI attack controller emits an `ai::AttackRequest` into the
   engine queue.
3. `process_ai_attack_requests` drains `take_attack_requests()` and appends each
   request to the bounded snapshot log.
4. `forward_ai_attack_request` maps `AttackStyle` to `combat::AttackCommand`
   and calls `CombatState::issue_attack_request` with default timing (`1200 ms`
   window, `2500 ms` cooldown). Busy rejections leave the existing slot intact
   and emit `AttackRejectedBusy`.
5. If the request started and the target actor is alive, hittable, and within
   `request.range` of `request.origin`, the bridge applies one hit:
   - actor kind `4` (`COMBAT_CALLBACK`) → `apply_hit_c8` (base 50, source
     attributed);
   - actor kind `2` (`SCRIPT_FX`) → no damage;
   - other kinds → `apply_hit_198` (base 30, no attacker credit).
6. `subtract_hp` sets the target damaged bit, interrupts its combat slot,
   calls `notify_damaged` (AI `+0xa4`), clamps HP, applies death/respawn rules,
   and calls `notify_death_animation` (AI `+0xa8`) on death. After a non-lethal
   hit, the bridge calls `AiEngine::notify_provoked(target, attacker)` so the
   target is provoked and targets its attacker.
7. `tick_combat_phase` advances combat timers (`tick(100.0)` ms) and drains
   combat events into session events/reward bookkeeping. Draining repeats in
   bounded passes so `DamageApplied`/`DeathAnimation` events produced by a
   pending action hit are delivered in the same tick (#124).
8. **Enemy awareness/retaliation (#124):** `tick_ai_phase` gives
   `attack_on_sight` wander actors the living player target within
   `sight_range` (the AI controller performs the LOS check and transitions to
   `AttackDemo2`). `SwitchOnSightOfPlayer` attack subcommands install the
   matching AI attack controller. Hostile actors are tagged
   `combat_retaliate` before damage; after non-lethal damage (which clears
   controllers via `AI+0xa4`) the session installs a looping `AttackDemo2`
   controller with resolved action/fallback timing, and recovers tagged idle
   provoked actors in `tick_ai_phase`. The player is never given an AI
   controller. See `docs/notes/close-range-combat.md`.

## 6. Tick order and timing

`GameSession::tick()` order:

1. Increment `tick`; draw one session RNG `u64` into `last_random`; compute
   `TimerAtoms`.
2. Input / dialogue waits / choice state: `Dialogue::tick`, decrement pending
   `Wait` ticks, resume a pending script cursor when its wait is resolved or
   clear stale waits. User input (`choose`, `skip_*`, `post_message`) happens
   between ticks as before.
3. AI phase: `sync_ai_from_entities`; `AiEngine::tick(0.1)` (100 ms per tick);
   drain and forward AI attack requests through combat; mirror AI state back to
   entities.
4. Combat phase: `CombatState::tick(100.0)` ms; drain combat events into
   `SessionEvent::Combat`, pending rewards, and the bounded combat event log;
   mirror AI state.
5. Entity tick: `EntityStore::tick`; completed door transitions become
   `SessionEvent::DoorTransition`.
6. Script VIG polling (deterministic lowercase VIG name order) and message queue
   dispatch.
7. Collect pending events into the bounded event log.

Deterministic sources: session/VM RNG is splitmix64 seeded by `config.seed`;
AI wander RNG is its own splitmix64 seeded by `config.seed`; combat RNG is
`MsVcRand` seeded by `config.seed as u32`. The three streams are separate and
documented; each is deterministically reset on load (`combat_rng` and AI engine
are rebuilt).

## 7. Snapshots and events

`GameSnapshot` adds:

- `ai: AiSnapshot` — actor summaries (id, character ref, name, kind, position,
  facing, velocity, alive, flags, target, animation), controller stacks and
  active controller labels, clock/substep counters, RNG state, queued attack
  requests, and opaque save passthrough.
- `combat: CombatSnapshot` — attack slots (actor, command, phase, busy,
  controller_active, elapsed/window/cooldown timing, cooldown) and pending
  events.
- `ai_combat: AiCombatBridgeSnapshot` — sorted `actor_links`
  (`character_id`, `actor_id`), `combat_rng_state`, recent processed AI attack
  requests, `pending_rewards`, and recent drained `combat_events`.

`persistent_snapshot()` normalizes transient state because typed AI/combat
runtime is regenerated, not written into the original save format: AI
clock/substep/RNG/queued requests/save passthrough, combat slots and pending
events, combat RNG state, and bridge attack/reward/event logs are cleared.

Session events:

- `SessionEvent::Combat(CombatEvent)` for attack started/rejected, window/cooldown
  transitions, damage applied, death animation, player death/respawn, damaged
  cleared, and reward hooks.
- `SessionEvent::Warning(String)` for non-fatal bridge/combat tick failures.
- `pending_rewards()` retains `RewardHook` entries until `take_pending_rewards()`.

## 8. Save and load behavior

- `s_ai.sav` baseline bytes are still preserved byte-for-byte by
  `persistence.rs` (fresh saves keep `AiSave::minimal()`).
- On save load, the AI engine is rebuilt from the active world map and actors
  are spawned from the loaded characters. The loaded `s_ai.sav` body is stored
  in `AiEngine::save_passthrough` for inspection; it is not interpreted as
  typed actor/controller state yet.
- Combat state resets (empty attack slots/events/rewards), and `combat_rng` is
  reseeded from `config.seed`.
- Restored from entities/save: character IDs/names, HP/max HP, stats, profile
  floats, flags, gold/items, damaged bit (`unknown_a8 & 1`), alive state, and
  entity AI flags from live commands (not saved in P records).
- Regenerated on load (not stored by the original format): AI actor IDs (fresh
  monotonically from 1 in entity ID order), controllers, velocity/targets,
  clock/RNG/attack queues, positions/facing derived from saved character
  load/default named positions, entity `CharacterAiState` (defaults), combat
  slots/timers/events/rewards.
- Loading `data/save/save-1` and resaving untouched still produces
  byte-identical `s_main.sav`, `s_script.sav`, and `s_ai.sav`, and produces 4
  live characters and 4 synced AI actors.

## 9. Tests and results

Synthetic (`tests/session_ai_combat.rs`, 8 passed, 2 ignored):

- `ai_attack_bridge_damages_target_notifies_ai_and_rewards` — AI attack
  controller and request, combat damage, HP decrease, busy/cooldown slot,
  second-attack `AttackRejectedBusy`, `DAMAGED-`/`ISDEAD-`/`INCOMBAT-`
  predicates, script `NormalDamage`, lethal damage/death animation event, AI
  death notification (`alive=false`, hurt requested), `ClearDamaged`,
  `AwardEP`/`ChangeXP` pending rewards, and AI provoke/target.
- `engage_follow_wander_and_controller_mirroring` — Engage movement and
  behavior mirror, Follow/Wander/MoveC/LookAt controllers, StopC idle.
- `entity_ai_commands_mirror_flags_and_predicates` — `FreezeC`/`UnFreezeC`,
  `CanBeHit`/`CannotBeHit`, `Lock`/`UnLock`, `SetWalkType`, `StopC`,
  `ISFROZEN-`/`CANBEHIT-`/`LOCKED-`.
- `combat_damage_command_matrix_routes_through_host` — Normal/NA, Fire, Earth,
  Water, Air, Spirit + NA, and `SubtractHP` through the VM/host.
- `actor_kind_four_attack_uses_contact_c8_damage` — actor kind 4 uses base 50.
- `script_vm_action_commands_and_predicates_route_through_host` — VIG polling
  runs scripted damage commands and predicates.
- `attack_flow_is_deterministic_for_same_seed_and_inputs` — full snapshot
  equality for same seed/inputs.
- `ai_and_combat_errors_are_explicit` — missing combat target, missing AI
  actor, unsupported AI command direct/VIG recorded error, AI busy guard
  rejection.

Ignored original-data tests (both passed with
`SOULBRINGER_GAME_DIR=E:\SteamLibrary\steamapps\common\Soulbringer`):

- `original_eriv_ai_combat_tick_replay_is_deterministic` — loads `eriv` twice,
  ticks 25 steps, asserts equal snapshots, 4+ AI actors, empty combat state.
- `original_save_ai_combat_state_and_byte_identical_resave` — loads `save-1`,
  asserts 4 characters / 4 AI actors / non-empty `s_ai.sav` passthrough, and
  byte-identical resave.
- Existing `tests/session_real_data.rs` ignored tests also pass (2 passed):
  original `eriv`/`tpalace` load and `save-1` byte-identical resave.

Commands:

- `cargo test --test session --test session_integration --test session_ai_combat`
  → **19 passed, 0 failed, 2 ignored** (4 + 7 + 8; 2 ignored in new file).
- `cargo test session` → matched binaries passed (new tests do not contain
  `session` in their test names; full run covers them).
- `cargo test --test session_ai_combat -- --ignored` and
  `cargo test --test session_real_data -- --ignored` with game dir → **4 passed,
  0 failed**.
- Full `cargo test --no-fail-fast` was attempted; all binaries up to
  `tests/launcher_cli.rs` passed, but the concurrent launcher work's
  `plain_start_without_launcher_feature_prints_build_hint_and_exits_two` test
  hung for over 60 seconds in the shared tree, so the run was stopped there.
  Earlier `tests/config_root.rs` failures in the shared tree were resolved by
  the concurrent launcher work. Those files were not edited by this task.

`rustfmt --edition 2024` was applied to the session files and
`tests/session_ai_combat.rs` plus the existing `tests/session*.rs` files.

## 10. Remaining gaps

- `s_ai.sav` polymorphic body is still opaque; typed AI/combat state is not
  written back. Save/load rebuilds actors from entities and resets combat.
- Player and AI melee attacks now share `combat::spatial` range, arc, and
  line-of-sight checks and collision blockers (see `docs/notes/combat-targeting.md`).
  Collision shapes are fallback circles/AABBs because `.col` extents, character
  extents, and door/cart extents are not decoded. Faction/relation tables and a
  full combat-module `can_be_hit` query remain open.
- `AddControl` wrapper subcommands (`Filter`, `Capture`, `DelayControl`,
  `PushControl`, `PopControl`, ...) remain recorded session control hooks rather
  than full AI sequences; standalone unsupported AI commands still record
  explicit errors.
- Default actor kind is `NORMAL`; mapping profile/entity data to kinds `2`/`4`
  is not reverse engineered.
- Reloaded character AI flags (`frozen`, `can_be_hit`, `locked`, `walk_mode`)
  are not stored in the original P record and reset to entity defaults; run-time
  positions/facing are regenerated from map starts/named positions on load.
- `AwardEP`/`ChangeXP` remain pending reward hooks; EP/XP field mutation is not
  applied because the exact profile offsets are open.
- `WaitUntilDamaged` remains the existing session deferred-wait hook, not a
  blocking script suspension tied to AI damage.
- `s_ai.sav` opaque body is not parsed into controller stacks; AI controllers
  are not restored across save/load.
