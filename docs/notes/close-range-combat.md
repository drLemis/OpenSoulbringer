# Close-range combat loop fixes (P8.9.7 / issue #124)

Status: implemented in `src/combat/actions.rs`, `src/combat/spatial.rs`,
`src/combat/mod.rs`, `src/session/ai_combat.rs`, `src/session/mod.rs`, and
`src/app/window.rs`. New coverage lives in
`tests/cases/core_data/combat_loop.rs` and
`tests/cases/real_data/combat_loop_real_data.rs`. No original game file was
modified and the original game was not launched.

## 1. Findings on main `4b93ace`

Synthetic and real Eriv probes found separate causes for the playtest report:

1. **False "too far" at adjacent contact.** Movement rejects a whole blocked
   step. With the #112 fixed steps (`48` walking, `72` running) and the #69/#116
   character collision radius (`16` each, `32` combined), the player can stop
   `80` units from a target when walking or up to `104` units when running,
   while the melee check rejected everything beyond `70` center units. The
   player could not close the remaining gap and attack reported out of range.
2. **Default attacks skipped decoded action profiles.** `player_attack_current`
   used the legacy wrapper path whenever no sidebar action was selected, even
   when `actions.dat` was loaded and the character had an equipped weapon or
   cinfo offensive ability. The legacy path also ignored weapon animation data.
3. **Fresh Eriv characters had no equipped weapon.** The player profile `P` has
   no offensive cinfo ability and the session starts with an empty inventory,
   so weapon/ability default resolution failed even with `actions.dat` loaded.
   The legacy path still allowed a 70-unit attack but had no decoded action
   phase/animation.
4. **Enemies ignored the player on sight.** `WanderButAttackOnSight` checked
   `actor.target`, but the session never gave sighted actors the player target;
   only the presentation filter/sight set was updated. `SwitchOnSightOfPlayer`
   attack triggers were recorded but their attack subcommand was not applied.
5. **Damaged enemies became idle.** `AI+0xa4` (`notify_damaged`) clears all AI
   controllers by design, and `notify_provoked` only set `target`/`provoked`.
   A brigand damaged by the player therefore ended combat and stood idle until
   something else installed a controller.
6. **Active-window hit events were delayed one tick.** A pending action hit is
   resolved after draining `ActionAttackActive`; the resulting `DamageApplied`
   and `DeathAnimation` events were left in `CombatState` until the next tick.

## 2. Fixes

- **Melee contact reach.** `melee_contact_reach(reach)` adds
  `MELEE_CONTACT_REACH_MARGIN = 2 * CHARACTER_COLLISION_RADIUS + 8 = 40`
  world units to the melee swing reach. A `70`-unit swing therefore accepts
  targets up to `110` center units away, covering the collision-blocked
  `80`/`104` fixed-step residues while staying far below the `1200` wrapper
  approach distance. Player selection, target HUD range state, action-profile
  validation, and legacy/AI melee checks use the same helper; ranged profiles
  keep their decoded range. Truly distant targets still return
  `TargetOutOfRange`.
- **Default action resolution.** `perform_player_attack` now resolves a
  decoded action profile for the player when no action is selected: first an
  offensive cinfo ability, then the equipped weapon's `actions.dat` record.
  Explicit selected action IDs still resolve strictly and missing IDs still
  return `MissingActionData`/`Failed`.
- **Unarmed fallback profile.** When an `actions.dat` table exists but the
  character has neither a usable ability nor an equipped weapon action (for
  example unarmed `P` at the Eriv start), the session uses
  `AttackActionProfile::unarmed_fallback()`: action ID `-1`, clip
  `unarmed_attack`, `200 ms` windup, `100 ms` active, `100 ms` recovery,
  `2500 ms` cooldown, and the shared `70`-unit melee arc. Synthetic sessions
  without `actions.dat` keep the legacy immediate wrapper path used by
  existing deterministic fixtures.
- **Visible phases and animation.** Action attacks emit
  `ActionAttackStarted`/`ActionAttackActive`; the animation runtime runs the
  decoded weapon clip (`weapon_action_<frame>`) or unarmed clip across
  windup/active/recovery frames, and damage is applied only in the active
  window after spatial revalidation.
- **Enemy aggro on sight.** `tick_ai_phase` gives an `attack_on_sight` wander
  actor the player target when the player is alive within `sight_range`; the
  AI controller then performs its normal LOS check and transitions to
  `AttackDemo2`. Sight-trigger `SwitchOnSightOfPlayer` attack subcommands now
  install the matching attack controller targeting the player. Hover/click
  hostility also treats attack-on-sight, provoked, damaged, and attacking
  actors as attackable.
- **No idle-in-combat enemies.** Before damage, hostile actors (bad alignment,
  attack/engage controller, attack-on-sight wander, or previously tagged) are
  tagged `combat_retaliate`. After a non-lethal hit, the session installs a
  looping `AttackDemo2` controller with decoded/fallback timing when
  `AI+0xa4` leaves the actor idle; `tick_ai_phase` also recovers any tagged
  provoked actor that is idle and targeting the player. The player is never
  given an AI controller.
- **Synchronous feedback drain.** `drain_combat_events_into_session` drains in
  bounded passes so damage/death/HUD events produced by a pending action hit
  reach the session and animation runtime in the same tick.

## 3. Tests

Synthetic (`tests/cases/core_data/combat_loop.rs`, 4 tests):

- collision-blocked adjacent approach (`80` units) attacks and shows
  windup/active/recovery frames, damages the target, and triggers retaliation;
- far target (`218` units) still reports `TargetOutOfRange`;
- equipped knife default attack uses action `512` (`weapon_action_15`), applies
  active-window damage, kills the target, and clears target/AI state;
- `WanderButAttackOnSight` enemy engages and damages the player without being
  hit first.

Real data (`tests/cases/real_data/combat_loop_real_data.rs`, 3 ignored tests;
run with `SOULBRINGER_GAME_DIR` and `--features real-data -- --ignored`):

- Eriv `ER_BRIG_2` encounter at `80` units: unarmed action phases/animation,
  active-window damage, brigand retaliation, repeated attacks, and death;
- Eriv `ER_BRIG_2` attack-on-sight aggro without prior damage;
- real equipped knife resolves its decoded weapon action profile and clip.

## 4. Remaining gaps

- The `actions.dat` per-action windup/active/recovery split remains the
  documented interim frame schedule; model action-set keyframes
  (`0x0218375c`) are still undecoded.
- Player movement still rejects whole blocked steps (no contact sliding), so
  the attack contact allowance compensates for the fixed-step residue.
- Cinematic/scripted actors without an attack-on-sight or sight-trigger
  wrapper remain script-controlled; maps relying on unimplemented wrappers
  still need their own script coverage.
- Auto-approach on a distant attack click is not added; the player closes
  distance with movement before attacking.
