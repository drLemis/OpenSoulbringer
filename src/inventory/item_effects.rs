//! Runtime state for item-use effects: timed effect slots, statuses,
//! afflictions, bombs, spell/message/key hooks.
//!
//! Original layout references (from `ghidra/notes/gameplay-gaps.md` 2.2):
//! - `0x00466bbc`: allocate one of 100 timed-effect slots (`0x03557a3c`
//!   count, stride `0x34` at `0x03556608`); callers set a tick handler at
//!   `+0x30`, timer decrement at `+0x28`, and a default `100.0f` second
//!   duration at `+0x18`.
//! - `0x035559a4`: 32-slot global status-name array; `ptn_haste`/`ptn_strength`
//!   refresh a status for `1000.0f` seconds.
//! - `0x02092f68` / `0x020933e8`: active affliction array/count;
//!   `ptn_curing`/`herb_cure` remove one matching entry.
//! - `0x0047e7dc`, `0x0047e61c`, `0x0047e45c`, `0x0047e29c`: bomb helpers.
//! - `0x0213f474`: message queue posts (`BFLUTE1`.., `BMORTAN_TEL_SCROLL`,
//!   `BBART_SCROLL_ON_FAITHSTONE`).
//! - `0x004814e8` + `nf_tdoor`: key/door helper hook.
//!
//! The per-tick handler amounts for timed slots are not fully reversed. This
//! module uses a deterministic documented model:
//! - Every timed slot ticks once per simulated second (`TIMED_EFFECT_TICK_MS`
//!   = 1000 ms) until its `100 s` timer expires.
//! - Heal/mana slots add `strength` per tick; fractional amounts accumulate
//!   and only whole integer points are applied.
//! - Poison afflictions deal `round(strength)` damage per second (minimum 1),
//!   clamped by the session entity HP rules. Sickness ticks without damage.
//! - Bombs have a deterministic 1000 ms fuse and apply area effects at the
//!   owner's position with per-kind radius/damage constants.
//!
//! These are explicitly marked as approximated semantics where the original
//! handler math remains open.

use super::item_use::ItemUseSpec;

/// Maximum active timed-effect slots (`0x03557a3c` count limit / 100 slots).
pub const MAX_TIMED_EFFECTS: usize = 100;
/// Maximum active status-name slots (`0x035559a4`, 32 entries).
pub const MAX_STATUS_EFFECTS: usize = 32;
/// Maximum deterministic affliction entries tracked at once (original array
/// capacity is dynamic/open; this is a safe cap).
pub const MAX_AFFLICTIONS: usize = 64;
/// Maximum queued item message records retained in snapshots.
pub const MAX_ITEM_MESSAGES: usize = 32;
/// Maximum recent item-effect events retained for snapshots.
pub const MAX_RECENT_ITEM_EVENTS: usize = 128;
/// Timed-effect tick period in milliseconds (one simulated second).
pub const TIMED_EFFECT_TICK_MS: u64 = 1000;
/// Common timed slot duration in seconds (`0x42c80000` = `100.0f`).
pub const DEFAULT_TIMED_DURATION_SECONDS: f32 = 100.0;
/// Status duration for `ptn_haste`/`ptn_strength` (`0x447a0000` = `1000.0f`).
pub const STATUS_DURATION_SECONDS: f32 = 1000.0;
/// Bomb fuse in milliseconds (approximation from helper call timing).
pub const BOMB_FUSE_MS: u64 = 1000;
/// Bomb area radius in world units (approximation; helpers take an explicit
/// float argument that was not decoded).
pub const BOMB_RADIUS: f32 = 150.0;

/// Handler kind of a timed effect slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TimedEffectKind {
    /// `0x004f3150` heal handler.
    Heal,
    /// `0x004f32e0` mana handler.
    Mana,
    /// `0x004f2fc0` damage/poison handler placeholder.
    Damage,
    /// `0x004f2ca0` shield/magic handler.
    Shield,
    /// `0x004f2e30` cure handler.
    Cure,
    /// `0x004f2b10` haste/status handler.
    Status,
}

impl TimedEffectKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Heal => "heal",
            Self::Mana => "mana",
            Self::Damage => "damage",
            Self::Shield => "shield",
            Self::Cure => "cure",
            Self::Status => "status",
        }
    }
}

/// One active timed-effect slot. Maps to the original 100-slot `0x34`-byte
/// table; `slot` is the stable slot index (`0..MAX_TIMED_EFFECTS`).
#[derive(Debug, Clone, PartialEq)]
pub struct TimedEffect {
    pub slot: usize,
    pub owner: String,
    pub kind: TimedEffectKind,
    pub source_action: u8,
    pub label: Option<String>,
    pub strength: f32,
    pub duration_ms: u64,
    pub remaining_ms: u64,
    pub since_tick_ms: u64,
    pub fractional_amount: f32,
    pub ticks_applied: u32,
}

/// One active status-name entry from the 32-slot status array.
#[derive(Debug, Clone, PartialEq)]
pub struct StatusEffect {
    pub owner: String,
    pub name: String,
    pub strength: f32,
    pub duration_ms: u64,
    pub remaining_ms: u64,
}

/// Active affliction kind (`0x02092f68` array entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AfflictionKind {
    /// Applied by `0x0041ac00` poison helpers.
    Poison,
    /// Applied by `0x004158c4` sickness helper.
    Sickness,
    /// Madness/trippy/booze state.
    Mad,
    /// `0x0047e084` drunk/booze state.
    Drunk,
}

impl AfflictionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Poison => "poison",
            Self::Sickness => "sickness",
            Self::Mad => "mad",
            Self::Drunk => "drunk",
        }
    }
}

/// One active affliction with deterministic tick state.
#[derive(Debug, Clone, PartialEq)]
pub struct AfflictionEffect {
    pub owner: String,
    pub kind: AfflictionKind,
    pub strength: f32,
    pub duration_ms: u64,
    pub remaining_ms: u64,
    pub since_tick_ms: u64,
    pub ticks_applied: u32,
}

impl AfflictionEffect {
    /// Damage applied per one-second tick (poison only).
    pub fn tick_damage(&self) -> i32 {
        match self.kind {
            AfflictionKind::Poison => (self.strength.round() as i32).max(1),
            _ => 0,
        }
    }
}

/// Bomb family matching item-use action IDs `22..=25`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BombKind {
    Hurt,
    Poison,
    Explode,
    Skeleton,
}

impl BombKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hurt => "hurt_bomb",
            Self::Poison => "poison_bomb",
            Self::Explode => "explode_bomb",
            Self::Skeleton => "skeleton_bomb",
        }
    }

    /// Approximated direct area damage on detonation.
    pub const fn damage(self) -> i32 {
        match self {
            Self::Hurt => 30,
            Self::Poison => 10,
            Self::Explode => 60,
            Self::Skeleton => 20,
        }
    }

    /// Approximated area radius in world units.
    pub const fn radius(self) -> f32 {
        match self {
            Self::Hurt => BOMB_RADIUS,
            Self::Poison => BOMB_RADIUS,
            Self::Explode => BOMB_RADIUS * 1.5,
            Self::Skeleton => BOMB_RADIUS,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label.to_ascii_lowercase().as_str() {
            "hurt_bomb" => Some(Self::Hurt),
            "poison_bomb" => Some(Self::Poison),
            "explode_bomb" => Some(Self::Explode),
            "skeleton_bomb" => Some(Self::Skeleton),
            _ => None,
        }
    }
}

/// One armed bomb effect.
#[derive(Debug, Clone, PartialEq)]
pub struct BombEffect {
    pub owner: String,
    pub kind: BombKind,
    pub fuse_ms: u64,
    pub radius: f32,
    pub damage: i32,
}

/// Event emitted by item-use hooks and timed-effect runtime. All fields are
/// integer/string so [`crate::session::SessionEvent`] can keep `Eq`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ItemEffectEvent {
    TimedEffectStarted {
        owner: String,
        kind: TimedEffectKind,
        slot: u8,
        source_action: u8,
        duration_ms: u64,
        strength_milli: i32,
        label: Option<String>,
    },
    TimedEffectRejected {
        owner: String,
        kind: TimedEffectKind,
    },
    TimedEffectTick {
        owner: String,
        kind: TimedEffectKind,
        amount: i32,
    },
    TimedEffectExpired {
        owner: String,
        kind: TimedEffectKind,
        label: Option<String>,
    },
    StatusApplied {
        owner: String,
        name: String,
        duration_ms: u64,
    },
    StatusExpired {
        owner: String,
        name: String,
    },
    AfflictionApplied {
        owner: String,
        kind: AfflictionKind,
        strength_milli: i32,
        duration_ms: u64,
    },
    AfflictionTick {
        owner: String,
        kind: AfflictionKind,
        damage: i32,
    },
    AfflictionRemoved {
        owner: String,
        kind: AfflictionKind,
    },
    AfflictionExpired {
        owner: String,
        kind: AfflictionKind,
    },
    CureAttempt {
        owner: String,
        removed: bool,
    },
    BombArmed {
        owner: String,
        kind: BombKind,
        fuse_ms: u64,
        radius_milli: i32,
        damage: i32,
    },
    BombDetonated {
        owner: String,
        kind: BombKind,
    },
    BombDamage {
        owner: String,
        target: String,
        amount: i32,
        hp_after: i32,
    },
    SpellCast {
        owner: String,
        spell: String,
        source: String,
    },
    Message {
        owner: String,
        text: String,
    },
    KeyDoorHook {
        owner: String,
        action_id: u8,
        marker: String,
    },
    ScriptHook {
        owner: String,
        label: String,
    },
    AcidDamage {
        owner: String,
        amount: i32,
        hp_after: i32,
    },
    DrunkApplied {
        owner: String,
    },
}

/// Actions returned from a runtime tick that need entity HP/mana mutation by
/// the session adapter.
#[derive(Debug, Clone, PartialEq)]
pub enum ItemEffectTickAction {
    Heal {
        owner: String,
        amount: i32,
    },
    Mana {
        owner: String,
        amount: i32,
    },
    Damage {
        owner: String,
        amount: i32,
    },
    BombDetonated {
        owner: String,
        kind: BombKind,
        radius: f32,
        damage: i32,
    },
}

/// Result of ticking the runtime.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemEffectTick {
    /// Entity-affecting actions in deterministic execution order.
    pub actions: Vec<ItemEffectTickAction>,
    /// Events produced this tick (also recorded in `recent_events`).
    pub events: Vec<ItemEffectEvent>,
}

/// Read-only snapshot of the item-effect runtime.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemEffectSnapshot {
    pub timed_effects: Vec<TimedEffect>,
    pub statuses: Vec<StatusEffect>,
    pub afflictions: Vec<AfflictionEffect>,
    pub bombs: Vec<BombEffect>,
    pub messages: Vec<String>,
    pub recent_events: Vec<ItemEffectEvent>,
    pub tick_count: u64,
    pub timed_effect_rejections: u64,
}

impl Default for ItemEffectSnapshot {
    fn default() -> Self {
        Self {
            timed_effects: Vec::new(),
            statuses: Vec::new(),
            afflictions: Vec::new(),
            bombs: Vec::new(),
            messages: Vec::new(),
            recent_events: Vec::new(),
            tick_count: 0,
            timed_effect_rejections: 0,
        }
    }
}

/// Mutable runtime for item-use timed/status/bomb/message effects. Transient:
/// not serialized into the original save files.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemEffectRuntime {
    slots: Vec<Option<TimedEffect>>,
    statuses: Vec<StatusEffect>,
    afflictions: Vec<AfflictionEffect>,
    bombs: Vec<BombEffect>,
    messages: Vec<String>,
    recent_events: Vec<ItemEffectEvent>,
    tick_count: u64,
    timed_effect_rejections: u64,
}

impl Default for ItemEffectRuntime {
    fn default() -> Self {
        Self {
            slots: vec![None; MAX_TIMED_EFFECTS],
            statuses: Vec::new(),
            afflictions: Vec::new(),
            bombs: Vec::new(),
            messages: Vec::new(),
            recent_events: Vec::new(),
            tick_count: 0,
            timed_effect_rejections: 0,
        }
    }
}

impl ItemEffectRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear all transient runtime state (map change/load).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Apply all runtime effects described by one applied item-use spec.
    ///
    /// Immediate HP/mana/damage is applied by the session adapter; this method
    /// creates timed slots, statuses, afflictions, bombs, and hook events in
    /// the original callback order.
    pub fn apply_item_use(&mut self, owner: &str, spec: &ItemUseSpec) -> Vec<ItemEffectEvent> {
        let mut events = Vec::new();

        // `ptn_haste` / `ptn_strength` and other named status helpers refresh
        // the 32-slot status array (duration 1000 s for the two potions).
        if let Some(name) = spec.status_name {
            let duration_ms = seconds_to_ms(if spec.status_duration_seconds > 0.0 {
                spec.status_duration_seconds
            } else {
                STATUS_DURATION_SECONDS
            });
            let strength = if spec.timed_strength > 0.0 {
                spec.timed_strength
            } else {
                0.5
            };
            if let Some(event) = self.try_apply_status(owner, name, strength, duration_ms) {
                events.push(event);
            }
        }

        // Drunk/booze state helper (`0x47e084`).
        if spec.drunk {
            if let Some(event) = self.apply_affliction(
                owner,
                AfflictionKind::Drunk,
                0.0,
                seconds_to_ms(STATUS_DURATION_SECONDS),
            ) {
                events.push(event);
            }
            let drunk = ItemEffectEvent::DrunkApplied {
                owner: owner.to_owned(),
            };
            self.record(&drunk);
            events.push(drunk);
        }

        // Sickness helper (`0x4158c4`).
        if spec.sickens {
            if let Some(event) = self.apply_affliction(
                owner,
                AfflictionKind::Sickness,
                0.0,
                seconds_to_ms(DEFAULT_TIMED_DURATION_SECONDS),
            ) {
                events.push(event);
            }
        }

        // Poison helper (`0x41ac00`): add a poison affliction with per-second
        // damage derived from the stored strength.
        if let Some(strength) = spec.poison_strength {
            if let Some(event) = self.apply_affliction(
                owner,
                AfflictionKind::Poison,
                strength,
                seconds_to_ms(DEFAULT_TIMED_DURATION_SECONDS),
            ) {
                events.push(event);
            }
        }

        // Cure helper: remove one matching affliction for the character.
        if spec.cures_affliction {
            let removed = self.remove_first_affliction(owner);
            let event = ItemEffectEvent::CureAttempt {
                owner: owner.to_owned(),
                removed,
            };
            self.record(&event);
            events.push(event);
        }

        // Timed slots (`0x466bbc`): heal, mana, then other status handlers.
        let duration_ms = seconds_to_ms(if spec.timed_duration_seconds > 0.0 {
            spec.timed_duration_seconds
        } else {
            DEFAULT_TIMED_DURATION_SECONDS
        });
        let strength = if spec.timed_strength > 0.0 {
            spec.timed_strength
        } else {
            0.5
        };
        let status_label = spec
            .status_name
            .or(spec.spell)
            .or(spec.bomb)
            .map(str::to_owned)
            .or_else(|| Some(spec.object_id.to_owned()));
        for _ in 0..spec.timed_heal_effects {
            let event = self.allocate_timed(
                owner,
                TimedEffectKind::Heal,
                spec.action_id,
                None,
                strength,
                duration_ms,
            );
            events.push(event);
        }
        for _ in 0..spec.timed_mana_effects {
            let event = self.allocate_timed(
                owner,
                TimedEffectKind::Mana,
                spec.action_id,
                None,
                strength,
                duration_ms,
            );
            events.push(event);
        }
        for _ in 0..spec.timed_status_effects {
            let event = self.allocate_timed(
                owner,
                TimedEffectKind::Status,
                spec.action_id,
                status_label.clone(),
                strength,
                duration_ms,
            );
            events.push(event);
        }

        // Bomb helpers (`0x47e7dc`/`0x47e61c`/`0x47e45c`/`0x47e29c`).
        if let Some(label) = spec.bomb {
            let kind = BombKind::from_label(label).unwrap_or(BombKind::Hurt);
            let radius = kind.radius();
            let damage = kind.damage();
            self.bombs.push(BombEffect {
                owner: owner.to_owned(),
                kind,
                fuse_ms: BOMB_FUSE_MS,
                radius,
                damage,
            });
            let event = ItemEffectEvent::BombArmed {
                owner: owner.to_owned(),
                kind,
                fuse_ms: BOMB_FUSE_MS,
                radius_milli: (radius * 1000.0).round() as i32,
                damage,
            };
            self.record(&event);
            events.push(event);
        }

        // Scroll/wand spell routines.
        if let Some(spell) = spec.spell {
            let source = if spec.consume_wand_charge {
                "wand"
            } else {
                "scroll"
            };
            let event = ItemEffectEvent::SpellCast {
                owner: owner.to_owned(),
                spell: spell.to_owned(),
                source: source.to_owned(),
            };
            self.record(&event);
            events.push(event);
            if let Some(status_name) = spell_status_name(spell) {
                if let Some(event) = self.try_apply_status(
                    owner,
                    status_name,
                    strength,
                    seconds_to_ms(DEFAULT_TIMED_DURATION_SECONDS),
                ) {
                    events.push(event);
                }
            }
        }

        // Message queue posts (`BFLUTE*`, `BMORTAN_TEL_SCROLL`,
        // `BBART_SCROLL_ON_FAITHSTONE`).
        if let Some(text) = spec.message {
            self.record_message(text);
            let event = ItemEffectEvent::Message {
                owner: owner.to_owned(),
                text: text.to_owned(),
            };
            self.record(&event);
            events.push(event);
        }

        // Key/door helper hook (`0x4814e8`, `nf_tdoor`). IDs 36 and 43 are
        // empty callbacks, so the spec has no marker for them.
        if let Some(marker) = spec.key_door {
            let event = ItemEffectEvent::KeyDoorHook {
                owner: owner.to_owned(),
                action_id: spec.action_id,
                marker: marker.to_owned(),
            };
            self.record(&event);
            events.push(event);
        }

        // `talendrah` script/flag hook (`0x4d9fc0`).
        if let Some(label) = spec.script_hook {
            let event = ItemEffectEvent::ScriptHook {
                owner: owner.to_owned(),
                label: label.to_owned(),
            };
            self.record(&event);
            events.push(event);
        }

        events
    }

    /// Apply a status entry, refreshing an existing same-owner/name slot.
    ///
    /// Returns `None` without recording a `StatusApplied` event when the
    /// 32-slot status array is full and no matching slot exists to refresh.
    pub fn try_apply_status(
        &mut self,
        owner: &str,
        name: &str,
        strength: f32,
        duration_ms: u64,
    ) -> Option<ItemEffectEvent> {
        if let Some(existing) = self.statuses.iter_mut().find(|status| {
            status.owner.eq_ignore_ascii_case(owner) && status.name.eq_ignore_ascii_case(name)
        }) {
            existing.remaining_ms = duration_ms;
            existing.duration_ms = duration_ms;
            existing.strength = strength;
        } else if self.statuses.len() < MAX_STATUS_EFFECTS {
            self.statuses.push(StatusEffect {
                owner: owner.to_owned(),
                name: name.to_owned(),
                strength,
                duration_ms,
                remaining_ms: duration_ms,
            });
        } else {
            return None;
        }
        let event = ItemEffectEvent::StatusApplied {
            owner: owner.to_owned(),
            name: name.to_owned(),
            duration_ms,
        };
        self.record(&event);
        Some(event)
    }

    /// Compatibility wrapper for callers that ignore status capacity.
    ///
    /// Source callers that record or forward events must use
    /// [`ItemEffectRuntime::try_apply_status`] and handle `None`. This wrapper
    /// keeps the historical `ItemEffectEvent` signature for external tests,
    /// but when the 32-slot status array is full it returns an unrecorded
    /// `StatusApplied` value. Do not push that return value into event streams.
    pub fn apply_status(
        &mut self,
        owner: &str,
        name: &str,
        strength: f32,
        duration_ms: u64,
    ) -> ItemEffectEvent {
        self.try_apply_status(owner, name, strength, duration_ms)
            .unwrap_or_else(|| ItemEffectEvent::StatusApplied {
                owner: owner.to_owned(),
                name: name.to_owned(),
                duration_ms,
            })
    }

    /// Add an affliction. Returns `None` when the safe capacity is reached.
    pub fn apply_affliction(
        &mut self,
        owner: &str,
        kind: AfflictionKind,
        strength: f32,
        duration_ms: u64,
    ) -> Option<ItemEffectEvent> {
        if self.afflictions.len() >= MAX_AFFLICTIONS {
            return None;
        }
        self.afflictions.push(AfflictionEffect {
            owner: owner.to_owned(),
            kind,
            strength,
            duration_ms,
            remaining_ms: duration_ms,
            since_tick_ms: 0,
            ticks_applied: 0,
        });
        let event = ItemEffectEvent::AfflictionApplied {
            owner: owner.to_owned(),
            kind,
            strength_milli: (strength * 1000.0).round() as i32,
            duration_ms,
        };
        self.record(&event);
        Some(event)
    }

    fn remove_first_affliction(&mut self, owner: &str) -> bool {
        if let Some(index) = self
            .afflictions
            .iter()
            .position(|affliction| affliction.owner.eq_ignore_ascii_case(owner))
        {
            let removed = self.afflictions.remove(index);
            let event = ItemEffectEvent::AfflictionRemoved {
                owner: owner.to_owned(),
                kind: removed.kind,
            };
            self.record(&event);
            true
        } else {
            false
        }
    }

    fn allocate_timed(
        &mut self,
        owner: &str,
        kind: TimedEffectKind,
        source_action: u8,
        label: Option<String>,
        strength: f32,
        duration_ms: u64,
    ) -> ItemEffectEvent {
        let Some(slot) = self.slots.iter().position(Option::is_none) else {
            self.timed_effect_rejections = self.timed_effect_rejections.saturating_add(1);
            let event = ItemEffectEvent::TimedEffectRejected {
                owner: owner.to_owned(),
                kind,
            };
            self.record(&event);
            return event;
        };
        let effect = TimedEffect {
            slot,
            owner: owner.to_owned(),
            kind,
            source_action,
            label: label.clone(),
            strength,
            duration_ms,
            remaining_ms: duration_ms,
            since_tick_ms: 0,
            fractional_amount: 0.0,
            ticks_applied: 0,
        };
        self.slots[slot] = Some(effect);
        let event = ItemEffectEvent::TimedEffectStarted {
            owner: owner.to_owned(),
            kind,
            slot: slot.min(u8::MAX as usize) as u8,
            source_action,
            duration_ms,
            strength_milli: (strength * 1000.0).round() as i32,
            label,
        };
        self.record(&event);
        event
    }

    /// Add a bomb directly (used by tests and session hooks).
    pub fn arm_bomb(
        &mut self,
        owner: &str,
        kind: BombKind,
        fuse_ms: u64,
        radius: f32,
        damage: i32,
    ) -> ItemEffectEvent {
        self.bombs.push(BombEffect {
            owner: owner.to_owned(),
            kind,
            fuse_ms,
            radius,
            damage,
        });
        let event = ItemEffectEvent::BombArmed {
            owner: owner.to_owned(),
            kind,
            fuse_ms,
            radius_milli: (radius * 1000.0).round() as i32,
            damage,
        };
        self.record(&event);
        event
    }

    fn record_message(&mut self, text: &str) {
        if self.messages.len() >= MAX_ITEM_MESSAGES {
            let drain = self.messages.len() - (MAX_ITEM_MESSAGES - 1);
            self.messages.drain(0..drain);
        }
        self.messages.push(text.to_owned());
    }

    /// Record an external event (for example `AcidDamage` or `BombDamage`).
    pub fn record(&mut self, event: &ItemEffectEvent) {
        if self.recent_events.len() >= MAX_RECENT_ITEM_EVENTS {
            let drain = self.recent_events.len() - (MAX_RECENT_ITEM_EVENTS - 1);
            self.recent_events.drain(0..drain);
        }
        self.recent_events.push(event.clone());
    }

    /// Active timed-effect slots in slot order.
    pub fn timed_effects(&self) -> Vec<&TimedEffect> {
        self.slots.iter().filter_map(Option::as_ref).collect()
    }

    /// One timed-effect slot by index.
    pub fn timed_effect(&self, slot: usize) -> Option<&TimedEffect> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    /// Number of occupied timed-effect slots.
    pub fn timed_effect_count(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    /// True when no timed effects, statuses, afflictions, or bombs remain.
    pub fn is_idle(&self) -> bool {
        self.timed_effect_count() == 0
            && self.statuses.is_empty()
            && self.afflictions.is_empty()
            && self.bombs.is_empty()
    }

    /// Active statuses.
    pub fn statuses(&self) -> &[StatusEffect] {
        &self.statuses
    }

    /// True when `owner` has the named status.
    pub fn has_status(&self, owner: &str, name: &str) -> bool {
        self.statuses.iter().any(|status| {
            status.owner.eq_ignore_ascii_case(owner) && status.name.eq_ignore_ascii_case(name)
        })
    }

    /// Remove every active status matching `owner` and `name`
    /// (case-insensitive). Returns true when at least one entry was removed.
    pub fn remove_status(&mut self, owner: &str, name: &str) -> bool {
        let mut removed = Vec::new();
        self.statuses.retain(|status| {
            let matches =
                status.owner.eq_ignore_ascii_case(owner) && status.name.eq_ignore_ascii_case(name);
            if matches {
                removed.push((status.owner.clone(), status.name.clone()));
            }
            !matches
        });
        for (owner, name) in &removed {
            let event = ItemEffectEvent::StatusExpired {
                owner: owner.clone(),
                name: name.clone(),
            };
            self.record(&event);
        }
        !removed.is_empty()
    }

    /// Remove all active statuses owned by `owner` and return how many were
    /// removed.
    pub fn clear_statuses(&mut self, owner: &str) -> usize {
        let mut removed = Vec::new();
        self.statuses.retain(|status| {
            if status.owner.eq_ignore_ascii_case(owner) {
                removed.push((status.owner.clone(), status.name.clone()));
                false
            } else {
                true
            }
        });
        for (owner, name) in &removed {
            let event = ItemEffectEvent::StatusExpired {
                owner: owner.clone(),
                name: name.clone(),
            };
            self.record(&event);
        }
        removed.len()
    }

    /// Active afflictions.
    pub fn afflictions(&self) -> &[AfflictionEffect] {
        &self.afflictions
    }

    /// True when `owner` has an affliction of `kind`.
    pub fn has_affliction(&self, owner: &str, kind: AfflictionKind) -> bool {
        self.afflictions.iter().any(|affliction| {
            affliction.owner.eq_ignore_ascii_case(owner) && affliction.kind == kind
        })
    }

    /// Remove every active affliction of `kind` owned by `owner`. Returns true
    /// when at least one entry was removed.
    pub fn remove_affliction(&mut self, owner: &str, kind: AfflictionKind) -> bool {
        let mut removed = Vec::new();
        self.afflictions.retain(|affliction| {
            let matches = affliction.owner.eq_ignore_ascii_case(owner) && affliction.kind == kind;
            if matches {
                removed.push((affliction.owner.clone(), affliction.kind));
            }
            !matches
        });
        for (owner, kind) in &removed {
            let event = ItemEffectEvent::AfflictionRemoved {
                owner: owner.clone(),
                kind: *kind,
            };
            self.record(&event);
        }
        !removed.is_empty()
    }

    /// Remove all active afflictions owned by `owner` and return how many were
    /// removed.
    pub fn clear_afflictions(&mut self, owner: &str) -> usize {
        let mut removed = Vec::new();
        self.afflictions.retain(|affliction| {
            if affliction.owner.eq_ignore_ascii_case(owner) {
                removed.push((affliction.owner.clone(), affliction.kind));
                false
            } else {
                true
            }
        });
        for (owner, kind) in &removed {
            let event = ItemEffectEvent::AfflictionRemoved {
                owner: owner.clone(),
                kind: *kind,
            };
            self.record(&event);
        }
        removed.len()
    }

    /// Armed bombs in arm order.
    pub fn bombs(&self) -> &[BombEffect] {
        &self.bombs
    }

    /// Queued item message strings in arrival order.
    pub fn messages(&self) -> &[String] {
        &self.messages
    }

    /// Recent item-effect events in arrival order.
    pub fn recent_events(&self) -> &[ItemEffectEvent] {
        &self.recent_events
    }

    /// Total runtime ticks processed.
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Snapshot of all runtime state.
    pub fn snapshot(&self) -> ItemEffectSnapshot {
        ItemEffectSnapshot {
            timed_effects: self.slots.iter().filter_map(|slot| slot.clone()).collect(),
            statuses: self.statuses.clone(),
            afflictions: self.afflictions.clone(),
            bombs: self.bombs.clone(),
            messages: self.messages.clone(),
            recent_events: self.recent_events.clone(),
            tick_count: self.tick_count,
            timed_effect_rejections: self.timed_effect_rejections,
        }
    }

    /// Advance all timed effects, statuses, afflictions, and bombs by `dt_ms`.
    pub fn tick(&mut self, dt_ms: u64) -> ItemEffectTick {
        let mut result = ItemEffectTick::default();
        self.tick_count = self.tick_count.saturating_add(1);
        if dt_ms == 0 {
            return result;
        }

        // Timed slots tick in ascending slot order.
        for slot_index in 0..self.slots.len() {
            let Some(effect) = self.slots[slot_index].as_mut() else {
                continue;
            };
            let owner = effect.owner.clone();
            let kind = effect.kind;
            let label = effect.label.clone();
            let strength = effect.strength;
            let duration_ms = effect.duration_ms;
            let mut remaining = effect.remaining_ms;
            let mut since_tick = effect.since_tick_ms;
            let mut fractional = effect.fractional_amount;
            let mut ticks_applied = effect.ticks_applied;
            let mut amount_events = Vec::new();
            let mut actions = Vec::new();
            let mut elapsed = dt_ms;
            // Advance internal 1-second tick timers while the slot is live.
            while elapsed > 0 && remaining > 0 {
                let step = elapsed.min(remaining);
                remaining -= step;
                since_tick += step;
                elapsed -= step;
                if since_tick >= TIMED_EFFECT_TICK_MS {
                    let tick_count = since_tick / TIMED_EFFECT_TICK_MS;
                    since_tick %= TIMED_EFFECT_TICK_MS;
                    for _ in 0..tick_count {
                        ticks_applied = ticks_applied.saturating_add(1);
                        match kind {
                            TimedEffectKind::Heal | TimedEffectKind::Mana => {
                                fractional += strength;
                                let whole = fractional.trunc();
                                fractional -= whole;
                                let amount = whole as i32;
                                if amount != 0 {
                                    let event = ItemEffectEvent::TimedEffectTick {
                                        owner: owner.clone(),
                                        kind,
                                        amount,
                                    };
                                    amount_events.push(event);
                                    if kind == TimedEffectKind::Heal {
                                        actions.push(ItemEffectTickAction::Heal {
                                            owner: owner.clone(),
                                            amount,
                                        });
                                    } else {
                                        actions.push(ItemEffectTickAction::Mana {
                                            owner: owner.clone(),
                                            amount,
                                        });
                                    }
                                }
                            }
                            TimedEffectKind::Damage => {
                                let amount = (strength.round() as i32).max(1);
                                let event = ItemEffectEvent::TimedEffectTick {
                                    owner: owner.clone(),
                                    kind,
                                    amount: -amount,
                                };
                                amount_events.push(event);
                                actions.push(ItemEffectTickAction::Damage {
                                    owner: owner.clone(),
                                    amount,
                                });
                            }
                            TimedEffectKind::Shield
                            | TimedEffectKind::Cure
                            | TimedEffectKind::Status => {}
                        }
                    }
                }
            }
            let expired = remaining == 0;
            if let Some(effect) = self.slots[slot_index].as_mut() {
                effect.remaining_ms = remaining;
                effect.since_tick_ms = since_tick;
                effect.fractional_amount = fractional;
                effect.ticks_applied = ticks_applied;
            }
            for event in &amount_events {
                self.record(event);
            }
            result.events.extend(amount_events);
            result.actions.extend(actions);
            if expired {
                let event = ItemEffectEvent::TimedEffectExpired {
                    owner: owner.clone(),
                    kind,
                    label,
                };
                self.record(&event);
                result.events.push(event);
                let _ = duration_ms;
                self.slots[slot_index] = None;
            }
        }

        // Statuses tick down in insertion/slot order.
        let mut idx = 0;
        while idx < self.statuses.len() {
            let expired = if let Some(status) = self.statuses.get_mut(idx) {
                status.remaining_ms = status.remaining_ms.saturating_sub(dt_ms);
                status.remaining_ms == 0
            } else {
                false
            };
            if expired {
                let removed = self.statuses.remove(idx);
                let event = ItemEffectEvent::StatusExpired {
                    owner: removed.owner,
                    name: removed.name,
                };
                self.record(&event);
                result.events.push(event);
            } else {
                idx += 1;
            }
        }

        // Afflictions tick once per simulated second.
        let mut idx = 0;
        while idx < self.afflictions.len() {
            let mut tick_events = Vec::new();
            let mut tick_actions = Vec::new();
            let mut expired = false;
            if let Some(affliction) = self.afflictions.get_mut(idx) {
                let owner = affliction.owner.clone();
                let kind = affliction.kind;
                let mut remaining = affliction.remaining_ms;
                let mut since_tick = affliction.since_tick_ms;
                let mut elapsed = dt_ms;
                while elapsed > 0 && remaining > 0 {
                    let step = elapsed.min(remaining);
                    remaining -= step;
                    since_tick += step;
                    elapsed -= step;
                    if since_tick >= TIMED_EFFECT_TICK_MS {
                        let count = since_tick / TIMED_EFFECT_TICK_MS;
                        since_tick %= TIMED_EFFECT_TICK_MS;
                        for _ in 0..count {
                            affliction.ticks_applied = affliction.ticks_applied.saturating_add(1);
                            let damage = affliction.tick_damage();
                            let event = ItemEffectEvent::AfflictionTick {
                                owner: owner.clone(),
                                kind,
                                damage,
                            };
                            tick_events.push(event);
                            if damage > 0 {
                                tick_actions.push(ItemEffectTickAction::Damage {
                                    owner: owner.clone(),
                                    amount: damage,
                                });
                            }
                        }
                    }
                }
                affliction.remaining_ms = remaining;
                affliction.since_tick_ms = since_tick;
                expired = remaining == 0;
            }
            for action in tick_actions {
                result.actions.push(action);
            }
            for event in tick_events {
                self.record(&event);
                result.events.push(event);
            }
            if expired {
                let removed = self.afflictions.remove(idx);
                let event = ItemEffectEvent::AfflictionExpired {
                    owner: removed.owner,
                    kind: removed.kind,
                };
                self.record(&event);
                result.events.push(event);
            } else {
                idx += 1;
            }
        }

        // Bomb fuses tick down in arm order.
        let mut idx = 0;
        while idx < self.bombs.len() {
            let detonate = {
                let bomb = &mut self.bombs[idx];
                bomb.fuse_ms = bomb.fuse_ms.saturating_sub(dt_ms);
                bomb.fuse_ms == 0
            };
            if detonate {
                let bomb = self.bombs.remove(idx);
                let event = ItemEffectEvent::BombDetonated {
                    owner: bomb.owner.clone(),
                    kind: bomb.kind,
                };
                self.record(&event);
                result.events.push(event);
                result.actions.push(ItemEffectTickAction::BombDetonated {
                    owner: bomb.owner,
                    kind: bomb.kind,
                    radius: bomb.radius,
                    damage: bomb.damage,
                });
            } else {
                idx += 1;
            }
        }

        result
    }
}

fn seconds_to_ms(seconds: f32) -> u64 {
    if seconds.is_finite() && seconds > 0.0 {
        (seconds as f64 * 1000.0).round() as u64
    } else {
        0
    }
}

fn spell_status_name(spell: &str) -> Option<&'static str> {
    match spell.to_ascii_lowercase().as_str() {
        "haste" => Some("haste"),
        "strength" => Some("strength"),
        "shield" => Some("shield"),
        "rage" => Some("rage"),
        "firefly" => Some("firefly"),
        _ => None,
    }
}
