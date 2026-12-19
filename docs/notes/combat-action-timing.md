# Per-action attack patterns, timing, and animation frames (P8.3.3 / issue #71)

Status: implemented in `src/inventory/actions.rs`, `src/dialogue/profile.rs`,
`src/combat/actions.rs`, `src/combat/state.rs`, `src/ai/controller.rs`,
`src/ai/engine.rs`, `src/session/ai_combat.rs`, `src/session/animation.rs`, and
`src/animation/mod.rs`. New coverage lives in `tests/combat_action_timing.rs`.
No original game file was modified and the original game was not launched.

## 1. Decoded `actions.dat` record mapping

The parser in `src/inventory/actions.rs` keeps the verified 26-token layout and
now exposes the decoded semantics confirmed by tracing the EXE loader and
consumers:

| Token (`+offset`) | Decoded meaning | Evidence |
|---|---|---|
| 1 (`+0x00`) | Action/ability ID | `FUN_0040d8d0`, action lookup loops |
| 2 (`+0x04`) | Object definition ID (`#` = null) | `FUN_00416044`/`004162a4`/`00416404`/`00416664` map it through the placement manager into descriptor `+6` index and `+8` group |
| 3 (`+0x24`) | `actNNN` / dictionary label | `FUN_0041a3d4` localizes it through `0x00640d64` |
| 4 (`+0x08`) | `adNNNN` sound key | loader `FUN_0040d8d0` |
| 5 (`+0x0c`) | Resource/power cost (low `u16` at descriptor `+0x0e`) | `FUN_00416664` stores it; `FUN_0041ea30` compares it with character secondary `+0x30`; `FUN_00418f18` checks it before use. Weapon actions are `0`; spell actions are `8..=600` |
| 6..13, 21..24 (`+0x10`) | Flag word; low byte stored at descriptor `+0x10` | loader; `FUN_00418f18` tests bits `1/2/4/0x20/0x800` for equipment/status requirements; `FUN_0041c07c`/`0041bd9c`/`0041c35c` helpers |
| 14 (`+0x14`) | Weapon class (`dagger`/`M1H`/`F1H`=1, `M2H`=2, `MSL`=3) | loader; `FUN_0041a2dc` stores it at descriptor `+2`; `FUN_0045ca8c` matches it |
| 15 (`+0x16`) | Action/animation frame index (descriptor `+4`) | `FUN_004162a4` stores it; `FUN_0045ca8c` matches active weapon action records on it; the frame list (`FUN_1004ecf0`) copies it to actor field `+0x44` |
| 16 (`+0x18`) | Capture/animation string (descriptor `+0x14`) | item/ability setup passes `Special_<capture>` to AI `+0x228`; descriptor stores the string |
| 17 (`+0x1c`) | Capture resource ID (low `u16` at descriptor `+0x12`) | constant per capture string in retail data (`MSP_LGT2`=234, `MSP_PER2`=715, ...) |
| 18 (`+0x1e`) | Execution/target mode (byte at descriptor `+0x0c`) | `FUN_004171d4`/`FUN_004168cc` dispatch on `1..3` (face then execute), `4..6` (direct callback), `7..9` (entity/position target) |
| 19 (`+0x20`) | Required skill (descriptor `+0x0a`); `9999` disables | `FUN_0041ea30` compares it with character stat 8 (`+0x28`) when token 5 is zero and stat 9 (`+0x2a`) when token 5 is nonzero |
| 20 (`+0x28`) | Spell school/label | `FUN_0041a484` checks the 13 retail school strings |

`ActionRecord` accessors: `kind`, `resource_cost`, `frame_index`,
`capture_resource_id`, `execution_mode`, `skill_requirement`,
`requirement_stat`, `usable_with`, `is_ranged_action`, `has_capture`.
`ActionsFile` adds `records_for_object`, `weapon_actions_for_object`, and
`weapon_action_for(object_id, weapon_class, frame_index)` matching the
`FUN_0045ca8c` selection key.

## 2. Decoded cinfo ability entries

`ProfileRegistry::parse_cinfo` now parses the 9 ability slots (`profile+0x9c`,
stride `0x1c`, decoded from `FUN_00534280`) into `ProfileAbility`:

- `action_id` (`+0x00`), `kind` (`Defensive`/`Offensive`, `+0x04`),
- `min_range` (`+0x08`), `max_range` (`+0x0c`),
  `cooldown_seconds` (`+0x10`), trailing condition (`+0x14`).

Evidence from the AI ability controller `FUN_1002bfb0`: it filters on
`offensive`/`defensive`/`healing`, accepts `min_range <= distance <= max_range`,
and gates retriggering with `cooldown_seconds + last_timestamp <= context_time`.
The `action_id` is resolved through `actions.dat`; all retail ability action IDs
exist in the action table.

## 3. Shared attack action profile and timing model

`src/combat/actions.rs` defines `AttackActionProfile`,
`ActionAnimationSelection`, `AbilityTimingData`, `AttackHitShape`, and
`AttackActionError`.

- **Verified constants** remain the outer wrapper values: `1200 ms` active/exit
  threshold, `2500 ms` cooldown base, `1100 ms` random jitter range, and shared
  `70.0` melee reach with a 120-degree cone.
- **Ability cooldown/range** come from cinfo floats when a matching ability
  exists: `f1 = min range`, `f2 = max range`, `f3 = cooldown seconds`.
- **Interim per-action frame schedule (fallback, marked unverified):**
  `actions.dat` has no explicit windup/active/recovery duration columns. The
  original weapon timeline is model animation/capture driven; the model
  action-set keyframe table (`0x0218375c`) is not decoded. Until it is, timing
  is derived from the verified record fields at `100 ms` per animation frame:
  - weapon actions: `windup_frames = 1 + min(frame_index / 4, 7)`,
    `active_frames = 1 + weapon_class`, `recovery_frames = 1 + weapon_class +
    (frame_index % 3)`;
  - ability/spell actions: `windup_frames = 1 + (execution_mode % 3)`,
    `active_frames = 1 + min(capture_resource_id / 256, 3)`,
    `recovery_frames = 1 + (frame_index % 3)`.
  - Ranged/missile weapon actions without a cinfo range use the documented
    wrapper-distance fallback (`1200.0`) because no per-action range column
    exists. Bow/crossbow object definitions in `obj.dat` are identified by
    `AmmoKind`, but retail `actions.dat` has no bow rows; selecting one without
    matching action data fails clearly.
- **Hit shape:** melee uses `MeleeArc { reach: 70, half_arc: PI/3 }`; ranged and
  ability actions use `RangedLine { range: max_range }` (range plus shared line
  of sight, no swing cone). The original per-class `+0x50` shape remains open.
- **Missing data:** resolving a missing action ID or missing weapon action
  returns `AttackActionError::MissingActionData`/`MissingWeaponAction`; no
  default profile is synthesized.

## 4. Player/AI shared pipeline and active-window damage

`CombatState` now supports action-driven slots through
`issue_action_attack_request` and phases `Windup -> Active -> Recovery ->
Cooldown` (legacy wrapper-only slots still start `Active` and keep historical
behavior/events). Action slots emit:

- `CombatEvent::ActionAttackStarted { actor, action_id, frame_index, animation }`
  so the animation runtime selects the capture/weapon action clip and frame
  count (`AnimationRuntime::trigger_action_attack`);
- `CombatEvent::ActionAttackActive { actor, action_id, frame_index }` when the
  active window opens.

Session integration:

- `GameSession` loads `data/actions.dat` when present and stores transient
  `player_selected_action` and `pending_action_hits`.
- Player attacks: `set_player_selected_action`, `player_action_attack`,
  `player_action_attack_current`, and `player_attack_current` (when a selection
  is set) use the decoded profile. A started action return
  `PlayerAttackOutcome::Started` and damage applies when the active event is
  drained, after revalidating range/arc/LOS (target movement during windup is
  respected). With no selected action and no data, the legacy wrapper path is
  retained for synthetic fixtures.
- AI attacks: `AttackController` carries `AiAttackTiming` resolved from the
  actor's offensive cinfo ability or equipped weapon action; the AI loop uses
  those windup/cooldown/range values instead of the config fallback when
  present. `AI` attack requests with timing resolve the same
  `AttackActionProfile` and queue the same pending-hit active-window process.
  Config fields in `AiConfig` remain only as documented fallbacks for synthetic
  attacks without decoded action data.
- **Default and unarmed resolution (#124):** when no sidebar action is
  selected, player attacks resolve the character's offensive cinfo ability or
  equipped weapon action. When `actions.dat` is loaded but no such action
  exists (fresh unarmed Eriv `P`), the session uses the documented
  `AttackActionProfile::unarmed_fallback()` (`action_id = -1`, clip
  `unarmed_attack`, `200/100/100 ms` phases, `2500 ms` cooldown). Synthetic
  sessions without `actions.dat` keep the legacy path. AI default requests use
  the same resolution, and the session drains events produced by pending hits
  in the same tick. See `docs/notes/close-range-combat.md`.
- **APIs for #70:** `GameSession::actions`,
  `weapon_action_ids_for_object`, `resolve_action_attack_profile`,
  `resolve_action_attack_profile_for_character`,
  `resolve_default_attack_profile_for_character`, `set_player_selected_action`,
  `player_selected_action`, `player_action_attack`, and
  `player_action_attack_current`; `ActionsFile` object/frame lookups; public
  `AttackActionProfile`/`ActionAnimationSelection` types.

## 5. Tests

`tests/combat_action_timing.rs` (7 tests, synthetic fixtures):

- decoded token semantics + distinct knife/broadsword/war-axe/bow action
  profiles with different windup/active/recovery and animation frame data;
- cinfo ability float mapping (range + cooldown) and ability profile resolution;
- `CombatState` phase progression and events from a decoded profile;
- missing action/weapon data errors in library and session;
- player action active-window damage and per-action animation clip/frames;
- active-window spatial revalidation after target movement;
- AI and player resolving the same profile timing and AI active-window hit.

Existing combat/session/formula/RNG tests remain passing.

## 6. Open questions / remaining gaps

1. Model action-set table `0x0218375c` and animation keyframe durations for
   weapon actions are not decoded; the per-frame windup/active/recovery split is
   an interim fallback derived from action fields.
2. Retail `actions.dat` has no bow records even though `obj.dat` defines bow and
   crossbow objects; ranged execution works from `MSL` action records/fixtures
   but a retail bow currently needs action data to resolve.
3. Exact original hit-shape/narrow-phase geometry (`+0x50`) and the weapon swing
   cone remain open; ranged uses the shared line-of-sight segment test.
4. AI ability controller callbacks `+0x114/+0x118/+0x128/+0x12c` and the
   meaning of the two unavailable markers (`-1` at `piVar8[2]/[3]`) are only
   partially traced; range/cooldown/type usage is confirmed.
5. Legacy `AiConfig` attack fallback values remain for synthetic/scripted
   attacks without action data.
