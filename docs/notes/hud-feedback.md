# P8.1.4 HUD feedback: script messages, enemy health, compass, and equipped weapon

Date: 2026-12-18. This note records the dynamic HUD feedback work for P8.1.4.
The HUD view model remains read-only from the session. The renderer consumes
`presentation.hud_messages`, session combat and AI state, player facing, and
the player inventory/equipment state.

## HUD view model

`src/render3d/hud.rs` adds these fields to `HudState`:

- `messages: Vec<HudMessageState>` holds active script messages in script
  order. `remaining_ticks` comes from `presentation.hud_messages`.
- `weapon: Option<HudWeapon>` holds the held or equipped item, its definition
  ID, display-name key, family (`HudWeaponKind`), held flag, and stable shape
  variant. `weapon_sword` remains as a compatibility fallback.
- `compass_needle: f32` holds the compass heading in radians clockwise from
  screen up. `compass` remains the visibility flag.

`HudState::reference_arrival()` keeps the reference sword state and adds an
upward compass needle. `HudState::tiles_only()` clears dynamic overlays.

## Session mapping

`src/app/common.rs` provides the read-only session mappers:

- `hud_messages_from_session` copies active, non-empty, unexpired messages.
  `active_hud_message_from_session` returns the newest message for the legacy
  text HUD box.
- `enemy_health_from_session` returns the living target in this order:
  1. The player's explicit AI target.
  2. The living target of the most recent `DamageApplied` combat event from
     the player.
  3. The nearest living non-player character that is in combat or targets the
     player.
  
  A dead target is skipped. The bar clears when no living target remains.
- `hud_weapon_from_session` reads the player's `held` item first and the
  equipped/drawn mirror second. It resolves the definition through `obj.dat`,
  derives the weapon family from `ItemClass` and T17 subtype, and creates a
  stable variant from the object ID. A non-weapon held item uses the generic
  marker.
- `compass_needle_from_session` derives the needle from player facing. North
  (`-PI/2`) points up. The original stuck-compass flag and exact needle rule
  remain open research.

`src/app/terrain.rs::hud_state_from_session` combines these helpers into
`HudState`. `src/app/common.rs::hud_view_from_session` fills the text HUD view
with the same enemy bar and newest message.

## Rendering

`src/render3d/hud.rs` draws the dynamic elements:

- Active script messages draw as centered boxes above the bottom bar. The box
  uses the `hbut` tooltip font, a dark fill, a gold border, and white text.
  Up to `MAX_VISIBLE_HUD_MESSAGES` (4) messages draw, newest at the bottom.
  `HudAssets` loads the English `.uni` files and resolves message keys at draw
  time, so `MessageId` keys show localized text.
- The enemy bar uses the existing `0x4D` gauge fill when the mapped fraction is
  present.
- The compass draws the `0x59` overlay sprite and a two-color needle at
  `compass_needle`.
- The weapon box draws a deterministic silhouette for sword, dagger, axe,
  blunt, spear, bow, crossbow, or generic held item. Same-family items differ
  by variant length and tint.

Expiry uses the existing session tick clock. `PresentationState::tick_clocks`
decrements `remaining_ticks` and removes expired messages.

## Windowed feedback and status line

`GameSession::push_hud_message` queues transient windowed feedback without
`SessionEvent::Message` or script history. The windowed game routes attack,
interact, save, quicksave, quickload, gamma, and choice errors through this
path when in game. The status line remains for menu errors, warnings, and rare
windowed errors.

## Tests

- `tests/hud_feedback.rs` (synthetic): message display and tick expiry,
  `MessageId` state, transient message expiry, enemy bar target/attack/death
  updates, weapon family/held/mirror changes, compass facing, and read-only
  mapping.
- `tests/hud_feedback_real_data.rs` (ignored, `SOULBRINGER_GAME_DIR`): loads
  original `eriv` and HUD assets. It checks a real script message renders and
  expires, a `MessageId` key localizes to the same pixels as its literal text,
  original `longsword` and `knife` definitions change the weapon display, and
  repeated HUD frames are byte-identical.

## Remaining gaps

- The enemy-bar selection rule is a deterministic approximation. The exact
  original target rule remains open.
- The compass needle uses player facing. The original stuck-compass behavior
  and camera-relative needle rule remain open.
- Weapon box art is procedural. The original bucket-4 UI 3D model path remains
  open.
- The HUD message box geometry and styling are approximations. Exact original
  message slots, fade, and stacking order remain open.
- Multiple active messages show the newest four. Older active messages remain
  in session state until expiry.
