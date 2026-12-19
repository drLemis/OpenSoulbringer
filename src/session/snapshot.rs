//! Combined read-only session snapshot for tests, renderer, and parity checks.

use std::collections::BTreeMap;

use crate::ai::{AiSnapshot, AttackRequest as AiAttackRequest};
use crate::audio::{AudioEvent, AudioSnapshot};
use crate::combat::{CombatEvent, CombatSnapshot, RewardHook};
use crate::dialogue::DialogueView;
use crate::entity::{CharacterId, EntityStoreSnapshot, ObjectId, PlacementKey, WorldPosition};
use crate::inventory::{
    CharacterInventory, Equipment, InventorySnapshot, ItemEffectSnapshot, ItemId, ItemPoolSnapshot,
    ItemSnapshot, ItemUseOutcome,
};
use crate::world::{PlayerStart, WorldSnapshot};

use super::GameSession;
use super::SpellbookState;
use super::events::{ScriptErrorRecord, SessionEvent, TimerAtoms};
use super::host::SessionEntityContext;
use super::presentation::{PresentationState, QuestLog};
use super::script_state::ScriptMetaState;
use super::state::PendingWait;

/// Compact map header/summary derived from the active `WorldSnapshot`.
#[derive(Debug, Clone, PartialEq)]
pub struct MapSummary {
    pub map_id: String,
    pub code: String,
    pub level: String,
    pub map_file: String,
    pub entry_point: String,
    pub width: u32,
    pub height: u32,
    pub cell_count: usize,
    pub placement_count: usize,
    pub object_placement_count: usize,
    pub model_count: usize,
    pub area_count: usize,
    pub player_start: Option<PlayerStart>,
    pub entry_start: Option<PlayerStart>,
}

impl From<&WorldSnapshot> for MapSummary {
    fn from(snapshot: &WorldSnapshot) -> Self {
        Self {
            map_id: snapshot.map_id.clone(),
            code: snapshot.code.clone(),
            level: snapshot.level.clone(),
            map_file: snapshot.map_file.clone(),
            entry_point: snapshot.entry_point.clone(),
            width: snapshot.width,
            height: snapshot.height,
            cell_count: snapshot.cell_count,
            placement_count: snapshot.placement_count,
            object_placement_count: snapshot.object_placement_count,
            model_count: snapshot.model_count,
            area_count: snapshot.area_count,
            player_start: snapshot.player_start.clone(),
            entry_start: snapshot.entry_start.clone(),
        }
    }
}

/// Snapshot of one character's equipment pointers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipmentSnapshot {
    pub held: Option<ItemId>,
    pub equipped_mirror: Option<ItemId>,
    pub left_hand: Option<ItemId>,
    pub slots: [Option<ItemId>; crate::inventory::EQUIP_SLOT_COUNT],
}

impl From<&Equipment> for EquipmentSnapshot {
    fn from(equipment: &Equipment) -> Self {
        Self {
            held: equipment.held,
            equipped_mirror: equipment.equipped_mirror,
            left_hand: equipment.left_hand,
            slots: equipment.slots,
        }
    }
}

/// Snapshot of one character's inventory state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterInventorySnapshot {
    pub name: String,
    pub gold: u32,
    pub backpack: InventorySnapshot,
    pub equipment: EquipmentSnapshot,
}

/// Snapshot of one shop.
#[derive(Debug, Clone, PartialEq)]
pub struct ShopSnapshot {
    pub id: String,
    pub field_20: u16,
    pub field_22: u16,
    pub buy_factor: f32,
    pub sell_factor: f32,
    pub stock: Vec<ItemId>,
    pub stock_pool_indices: Vec<i32>,
}

/// Snapshot of the session inventory subsystem.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionInventorySnapshot {
    pub item_pool: ItemPoolSnapshot,
    pub item_pool_error: Option<String>,
    pub characters: Vec<CharacterInventorySnapshot>,
    pub shops: Vec<ShopSnapshot>,
}

/// Snapshot of a pending script wait.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingWaitSnapshot {
    Speech,
    Choice,
    Character {
        char_id: String,
        timeout_ticks: Option<u64>,
    },
    Ticks {
        remaining: u64,
    },
    Clock {
        deadline_ms: u64,
    },
    Fade,
    Camera,
    DoorStill {
        door: String,
    },
}

impl From<&PendingWait> for PendingWaitSnapshot {
    fn from(wait: &PendingWait) -> Self {
        match wait {
            PendingWait::Speech => Self::Speech,
            PendingWait::Choice => Self::Choice,
            PendingWait::Character {
                char_id,
                timeout_ticks,
            } => Self::Character {
                char_id: char_id.clone(),
                timeout_ticks: *timeout_ticks,
            },
            PendingWait::Ticks { remaining } => Self::Ticks {
                remaining: *remaining,
            },
            PendingWait::Clock { deadline_ms } => Self::Clock {
                deadline_ms: *deadline_ms,
            },
            PendingWait::Fade => Self::Fade,
            PendingWait::Camera => Self::Camera,
            PendingWait::DoorStill { door } => Self::DoorStill { door: door.clone() },
        }
    }
}

/// Snapshot of script/VM integration state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptStateSnapshot {
    pub script_count: usize,
    pub parse_issue_count: usize,
    pub loaded_script_files: Vec<String>,
    pub current_script: Option<String>,
    pub player_model: Option<String>,
    pub global_setup_done: bool,
    pub level_setups_run: Vec<String>,
    pub pending_job: Option<String>,
    pub pending_block: Option<String>,
    pub pending_wait: Option<PendingWaitSnapshot>,
    pub error_count: usize,
    pub errors: Vec<ScriptErrorRecord>,
    pub script_paused: bool,
    pub script_logon: bool,
    pub script_abort: bool,
    pub messages_enabled: bool,
}

/// Snapshot of one `save.dat` slot metadata record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotMetadataSnapshot {
    pub slot: u16,
    pub name: String,
    pub level: i16,
    pub timestamp: u32,
}

/// Snapshot of save integration state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInfo {
    pub loaded_slot: Option<i32>,
    pub last_saved_slot: Option<i32>,
    pub has_baseline: bool,
    pub area: Option<String>,
    pub world_map: Option<String>,
    pub last_teleport: String,
    pub item_slots: usize,
    pub character_count: usize,
    pub door_count: usize,
    pub shop_count: usize,
    pub flag_count: usize,
    pub save_dat_slots: Vec<SlotMetadataSnapshot>,
}

/// Link between an entity character ID and its AI actor ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiActorLinkSnapshot {
    pub character_id: u32,
    pub actor_id: u32,
}

/// Bridge-specific AI/combat state not contained in the raw module snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct AiCombatBridgeSnapshot {
    pub actor_links: Vec<AiActorLinkSnapshot>,
    pub combat_rng_state: u32,
    pub recent_attack_requests: Vec<AiAttackRequest>,
    pub pending_rewards: Vec<RewardHook>,
    pub recent_combat_events: Vec<CombatEvent>,
}

/// Combined read-only snapshot of the entire session.
#[derive(Debug, Clone, PartialEq)]
pub struct GameSnapshot {
    pub map: Option<MapSummary>,
    pub entities: EntityStoreSnapshot,
    pub inventory: SessionInventorySnapshot,
    pub dialogue: DialogueView,
    pub flags: BTreeMap<String, i16>,
    pub ai: AiSnapshot,
    pub combat: CombatSnapshot,
    pub ai_combat: AiCombatBridgeSnapshot,
    /// Global level-up point counter (`DAT_006b84b4` analogue).
    pub skill_points: u32,
    /// Recent item-use outcomes (transient).
    pub item_use_log: Vec<ItemUseOutcome>,
    /// Timed effects, statuses, afflictions, bombs, and recent item events
    /// (transient).
    pub item_effects: ItemEffectSnapshot,
    /// Per-character learned spells, attuned schools, and Seculorum state.
    pub magic: BTreeMap<String, SpellbookState>,
    pub tick: u64,
    pub rng_state: u64,
    pub last_random: u64,
    pub timers: TimerAtoms,
    pub scripts: ScriptStateSnapshot,
    pub presentation: PresentationState,
    pub quest_log: QuestLog,
    pub script_meta: ScriptMetaState,
    pub remembered_ep: Option<u32>,
    pub audio: AudioSnapshot,
    pub audio_events: Vec<AudioEvent>,
    pub save: SaveInfo,
    pub pending_events: Vec<SessionEvent>,
}

impl GameSnapshot {
    /// Return a normalized copy containing only state that survives a
    /// save/load round trip. Clock/RNG fields, pending events, dialogue tick,
    /// entity tick, and slot bookkeeping are reset so two snapshots around a
    /// save/load can be compared directly. Unknown opaque save sections and
    /// raw byte buffers are still preserved by the full snapshot and by the
    /// untouched-save round-trip test.
    pub fn persistent_snapshot(&self) -> Self {
        let mut copy = self.clone();
        copy.tick = 0;
        copy.rng_state = 0;
        copy.last_random = 0;
        copy.timers = TimerAtoms::default();
        copy.entities.tick = 0;
        copy.dialogue.tick = 0;
        copy.pending_events.clear();
        copy.save.loaded_slot = None;
        copy.save.last_saved_slot = None;
        copy.save.has_baseline = false;
        copy.entities.definitions.clear();
        copy.scripts.loaded_script_files.clear();
        // Typed AI/combat runtime state is regenerated on load: timers, RNG,
        // queues, attack slots, and bridge logs are transient.
        copy.ai.clock = crate::ai::AiClock::default();
        copy.ai.rng_state = 0;
        copy.ai.queued_attack_requests.clear();
        copy.ai.save_passthrough.clear();
        copy.combat = CombatSnapshot {
            actors: Vec::new(),
            pending_events: Vec::new(),
        };
        copy.ai_combat.combat_rng_state = 0;
        copy.ai_combat.recent_attack_requests.clear();
        copy.ai_combat.pending_rewards.clear();
        copy.ai_combat.recent_combat_events.clear();
        copy.skill_points = 0;
        copy.item_use_log.clear();
        copy.item_effects = ItemEffectSnapshot::default();
        copy.script_meta.profile_flags.clear();
        copy.script_meta.mcap_overrides.clear();
        for character in &mut copy.entities.characters {
            character.ai = crate::entity::CharacterAiState::default();
        }
        // Presentation/audio runtime state is regenerated on load, not stored
        // by the original save format.
        copy.presentation = PresentationState::default();
        copy.audio.clock_ms = 0;
        copy.audio.rng_state = 0;
        copy.audio.samples_off = false;
        copy.audio.sfx_slots.clear();
        copy.audio.attached.clear();
        copy.audio.music = None;
        copy.audio.voice = None;
        copy.audio.speaking = false;
        copy.audio.next_area_sfx_random = false;
        copy.audio.cutscene = None;
        copy.audio.event_count = 0;
        copy.audio_events.clear();
        copy
    }
}

/// Snapshot of one live character's persisted identity fields useful for
/// parity tests alongside the full entity snapshot.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionCharacterRef {
    pub id: CharacterId,
    pub name: String,
    pub position: WorldPosition,
}

/// Snapshot of one entity object reference for helper diagnostics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionObjectRef {
    pub id: ObjectId,
    pub name: String,
    pub placement: Option<PlacementKey>,
}

pub(crate) fn build_game_snapshot(session: &GameSession) -> GameSnapshot {
    let map = session.world.as_ref().map(|world| {
        let snapshot = world.snapshot();
        MapSummary::from(&snapshot)
    });
    let inventory = session_inventory_snapshot(session);
    let flags = session
        .vm
        .variables()
        .iter()
        .map(|(name, value)| (name.clone(), *value as i16))
        .collect();
    let pending_job = session
        .pending_job
        .as_ref()
        .map(|job| job.script_file.clone());
    let pending_block = session.pending_job.as_ref().map(|job| job.block.clone());
    let errors = session.script_errors.clone();
    let save_dat_slots = session
        .save_dat
        .slots
        .iter()
        .map(|record| SlotMetadataSnapshot {
            slot: record.slot,
            name: record.name(),
            level: record.level,
            timestamp: record.timestamp,
        })
        .collect();
    let (area, world_map) = session
        .world
        .as_ref()
        .map(|world| {
            (
                Some(world.entry().level.clone()),
                Some(world.entry().map_file.clone()),
            )
        })
        .unwrap_or((None, None));
    let save = SaveInfo {
        loaded_slot: session.loaded_slot,
        last_saved_slot: session.last_saved_slot,
        has_baseline: session.baseline_save.is_some(),
        area,
        world_map,
        last_teleport: session.last_teleport.name.clone(),
        item_slots: session.items.len(),
        character_count: session.entities.character_count(),
        door_count: session.entities.door_count(),
        shop_count: session.inventory.shops.len(),
        flag_count: session.vm.variables().len(),
        save_dat_slots,
    };
    GameSnapshot {
        map,
        entities: session.entities.snapshot(),
        inventory,
        dialogue: session.dialogue.view(),
        flags,
        ai: session.ai.snapshot(),
        combat: session.combat.snapshot(),
        ai_combat: AiCombatBridgeSnapshot {
            actor_links: session.ai_actor_links_snapshot(),
            combat_rng_state: session.combat_rng_snapshot_state(),
            recent_attack_requests: session.ai_attack_log.clone(),
            pending_rewards: session.pending_rewards.clone(),
            recent_combat_events: session.combat_event_log.clone(),
        },
        skill_points: session.skill_points,
        item_use_log: session.item_use_log.clone(),
        item_effects: session.item_effects.snapshot(),
        magic: {
            let mut magic = BTreeMap::new();
            for character in session.entities.characters() {
                let state = session.spellbook(&character.script_id);
                if !state.is_empty() {
                    magic.insert(character.script_id.clone(), state);
                }
            }
            magic
        },
        tick: session.tick,
        rng_state: session.rng.state(),
        last_random: session.last_random,
        timers: session.timers,
        scripts: ScriptStateSnapshot {
            script_count: session.scripts.len(),
            parse_issue_count: session.script_parse_issues.len(),
            loaded_script_files: session.loaded_script_files.iter().cloned().collect(),
            current_script: session.current_script.clone(),
            player_model: session.player_model.clone(),
            global_setup_done: session.global_setup_done,
            level_setups_run: session.levels_setups_run.iter().cloned().collect(),
            pending_job,
            pending_block,
            pending_wait: session.pending_wait.as_ref().map(PendingWaitSnapshot::from),
            error_count: errors.len(),
            errors,
            script_paused: session.script_paused,
            script_logon: session.script_logon,
            script_abort: session.script_abort,
            messages_enabled: session.messages_enabled,
        },
        presentation: session.presentation.clone(),
        quest_log: session.quest_log.clone(),
        script_meta: session.script_meta.clone(),
        remembered_ep: session.remembered_ep,
        audio: {
            let mut audio = session.audio.snapshot();
            audio.event_count = session.audio.events().len();
            audio
        },
        audio_events: session.audio.events().to_vec(),
        save,
        pending_events: session.pending_events.clone(),
    }
}

fn session_inventory_snapshot(session: &GameSession) -> SessionInventorySnapshot {
    let (item_pool, item_pool_error) = match session.items.snapshot(&session.item_db) {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (
            ItemPoolSnapshot { slots: Vec::new() },
            Some(error.to_string()),
        ),
    };
    let mut characters = Vec::new();
    for entry in &session.inventory.characters {
        let backpack = entry
            .inventory
            .backpack
            .snapshot(&session.items, &session.item_db)
            .unwrap_or(InventorySnapshot {
                capacity: entry.inventory.backpack.capacity(),
                slots: Vec::new(),
            });
        characters.push(CharacterInventorySnapshot {
            name: entry.name.clone(),
            gold: entry.inventory.gold,
            backpack,
            equipment: EquipmentSnapshot::from(&entry.inventory.equipment),
        });
    }
    let shops = session
        .inventory
        .shops
        .iter()
        .map(|shop| ShopSnapshot {
            id: shop.id.clone(),
            field_20: shop.field_20,
            field_22: shop.field_22,
            buy_factor: shop.buy_factor,
            sell_factor: shop.sell_factor,
            stock: shop.stock().to_vec(),
            stock_pool_indices: shop.stock_pool_indices(),
        })
        .collect();
    SessionInventorySnapshot {
        item_pool,
        item_pool_error,
        characters,
        shops,
    }
}

#[allow(dead_code)]
fn _keep_types(_: &CharacterInventory, _: &ItemSnapshot, _: &SessionEntityContext<'_>) {}
