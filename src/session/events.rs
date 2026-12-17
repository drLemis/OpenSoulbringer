//! Session-level events, script errors, and timing helpers.

use crate::combat::CombatEvent;
use crate::entity::EntityMessage;
use crate::inventory::ItemEffectEvent;

/// One recorded script execution failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptErrorRecord {
    /// Source script file name, when known.
    pub script: String,
    /// Block name (`SETUP`, VIG name, or synthetic block label).
    pub block: String,
    /// 1-based line number, when known.
    pub line: usize,
    /// Lowercase command name, when known.
    pub command: Option<String>,
    /// Human-readable message.
    pub message: String,
}

/// One session event emitted by entity, inventory, dialogue, or script work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionEvent {
    /// Entity command notification forwarded through `EntityContext`.
    Entity(EntityMessage),
    /// On-screen `Message` / `MessageId` script notification.
    Message { text: String, duration: Option<i64> },
    /// A script command was accepted with recorded state but no simulation effect.
    ScriptCommand { command: String, args: Vec<String> },
    /// A recording of a dialogue warning.
    DialogueWarning(String),
    /// A door transition completed during an entity tick.
    DoorTransition {
        door_id: crate::entity::DoorId,
        name: String,
        state: crate::entity::DoorState,
    },
    /// An inventory operation completed (`Gold+`, `AwardOb`, `Stock`, ...).
    InventoryCommand { command: String, summary: String },
    /// A combat event drained from `CombatState` (damage, death, attack,
    /// reward, or cooldown transition).
    Combat(CombatEvent),
    /// An item-use effect event (timed slot tick, status, affliction, bomb,
    /// spell, message, or key/door hook).
    ItemEffect(ItemEffectEvent),
    /// A non-fatal simulation warning from an AI/combat bridge step.
    Warning(String),
}

/// Global timer atoms computed for one simulation tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct TimerAtoms {
    pub tenthsec: bool,
    pub halfsec: bool,
    pub onesec: bool,
    pub fivesec: bool,
    pub tensec: bool,
    pub onemin: bool,
}

impl TimerAtoms {
    /// Simulation tick length in milliseconds (100 ms per tick).
    pub const TICK_MILLIS: u64 = 100;

    /// Compute timer atoms for a 1-based completed tick count.
    ///
    /// Each atom is true on the tick where its threshold is reached and
    /// cleared on the following tick, matching the one-tick flag behavior of
    /// the original timer poll.
    pub fn for_tick(tick: u64) -> Self {
        let millis = tick.saturating_mul(Self::TICK_MILLIS);
        Self {
            tenthsec: millis >= 100 && (millis / 100) * 100 == millis,
            halfsec: millis >= 500 && millis % 500 == 0,
            onesec: millis >= 1_000 && millis % 1_000 == 0,
            fivesec: millis >= 5_000 && millis % 5_000 == 0,
            tensec: millis >= 10_000 && millis % 10_000 == 0,
            onemin: millis >= 60_000 && millis % 60_000 == 0,
        }
    }

    /// Return true when any timer atom is set.
    pub fn any(self) -> bool {
        self.tenthsec || self.halfsec || self.onesec || self.fivesec || self.tensec || self.onemin
    }
}
