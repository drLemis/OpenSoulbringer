//! Game session integration (Phase 4).
//!
//! [`GameSession`] binds world/map loading, the entity store, item database,
//! inventory/equipment/shops, dialogue state, a script VM with a session-owned
//! [`ScriptHost`](crate::script::ScriptHost), deterministic ticks/RNG, events,
//! and save/load into one headless session object.
//!
//! See `docs/notes/session-implementation.md` for the ownership diagram,
//! supported command/predicate table, loop rules, and save mapping.

mod action_combo;
mod ai_combat;
mod animation;
mod audio_state;
mod config;
pub mod debug;
mod error;
mod events;
mod host;
mod interaction;
pub mod magic;
mod persistence;
mod presentation;
mod script_state;
mod snapshot;
mod state;
mod traversal;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use crate::ai::{ActorId, AiConfig, AiEngine, AttackRequest as AiAttackRequest, WorldPoint};
use crate::animation::{AnimationRuntime, SESSION_TICK_MS};
use crate::audio::{
    AudioEngine, AudioEvent, AudioSnapshot, NullSoundBackend, VoiceStopReason, WavTable, WsfxTable,
};
use crate::combat::{CombatEvent, CombatState, MsVcRand, RewardHook};
use crate::data::nwobj::{NwObjFile, parse_file as parse_nwobj_file};
use crate::dialogue::{
    Dialogue, ProfileRegistry, TextDictionary, VoicePartMap, load_stage1_dictionary,
};
use crate::entity::{
    CharacterId, CharacterSpawn, DoorComponent, DoorSpawn, DoorState, EntityStore, WorldPosition,
};
use crate::inventory::{
    ActionsFile, BuyOutcome, CharacterInventory, EQUIP_SLOT_HELD, EquipOutcome, EquipmentBonuses,
    IdentifyOutcome, InventoryError, ItemCategory, ItemDatabase, ItemEffectEvent,
    ItemEffectRuntime, ItemEffectSnapshot, ItemId, ItemPool, ItemUseOutcome, RepairOutcome,
    SellOutcome, Shop, TradeError, UnequipOutcome, buy, identify, identify_item, load_actions_file,
    repair, repair_item, sell,
};
use crate::save::{LastTeleport, ReleaseBlock, SaveDat, SaveData};
use crate::script::parser::{
    Block, BlockKind, Expr, Script, Statement, parse_script_file, parse_script_named,
};
use crate::script::{ScriptCursor, ScriptVM, StepOutcome, Value, VmError, VmOptions};
use crate::world::{MapsTable, WorldMap, WorldSnapshot};
use action_combo::ActiveCombo;
use ai_combat::PendingActionHit;

pub use crate::inventory::{SpellEffect, SpellElement, SpellSchool};
pub use action_combo::{
    ComboButtonOutcome, ComboRunSnapshot, ComboStartError, ComboStopReason, ComboStopRecord,
    SidebarSlotOutcome,
};
pub use ai_combat::{
    CombatTargetInfo, CombatTargetState, PLAYER_ATTACK_COMMAND, PLAYER_ATTACK_RANGE,
    PLAYER_INTERACT_RANGE, PlayerAttackOutcome, PlayerInteractOutcome, TargetSelectionOutcome,
};
use audio_state::SessionAudio;
pub use config::{ScriptToggles, SessionConfig};
pub use debug::{DebugCommandOutput, DebugConsoleEffect};
pub use error::{ScriptParseIssue, SessionError};
pub use events::{ScriptErrorRecord, SessionEvent, TimerAtoms};
use host::{ActionOutcome, SessionEntityContext, SessionScriptHost};
pub use interaction::{
    ContainerItemView, ContainerRef, ContainerSlotRef, ContainerView, WORLD_INTERACT_RANGE,
    WorldInteractionOutcome, WorldTarget, WorldTargetKind,
};
pub use magic::{
    MAX_SECULORUM_BIAS, RESISTANCE_PER_SECULORUM, STATUS_ATTACK_BONUS, STATUS_DEFENSE_BONUS,
    Seculorum, SpellCastError, SpellCastOutcome, SpellPanelEntry, SpellbookState,
};
pub use presentation::{
    AmbientRecord, CameraMode, CameraState, CaptureNotification, CaptureRecord, CartState,
    ControlSpec, ControllerStackState, CreditLineRecord, DelayedControlRecord, DoveState,
    EffectRecord, EpilogueState, EquipmentTheftRecord, FadeState, FilterControlRecord,
    FilterRecord, FireRecord, HudMessage, HudMessageRecord, InlineFilterRecord, LightRadiusState,
    LiquidState, McapOverride, MessagePumpState, PresentationState, QuestEntry, QuestLog,
    ScheduledNotification, SequenceMode, SequenceState, ShopPanelState, SightTriggerRecord,
    SpecialControlRecord, SpellPanelState, SwapRecord, SwordState, TRANSITION_FADE_TICKS,
    TeleportMoveRecord, TeleportState, UiPanelState, UiToggles, WeatherCue, WeatherState,
};
pub use script_state::{
    CharsetTable, HexCompassList, HexStoneEntry, HexStoneStore, MacroEntry, MacroStore,
    ScriptMetaState,
};
pub use snapshot::{
    AiActorLinkSnapshot, AiCombatBridgeSnapshot, CharacterInventorySnapshot, EquipmentSnapshot,
    GameSnapshot, MapSummary, PendingWaitSnapshot, SaveInfo, ScriptStateSnapshot,
    SessionCharacterRef, SessionInventorySnapshot, SessionObjectRef, ShopSnapshot,
    SlotMetadataSnapshot,
};
pub use state::LoadedScript;
pub(crate) use state::ScriptHookState;
use state::{PendingScriptJob, PendingWait, SessionInventoryState, VigBlock};
pub use traversal::{
    CartView, DOOR_EXIT_FORWARD_OFFSET, DoorOutcome, MAP_ARRIVAL_FADE_TICKS, MapArrival,
    TRANSITION_INPUT_LOCK_TICKS, TraversalOutcome, check_teleport_transitions,
};

/// Small deterministic splitmix64 generator owned by the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeterministicRng {
    state: u64,
}

impl DeterministicRng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Current internal state.
    pub fn state(&self) -> u64 {
        self.state
    }

    /// Next deterministic `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Reason a visible game-over flow was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOverRequest {
    /// The player character reached zero HP outside the respawn path.
    PlayerDied,
    /// A script executed the `GameOver` command.
    ScriptGameOver,
}

/// Owned game session state.
pub struct GameSession {
    config: SessionConfig,
    maps: MapsTable,
    nwobj: NwObjFile,
    world: Option<WorldMap>,
    active_map: Option<String>,
    entities: EntityStore,
    item_db: ItemDatabase,
    items: ItemPool,
    inventory: SessionInventoryState,
    dialogue: Dialogue,
    vm: ScriptVM,
    scripts: Vec<LoadedScript>,
    vigs: Vec<VigBlock>,
    /// Transient VIG execution counts keyed by lowercase VIG name (not saved
    /// or included in snapshots).
    vig_trigger_counts: BTreeMap<String, u64>,
    script_parse_issues: Vec<ScriptParseIssue>,
    script_errors: Vec<ScriptErrorRecord>,
    global_setup_done: bool,
    levels_setups_run: BTreeSet<String>,
    loaded_script_files: BTreeSet<String>,
    current_script: Option<String>,
    player_model: Option<String>,
    messages_enabled: bool,
    remembered_ep: Option<u32>,
    pub(crate) script_hooks: ScriptHookState,
    script_meta: ScriptMetaState,
    presentation: PresentationState,
    quest_log: QuestLog,
    audio: SessionAudio,
    pending_flag_sets: Vec<(String, i64)>,
    script_index_dirty: bool,
    synced_loaded_scripts: BTreeSet<String>,
    pending_job: Option<PendingScriptJob>,
    pending_wait: Option<PendingWait>,
    /// True while `skip_cutscene` fast-forwards the suspended script and its
    /// queued capture notifications instead of aborting them (transient).
    cutscene_fast_forward: bool,
    /// Character names touched by AI/control script commands in the current
    /// or most recent script job (transient; skip cleanup set).
    pending_job_touched: BTreeSet<String>,
    /// Character names touched while `skip_cutscene` fast-forwards nested
    /// callbacks/VIGs (transient; skip cleanup set).
    cutscene_fast_forward_touched: BTreeSet<String>,
    /// Current VM variable table while the VM is temporarily moved out for a
    /// resumable script run; lets host actions read live script flags.
    active_script_variables: Option<HashMap<String, i64>>,
    /// Virtual script clock during cutscene fast-forward (does not advance the
    /// real session tick/clock/timer atoms).
    cutscene_fast_forward_clock_ms: Option<u64>,
    /// True when the most recent `skip_cutscene` could not complete normally
    /// (guard hit, loop truncation, or remaining script error).
    last_skip_cutscene_incomplete: bool,
    /// Internal fast-forward incomplete flag while a skip is running.
    cutscene_skip_incomplete: bool,
    pending_events: Vec<SessionEvent>,
    event_log: Vec<SessionEvent>,
    timers: TimerAtoms,
    script_paused: bool,
    script_logon: bool,
    script_abort: bool,
    tick: u64,
    rng: DeterministicRng,
    last_random: u64,
    ai: AiEngine,
    /// Deterministic per-actor animation state (outside `GameSnapshot` so
    /// existing replay checkpoint hashes stay stable).
    animations: AnimationRuntime,
    combat: CombatState,
    combat_rng: MsVcRand,
    /// Global level-up point counter analogous to `DAT_006b84b4`.
    skill_points: u32,
    /// Original `DAT_0355632c` player zero-HP respawn-heal switch.
    player_respawn_on_zero: bool,
    /// Original `DAT_0357dbd0` generic-death-on-player switch.
    generic_death_on_player_zero: bool,
    /// True until the window/replay consumes a player zero-HP game-over flow.
    player_death_pending: bool,
    /// True after a death request was consumed, so a held zero HP does not
    /// reopen the game-over screen every tick.
    player_death_acknowledged: bool,
    /// Recent item-use outcomes (transient; not saved).
    item_use_log: Vec<ItemUseOutcome>,
    /// Timed effects, statuses, afflictions, bombs, and item hooks (transient;
    /// not saved).
    item_effects: ItemEffectRuntime,
    /// Per-character learned spells, attuned schools, and Seculorum state
    /// (keys are lowercase character names; persisted in `s_live.json`).
    magic_books: BTreeMap<String, SpellbookState>,
    /// Last `f_ATTUNED_*` presence bitmask synced into the player's spellbook.
    /// Transient cache that avoids re-walking school spells every tick.
    synced_attuned_flags: Option<u16>,
    ai_actor_for_character: BTreeMap<CharacterId, ActorId>,
    ai_attack_log: Vec<AiAttackRequest>,
    /// Decoded `actions.dat` table when present in the data root (transient).
    actions: ActionsFile,
    /// Selected action for the next player attack (set by the action sidebar
    /// or combos; transient).
    player_selected_action: Option<i32>,
    /// Live action sidebar model (transient UI state).
    action_sidebar: crate::app::parity::ActionSidebarState,
    /// Live combo editor state (definitions persist via `MacroStore`).
    combo_editor: crate::app::parity::ComboEditorState,
    /// Active combo run, if any (transient).
    active_combo: Option<ActiveCombo>,
    /// Most recent combo stop reason for feedback/tests (transient).
    last_combo_stop: Option<ComboStopRecord>,
    /// Monotonic stop sequence used by the window.
    combo_stop_sequence: u64,
    /// Pending action-driven hits applied when the active window opens.
    pending_action_hits: BTreeMap<crate::entity::CharacterId, PendingActionHit>,
    /// Manual/app combat target selection (transient; not saved).
    combat_target_state: CombatTargetState,
    pending_rewards: Vec<RewardHook>,
    combat_event_log: Vec<CombatEvent>,
    baseline_save: Option<SaveData>,
    baseline_live_state: Option<crate::save::LiveState>,
    save_dat: SaveDat,
    last_teleport: LastTeleport,
    /// Teleport trigger rectangle tracking (transient; not saved).
    tele_tracker_initialized: bool,
    last_tele_rect: Option<String>,
    /// Remaining ticks that keep player input locked through a map/door
    /// transition (transient; not saved).
    transition_input_lock_ticks: u32,
    /// Monotonic map-arrival counter (transient; not saved).
    arrival_sequence: u64,
    /// Latest map arrival/teleport lifecycle record (transient; not saved).
    last_arrival: Option<MapArrival>,
    /// Numeric cart ID currently ridden by the player (transient).
    pub(crate) riding_cart: Option<i32>,
    /// Transient presentation discontinuity clock (never saved or snapshotted).
    presentation_discontinuity_clock: u64,
    /// Last global map/load presentation discontinuity serial.
    presentation_global_serial: u64,
    /// Last per-character position discontinuity serial.
    presentation_character_serials: BTreeMap<CharacterId, u64>,
    /// Current nearest/selected world interaction target (transient UI state).
    world_target: Option<WorldTarget>,
    /// Currently opened/searched container view (transient UI state).
    open_container: Option<ContainerView>,
    /// Entity objects removed by interaction; persisted via `s_live.json`.
    world_removed_objects: Vec<crate::save::LiveWorldObjectRemoval>,
    release: ReleaseBlock,
    last_saved_slot: Option<i32>,
    loaded_slot: Option<i32>,
    last_save_dir: Option<PathBuf>,
}

impl fmt::Debug for GameSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GameSession")
            .field("data_root", &self.config.data_root)
            .field("active_map", &self.active_map)
            .field("tick", &self.tick)
            .field("script_count", &self.scripts.len())
            .field("script_errors", &self.script_errors.len())
            .field("pending_job", &self.pending_job.is_some())
            .field("pending_wait", &self.pending_wait)
            .field("audio", &self.audio)
            .finish()
    }
}

fn shop_trade_context<'a>(
    inventory: &'a mut SessionInventoryState,
    character: &str,
    shop_id: &str,
) -> Result<(&'a mut CharacterInventory, &'a mut Shop), TradeError> {
    let character_index =
        inventory
            .find_index(character)
            .ok_or_else(|| TradeError::UnknownCharacter {
                name: character.to_owned(),
            })?;
    let shop_index = inventory
        .shop_index(shop_id)
        .ok_or_else(|| TradeError::UnknownShop {
            shop_id: shop_id.to_owned(),
        })?;
    let SessionInventoryState { characters, shops } = inventory;
    Ok((
        &mut characters[character_index].inventory,
        &mut shops[shop_index],
    ))
}

impl GameSession {
    /// Create a session from `config.data_root`.
    ///
    /// Required files: `data/maps.dat` and `data/nwobj.dat`. `data/obj.dat`
    /// and `data/iobjs.dat` load the item database when present; a missing item
    /// database yields an empty database so map/script-only fixtures work.
    /// Localization and profile files are loaded when available.
    pub fn new(config: SessionConfig) -> Result<Self, SessionError> {
        let maps = MapsTable::load(&config.data_root).map_err(SessionError::MapsTable)?;
        let nwobj_path = config.data_root.join("data").join("nwobj.dat");
        let nwobj = parse_nwobj_file(&nwobj_path).map_err(|err| SessionError::NwObj {
            path: nwobj_path.clone(),
            message: err.message,
        })?;
        let item_db = load_item_database(&config.data_root)?;
        let actions = load_actions_file(config.data_root.join("data").join("actions.dat"))
            .unwrap_or_default();
        let (dictionary, profiles) = load_dialogue_data(&config.data_root);
        let dialogue = Dialogue::with_dictionary(dictionary).with_profiles(profiles);
        let options = VmOptions {
            max_steps: config.script.max_steps,
            max_loop_iterations: config.script.max_loop_iterations,
            max_call_depth: config.script.max_call_depth,
        };
        let vm = ScriptVM::with_options(options);
        let dat_path = crate::save::save_dat_path(&config.data_root);
        let save_dat = SaveDat::read_or_default(&dat_path).unwrap_or_else(|_| SaveDat::empty());
        let rng = DeterministicRng::new(config.seed);
        let seed = config.seed;
        let ai = AiEngine::new(AiConfig {
            seed,
            ..AiConfig::default()
        });
        let combat_rng = MsVcRand::new(seed as u32);
        let audio = SessionAudio::load(&config.data_root.clone(), seed);
        let mut session = Self {
            config,
            maps,
            nwobj,
            world: None,
            active_map: None,
            entities: EntityStore::new(),
            item_db,
            items: ItemPool::new(),
            inventory: SessionInventoryState::default(),
            dialogue,
            vm,
            scripts: Vec::new(),
            vigs: Vec::new(),
            vig_trigger_counts: BTreeMap::new(),
            script_parse_issues: Vec::new(),
            script_errors: Vec::new(),
            global_setup_done: false,
            levels_setups_run: BTreeSet::new(),
            loaded_script_files: BTreeSet::new(),
            current_script: None,
            player_model: None,
            messages_enabled: true,
            remembered_ep: None,
            script_hooks: ScriptHookState::default(),
            script_meta: ScriptMetaState::default(),
            presentation: PresentationState::default(),
            quest_log: QuestLog::default(),
            audio,
            pending_flag_sets: Vec::new(),
            script_index_dirty: false,
            synced_loaded_scripts: BTreeSet::new(),
            pending_job: None,
            pending_wait: None,
            cutscene_fast_forward: false,
            pending_job_touched: BTreeSet::new(),
            cutscene_fast_forward_touched: BTreeSet::new(),
            active_script_variables: None,
            cutscene_fast_forward_clock_ms: None,
            last_skip_cutscene_incomplete: false,
            cutscene_skip_incomplete: false,
            pending_events: Vec::new(),
            event_log: Vec::new(),
            timers: TimerAtoms::default(),
            script_paused: false,
            script_logon: true,
            script_abort: false,
            tick: 0,
            rng,
            last_random: 0,
            ai,
            animations: AnimationRuntime::new(),
            combat: CombatState::new(),
            combat_rng,
            skill_points: 0,
            player_respawn_on_zero: false,
            generic_death_on_player_zero: false,
            player_death_pending: false,
            player_death_acknowledged: false,
            item_use_log: Vec::new(),
            item_effects: ItemEffectRuntime::new(),
            magic_books: BTreeMap::new(),
            synced_attuned_flags: None,
            ai_actor_for_character: BTreeMap::new(),
            ai_attack_log: Vec::new(),
            actions,
            player_selected_action: None,
            action_sidebar: {
                let mut sidebar = crate::app::parity::ActionSidebarState::new();
                sidebar.set_combos(vec!["Combo1".to_owned()]);
                sidebar
            },
            combo_editor: {
                let mut editor = crate::app::parity::ComboEditorState::default();
                editor.set_open(false);
                editor
            },
            active_combo: None,
            last_combo_stop: None,
            combo_stop_sequence: 0,
            pending_action_hits: BTreeMap::new(),
            combat_target_state: CombatTargetState::default(),
            pending_rewards: Vec::new(),
            combat_event_log: Vec::new(),
            baseline_save: None,
            baseline_live_state: None,
            save_dat,
            last_teleport: LastTeleport::new(0, ""),
            tele_tracker_initialized: false,
            last_tele_rect: None,
            transition_input_lock_ticks: 0,
            arrival_sequence: 0,
            last_arrival: None,
            riding_cart: None,
            presentation_discontinuity_clock: 0,
            presentation_global_serial: 0,
            presentation_character_serials: BTreeMap::new(),
            world_target: None,
            open_container: None,
            world_removed_objects: Vec::new(),
            release: ReleaseBlock::from_marker("*RELEASE*"),
            last_saved_slot: None,
            loaded_slot: None,
            last_save_dir: None,
        };
        session.register_nwobj_placements()?;
        if session.config.script.enabled {
            session.scan_scripts()?;
        }
        if session.config.script.enabled && session.config.script.run_global_setup {
            session.run_global_setup_once();
        }
        Ok(session)
    }

    // ------------------------------------------------------------------
    // Configuration / accessors
    // ------------------------------------------------------------------

    pub fn config(&self) -> &SessionConfig {
        &self.config
    }

    pub fn data_root(&self) -> &Path {
        &self.config.data_root
    }

    pub fn seed(&self) -> u64 {
        self.config.seed
    }

    /// Parsed `maps.dat` table.
    pub fn maps(&self) -> &MapsTable {
        &self.maps
    }

    /// Parsed `nwobj.dat` file.
    pub fn nwobj(&self) -> &NwObjFile {
        &self.nwobj
    }

    /// Active world, if a map is loaded.
    pub fn world(&self) -> Option<&WorldMap> {
        self.world.as_ref()
    }

    /// Alias for [`GameSession::world`].
    pub fn map(&self) -> Option<&WorldMap> {
        self.world.as_ref()
    }

    /// True when the active level's entry script explicitly clears weather.
    ///
    /// Every original interior level script calls
    /// `SetWeather 0 0 0 0 0 0 0 0` in `TempSetup` (or `SETUP`). This keeps
    /// weather off even when runtime weather state is absent, such as after
    /// loading an original save that has no live-state sidecar.
    pub fn active_level_clears_weather(&self) -> bool {
        let Some(level) = self.active_level() else {
            return false;
        };
        let Some(script) = self.find_script_by_stem(&level) else {
            return false;
        };
        script.script.blocks.iter().any(|block| {
            let entry_block = matches!(block.kind, BlockKind::Setup)
                || matches!(
                    &block.kind,
                    BlockKind::Vig { name, .. } if name.eq_ignore_ascii_case("tempsetup")
                );
            entry_block && statements_clear_weather(&block.body)
        })
    }

    /// True when the player's current world position is inside an original
    /// indoor trigger area from `areas.dat`.
    ///
    /// Original outdoor levels with same-map building interiors mark them with
    /// the interior ambient zone names `int` or `intwind`; `jake` also marks
    /// the house interior as `justinside`. Explicit `ext`/`outside` zones win
    /// if a boundary rectangle overlaps both.
    pub fn player_in_indoor_area(&self) -> bool {
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let Some(player) = self.entities.find_character_by_name("P") else {
            return false;
        };
        let x = i32::from(player.position.x);
        let y = i32::from(player.position.y);
        let mut indoor = false;
        let mut outdoor = false;
        for area in world.areas_at(x, y) {
            let name = area.name.trim().to_ascii_lowercase();
            match name.as_str() {
                "int" | "intwind" | "justinside" => indoor = true,
                "ext" | "outside" => outdoor = true,
                _ => {}
            }
        }
        indoor && !outdoor
    }

    /// True when weather should be suppressed for the current player location:
    /// the active level clears weather in its entry script or the player is in
    /// an original indoor area.
    pub fn player_is_indoors(&self) -> bool {
        self.active_level_clears_weather() || self.player_in_indoor_area()
    }

    /// Stable snapshot of the active map, or [`SessionError::NoMapLoaded`].
    pub fn map_snapshot(&self) -> Result<WorldSnapshot, SessionError> {
        self.world
            .as_ref()
            .map(WorldMap::snapshot)
            .ok_or(SessionError::NoMapLoaded)
    }

    /// Legacy alias for [`GameSession::map_snapshot`] retained for the
    /// world/render integration. Use [`GameSession::game_snapshot`] for the
    /// combined session snapshot.
    pub fn snapshot(&self) -> Result<WorldSnapshot, SessionError> {
        self.map_snapshot()
    }

    /// Entity store access.
    pub fn entities(&self) -> &EntityStore {
        &self.entities
    }

    /// Mutable entity store access for AI/combat hooks and tests.
    pub fn entities_mut(&mut self) -> &mut EntityStore {
        &mut self.entities
    }

    /// Item definition database.
    pub fn item_db(&self) -> &ItemDatabase {
        &self.item_db
    }

    /// Global item pool.
    pub fn items(&self) -> &ItemPool {
        &self.items
    }

    /// Mutable item pool access.
    pub fn items_mut(&mut self) -> &mut ItemPool {
        &mut self.items
    }

    /// Character inventories in deterministic insertion order.
    pub fn character_inventory(&self, name: &str) -> Option<&CharacterInventory> {
        self.inventory.find(name)
    }

    /// Mutable character inventory access.
    pub fn character_inventory_mut(&mut self, name: &str) -> Option<&mut CharacterInventory> {
        self.inventory.find_mut(name)
    }

    /// Shops owned by the session.
    pub fn shops(&self) -> &[Shop] {
        &self.inventory.shops
    }

    /// Mutable shop access.
    pub fn shops_mut(&mut self) -> &mut [Shop] {
        &mut self.inventory.shops
    }

    /// Add an empty shop when it is not already present.
    pub fn add_shop(&mut self, id: &str) -> usize {
        self.inventory.ensure_shop(id)
    }

    /// Buy `quantity` units of `object_id` for `character` from `shop_id`.
    pub fn shop_buy(
        &mut self,
        character: &str,
        shop_id: &str,
        object_id: &str,
        quantity: u32,
    ) -> Result<BuyOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        buy(
            character_inventory,
            shop,
            items,
            item_db,
            object_id,
            quantity,
        )
    }

    /// Sell `quantity` units of `object_id` from `character` to `shop_id`.
    pub fn shop_sell(
        &mut self,
        character: &str,
        shop_id: &str,
        object_id: &str,
        quantity: u32,
    ) -> Result<SellOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        sell(
            character_inventory,
            shop,
            items,
            item_db,
            object_id,
            quantity,
        )
    }

    /// Repair `object_id` for `character` at `shop_id`.
    pub fn shop_repair(
        &mut self,
        character: &str,
        shop_id: &str,
        object_id: &str,
    ) -> Result<RepairOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        repair(character_inventory, shop, items, item_db, object_id)
    }

    /// Identify `object_id` for `character` at `shop_id`.
    pub fn shop_identify(
        &mut self,
        character: &str,
        shop_id: &str,
        object_id: &str,
    ) -> Result<IdentifyOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        identify(character_inventory, shop, items, item_db, object_id)
    }

    /// Repair one specific backpack item instance for `character` at `shop_id`.
    pub fn shop_repair_item(
        &mut self,
        character: &str,
        shop_id: &str,
        item: ItemId,
    ) -> Result<RepairOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        repair_item(character_inventory, shop, items, item_db, item)
    }

    /// Identify one specific backpack item instance for `character` at `shop_id`.
    pub fn shop_identify_item(
        &mut self,
        character: &str,
        shop_id: &str,
        item: ItemId,
    ) -> Result<IdentifyOutcome, TradeError> {
        let GameSession {
            inventory,
            items,
            item_db,
            ..
        } = self;
        let (character_inventory, shop) = shop_trade_context(inventory, character, shop_id)?;
        identify_item(character_inventory, shop, items, item_db, item)
    }

    /// Consume the active `ShopPanel` request and mark it inactive.
    pub fn take_shop_panel_request(&mut self) -> Option<ShopPanelState> {
        let panel = self.presentation.shop_panel.as_mut()?;
        if !panel.active {
            return None;
        }
        let request = panel.clone();
        panel.active = false;
        Some(request)
    }

    /// Equip an item into a character's matching equipment slot.
    ///
    /// Armor/accessory definitions use the verified T32 slot map. Weapons do
    /// not use T32: they are placed in the held/drawn pointers (`+0x174` and
    /// `+0x178`) and the returned outcome uses [`EQUIP_SLOT_HELD`] as its slot.
    pub fn equip_item(
        &mut self,
        character: &str,
        item: ItemId,
    ) -> Result<EquipOutcome, SessionError> {
        if self.inventory.find(character).is_none() {
            return Err(SessionError::MissingEntity {
                name: character.to_owned(),
            });
        }
        let def_ref = self.items.get_active(item)?.def_ref;
        let category = self.item_db.require(def_ref)?.category;
        let entry =
            self.inventory
                .find_mut(character)
                .ok_or_else(|| SessionError::MissingEntity {
                    name: character.to_owned(),
                })?;
        if category == ItemCategory::Weapon {
            let previous = entry.equipment.held;
            entry.equipment.make_held(Some(item));
            entry.equipment.sync_equipped_mirror();
            let displaced = if previous == Some(item) {
                None
            } else {
                previous
            };
            return Ok(EquipOutcome {
                slot: EQUIP_SLOT_HELD,
                equipped: item,
                displaced,
            });
        }
        let outcome = entry.equipment.equip(&self.items, &self.item_db, item)?;
        Ok(outcome)
    }

    /// Remove an item from the equipment slots and held/left-hand pointers.
    pub fn unequip_item(
        &mut self,
        character: &str,
        item: ItemId,
    ) -> Result<UnequipOutcome, SessionError> {
        let entry =
            self.inventory
                .find_mut(character)
                .ok_or_else(|| SessionError::MissingEntity {
                    name: character.to_owned(),
                })?;
        Ok(entry.equipment.unequip_item_all(item))
    }

    /// Drop an item from a character's backpack or equipment to the current
    /// map (`LooseOb` behavior: removed from the container, equipment
    /// references cleared, tagged with the active map).
    pub fn drop_item(&mut self, character: &str, item: ItemId) -> Result<bool, SessionError> {
        let index =
            self.inventory
                .find_index(character)
                .ok_or_else(|| SessionError::MissingEntity {
                    name: character.to_owned(),
                })?;
        let mut changed = false;
        {
            let GameSession {
                items, inventory, ..
            } = self;
            let entry =
                inventory
                    .characters
                    .get_mut(index)
                    .ok_or_else(|| SessionError::MissingEntity {
                        name: character.to_owned(),
                    })?;
            let has_reference = entry.inventory.equipment.held == Some(item)
                || entry.inventory.equipment.equipped_mirror == Some(item)
                || entry.inventory.equipment.left_hand == Some(item)
                || entry
                    .inventory
                    .equipment
                    .slots
                    .iter()
                    .any(|slot| *slot == Some(item));
            match entry.inventory.backpack.remove_item_recursive(items, item) {
                Ok(_) => changed = true,
                Err(InventoryError::ItemNotInInventory { .. }) => {}
                Err(error) => return Err(error.into()),
            }
            if has_reference {
                entry.inventory.equipment.clear_item_references(item);
                changed = true;
            }
        }
        if !changed {
            return Err(SessionError::Inventory(
                InventoryError::ItemNotInInventory { item },
            ));
        }
        let map_tag = self.active_level().unwrap_or_default();
        let instance = self.items.get_mut(item)?;
        instance.tag = map_tag;
        instance.slot_index = 0;
        Ok(true)
    }

    /// Mark an item examined (`+0x49` bit `0x08`) and return its identified
    /// description key when available.
    pub fn examine_item(&mut self, character: &str, item: ItemId) -> Result<String, SessionError> {
        if self.inventory.find_index(character).is_none() {
            return Err(SessionError::MissingEntity {
                name: character.to_owned(),
            });
        }
        let instance = self.items.get_mut(item)?;
        instance.set_examined(true);
        let def = self.item_db.get(instance.def_ref);
        Ok(def
            .map(|def| def.identified_desc_key.trim().to_owned())
            .unwrap_or_default())
    }

    /// Live equipment bonuses for a character (armor regions, ring stats,
    /// weapon bonus).
    pub fn equipment_bonuses(&self, character: &str) -> Result<EquipmentBonuses, SessionError> {
        let entry = self
            .inventory
            .find(character)
            .ok_or_else(|| SessionError::MissingEntity {
                name: character.to_owned(),
            })?;
        Ok(entry.equipment.bonuses(&self.items, &self.item_db)?)
    }

    /// Make an item the character's held (`+0x174`) item.
    pub fn hold_item(&mut self, character: &str, item: Option<ItemId>) -> Result<(), SessionError> {
        let entry =
            self.inventory
                .find_mut(character)
                .ok_or_else(|| SessionError::MissingEntity {
                    name: character.to_owned(),
                })?;
        entry.equipment.make_held(item);
        Ok(())
    }

    /// Use an item from a character's backpack using the verified
    /// `actions.dat` action mapping (IDs `0..=81`).
    ///
    /// Consumption follows the action spec (stack decrement/delete or wand
    /// charge). Immediate HP heals clamp to max HP; immediate mana adds/drains
    /// on `secondary[0]` (clamped to the `i16` range). Timed effect counts,
    /// status names, bomb/spell/message/hook labels are returned in the
    /// outcome and logged; timed effects, timed damage/bombs, and scroll/wand
    /// spell world effects run through the session item-effect and combat
    /// pipelines.
    pub fn use_item(
        &mut self,
        character: &str,
        object_id: &str,
    ) -> Result<Option<ItemUseOutcome>, SessionError> {
        self.cancel_combo_if_active(ComboStopReason::NewAction);
        self.use_item_internal(character, object_id)
    }

    pub(crate) fn use_item_internal(
        &mut self,
        character: &str,
        object_id: &str,
    ) -> Result<Option<ItemUseOutcome>, SessionError> {
        let index =
            self.inventory
                .find_index(character)
                .ok_or_else(|| SessionError::MissingEntity {
                    name: character.to_owned(),
                })?;
        let outcome =
            {
                let GameSession {
                    item_db,
                    items,
                    inventory,
                    ..
                } = self;
                let entry = inventory.characters.get_mut(index).ok_or_else(|| {
                    SessionError::MissingEntity {
                        name: character.to_owned(),
                    }
                })?;
                entry
                    .inventory
                    .use_backpack_item(items, item_db, object_id)?
            };
        let Some(outcome) = outcome else {
            return Ok(None);
        };
        let mut acid_event = None;
        if outcome.applied {
            let spec = outcome.spec;
            if let Ok(entity) = self.entities.character_by_name_mut(character) {
                if spec.hp_restore > 0 && entity.is_alive() {
                    let max_hp = i32::from(entity.max_hp).max(0);
                    let next =
                        (i32::from(entity.hp) + i32::from(spec.hp_restore)).clamp(0, max_hp) as i16;
                    entity.set_hp(next);
                }
                let mana_delta = i32::from(spec.mana_restore) - i32::from(spec.mana_drain);
                if mana_delta != 0 {
                    let next = i32::from(entity.secondary[0]) + mana_delta;
                    entity.secondary[0] =
                        next.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                }
                if spec.acid_damage > 0 && entity.is_alive() {
                    let next = (i32::from(entity.hp) - i32::from(spec.acid_damage)).max(0) as i16;
                    entity.set_hp(next);
                    acid_event = Some(ItemEffectEvent::AcidDamage {
                        owner: character.to_owned(),
                        amount: i32::from(spec.acid_damage),
                        hp_after: i32::from(next),
                    });
                }
            }
            let events = self.item_effects.apply_item_use(character, &spec);
            if let Some(event) = acid_event {
                self.item_effects.record(&event);
                self.pending_events.push(SessionEvent::ItemEffect(event));
            }
            let mut world_spells = Vec::new();
            for event in events {
                if let ItemEffectEvent::SpellCast {
                    owner,
                    spell,
                    source,
                } = &event
                    && (source.eq_ignore_ascii_case("scroll")
                        || source.eq_ignore_ascii_case("wand"))
                {
                    world_spells.push((owner.clone(), spell.clone()));
                }
                self.pending_events.push(SessionEvent::ItemEffect(event));
            }
            for (owner, spell) in world_spells {
                self.apply_item_spell_world_effect(&owner, &spell);
            }
            if spec.key_door.is_some() {
                let _ = self.handle_key_door_hook(character, spec.object_id);
            }
        }
        if self.item_use_log.len() >= 64 {
            let drain = self.item_use_log.len() - 63;
            self.item_use_log.drain(0..drain);
        }
        self.item_use_log.push(outcome.clone());
        Ok(Some(outcome))
    }

    /// Recent item-use outcomes (transient; not part of save data).
    pub fn item_use_log(&self) -> &[ItemUseOutcome] {
        &self.item_use_log
    }

    /// Mutable runtime state for timed effects, statuses, afflictions, bombs,
    /// and item-use hook events.
    pub fn item_effects(&self) -> &ItemEffectRuntime {
        &self.item_effects
    }

    /// Mutable access to the transient item-effect runtime.
    pub fn item_effects_mut(&mut self) -> &mut ItemEffectRuntime {
        &mut self.item_effects
    }

    /// Read-only snapshot of the item-effect runtime.
    pub fn item_effect_snapshot(&self) -> ItemEffectSnapshot {
        self.item_effects.snapshot()
    }

    /// Dialogue state.
    pub fn dialogue(&self) -> &Dialogue {
        &self.dialogue
    }

    /// Mutable dialogue state.
    pub fn dialogue_mut(&mut self) -> &mut Dialogue {
        &mut self.dialogue
    }

    /// Dialogue view snapshot.
    pub fn dialogue_view(&self) -> crate::dialogue::DialogueView {
        self.dialogue.view()
    }

    /// Recent in-memory dialogue lines (QoL history; not part of simulation
    /// snapshots or save data).
    pub fn dialogue_history(&self) -> &[crate::dialogue::DialogueHistoryEntry] {
        self.dialogue.history()
    }

    /// Clear the in-memory dialogue history.
    pub fn clear_dialogue_history(&mut self) {
        self.dialogue.clear_history();
    }

    /// Script VM access.
    pub fn vm(&self) -> &ScriptVM {
        &self.vm
    }

    /// Loaded parsed scripts in deterministic file-name order.
    pub fn scripts(&self) -> &[LoadedScript] {
        &self.scripts
    }

    pub fn script_count(&self) -> usize {
        self.scripts.len()
    }

    /// Parse diagnostics captured during script scanning (empty in strict mode
    /// unless `allow_parse_errors` is enabled). Also check
    /// [`GameSession::script_parse_issue_count`].
    pub fn script_parse_issues(&self) -> &[ScriptParseIssue] {
        &self.script_parse_issues
    }

    pub fn script_parse_issue_count(&self) -> usize {
        self.script_parse_issues.len()
    }

    /// Recorded script execution errors.
    pub fn script_errors(&self) -> &[ScriptErrorRecord] {
        &self.script_errors
    }

    pub fn clear_script_errors(&mut self) {
        self.script_errors.clear();
    }

    /// Transient VIG execution counts keyed by lowercase VIG name.
    pub fn vig_trigger_counts(&self) -> &BTreeMap<String, u64> {
        &self.vig_trigger_counts
    }

    /// Clear transient VIG execution counts.
    pub fn clear_vig_trigger_counts(&mut self) {
        self.vig_trigger_counts.clear();
    }

    fn record_vig_trigger(&mut self, name: &str) {
        let count = self
            .vig_trigger_counts
            .entry(name.to_ascii_lowercase())
            .or_insert(0);
        *count = count.saturating_add(1);
    }

    /// Pending session events not yet drained into the event log.
    pub fn pending_events(&self) -> &[SessionEvent] {
        &self.pending_events
    }

    /// Take the pending events queue.
    pub fn take_pending_events(&mut self) -> Vec<SessionEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Drained event log (bounded).
    pub fn events(&self) -> &[SessionEvent] {
        &self.event_log
    }

    /// Timer atoms computed on the most recent tick.
    pub fn timer_atoms(&self) -> TimerAtoms {
        self.timers
    }

    /// Current script flags/variables (`CFlags`), sorted by lowercase name.
    pub fn flags(&self) -> BTreeMap<String, i16> {
        self.vm
            .variables()
            .iter()
            .map(|(name, value)| (name.clone(), *value as i16))
            .collect()
    }

    /// Flag value by case-insensitive name.
    pub fn flag(&self, name: &str) -> Option<i16> {
        self.vm
            .variables()
            .get(&name.to_ascii_lowercase())
            .map(|value| *value as i16)
    }

    /// Set or replace a flag value.
    pub fn set_flag(&mut self, name: &str, value: i16) {
        self.vm.set_variable(name, i64::from(value));
    }

    /// Remove a flag if present.
    pub fn remove_flag(&mut self, name: &str) {
        self.vm.remove_variable(name);
    }

    /// Current save slot metadata table.
    pub fn slot_metadata(&self, slot: usize) -> Option<&crate::save::SlotRecord> {
        self.save_dat.record(slot)
    }

    /// Last saved directory, when any.
    pub fn last_save_dir(&self) -> Option<&Path> {
        self.last_save_dir.as_deref()
    }

    /// `CAM` section from the loaded/saved baseline when it belongs to the
    /// active map. Returns `None` when no baseline save exists, no map is
    /// loaded, or the active map differs from the baseline save's area.
    pub fn loaded_camera_section(&self) -> Option<crate::save::CameraSection> {
        let save = self.baseline_save.as_ref()?;
        let world = self.world.as_ref()?;
        let area = save.main.header.area.as_str();
        if !area.is_empty() && !world.entry().level.eq_ignore_ascii_case(area) {
            return None;
        }
        Some(save.main.camera.clone())
    }

    /// Combined read-only snapshot.
    pub fn game_snapshot(&self) -> GameSnapshot {
        snapshot::build_game_snapshot(self)
    }

    /// Transient global presentation discontinuity serial (map loads/resets).
    /// Not part of saves, snapshots, or deterministic replay hashes.
    pub fn presentation_discontinuity_serial(&self) -> u64 {
        self.presentation_global_serial
    }

    /// Transient per-character position discontinuity serial (teleports,
    /// placements, cart boarding, load). Not saved or snapshotted.
    pub fn character_discontinuity_serial(&self, character_id: CharacterId) -> u64 {
        self.presentation_character_serials
            .get(&character_id)
            .copied()
            .unwrap_or(0)
    }

    fn next_presentation_discontinuity(&mut self) -> u64 {
        self.presentation_discontinuity_clock =
            self.presentation_discontinuity_clock.wrapping_add(1);
        if self.presentation_discontinuity_clock == 0 {
            self.presentation_discontinuity_clock = 1;
        }
        self.presentation_discontinuity_clock
    }

    /// Mark one character's visual position as discontinuous from the prior
    /// tick so presentation interpolation snaps instead of sliding.
    pub(crate) fn mark_character_discontinuity(&mut self, character_id: CharacterId) {
        let serial = self.next_presentation_discontinuity();
        self.presentation_character_serials
            .insert(character_id, serial);
    }

    /// Mark a map load/reset as a global visual discontinuity.
    pub(crate) fn mark_global_presentation_discontinuity(&mut self) {
        let serial = self.next_presentation_discontinuity();
        self.presentation_global_serial = serial;
    }

    /// Session-owned presentation and script world state.
    pub fn presentation(&self) -> &PresentationState {
        &self.presentation
    }

    /// Queue a transient HUD message from a non-script feedback path (for
    /// example a windowed attack or save result). The message expires after
    /// `duration_ticks` session ticks and does not emit `SessionEvent::Message`
    /// or touch the script message history.
    pub fn push_hud_message(&mut self, text: impl Into<String>, duration_ticks: u32) {
        self.presentation.hud_messages.push(HudMessage {
            text: text.into(),
            duration: None,
            remaining_ticks: Some(duration_ticks.max(1)),
        });
        if self.presentation.hud_messages.len() > 64 {
            let drain = self.presentation.hud_messages.len() - 64;
            self.presentation.hud_messages.drain(0..drain);
        }
    }

    /// Start a scripted or windowed fade from the current level to `target`.
    /// Progress advances through session ticks or [`Self::advance_fade_clock`].
    pub fn start_fade(&mut self, target: i32, duration_ticks: u32) {
        self.presentation.fade.start(target, duration_ticks);
    }

    /// Restart a fade from an explicit opacity level (used for transition
    /// fade-ins from opaque black).
    pub fn restart_fade(&mut self, from: i32, target: i32, duration_ticks: u32) {
        self.presentation
            .fade
            .restart_from(from, target, duration_ticks);
    }

    /// Advance only the fade clock by one tick. Windowed transition pauses use
    /// this instead of a full simulation tick while screens are open.
    pub fn advance_fade_clock(&mut self) {
        self.presentation.fade.tick();
    }

    /// Typed quest log entries (`QLAdd` / `QLRemove` / `QLDelete`).
    pub fn quest_log(&self) -> &QuestLog {
        &self.quest_log
    }

    /// Typed script bookkeeping (macros, hex stones, compass, charsets,
    /// profile flags).
    pub fn script_meta(&self) -> &ScriptMetaState {
        &self.script_meta
    }

    /// Typed macro entries (`CHAR_MACRO_MAN`).
    pub fn macros(&self) -> &MacroStore {
        &self.script_meta.macros
    }

    /// Typed hex stone entries (`HEX_STONE`).
    pub fn hex_stones(&self) -> &HexStoneStore {
        &self.script_meta.hex_stones
    }

    /// Typed hex compass entries (`HEXCOMPLIST`).
    pub fn hex_compass(&self) -> &HexCompassList {
        &self.script_meta.hex_compass
    }

    /// Typed character set map (`CHARSET`).
    pub fn charsets(&self) -> &CharsetTable {
        &self.script_meta.charsets
    }

    /// Session audio engine (headless `NullSoundBackend`).
    pub fn audio(&self) -> &AudioEngine<NullSoundBackend> {
        self.audio.engine()
    }

    /// Mutable audio engine access for tests and embedding.
    pub fn audio_mut(&mut self) -> &mut AudioEngine<NullSoundBackend> {
        self.audio.engine_mut()
    }

    /// Audio engine snapshot.
    pub fn audio_snapshot(&self) -> AudioSnapshot {
        self.audio.snapshot()
    }

    /// Recent audio engine events drained into the session log.
    pub fn audio_events(&self) -> &[AudioEvent] {
        self.audio.events()
    }

    /// Parsed `wavs.dat` table (empty when unavailable).
    pub fn audio_wav_table(&self) -> &WavTable {
        self.audio.wavs()
    }

    /// Parsed `wsfx.dat` table (empty when unavailable).
    pub fn audio_wsfx_table(&self) -> &WsfxTable {
        self.audio.wsfx()
    }

    /// Current session clock in milliseconds (100 ms per simulation tick).
    pub fn clock_ms(&self) -> u64 {
        self.tick.saturating_mul(TimerAtoms::TICK_MILLIS)
    }

    /// Script time source. During cutscene fast-forward this is the virtual
    /// fast-forward clock and does not change the real session tick/clock.
    pub(crate) fn script_clock_ms(&self) -> u64 {
        self.cutscene_fast_forward_clock_ms
            .unwrap_or_else(|| self.clock_ms())
    }

    /// True when the last skip hit a guard, loop truncation, or script error.
    pub fn last_skip_cutscene_incomplete(&self) -> bool {
        self.last_skip_cutscene_incomplete
    }

    /// Convert a script `Wait <n>` argument to milliseconds using the decoded
    /// `n * 0.0015` seconds multiplier from `_DAT_00709bf0`.
    pub fn wait_duration_ms(n: i64) -> u64 {
        if n <= 0 {
            return 0;
        }
        ((n as u64).saturating_mul(3).saturating_add(1)) / 2
    }

    /// Report that `character` now sees the player. Completes attached
    /// `CompletesOnSightOfPlayer` filters, matching filter/control wrappers,
    /// inline filters and sight-trigger wrappers.
    pub fn notify_sight_of_player(&mut self, character: &str) -> bool {
        let key = character.to_ascii_lowercase();
        let changed = self.presentation.sight_of_player.insert(key.clone());
        let mut completions = Vec::new();
        let mut flags = Vec::new();
        for filter in &mut self.presentation.filters {
            if filter.active
                && filter.character.eq_ignore_ascii_case(character)
                && filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
            {
                filter.active = false;
                filter.completed = true;
                completions.push(filter.character.clone());
            }
        }
        for control in &mut self.presentation.filter_controls {
            if control.active && control.character.eq_ignore_ascii_case(character) {
                control.active = false;
                control.completed = true;
                control.requires_sight_of_player = false;
                if let Some(flag) = control.flag.clone() {
                    flags.push(flag);
                }
            }
        }
        for flag in flags {
            self.queue_flag_set(&flag, 0);
        }
        let triggered = self.apply_sight_triggers_for(&key);
        self.apply_pending_flag_sets();
        changed || !completions.is_empty() || triggered
    }

    /// Apply sight-trigger wrappers for one lowercase character key.
    /// Returns true when at least one trigger fired.
    pub(crate) fn apply_sight_triggers_for(&mut self, character_key: &str) -> bool {
        let mut fired = Vec::new();
        for (index, trigger) in self.presentation.sight_triggers.iter_mut().enumerate() {
            if !trigger.triggered && trigger.character.eq_ignore_ascii_case(character_key) {
                trigger.triggered = true;
                trigger.trigger_count = trigger.trigger_count.saturating_add(1);
                fired.push((
                    index,
                    trigger.character.clone(),
                    trigger.subcommand.clone(),
                    trigger.args.clone(),
                ));
            }
        }
        if fired.is_empty() {
            return false;
        }
        for (index, character, subcommand, args) in fired {
            let mut applied = false;
            match subcommand.to_ascii_lowercase().as_str() {
                "setscriptflagcontrol" => {
                    if let Some(flag) = args.first() {
                        self.queue_flag_set(flag, 0);
                        applied = true;
                    }
                }
                "popcontrol" => {
                    self.pop_control_stack(&character);
                    applied = true;
                }
                other => {
                    applied = self.trigger_ai_attack_on_sight(&character, other);
                }
            }
            if let Some(trigger) = self.presentation.sight_triggers.get_mut(index) {
                trigger.applied = applied;
            }
        }
        true
    }

    pub(crate) fn pop_control_stack(&mut self, character: &str) {
        let key = character.to_ascii_lowercase();
        let frame = self
            .presentation
            .controller_stacks
            .get_mut(&key)
            .and_then(|stack| {
                stack.pop_count = stack.pop_count.saturating_add(1);
                stack.frames.pop()
            });
        if let Some(frame) = frame {
            if frame.is_empty() {
                self.presentation.pending_control_sequences.remove(&key);
            } else {
                self.presentation
                    .pending_control_sequences
                    .insert(key, frame);
            }
        }
    }

    /// Clear the reported sight-of-player state for a character.
    pub fn clear_sight_of_player(&mut self, character: &str) {
        self.presentation
            .sight_of_player
            .remove(&character.to_ascii_lowercase());
    }

    pub(crate) fn queue_flag_set(&mut self, name: &str, value: i64) {
        self.pending_flag_sets
            .push((name.to_ascii_lowercase(), i64::from(value as i16)));
    }

    pub(crate) fn apply_pending_flag_sets(&mut self) {
        if self.pending_flag_sets.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.pending_flag_sets);
        for (name, value) in pending {
            self.vm.set_variable(&name, value);
        }
    }

    pub(crate) fn mark_script_index_dirty(&mut self) {
        self.script_index_dirty = true;
    }

    /// Snapshot of the live script variable table for host actions.
    pub(crate) fn active_script_variables_snapshot(&self) -> HashMap<String, i64> {
        self.active_script_variables
            .clone()
            .unwrap_or_else(|| self.vm.variables().clone())
    }

    /// Record a character whose AI/control state the current script job
    /// touched so cutscene skip cleanup can release its controllers.
    pub(crate) fn note_script_touched_character(&mut self, name: &str) {
        if !self.cutscene_fast_forward && self.active_script_variables.is_none() {
            return;
        }
        let key = name.to_ascii_lowercase();
        self.pending_job_touched.insert(key.clone());
        if self.cutscene_fast_forward {
            self.cutscene_fast_forward_touched.insert(key);
        }
    }

    pub(crate) fn rebuild_script_index_if_dirty(&mut self) {
        self.sync_script_index_for_active_map();
    }

    /// Keep the VM block table limited to the currently loaded scripts:
    /// global helper scripts plus the active level script. Other map scripts
    /// stay parsed in `scripts` for inspection/loading but do not register VIGs
    /// until their map is loaded.
    pub(crate) fn sync_script_index_for_active_map(&mut self) {
        let active_level = self.active_level();
        let level_file = active_level.as_deref().and_then(|level| {
            self.find_script_by_stem(level)
                .map(|script| script.file_name.clone())
        });
        let mut changed = self.script_index_dirty;
        if active_level.is_some() {
            let level_scripts: Vec<String> = self
                .loaded_script_files
                .iter()
                .filter(|file| self.is_level_script_file(file))
                .cloned()
                .collect();
            for file in level_scripts {
                if level_file
                    .as_deref()
                    .is_none_or(|wanted| !wanted.eq_ignore_ascii_case(&file))
                {
                    self.loaded_script_files.remove(&file);
                    changed = true;
                }
            }
            if let Some(file) = level_file {
                let already_loaded = self
                    .loaded_script_files
                    .iter()
                    .any(|loaded| loaded.eq_ignore_ascii_case(&file));
                if !already_loaded && self.loaded_script_files.insert(file) {
                    changed = true;
                }
            }
        }
        if changed || self.synced_loaded_scripts != self.loaded_script_files {
            self.script_index_dirty = false;
            self.rebuild_script_index();
        }
    }

    fn is_level_script_file(&self, file_name: &str) -> bool {
        Path::new(file_name)
            .file_stem()
            .and_then(|value| value.to_str())
            .is_some_and(|stem| self.maps.resolve(stem).is_some())
    }

    // ------------------------------------------------------------------
    // Tick / RNG
    // ------------------------------------------------------------------

    /// Number of completed session ticks.
    pub fn tick_count(&self) -> u64 {
        self.tick
    }

    /// Current deterministic RNG state.
    pub fn rng_state(&self) -> u64 {
        self.rng.state()
    }

    /// Last value returned by the session RNG.
    pub fn last_random(&self) -> u64 {
        self.last_random
    }

    /// AI engine access.
    pub fn ai(&self) -> &AiEngine {
        &self.ai
    }

    /// Mutable AI engine access for tests and external hooks.
    pub fn ai_mut(&mut self) -> &mut AiEngine {
        &mut self.ai
    }

    /// Combat state access.
    pub fn combat(&self) -> &CombatState {
        &self.combat
    }

    /// Mutable combat state access for tests and external hooks.
    pub fn combat_mut(&mut self) -> &mut CombatState {
        &mut self.combat
    }

    /// Current combat RNG state.
    pub fn combat_rng_state(&self) -> u32 {
        self.combat_rng.state()
    }

    /// Pending reward hooks drained from combat events.
    pub fn pending_rewards(&self) -> &[RewardHook] {
        &self.pending_rewards
    }

    /// Take pending reward hooks, leaving the list empty.
    pub fn take_pending_rewards(&mut self) -> Vec<RewardHook> {
        std::mem::take(&mut self.pending_rewards)
    }

    /// Recent combat events drained into the session event stream.
    pub fn recent_combat_events(&self) -> &[CombatEvent] {
        &self.combat_event_log
    }

    /// Global level-up point counter (`DAT_006b84b4` analogue), credited by
    /// `EP_LEVEL_UP_POINTS` per `AwardEP` level gain.
    pub fn skill_points(&self) -> u32 {
        self.skill_points
    }

    /// Original `DAT_0355632c` switch: restore max HP on player zero HP.
    pub fn player_respawn_on_zero(&self) -> bool {
        self.player_respawn_on_zero
    }

    /// Set the player zero-HP respawn-heal switch.
    pub fn set_player_respawn_on_zero(&mut self, enabled: bool) {
        self.player_respawn_on_zero = enabled;
    }

    /// Original `DAT_0357dbd0` switch: let the player use generic death cleanup.
    pub fn generic_death_on_player_zero(&self) -> bool {
        self.generic_death_on_player_zero
    }

    /// Set the generic-death-on-player switch.
    pub fn set_generic_death_on_player_zero(&mut self, enabled: bool) {
        self.generic_death_on_player_zero = enabled;
    }

    /// Apply a character panel commit to the live player character.
    ///
    /// `stats` is the final five-stat array in `CharacterStat::ALL` order
    /// (Combat, Strength, Speed, Magic, Health) and `remaining_points` is the
    /// unspent point total that carries forward. Already committed stats can
    /// only stay the same or increase, and the point arithmetic must match
    /// `skill_points - spent`.
    pub fn apply_character_advancement(
        &mut self,
        stats: [u16; 5],
        remaining_points: u32,
    ) -> Result<(), SessionError> {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Err(SessionError::MissingEntity {
                name: "P".to_owned(),
            });
        };
        let old = player.panel_stats();
        let mut spent = 0u32;
        for (index, (&new, &previous)) in stats.iter().zip(old.iter()).enumerate() {
            if new < previous {
                return Err(SessionError::InvalidState(format!(
                    "character stat {index} cannot be reduced below its locked value"
                )));
            }
            spent = spent.saturating_add(u32::from(new - previous));
        }
        if spent > self.skill_points {
            return Err(SessionError::InvalidState(format!(
                "character advancement spent {spent} points but only {} are available",
                self.skill_points
            )));
        }
        let expected_remaining = self.skill_points - spent;
        if remaining_points != expected_remaining {
            return Err(SessionError::InvalidState(format!(
                "character advancement carry-forward {remaining_points} does not match {expected_remaining}"
            )));
        }
        let player_id = player.id;
        if let Ok(character) = self.entities.character_mut(player_id) {
            character.set_panel_stats(stats);
        }
        self.skill_points = remaining_points;
        self.sync_ai_from_entities();
        Ok(())
    }

    /// True when the player `P` exists and has zero HP or the dead flag.
    pub fn player_is_dead(&self) -> bool {
        self.entities
            .find_character_by_name("P")
            .is_some_and(|player| player.is_dead())
    }

    /// True when the current player entity is alive.
    pub fn player_is_alive(&self) -> bool {
        self.entities
            .find_character_by_name("P")
            .is_some_and(|player| player.is_alive())
    }

    /// Consume a pending visible game-over request.
    ///
    /// A player zero-HP death is acknowledged once so the UI opens one
    /// game-over prompt. A script `GameOver` command clears its epilogue flag
    /// when consumed so it cannot re-trigger every tick.
    pub fn take_game_over_request(&mut self) -> Option<GameOverRequest> {
        if !self.player_death_pending && self.player_is_dead() && !self.player_death_acknowledged {
            self.player_death_pending = true;
        }
        if self.player_death_pending {
            self.player_death_pending = false;
            self.player_death_acknowledged = true;
            self.combat_target_state.clear();
            return Some(GameOverRequest::PlayerDied);
        }
        if self.presentation.epilogue.game_over_requested {
            self.presentation.epilogue.game_over_requested = false;
            self.combat_target_state.clear();
            return Some(GameOverRequest::ScriptGameOver);
        }
        None
    }

    /// Clear game-over request flags and epilogue request state.
    pub fn clear_game_over_state(&mut self) {
        self.player_death_pending = false;
        self.presentation.epilogue.game_over_requested = false;
        self.presentation.epilogue.active = false;
    }

    /// Restore the player to a safe alive state after death or a game-over
    /// prompt: max HP, cleared death/combat state, cleared game-over flags.
    pub fn respawn_player(&mut self) -> bool {
        let Some(player_id) = self
            .entities
            .find_character_by_name("P")
            .map(|player| player.id)
        else {
            self.clear_game_over_state();
            return false;
        };
        let max_hp = self
            .entities
            .find_character(player_id)
            .map(|player| player.max_hp.max(1))
            .unwrap_or(1);
        if let Ok(character) = self.entities.character_mut(player_id) {
            character.set_hp(max_hp);
            character.ai.target = None;
            character.ai.movement_target = None;
        }
        self.combat.clear_actor(player_id.0);
        self.combat_target_state.clear();
        if let Some(actor_id) = self.ai_actor_for_character.get(&player_id).copied() {
            let _ = self.ai.clear_controllers(actor_id);
            let _ = self.ai.set_target(actor_id, None);
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.velocity = WorldPoint::ZERO;
                actor.target = None;
                actor.alive = true;
            }
        }
        self.animations.clear_death(player_id);
        self.clear_game_over_state();
        self.player_death_acknowledged = false;
        self.mark_character_discontinuity(player_id);
        self.sync_ai_from_entities();
        true
    }

    /// Resolve the game-over prompt's Retry action. Dead players respawn;
    /// script-triggered game-over flags clear back to safe gameplay state.
    pub fn retry_after_game_over(&mut self) -> bool {
        let was_dead = self.player_is_dead();
        let resolved = if was_dead {
            self.respawn_player()
        } else {
            self.clear_game_over_state();
            self.player_death_acknowledged = false;
            self.player_death_pending = false;
            true
        };
        if self.cutscene_active() {
            let _ = self.skip_cutscene();
        }
        self.presentation.light_radii = LightRadiusState::default();
        resolved
    }

    /// Set the pending death flag when the player entity is at zero HP.
    pub(crate) fn sync_player_death_state(&mut self) {
        if self.player_is_dead() {
            if !self.player_death_acknowledged {
                self.player_death_pending = true;
            }
        } else {
            self.player_death_pending = false;
            self.player_death_acknowledged = false;
        }
    }

    /// Advance the session by one deterministic tick.
    ///
    /// Tick order: input/dialogue waits/choice state, AI update and attack
    /// bridge, combat timers/events, entity tick, script VIG polling/message
    /// dispatch, and event collection.
    pub fn tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.transition_input_lock_ticks = self.transition_input_lock_ticks.saturating_sub(1);
        self.last_random = self.rng.next_u64();
        self.timers = TimerAtoms::for_tick(self.tick);
        // 0. Audio clock and fade/camera presentation clocks.
        self.audio.advance(TimerAtoms::TICK_MILLIS);
        self.sync_script_index_for_active_map();
        let expired_captures = self.presentation.tick_clocks();
        for key in expired_captures {
            if let Ok(character) = self.entities.character_by_name_mut(&key) {
                character.ai.animation = None;
            }
        }
        self.advance_animations(SESSION_TICK_MS);
        // 1. Input / dialogue waits / choice state.
        let was_dialogue_speaking = self.dialogue.is_speaking();
        self.dialogue.tick();
        if was_dialogue_speaking
            && !self.dialogue.is_speaking()
            && self.audio.engine().is_speaking()
        {
            self.audio
                .engine_mut()
                .stop_voice(VoiceStopReason::StopCommand);
        }
        if let Some(PendingWait::Ticks { remaining }) = self.pending_wait.as_mut() {
            if *remaining > 0 {
                *remaining -= 1;
            }
        }
        if self.pending_job.is_some() {
            let _ = self.resume_pending_job_if_ready();
        } else if self.wait_is_ready() {
            self.pending_wait = None;
        }
        self.apply_pending_flag_sets();
        // 2. AI engine update and attack-request bridge.
        self.tick_ai_phase();
        // 3. Combat timers, cooldowns, and event drain.
        self.tick_combat_phase();
        // 3b. Combo executor advances after combat phase updates.
        self.tick_combo_phase();
        self.refresh_action_sidebar();
        // 4. Entity tick (characters/objects/doors).
        let report = self.entities.tick();
        for transition in report.door_transitions {
            self.pending_events.push(SessionEvent::DoorTransition {
                door_id: transition.door_id,
                name: transition.name,
                state: transition.state,
            });
        }
        // 4b. Timed item effects, statuses, afflictions, and bombs.
        self.tick_item_effects();
        // 4c. Teleport rectangle transitions from `tele.dat`.
        let _ = check_teleport_transitions(self);
        self.sync_world_wsfx();
        // 5. Presentation/control filters, timed captures, and waiting flags.
        self.tick_presentation_controls();
        self.apply_pending_flag_sets();
        self.sync_attuned_schools_from_flags("P");
        self.complete_finished_control_actions();
        // 6. Script VIG polling and message dispatch.
        if self.config.script.enabled
            && self.config.script.poll_vigs
            && !self.script_paused
            && self.pending_job.is_none()
        {
            self.poll_vigs();
        }
        self.consume_message_queue();
        self.sync_player_death_state();
        self.sync_animations_from_world();
        // 7. Collect events into the bounded event log.
        self.process_pending_events();
        self.audio.drain();
        self.tick
    }

    /// Advance the session by `count` ticks.
    pub fn advance_ticks(&mut self, count: u64) -> u64 {
        for _ in 0..count {
            self.tick();
        }
        self.tick
    }

    /// Draw the next deterministic random value directly.
    pub fn next_random_u64(&mut self) -> u64 {
        self.rng.next_u64()
    }

    // ------------------------------------------------------------------
    // Map loading
    // ------------------------------------------------------------------

    /// Move the player character `P` by a world-space delta in 24.8 fixed
    /// units. The target must stay inside the active map, pass the actor
    /// walkability query (`WorldMap::walkable_for_actor_at`, which allows
    /// `hcoll == 0` and shape-9 special surfaces), and pass the shared
    /// collision sweep against living characters, map objects, closed doors,
    /// and carts. The height is refreshed from `WorldMap::height_at` and the
    /// AI actor bridge is synced.
    ///
    /// When a diagonal destination is blocked, X-only then Y-only movement is
    /// tried so the player slides along walls. Returns `true` when the player
    /// moved.
    pub fn move_player(&mut self, dx: i32, dy: i32) -> bool {
        if dx == 0 && dy == 0 {
            return false;
        }
        if self.player_is_dead() || self.transition_input_locked() {
            return false;
        }
        if self.riding_cart.is_some() {
            let moved = self.move_riding_cart_delta(dx, dy);
            if moved {
                self.cancel_combo_if_active(ComboStopReason::PlayerMoved);
            }
            return moved;
        }
        // Deterministic status movement consumption approximation:
        // - `haste` (multiplier > 1) attempts one extra step in the same
        //   direction when the first step succeeds and the next tile is
        //   walkable;
        // - `slow` (multiplier < 1) skips movement on odd session ticks;
        // - no haste/slow status keeps the original single-step behavior.
        let multiplier = self.status_move_multiplier("P");
        if self.movement_tick_delayed("P") {
            return false;
        }
        let moved = self.move_player_single_step(dx, dy);
        if moved && multiplier > 1.0 {
            let _ = self.move_player_single_step(dx, dy);
        }
        moved
    }

    fn move_player_single_step(&mut self, dx: i32, dy: i32) -> bool {
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let Ok(id) = self.entities.character_by_name("P").map(|c| c.id) else {
            return false;
        };
        let current = match self.entities.character(id) {
            Ok(character) => character.position,
            Err(_) => return false,
        };
        let cx = i32::from(current.x);
        let cy = i32::from(current.y);
        let from = WorldPoint::new(f32::from(current.x), f32::from(current.y));
        let self_proxy = crate::ai::CollisionProxy::circle(
            0,
            0,
            0,
            from,
            crate::combat::CHARACTER_COLLISION_RADIUS,
            0,
        );
        let door_blocked = |target_x: i32, target_y: i32| -> bool {
            self.door_blocks_segment((cx, cy), (target_x, target_y))
        };
        let try_target = |target_x: i32, target_y: i32| -> Option<(i32, i32)> {
            if !(0..=i32::from(u16::MAX)).contains(&target_x)
                || !(0..=i32::from(u16::MAX)).contains(&target_y)
            {
                return None;
            }
            if !world.walkable_for_actor_segment((cx, cy), (target_x, target_y))
                || door_blocked(target_x, target_y)
            {
                return None;
            }
            let to = WorldPoint::new(target_x as f32, target_y as f32);
            let blockers =
                self.combat_blockers(from, to, &[id], crate::combat::CHARACTER_COLLISION_RADIUS);
            crate::combat::line_of_sight_clear(from, to, &self_proxy, &blockers)
                .then_some((target_x, target_y))
        };
        let destination = if dx != 0 && dy != 0 {
            try_target(cx + dx, cy + dy)
                .or_else(|| try_target(cx + dx, cy))
                .or_else(|| try_target(cx, cy + dy))
        } else {
            try_target(cx + dx, cy + dy)
        };
        let Some((tx, ty)) = destination else {
            return false;
        };
        let moved_x = tx - cx;
        let moved_y = ty - cy;
        let z = world.height_at(tx, ty).unwrap_or(current.z);
        if let Ok(character) = self.entities.character_mut(id) {
            character.position = WorldPosition::new(tx as u16, ty as u16, z);
            character.facing = (moved_y as f32).atan2(moved_x as f32);
        }
        self.sync_ai_from_entities();
        self.cancel_combo_if_active(ComboStopReason::PlayerMoved);
        true
    }

    /// Place the player `P` at a named point from `spos.dat` or `tele.dat`
    /// without running script side effects.
    ///
    /// The point center (`x + size_a / 2`, `y + size_b / 2`) must pass actor
    /// walkability. Height comes from `WorldMap::height_at`, facing from the
    /// point angle, and the AI actor bridge is synced. Returns `Ok(false)` when
    /// the point does not exist, the player is absent, or the point is not
    /// walkable.
    pub fn place_player_at_named_point(&mut self, id: &str) -> Result<bool, SessionError> {
        let Some(world) = self.world.as_ref() else {
            return Err(SessionError::NoMapLoaded);
        };
        let Some(point) = world
            .text()
            .spos
            .iter()
            .chain(world.text().tele.iter())
            .find(|point| point.id.eq_ignore_ascii_case(id))
            .cloned()
        else {
            return Ok(false);
        };
        let x = point
            .x
            .saturating_add(i32::from(point.size_a) / 2)
            .clamp(0, i32::from(u16::MAX)) as u16;
        let y = point
            .y
            .saturating_add(i32::from(point.size_b) / 2)
            .clamp(0, i32::from(u16::MAX)) as u16;
        if !world.walkable_for_actor_at(i32::from(x), i32::from(y)) {
            return Ok(false);
        }
        let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
        let Ok(player) = self.entities.character_by_name_mut("P") else {
            return Ok(false);
        };
        let player_id = player.id;
        player.position = WorldPosition::new(x, y, z);
        player.facing = point.angle;
        self.mark_character_discontinuity(player_id);
        self.sync_ai_from_entities();
        self.sync_world_wsfx();
        Ok(true)
    }

    /// Load and activate a map by identifier. The active world is replaced only
    /// when loading succeeds.
    pub fn load_map(&mut self, identifier: &str) -> Result<&WorldMap, SessionError> {
        self.load_map_impl(identifier, true)?;
        Ok(self.world.as_ref().expect("world was just assigned"))
    }

    /// Internal map loader. `record_arrival` records a non-fading map-arrival
    /// lifecycle entry for direct loads; travel records its own post-placement
    /// arrival with a transition fade hook.
    pub(crate) fn load_map_impl(
        &mut self,
        identifier: &str,
        record_arrival: bool,
    ) -> Result<(), SessionError> {
        let world = WorldMap::load(
            &self.config.data_root,
            &self.maps,
            identifier,
            Some(&self.nwobj),
        )
        .map_err(SessionError::Map)?;
        let previous_map = self.active_map.clone().unwrap_or_default();
        let level = world.entry().level.clone();
        let replacing_map = self.world.is_some() || self.active_map.is_some();
        let previous_fade = self.presentation.fade.clone();
        self.reset_entity_store_preserving_definitions()?;
        self.presentation_character_serials.clear();
        self.mark_global_presentation_discontinuity();
        self.inventory.clear_characters();
        self.vig_trigger_counts.clear();
        self.pending_job = None;
        self.pending_wait = None;
        self.cutscene_fast_forward = false;
        self.pending_job_touched.clear();
        self.cutscene_fast_forward_touched.clear();
        self.dialogue.clear_pending_controls();
        self.pending_flag_sets.clear();
        self.timers = TimerAtoms::default();
        self.presentation.reset_for_map();
        self.presentation.water_started_tick = self.tick;
        if replacing_map {
            if previous_fade.target >= 100 || (previous_fade.is_opaque() && !previous_fade.active) {
                // A script already faded to opaque black: stay black until it
                // runs its own fade-out.
                self.presentation.fade.snap_to(100);
            } else {
                self.presentation
                    .begin_transition_fade_in(TRANSITION_FADE_TICKS);
            }
        }
        self.world = Some(world);
        self.active_map = Some(level.clone());
        self.tele_tracker_initialized = false;
        self.last_tele_rect = None;
        self.transition_input_lock_ticks = 0;
        self.world_target = None;
        self.open_container = None;
        self.riding_cart = None;
        self.init_cart_positions_for_map();
        self.sync_script_index_for_active_map();
        self.reset_ai_combat_state()?;
        self.add_doors_from_level_text(&level)?;
        self.spawn_visible_objects_for_active_map()?;
        self.create_player_if_absent()?;
        self.sync_ai_from_entities();
        if self.config.script.enabled
            && self.config.script.run_level_setup
            && !self.levels_setups_run.contains(&level.to_ascii_lowercase())
        {
            self.run_level_setup_for(&level);
        }
        if self.config.script.enabled && self.config.script.run_level_setup {
            self.run_map_entry_hooks();
        }
        if record_arrival {
            let world = self.world.as_ref().expect("world was just assigned");
            let entry = world
                .entry_start()
                .map(|start| start.name.clone())
                .unwrap_or_else(|| world.entry().entry_point.clone());
            let position = self
                .entities
                .find_character_by_name("P")
                .map(|player| player.position)
                .unwrap_or_default();
            self.record_map_arrival(previous_map, level, entry, position, false);
        }
        self.sync_world_wsfx();
        Ok(())
    }

    /// Evaluate world SFX scheduling and attached area/cell activation for the
    /// active map and player position.
    pub(crate) fn sync_world_wsfx(&mut self) {
        let Some(level) = self.active_level() else {
            return;
        };
        let position = self
            .entities
            .find_character_by_name("P")
            .map(|player| player.position)
            .unwrap_or_default();
        let x = i32::from(position.x);
        let y = i32::from(position.y);
        let areas: Vec<String> = self
            .world
            .as_ref()
            .map(|world| {
                world
                    .areas_at(x, y)
                    .into_iter()
                    .map(|area| area.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let cell = crate::world::cell_coords(x, y);
        let now_ms = self.clock_ms();
        self.audio.sync_wsfx_location(&level, cell, &areas, now_ms);
    }

    /// Initialize cart records from `levels/<level>/rtr.dat` when present.
    ///
    /// Each `rtr.dat` record is `x,y,model` / name / terminator. Names of the
    /// form `cart<N>` map to cart id `N`; `slaverstone`/`slave` maps to id 0.
    /// Positions are kept in map units and updated by `MoveCart`.
    pub(crate) fn init_cart_positions_for_map(&mut self) {
        self.presentation.carts.clear();
        let Some(level) = self.active_level() else {
            return;
        };
        let Ok(level_dir) = crate::world::hed::resolve_level_dir(&self.config.data_root, &level)
        else {
            return;
        };
        let mut path = level_dir.join("rtr.dat");
        if !path.is_file() {
            if let Ok(entries) = fs::read_dir(&level_dir) {
                for entry in entries.flatten() {
                    if entry
                        .file_name()
                        .to_str()
                        .is_some_and(|name| name.eq_ignore_ascii_case("rtr.dat"))
                    {
                        path = entry.path();
                        break;
                    }
                }
            }
        }
        let Ok(text) = fs::read_to_string(&path) else {
            return;
        };
        let lines: Vec<&str> = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let mut index = 0usize;
        while index + 1 < lines.len() {
            let coords: Vec<&str> = lines[index].split(',').collect();
            if coords.len() < 3 {
                index += 1;
                continue;
            }
            let (Ok(x), Ok(y)) = (
                coords[0].trim().parse::<i32>(),
                coords[1].trim().parse::<i32>(),
            ) else {
                index += 1;
                continue;
            };
            let name = lines[index + 1];
            let lower = name.to_ascii_lowercase();
            let id = if let Some(rest) = lower.strip_prefix("cart") {
                rest.parse::<i32>().unwrap_or(0)
            } else if lower.contains("slaver") || lower == "slave" {
                0
            } else {
                index += 3;
                continue;
            };
            self.presentation
                .carts
                .entry(id)
                .or_insert_with(|| CartState {
                    id,
                    last_direction: String::new(),
                    move_count: 0,
                    position: None,
                })
                .position = Some((x, y));
            index += 3;
        }
    }

    /// Run the original `FUN_005f46e0` map-entry hook order after the level
    /// `SETUP` block: `EnteringMap` first, then `TempSetup`. Both VIG bodies run
    /// directly without evaluating their header condition.
    pub(crate) fn run_map_entry_hooks(&mut self) {
        for hook in ["EnteringMap", "TempSetup"] {
            let key = hook.to_ascii_lowercase();
            let Some(vig) = self.vigs.iter().find(|vig| vig.name == key).cloned() else {
                continue;
            };
            self.presentation.map_hook_runs.push(hook.to_owned());
            self.presentation.hook_history.push(hook.to_owned());
            let _ = self.execute_block_job(&vig.body, &vig.script_file, &vig.name);
            if self.pending_job.is_some() {
                break;
            }
        }
    }

    fn add_doors_from_level_text(&mut self, level: &str) -> Result<(), SessionError> {
        let doors = self
            .world
            .as_ref()
            .map(|world| world.text().doors.clone())
            .unwrap_or_default();
        for door in doors {
            let map = if door.level.trim().is_empty() {
                level.to_owned()
            } else {
                door.level.clone()
            };
            if self.entities.door_by_map_name(&map, &door.name).is_ok() {
                continue;
            }
            let mut spawn = DoorSpawn::new(door.name, map);
            let entry_count = door.entries.len().min(4) as u8;
            spawn.component_count = Some(
                u8::try_from(door.declared_count)
                    .unwrap_or(entry_count)
                    .min(4),
            );
            spawn.state = u8::try_from(door.field_a)
                .ok()
                .and_then(DoorState::from_raw)
                .unwrap_or(DoorState::Closed);
            spawn.speed = if door.speed.is_finite() && door.speed > 0.0 {
                door.speed
            } else {
                crate::entity::DEFAULT_DOOR_SPEED
            };
            spawn.closed_ratio = Some(match spawn.state {
                DoorState::Open | DoorState::Opening => 0.0,
                DoorState::Closed | DoorState::Closing | DoorState::Locked | DoorState::Locking => {
                    1.0
                }
            });
            spawn.flags = 0;
            spawn.components = door
                .entries
                .iter()
                .take(4)
                .map(|entry| DoorComponent {
                    object_index: entry.object_id.max(0) as u32,
                    closed_position: entry.closed.map(|value| value as u32),
                    open_position: entry.open.map(|value| value as u32),
                    angle_1: entry.closed_angle,
                    angle_2: entry.open_angle,
                })
                .collect();
            self.entities.add_door(spawn)?;
        }
        Ok(())
    }

    fn create_player_if_absent(&mut self) -> Result<(), SessionError> {
        if self.entities.find_character_by_name("P").is_none() {
            let (position, facing) = self.default_player_position();
            let mut spawn = CharacterSpawn::new("P", "P");
            spawn.position = position;
            spawn.facing = facing;
            let id = self.entities.spawn_character(spawn)?;
            let _ = self.dialogue.profiles_mut().register_character("P", "P");
            let _ = id;
        }
        self.ensure_inventory_for_character("P");
        Ok(())
    }

    fn default_player_position(&self) -> (WorldPosition, f32) {
        let Some(world) = self.world.as_ref() else {
            return (WorldPosition::default(), 0.0);
        };
        if let Some(start) = world.player_start() {
            return start_position(world, start);
        }
        if let Some(start) = world.entry_start() {
            return start_position(world, start);
        }
        (WorldPosition::default(), 0.0)
    }

    // ------------------------------------------------------------------
    // Dialogue / input
    // ------------------------------------------------------------------

    /// Post a message topic into the dialogue message queue (`PostMsg`).
    pub fn post_message(&mut self, topic: &str) -> Result<(), SessionError> {
        self.dialogue.post_message(topic)?;
        Ok(())
    }

    /// Select a displayed choice row by zero-based row number.
    pub fn choose_row(&mut self, row: usize) -> Result<(), SessionError> {
        self.dialogue.select_choice_row(row)?;
        if self.pending_job.is_none() {
            self.pending_wait = None;
        }
        Ok(())
    }

    /// Select the first choice row with the given declared index byte.
    pub fn choose_declared(&mut self, index: u8) -> Result<(), SessionError> {
        self.dialogue.select_choice_declared(index)?;
        if self.pending_job.is_none() {
            self.pending_wait = None;
        }
        Ok(())
    }

    /// Select a choice by row, falling back to declared index when the value
    /// is not a valid row number. If both interpretations are possible the
    /// row interpretation wins.
    pub fn choose(&mut self, row_or_index: usize) -> Result<(), SessionError> {
        if row_or_index < self.dialogue.choice_count() {
            return self.choose_row(row_or_index);
        }
        let index = u8::try_from(row_or_index).map_err(|_| {
            SessionError::Choice(format!("choice index {row_or_index} is outside 0..=255"))
        })?;
        self.choose_declared(index)
    }

    /// Skip the active dialogue speech line.
    pub fn skip_speech(&mut self) -> bool {
        let skipped = self.dialogue.skip_speech();
        if skipped {
            self.audio_mut().stop_voice(VoiceStopReason::StopCommand);
        }
        if self.pending_job.is_none() && self.wait_is_ready() {
            self.pending_wait = None;
        }
        skipped
    }

    /// Cancel the active dialogue choice menu with result `0`.
    pub fn cancel_choice(&mut self) -> bool {
        let cancelled = self.dialogue.cancel_choice();
        if self.pending_job.is_none() && self.wait_is_ready() {
            self.pending_wait = None;
        }
        cancelled
    }

    /// Skip/cancel both speech and an active choice menu.
    pub fn skip_dialogue(&mut self) {
        let was_speaking = self.dialogue.is_speaking();
        self.dialogue.skip();
        if was_speaking {
            self.audio_mut().stop_voice(VoiceStopReason::StopCommand);
        }
        if self.pending_job.is_none() && self.wait_is_ready() {
            self.pending_wait = None;
        }
    }

    /// True while a scripted cutscene, dialogue, or `PlayerControl off` state
    /// owns the player. The window suppresses player keyboard movement, click
    /// and hold movement, and world context clicks while this is true.
    pub fn player_input_locked(&self) -> bool {
        self.transition_input_lock_ticks > 0
            || self.cutscene_active()
            || !self.dialogue.player_control()
            || self.dialogue.menu_active()
            || self.dialogue.is_speaking()
            || self.player_script_controlled()
    }

    /// True while a map or door transition still holds the brief arrival
    /// input lock.
    pub fn transition_input_locked(&self) -> bool {
        self.transition_input_lock_ticks > 0
    }

    /// Remaining ticks of the map/door transition input lock.
    pub fn transition_input_lock_ticks(&self) -> u32 {
        self.transition_input_lock_ticks
    }

    /// True while the player character `P` has an active scripted AI controller
    /// or is in scripted behavior mode. Scripted `MoveC` and other AI controllers
    /// still move actors while player input is locked.
    pub fn player_script_controlled(&self) -> bool {
        let Ok(player) = self.entities.character_by_name("P") else {
            return false;
        };
        if player.ai.behavior == crate::entity::AiBehaviorMode::Scripted {
            return true;
        }
        self.ai_actor_for_character
            .get(&player.id)
            .copied()
            .and_then(|actor_id| self.ai.actor(actor_id))
            .is_some_and(|actor| !actor.is_idle())
    }

    /// True while a scripted cutscene/sequence owns presentation state or a
    /// blocking cutscene-style wait. Used to suppress world clicks and resolve
    /// the `.` skip shortcut contextually.
    pub fn cutscene_active(&self) -> bool {
        self.dialogue.widescreen()
            || !self.presentation.active_captures.is_empty()
            || !self.dialogue.pending_control_names().is_empty()
            || !self.presentation.scheduled_notifications.is_empty()
            || matches!(
                self.pending_wait,
                Some(PendingWait::Character { .. } | PendingWait::Fade | PendingWait::Camera)
            )
    }

    /// Skip the active scripted cutscene/dialogue sequence (`.` SkipCutscene)
    /// by fast-forwarding it to completion.
    ///
    /// The suspended script cursor resumes deterministically with the original
    /// skip flag active. Blocking waits complete, `GetChoice` takes the skip
    /// result `0` branch, and remaining commands dispatch through the normal
    /// host. When the script reaches its end without errors or guards, its
    /// final presentation and controller state is preserved. Only an
    /// incomplete/aborted fast-forward forces cutscene-lock cleanup.
    ///
    /// Returns `true` when there was an active cutscene/dialogue/wait to
    /// process. Use [`Self::last_skip_cutscene_incomplete`] to detect guard,
    /// truncation, or script-error completion.
    pub fn skip_cutscene(&mut self) -> bool {
        let active = self.cutscene_active()
            || self.pending_job.is_some()
            || self.pending_wait.is_some()
            || self.dialogue.is_speaking()
            || self.dialogue.menu_active();
        if !active {
            return false;
        }

        let had_pending_job = self.pending_job.is_some();
        let mut cleanup = BTreeSet::new();
        for key in self.presentation.active_captures.keys() {
            cleanup.insert(key.to_ascii_lowercase());
        }
        for name in self.dialogue.pending_control_names() {
            cleanup.insert(name.to_ascii_lowercase());
        }
        cleanup.extend(self.pending_job_touched.iter().cloned());

        let prior_skip = self.dialogue.skip_flag();
        let prior_abort = self.dialogue.abort_flag();
        self.cutscene_fast_forward = true;
        self.cutscene_skip_incomplete = false;
        self.cutscene_fast_forward_clock_ms = Some(self.clock_ms());
        self.cutscene_fast_forward_touched.clear();
        self.cutscene_fast_forward_touched
            .extend(self.pending_job_touched.iter().cloned());
        self.dialogue.set_skip_flag(true);
        if self.dialogue.is_speaking() {
            self.dialogue.skip_speech();
        }
        self.audio_mut().stop_voice(VoiceStopReason::StopCommand);
        let completed_normally = self.fast_forward_cutscene_state();
        self.cutscene_fast_forward = false;
        self.cutscene_fast_forward_clock_ms = None;
        self.dialogue.set_skip_flag(prior_skip);
        self.dialogue.set_abort_flag(prior_abort);
        let incomplete = self.cutscene_skip_incomplete || !completed_normally;
        let force_cleanup = incomplete || !had_pending_job;

        cleanup.extend(self.cutscene_fast_forward_touched.iter().cloned());
        cleanup.extend(self.pending_job_touched.iter().cloned());
        for name in self.dialogue.pending_control_names() {
            cleanup.insert(name.to_ascii_lowercase());
        }

        // Finish captures/timers/doors everywhere. In the normal path this
        // keeps the script's final presentation choices and persistent
        // controllers (fade target, camera, widescreen, HUD toggles, light
        // radius).
        let _ = self.finish_fast_forward_timers();
        self.pending_job = None;
        self.pending_wait = None;
        self.dialogue.clear_pending_controls();
        self.dialogue.skip();
        self.audio_mut().stop_voice(VoiceStopReason::StopCommand);

        if force_cleanup {
            self.presentation.active_captures.clear();
            self.presentation.scheduled_notifications.clear();
            self.dialogue.set_widescreen(false);
            self.dialogue.set_player_control(true);
            self.presentation.ui_toggles.photo_mode = false;
            self.presentation.ui_toggles.mouse_visible = true;
            self.presentation.camera.normal_cam();
            self.presentation.fade.snap_to(0);
            self.presentation.light_radii = LightRadiusState::default();
            self.animations.cancel_captures();
            let _ = self.snap_fast_forward_controllers();
            self.presentation.pending_control_sequences.clear();
            self.presentation.filter_controls.clear();
            self.presentation.inline_filters.clear();
            self.presentation.delayed_controls.clear();
            self.presentation.special_controls.clear();
            for name in cleanup {
                let character_id = self
                    .entities
                    .find_character_by_name(&name)
                    .map(|character| character.id);
                if let Ok(character) = self.entities.character_by_name_mut(&name) {
                    character.ai.animation = None;
                }
                if let Some(id) = character_id {
                    if let Some(actor_id) = self.ai_actor_for_character.get(&id).copied() {
                        if let Some(actor) = self.ai.actor_mut(actor_id) {
                            actor.controllers.clear();
                            actor.velocity = WorldPoint::ZERO;
                            actor.target = None;
                        }
                    }
                }
            }
            if let Some(player_id) = self
                .entities
                .find_character_by_name("P")
                .map(|character| character.id)
            {
                if let Some(actor_id) = self.ai_actor_for_character.get(&player_id).copied() {
                    if let Some(actor) = self.ai.actor_mut(actor_id) {
                        actor.controllers.clear();
                        actor.velocity = WorldPoint::ZERO;
                        actor.target = None;
                    }
                }
            }
        } else {
            // Normal fast-forward completion: keep intentional presentation
            // and persistent controllers.
            self.animations.cancel_captures();
        }
        self.pending_job_touched.clear();
        self.cutscene_fast_forward_touched.clear();
        self.last_skip_cutscene_incomplete = incomplete;
        self.apply_pending_flag_sets();
        self.mirror_ai_to_entities();
        self.sync_animations_from_world();
        self.audio.drain();
        true
    }

    fn record_skip_error(&mut self, script: &str, block: &str, message: &str) {
        self.script_errors.push(ScriptErrorRecord {
            script: script.to_owned(),
            block: block.to_owned(),
            line: 0,
            command: None,
            message: message.to_owned(),
        });
        self.cutscene_skip_incomplete = true;
    }

    fn min_scheduled_notification_due(&self) -> Option<u64> {
        self.presentation
            .scheduled_notifications
            .iter()
            .map(|notification| notification.due_ms)
            .min()
    }

    /// Drive the active script job and queued capture notifications to
    /// completion while `cutscene_fast_forward` is true. Returns `true` when
    /// all script work completed without a guard, truncation, or error.
    fn fast_forward_cutscene_state(&mut self) -> bool {
        const MAX_ITERATIONS: usize = 250_000;
        const MAX_NOTIFICATIONS: usize = 10_000;
        const MAX_JOB_STACK: usize = 32;
        let mut iterations = 0usize;
        let mut notifications_fired = 0usize;
        let mut job_stack: Vec<(
            PendingScriptJob,
            Option<u64>,
            (usize, crate::script::VmStats),
        )> = Vec::new();
        let mut active_resume_at: Option<u64> = None;
        let mut clean = true;

        if self.pending_wait.is_some() {
            active_resume_at = Some(self.resolve_pending_wait_fast_forward());
        }

        loop {
            if iterations >= MAX_ITERATIONS {
                self.record_skip_error(
                    "cutscene-skip",
                    "FAST_FORWARD",
                    "fast-forward iteration guard reached; remaining script work was truncated",
                );
                clean = false;
                break;
            }
            iterations += 1;

            if self.pending_wait.is_some() {
                active_resume_at = Some(self.resolve_pending_wait_fast_forward());
            }

            // Restore a suspended outer job before deciding whether its due
            // notifications run before the next resume.
            if self.pending_job.is_none() {
                if let Some((job, resume_at, counters)) = job_stack.pop() {
                    self.vm.restore_runtime_counters(counters);
                    self.vm.set_call_depth(job.cursor.call_depth());
                    self.pending_job = Some(job);
                    active_resume_at = resume_at;
                    continue;
                }
            }

            let current = self.script_clock_ms();
            let cutoff = active_resume_at.map(|target| target.max(current));
            let min_due = self.min_scheduled_notification_due();

            if let Some(min_due) = min_due {
                let has_work = self.pending_job.is_some();
                let fire_now = if has_work {
                    cutoff.is_some_and(|target| min_due <= target)
                } else if !job_stack.is_empty() {
                    false
                } else {
                    // Final drain after script completion: advance virtual time
                    // to each remaining notification's due time in order.
                    true
                };
                if fire_now {
                    if notifications_fired >= MAX_NOTIFICATIONS {
                        self.record_skip_error(
                            "cutscene-skip",
                            "FAST_FORWARD",
                            "fast-forward notification guard reached; queued capture callbacks were cleared",
                        );
                        self.presentation.scheduled_notifications.clear();
                        clean = false;
                    } else {
                        let target_now = min_due.max(current);
                        self.cutscene_fast_forward_clock_ms = Some(target_now);
                        if let Some(job) = self.pending_job.take() {
                            if job_stack.len() < MAX_JOB_STACK {
                                let _ = self.finish_fast_forward_timers();
                                let counters = self.vm.runtime_counters();
                                job_stack.push((job, active_resume_at, counters));
                                active_resume_at = None;
                                if let Some(vig) = self.pop_next_scheduled_notification_fast() {
                                    notifications_fired += 1;
                                    self.fire_notification_vig_fast(&vig);
                                    continue;
                                }
                                if let Some((job, resume_at, counters)) = job_stack.pop() {
                                    self.vm.restore_runtime_counters(counters);
                                    self.vm.set_call_depth(job.cursor.call_depth());
                                    self.pending_job = Some(job);
                                    active_resume_at = resume_at;
                                }
                                continue;
                            }
                            self.pending_job = Some(job);
                        } else {
                            let _ = self.finish_fast_forward_timers();
                            if let Some(vig) = self.pop_next_scheduled_notification_fast() {
                                notifications_fired += 1;
                                self.fire_notification_vig_fast(&vig);
                                continue;
                            }
                        }
                    }
                }
            }

            if let Some(target) = active_resume_at {
                if current < target {
                    self.cutscene_fast_forward_clock_ms = Some(target);
                    active_resume_at = None;
                    continue;
                }
                active_resume_at = None;
            }

            if let Some(mut job) = self.pending_job.take() {
                if !self.wait_is_ready() {
                    let script = job.script_file.clone();
                    let block = job.block.clone();
                    self.pending_job = Some(job);
                    self.record_skip_error(
                        &script,
                        &block,
                        "fast-forward stopped with a pending wait that could not resolve",
                    );
                    clean = false;
                    break;
                }
                self.pending_wait = None;
                let _ = self.finish_fast_forward_timers();
                match self.resume_cursor_job(&mut job.cursor, &job.script_file, &job.block) {
                    Ok(StepOutcome::Completed) => {
                        self.pending_job_touched.clear();
                    }
                    Ok(StepOutcome::Yielded) => {
                        self.pending_job = Some(job);
                    }
                    Err(_) => {
                        self.pending_wait = None;
                        clean = false;
                    }
                }
                continue;
            }

            if job_stack.is_empty() && self.finish_fast_forward_timers() {
                continue;
            }
            break;
        }

        if self.pending_job.is_some() || !job_stack.is_empty() {
            clean = false;
            if self.pending_job.is_some() && iterations < MAX_ITERATIONS {
                self.record_skip_error(
                    "cutscene-skip",
                    "FAST_FORWARD",
                    "fast-forward stopped with an unfinished script job",
                );
            }
        }
        if let Some(job) = self.pending_job.take() {
            let mut cursor = job.cursor;
            self.vm.abort_cursor(&mut cursor);
        }
        for (job, _, _) in job_stack {
            let mut cursor = job.cursor;
            self.vm.abort_cursor(&mut cursor);
        }
        if !self.presentation.scheduled_notifications.is_empty() {
            self.record_skip_error(
                "cutscene-skip",
                "FAST_FORWARD",
                "fast-forward ended with queued capture callbacks still pending",
            );
            self.presentation.scheduled_notifications.clear();
            clean = false;
        }
        self.pending_wait = None;
        self.vm.set_call_depth(0);
        clean && !self.cutscene_skip_incomplete
    }

    fn resolve_pending_wait_fast_forward(&mut self) -> u64 {
        let now = self.script_clock_ms();
        let Some(wait) = self.pending_wait.take() else {
            return now;
        };
        match wait {
            PendingWait::Speech => {
                if self.dialogue.is_speaking() {
                    self.dialogue.skip_speech();
                    self.audio_mut().stop_voice(VoiceStopReason::StopCommand);
                }
                now
            }
            PendingWait::Choice => {
                self.dialogue.cancel_choice();
                now
            }
            PendingWait::Character { char_id, .. } => {
                let key = char_id.to_ascii_lowercase();
                let advance_ticks = self
                    .presentation
                    .active_captures
                    .get(&key)
                    .copied()
                    .unwrap_or(0);
                self.finish_fast_forward_character(&char_id);
                self.dialogue.complete_control_action(&char_id);
                now.saturating_add(u64::from(advance_ticks) * TimerAtoms::TICK_MILLIS)
            }
            PendingWait::Ticks { remaining } => {
                now.saturating_add(remaining * TimerAtoms::TICK_MILLIS)
            }
            PendingWait::Clock { deadline_ms } => deadline_ms.max(now),
            PendingWait::Fade => {
                let remaining = self
                    .presentation
                    .fade
                    .duration_ticks
                    .saturating_sub(self.presentation.fade.elapsed_ticks);
                self.presentation.fade.complete();
                now.saturating_add(u64::from(remaining) * TimerAtoms::TICK_MILLIS)
            }
            PendingWait::Camera => {
                let remaining = self.presentation.camera.move_remaining_ticks;
                self.presentation.camera.complete_move();
                now.saturating_add(u64::from(remaining) * TimerAtoms::TICK_MILLIS)
            }
            PendingWait::DoorStill { door } => {
                let _ = self.settle_fast_forward_door(&door);
                now
            }
        }
    }

    fn finish_fast_forward_character(&mut self, name: &str) {
        let key = name.to_ascii_lowercase();
        if self.presentation.active_captures.remove(&key).is_some() {
            self.animations.finish_capture(&key);
        }
        if let Ok(character) = self.entities.character_by_name_mut(&key) {
            character.ai.animation = None;
        }
        let _ = self.snap_fast_forward_controllers();
    }

    /// Complete timer-driven cutscene state that fast-forward treats as
    /// elapsed: capture timers, fade/camera transitions, door transitions,
    /// finite scripted controllers, and now-complete `UUComplete` controls.
    fn finish_fast_forward_timers(&mut self) -> bool {
        let mut changed = false;
        if !self.presentation.active_captures.is_empty() {
            let keys: Vec<String> = self.presentation.active_captures.keys().cloned().collect();
            self.presentation.active_captures.clear();
            for key in keys {
                self.animations.finish_capture(&key);
                if let Ok(character) = self.entities.character_by_name_mut(&key) {
                    let _ = character.ai.animation.take();
                }
            }
            changed = true;
        }
        if self.presentation.fade.active {
            self.presentation.fade.complete();
            changed = true;
        }
        if self.presentation.camera.moving {
            self.presentation.camera.complete_move();
            changed = true;
        }
        if self.settle_fast_forward_doors() {
            changed = true;
        }
        if self.snap_fast_forward_controllers() {
            changed = true;
        }
        let pending_before = self.dialogue.pending_control_names().len();
        self.complete_finished_control_actions();
        if self.dialogue.pending_control_names().len() != pending_before {
            changed = true;
        }
        if changed {
            self.apply_pending_flag_sets();
        }
        changed
    }

    fn fast_forward_control_scope(&self) -> BTreeSet<String> {
        let mut scope = BTreeSet::new();
        for key in self.presentation.active_captures.keys() {
            scope.insert(key.to_ascii_lowercase());
        }
        for name in self.dialogue.pending_control_names() {
            scope.insert(name.to_ascii_lowercase());
        }
        scope.extend(self.pending_job_touched.iter().cloned());
        scope.extend(self.cutscene_fast_forward_touched.iter().cloned());
        if self.player_script_controlled() {
            scope.insert("p".to_owned());
        }
        scope
    }

    /// Snap remaining finite `MoveTo` and non-follow `LookAt` controllers for
    /// actors touched by the cutscene. Unrelated ambient actors and persistent
    /// follow/attack/engage controllers stay intact.
    pub(crate) fn snap_fast_forward_controllers(&mut self) -> bool {
        let scope = self.fast_forward_control_scope();
        if scope.is_empty() {
            return false;
        }
        let actor_ids: Vec<ActorId> = self
            .ai
            .actors()
            .filter(|actor| scope.contains(&actor.script_name.to_ascii_lowercase()))
            .map(|actor| actor.id)
            .collect();
        let mut changed = false;
        let mut changed_actors = Vec::new();

        // MoveTo first so LookAt targets use settled positions.
        for actor_id in &actor_ids {
            let Some(actor) = self.ai.actor(*actor_id) else {
                continue;
            };
            if !actor
                .controllers
                .iter()
                .any(|controller| matches!(controller.kind, crate::ai::ControllerKind::MoveTo(_)))
            {
                continue;
            }
            let controllers = actor.controllers.clone();
            let mut position = actor.position;
            let mut facing = actor.facing;
            let mut kept = Vec::with_capacity(controllers.len());
            let mut removed = false;
            let mut transform_changed = false;
            for controller in controllers {
                match controller.kind {
                    crate::ai::ControllerKind::MoveTo(move_to) => {
                        removed = true;
                        let old_position = position;
                        let old_facing = facing;
                        let destination = move_to.destination;
                        let reachable = if move_to.movement.path_failed {
                            false
                        } else if move_to.movement.path.is_some() {
                            true
                        } else {
                            self.world.as_ref().is_some_and(|world| {
                                let to =
                                    (destination.x.round() as i32, destination.y.round() as i32);
                                if !world.walkable_for_actor_at(to.0, to.1) {
                                    return false;
                                }
                                for step in 1..=32 {
                                    let t = step as f32 / 32.0;
                                    let x = old_position.x + (destination.x - old_position.x) * t;
                                    let y = old_position.y + (destination.y - old_position.y) * t;
                                    if !world
                                        .walkable_for_actor_at(x.round() as i32, y.round() as i32)
                                    {
                                        return false;
                                    }
                                }
                                true
                            })
                        };
                        if reachable {
                            position = destination;
                            if let Some(angle) =
                                move_to.face_angle.filter(|angle| angle.is_finite())
                            {
                                facing = crate::ai::normalize_angle(angle);
                            } else if old_position.distance(destination) > 1.0e-6 {
                                facing = crate::ai::angle_to(old_position, destination);
                            }
                            if old_position.distance(position) > 1.0e-6
                                || crate::ai::normalize_angle(old_facing - facing).abs() > 1.0e-6
                            {
                                transform_changed = true;
                            }
                        }
                    }
                    _ => kept.push(controller),
                }
            }
            if removed {
                if let Some(actor) = self.ai.actor_mut(*actor_id) {
                    actor.position = position;
                    actor.facing = facing;
                    actor.velocity = WorldPoint::ZERO;
                    actor.controllers = kept;
                }
                if transform_changed {
                    changed = true;
                    changed_actors.push(*actor_id);
                }
            }
        }

        // Then apply finite LookAt controllers using the updated positions.
        let mut look_updates: Vec<(ActorId, f32, Vec<crate::ai::Controller>, bool)> = Vec::new();
        for actor_id in &actor_ids {
            let Some(actor) = self.ai.actor(*actor_id) else {
                continue;
            };
            if !actor.controllers.iter().any(|controller| {
                matches!(
                    &controller.kind,
                    crate::ai::ControllerKind::LookAt(look) if !look.follow
                )
            }) {
                continue;
            }
            let mut facing = actor.facing;
            let mut kept = Vec::with_capacity(actor.controllers.len());
            let mut removed = false;
            let mut facing_changed = false;
            for controller in actor.controllers.clone() {
                match controller.kind {
                    crate::ai::ControllerKind::LookAt(look) if !look.follow => {
                        removed = true;
                        let point = match look.target {
                            crate::ai::LookAtTarget::Point(point) => Some(point),
                            crate::ai::LookAtTarget::Actor(target_id) => self
                                .ai
                                .actor(target_id)
                                .filter(|target| target.alive)
                                .map(|target| target.position),
                        };
                        if let Some(point) = point {
                            if point.is_finite() && actor.position.distance_sq(point) > 1.0e-8 {
                                let next = crate::ai::angle_to(actor.position, point);
                                if crate::ai::normalize_angle(facing - next).abs() > 1.0e-6 {
                                    facing_changed = true;
                                }
                                facing = next;
                            }
                        }
                    }
                    _ => kept.push(controller),
                }
            }
            if removed {
                look_updates.push((*actor_id, facing, kept, facing_changed));
            }
        }
        for (actor_id, facing, kept, facing_changed) in look_updates {
            if let Some(actor) = self.ai.actor_mut(actor_id) {
                actor.facing = crate::ai::normalize_angle(facing);
                actor.velocity = WorldPoint::ZERO;
                actor.controllers = kept;
            }
            if facing_changed {
                changed = true;
                changed_actors.push(actor_id);
            }
        }

        if changed {
            let character_ids: Vec<CharacterId> = changed_actors
                .iter()
                .filter_map(|actor_id| {
                    self.ai_actor_for_character
                        .iter()
                        .find(|(_, linked)| *linked == actor_id)
                        .map(|(character_id, _)| *character_id)
                })
                .collect();
            for character_id in character_ids {
                self.mark_character_discontinuity(character_id);
            }
            self.mirror_ai_to_entities();
        }
        changed
    }

    fn settle_fast_forward_doors(&mut self) -> bool {
        let door_ids: Vec<_> = self
            .entities
            .doors()
            .filter(|door| door.state.is_transitional())
            .map(|door| door.id)
            .collect();
        let mut completions = Vec::new();
        for door_id in door_ids {
            let transition = self.entities.door_mut(door_id).ok().and_then(|door| {
                door.settle_transition()
                    .map(|state| (door.name.clone(), state))
            });
            if let Some((name, state)) = transition {
                completions.push((door_id, name, state));
            }
        }
        let changed = !completions.is_empty();
        for (door_id, name, state) in completions {
            self.pending_events.push(SessionEvent::DoorTransition {
                door_id,
                name,
                state,
            });
        }
        changed
    }

    fn settle_fast_forward_door(&mut self, name: &str) -> bool {
        let door_id = if let Some(level) = self.active_level() {
            self.entities
                .door_by_map_name(&level, name)
                .ok()
                .map(|door| door.id)
        } else {
            None
        }
        .or_else(|| {
            let doors = self.entities.doors_named(name);
            if doors.len() == 1 {
                Some(doors[0].id)
            } else {
                None
            }
        });
        let Some(door_id) = door_id else {
            return false;
        };
        let transition = self.entities.door_mut(door_id).ok().and_then(|door| {
            door.settle_transition()
                .map(|state| (door.name.clone(), state))
        });
        if let Some((door_name, state)) = transition {
            self.pending_events.push(SessionEvent::DoorTransition {
                door_id,
                name: door_name,
                state,
            });
            true
        } else {
            false
        }
    }

    fn pop_next_scheduled_notification_fast(&mut self) -> Option<String> {
        if self.presentation.scheduled_notifications.is_empty() {
            return None;
        }
        let mut best = 0usize;
        for index in 1..self.presentation.scheduled_notifications.len() {
            if self.presentation.scheduled_notifications[index].due_ms
                < self.presentation.scheduled_notifications[best].due_ms
            {
                best = index;
            }
        }
        let notification = self.presentation.scheduled_notifications.remove(best);
        self.presentation
            .fired_notifications
            .push(notification.vig.clone());
        if self.presentation.fired_notifications.len() > 256 {
            let drain = self.presentation.fired_notifications.len() - 256;
            self.presentation.fired_notifications.drain(0..drain);
        }
        Some(notification.vig)
    }

    fn fire_notification_vig_fast(&mut self, vig: &str) {
        self.vm.set_call_depth(0);
        if self.run_vig_now(vig).is_err() {
            self.cutscene_skip_incomplete = true;
        }
    }

    /// Complete a pending character control action (`UUComplete`).
    pub fn complete_control_action(&mut self, char_id: &str) -> bool {
        let completed = self.dialogue.complete_control_action(char_id);
        if self.pending_job.is_none() && self.wait_is_ready() {
            self.pending_wait = None;
        }
        completed
    }

    /// Reset transient dialogue state (line, choices, message queue, portrait
    /// cache, flags) while keeping the loaded dictionary and profiles.
    pub fn reset_dialogue_transient(&mut self) {
        let dictionary = self.dialogue.dictionary().clone();
        let profiles = self.dialogue.profiles().clone();
        let voice_parts = self.dialogue.voice_parts().clone();
        let timing = *self.dialogue.timing();
        let language = self.dialogue.language().to_owned();
        let layout = self.dialogue.choice_layout();
        self.dialogue = Dialogue::with_dictionary(dictionary)
            .with_profiles(profiles)
            .with_voice_parts(voice_parts)
            .with_timing(timing)
            .with_language(language)
            .with_choice_layout(layout);
        self.vig_trigger_counts.clear();
    }

    // ------------------------------------------------------------------
    // Script execution integration
    // ------------------------------------------------------------------

    fn scan_scripts(&mut self) -> Result<(), SessionError> {
        let script_dir = self.config.data_root.join("data").join("script");
        if !script_dir.is_dir() {
            return Ok(());
        }
        let mut paths: Vec<PathBuf> = fs::read_dir(&script_dir)
            .map_err(|error| SessionError::Io {
                path: script_dir.clone(),
                message: error.to_string(),
            })?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.to_ascii_lowercase().ends_with(".s"))
            })
            .collect();
        paths.sort_by(|left, right| {
            let left_name = left
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let right_name = right
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            left_name.cmp(&right_name).then_with(|| left.cmp(right))
        });
        for path in paths {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("")
                .to_owned();
            match parse_script_file(&path) {
                Ok(script) => {
                    self.scripts.push(LoadedScript {
                        file_name,
                        path,
                        script,
                    });
                }
                Err(errors) => {
                    let issues: Vec<ScriptParseIssue> = errors
                        .into_iter()
                        .map(|error| ScriptParseIssue {
                            file: error.file.unwrap_or_else(|| file_name.clone()),
                            line: error.line,
                            message: format!("column {}: {}", error.column, error.message),
                        })
                        .collect();
                    if !self.config.script.allow_parse_errors {
                        return Err(SessionError::BadScript {
                            file: file_name,
                            issues,
                        });
                    }
                    self.script_parse_issues.extend(issues);
                }
            }
        }
        let helper_files: Vec<String> = self
            .scripts
            .iter()
            .filter(|script| !self.is_level_script(script))
            .map(|script| script.file_name.clone())
            .collect();
        for file in helper_files {
            self.loaded_script_files.insert(file);
        }
        self.rebuild_script_index();
        Ok(())
    }

    fn rebuild_script_index(&mut self) {
        let variables: Vec<(String, i64)> = self
            .vm
            .variables()
            .iter()
            .map(|(name, value)| (name.clone(), *value))
            .collect();
        let options = VmOptions {
            max_steps: self.config.script.max_steps,
            max_loop_iterations: self.config.script.max_loop_iterations,
            max_call_depth: self.config.script.max_call_depth,
        };
        let mut vm = ScriptVM::with_options(options);
        for (name, value) in variables {
            vm.set_variable(&name, value);
        }
        let active_level = self.active_level().map(|level| level.to_ascii_lowercase());
        let loaded_files = self.loaded_script_files.clone();
        let mut ordered: Vec<&LoadedScript> = self
            .scripts
            .iter()
            .filter(|loaded| {
                loaded_files
                    .iter()
                    .any(|file| file.eq_ignore_ascii_case(&loaded.file_name))
            })
            .collect();
        if let Some(level) = active_level {
            ordered.sort_by_key(|loaded| {
                let stem = Path::new(&loaded.file_name)
                    .file_stem()
                    .and_then(|value| value.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if stem == level { 1u8 } else { 0u8 }
            });
        }
        let mut vigs: Vec<VigBlock> = Vec::new();
        for loaded in ordered {
            vm.register_script(&loaded.script);
            for block in &loaded.script.blocks {
                if let BlockKind::Vig {
                    name, condition, ..
                } = &block.kind
                {
                    let candidate = VigBlock {
                        name: name.clone(),
                        condition: condition.clone(),
                        body: block.body.clone(),
                        script_file: loaded.file_name.clone(),
                        line: block.line,
                    };
                    if let Some(existing) = vigs
                        .iter_mut()
                        .find(|vig| vig.name.eq_ignore_ascii_case(name))
                    {
                        *existing = candidate;
                    } else {
                        vigs.push(candidate);
                    }
                }
            }
        }
        self.vm = vm;
        self.vigs = vigs;
        self.synced_loaded_scripts = self.loaded_script_files.clone();
    }

    /// Parse and register an in-memory script under `file_name`. Useful for
    /// tests and embedding; parse errors return [`SessionError::BadScript`].
    pub fn load_script_source(
        &mut self,
        file_name: &str,
        source: &str,
    ) -> Result<(), SessionError> {
        let script = parse_script_named(file_name, source).map_err(|errors| {
            let issues: Vec<ScriptParseIssue> = errors
                .into_iter()
                .map(|error| ScriptParseIssue {
                    file: error.file.unwrap_or_else(|| file_name.to_owned()),
                    line: error.line,
                    message: format!("column {}: {}", error.column, error.message),
                })
                .collect();
            SessionError::BadScript {
                file: file_name.to_owned(),
                issues,
            }
        })?;
        let key = file_name.to_ascii_lowercase();
        if let Some(existing) = self
            .scripts
            .iter_mut()
            .find(|loaded| loaded.file_name.to_ascii_lowercase() == key)
        {
            existing.script = script;
        } else {
            self.scripts.push(LoadedScript {
                file_name: file_name.to_owned(),
                path: PathBuf::from(file_name),
                script,
            });
            self.scripts.sort_by(|left, right| {
                left.file_name
                    .to_ascii_lowercase()
                    .cmp(&right.file_name.to_ascii_lowercase())
            });
        }
        self.loaded_script_files.insert(file_name.to_owned());
        self.rebuild_script_index();
        Ok(())
    }

    /// Load a script file by name from `data/script` and register it.
    pub fn load_script_file(&mut self, file_name: &str) -> Result<(), SessionError> {
        let path = find_script_path(&self.config.data_root, file_name).ok_or_else(|| {
            SessionError::MissingScript {
                name: file_name.to_owned(),
            }
        })?;
        let source = fs::read_to_string(&path).map_err(|error| SessionError::Io {
            path: path.clone(),
            message: error.to_string(),
        })?;
        self.load_script_source(file_name, &source)
    }

    fn find_script_by_file(&self, file_name: &str) -> Option<&LoadedScript> {
        self.scripts
            .iter()
            .find(|script| script.file_name.eq_ignore_ascii_case(file_name))
    }

    fn find_script_by_stem(&self, stem: &str) -> Option<&LoadedScript> {
        self.scripts.iter().find(|script| {
            Path::new(&script.file_name)
                .file_stem()
                .and_then(|value| value.to_str())
                .is_some_and(|value| value.eq_ignore_ascii_case(stem))
        })
    }

    fn is_level_script(&self, script: &LoadedScript) -> bool {
        Path::new(&script.file_name)
            .file_stem()
            .and_then(|value| value.to_str())
            .is_some_and(|stem| self.maps.resolve(stem).is_some())
    }

    fn run_global_setup_once(&mut self) {
        if self.global_setup_done {
            return;
        }
        self.global_setup_done = true;
        let setup_blocks: Vec<(String, Block)> = self
            .scripts
            .iter()
            .filter(|script| !self.is_level_script(script))
            .flat_map(|script| {
                script
                    .script
                    .blocks
                    .iter()
                    .filter(|block| matches!(block.kind, BlockKind::Setup))
                    .map(move |block| (script.file_name.clone(), block.clone()))
            })
            .collect();
        for (file_name, block) in setup_blocks {
            let _ = self.execute_block_job(&block.body, &file_name, "SETUP");
            if self.pending_job.is_some() {
                break;
            }
        }
    }

    fn run_level_setup_for(&mut self, level: &str) {
        let key = level.to_ascii_lowercase();
        self.levels_setups_run.insert(key);
        let Some(script) = self.find_script_by_stem(level).cloned() else {
            return;
        };
        self.current_script = Some(script.file_name.clone());
        self.loaded_script_files.insert(script.file_name.clone());
        let blocks: Vec<Block> = script
            .script
            .blocks
            .iter()
            .filter(|block| matches!(block.kind, BlockKind::Setup))
            .cloned()
            .collect();
        for block in blocks {
            let _ = self.execute_block_job(&block.body, &script.file_name, "SETUP");
            if self.pending_job.is_some() {
                break;
            }
        }
    }

    /// Execute a script statement body with the resumable VM and session host.
    /// Returns `Ok(true)` when the body completed, `Ok(false)` when it yielded
    /// with [`GameSession::pending_job`] set.
    fn execute_block_job(
        &mut self,
        body: &[Statement],
        script_file: &str,
        block_name: &str,
    ) -> Result<bool, SessionError> {
        if self.pending_job.is_some() {
            return Err(SessionError::InvalidState(
                "a script job is already pending".to_owned(),
            ));
        }
        if !self.cutscene_fast_forward {
            self.pending_job_touched.clear();
        }
        self.pending_wait = None;
        self.vm.reset_stats();
        let mut cursor = self.vm.start_body(body);
        match self.resume_cursor_job(&mut cursor, script_file, block_name) {
            Ok(StepOutcome::Completed) => {
                self.pending_job_touched.clear();
                Ok(true)
            }
            Ok(StepOutcome::Yielded) => {
                self.pending_job = Some(PendingScriptJob {
                    cursor,
                    script_file: script_file.to_owned(),
                    block: block_name.to_owned(),
                });
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    fn resume_cursor_job(
        &mut self,
        cursor: &mut ScriptCursor,
        script_file: &str,
        block_name: &str,
    ) -> Result<StepOutcome, SessionError> {
        let mut vm = std::mem::take(&mut self.vm);
        let loops_before = vm.stats().loops_truncated;
        let result = {
            let mut host = SessionScriptHost::new(self);
            vm.resume(cursor, &mut host)
        };
        let truncated = vm.stats().loops_truncated > loops_before;
        self.active_script_variables = None;
        if truncated && self.cutscene_fast_forward {
            self.script_errors.push(ScriptErrorRecord {
                script: script_file.to_owned(),
                block: block_name.to_owned(),
                line: 0,
                command: None,
                message: "fast-forward loop iteration limit truncated WHILE loop".to_owned(),
            });
            self.cutscene_skip_incomplete = true;
        }
        if let Err(error) = &result {
            vm.abort_cursor(cursor);
            self.script_errors.push(ScriptErrorRecord {
                script: script_file.to_owned(),
                block: block_name.to_owned(),
                line: error.line,
                command: error.command.clone(),
                message: error.message.clone(),
            });
            if self.cutscene_fast_forward {
                self.cutscene_skip_incomplete = true;
            }
        }
        self.vm = vm;
        self.apply_pending_flag_sets();
        self.rebuild_script_index_if_dirty();
        match result {
            Ok(outcome) => Ok(outcome),
            Err(error) => Err(SessionError::Script(error)),
        }
    }

    fn wait_is_ready(&self) -> bool {
        match self.pending_wait.as_ref() {
            None => true,
            Some(PendingWait::Speech) => !self.dialogue.is_speaking(),
            Some(PendingWait::Choice) => !self.dialogue.menu_active(),
            Some(PendingWait::Character { char_id, .. }) => {
                !self.dialogue.has_pending_control(char_id)
            }
            Some(PendingWait::Ticks { remaining }) => *remaining == 0,
            Some(PendingWait::Clock { deadline_ms }) => {
                self.script_abort || self.script_clock_ms() >= *deadline_ms
            }
            Some(PendingWait::Fade) => !self.presentation.fade.active,
            Some(PendingWait::Camera) => !self.presentation.camera.moving,
            Some(PendingWait::DoorStill { door }) => self.door_still_wait_ready(door),
        }
    }

    fn door_still_wait_ready(&self, name: &str) -> bool {
        let transitioning = |state: DoorState| {
            matches!(
                state,
                DoorState::Closing | DoorState::Opening | DoorState::Locking
            )
        };
        if let Some(level) = self.active_level() {
            if let Ok(door) = self.entities.door_by_map_name(&level, name) {
                return !transitioning(door.state);
            }
        }
        let doors = self.entities.doors_named(name);
        if doors.len() == 1 {
            return !transitioning(doors[0].state);
        }
        true
    }

    fn tick_presentation_controls(&mut self) {
        let mut damaged = BTreeSet::new();
        for character in self.entities.characters() {
            if (character.unknown_a8 & 1) != 0 || character.hp < character.max_hp {
                damaged.insert(character.script_id.to_ascii_lowercase());
            }
        }
        let mut sight = self.presentation.sight_of_player.clone();
        // Deterministic approximation of "sight of player": any living
        // character within the AI sight range observes the player. Scripts or
        // tests can also call `notify_sight_of_player` explicitly.
        let sight_range = self.ai.config().sight_range;
        let range_sq = sight_range * sight_range;
        let observed: Vec<String> = match self.entities.find_character_by_name("P") {
            Some(player) if player.is_alive() => {
                let px = f32::from(player.position.x);
                let py = f32::from(player.position.y);
                self.entities
                    .characters()
                    .filter(|character| {
                        character.is_alive() && !character.script_id.eq_ignore_ascii_case("P")
                    })
                    .filter(|character| {
                        let dx = f32::from(character.position.x) - px;
                        let dy = f32::from(character.position.y) - py;
                        dx * dx + dy * dy <= range_sq
                    })
                    .map(|character| character.script_id.to_ascii_lowercase())
                    .collect()
            }
            _ => Vec::new(),
        };
        for key in observed {
            if self.presentation.sight_of_player.insert(key.clone()) {
                sight.insert(key);
            }
        }
        for filter in &mut self.presentation.filters {
            if !filter.active {
                continue;
            }
            let character = filter.character.to_ascii_lowercase();
            if filter.kind.eq_ignore_ascii_case("CompletesOnDamaged")
                && damaged.contains(&character)
            {
                filter.active = false;
                filter.completed = true;
                continue;
            }
            if filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
                && sight.contains(&character)
            {
                filter.active = false;
                filter.completed = true;
                continue;
            }
            if let Some(remaining) = filter.remaining_ticks.as_mut() {
                if *remaining > 0 {
                    *remaining -= 1;
                }
                if *remaining == 0 {
                    filter.active = false;
                    filter.completed = true;
                }
            }
        }

        let mut flags = Vec::new();
        for control in &mut self.presentation.filter_controls {
            if !control.active {
                continue;
            }
            let character = control.character.to_ascii_lowercase();
            if sight.contains(&character) {
                control.active = false;
                control.completed = true;
                control.requires_sight_of_player = false;
                if let Some(flag) = control.flag.clone() {
                    flags.push(flag);
                }
                continue;
            }
            if control.requires_sight_of_player {
                continue;
            }
            if let Some(remaining) = control.remaining_ticks.as_mut() {
                if *remaining > 0 {
                    *remaining -= 1;
                }
                if *remaining == 0 {
                    control.active = false;
                    control.completed = true;
                    if let Some(flag) = control.flag.clone() {
                        flags.push(flag);
                    }
                }
            }
        }
        for flag in flags {
            self.queue_flag_set(&flag, 0);
        }

        // Inline Filter wrappers and sight triggers.
        for filter in &mut self.presentation.inline_filters {
            if !filter.active {
                continue;
            }
            let character = filter.character.to_ascii_lowercase();
            if filter.kind.eq_ignore_ascii_case("CompletesOnDamaged")
                && damaged.contains(&character)
            {
                filter.active = false;
                filter.completed = true;
                continue;
            }
            if filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
                && sight.contains(&character)
            {
                filter.active = false;
                filter.completed = true;
                continue;
            }
            if let Some(remaining) = filter.remaining_ticks.as_mut() {
                if *remaining > 0 {
                    *remaining -= 1;
                }
                if *remaining == 0 {
                    filter.active = false;
                    filter.completed = true;
                }
            }
        }
        for key in sight.clone() {
            self.apply_sight_triggers_for(&key);
        }

        let waiting: Vec<String> = self
            .presentation
            .wait_until_damaged
            .iter()
            .cloned()
            .collect();
        for name in waiting {
            let key = name.to_ascii_lowercase();
            let is_damaged = damaged.contains(&key)
                || self
                    .entities
                    .find_character_by_name(&name)
                    .is_some_and(|character| {
                        (character.unknown_a8 & 1) != 0 || character.hp < character.max_hp
                    });
            if is_damaged {
                self.presentation.wait_until_damaged.remove(&name);
            }
        }

        let now = self.clock_ms();
        let mut due = Vec::new();
        let mut remaining = Vec::new();
        for notification in self.presentation.scheduled_notifications.drain(..) {
            if notification.due_ms <= now {
                due.push(notification);
            } else {
                remaining.push(notification);
            }
        }
        self.presentation.scheduled_notifications = remaining;
        due.sort_by_key(|notification| notification.due_ms);
        for notification in due {
            if self.pending_job.is_some() {
                self.presentation.scheduled_notifications.push(notification);
                continue;
            }
            self.presentation
                .fired_notifications
                .push(notification.vig.clone());
            if self.presentation.fired_notifications.len() > 256 {
                let drain = self.presentation.fired_notifications.len() - 256;
                self.presentation.fired_notifications.drain(0..drain);
            }
            let _ = self.run_vig_now(&notification.vig);
        }
        self.apply_pending_flag_sets();
    }

    fn resume_pending_job_if_ready(&mut self) -> Result<(), SessionError> {
        let ready = self.wait_is_ready();
        if !ready {
            return Ok(());
        }
        let Some(mut job) = self.pending_job.take() else {
            self.pending_wait = None;
            return Ok(());
        };
        self.pending_wait = None;
        let result = self.resume_cursor_job(&mut job.cursor, &job.script_file, &job.block);
        match result {
            Ok(StepOutcome::Completed) => {
                self.pending_job_touched.clear();
                Ok(())
            }
            Ok(StepOutcome::Yielded) => {
                self.pending_job = Some(job);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn poll_vigs(&mut self) {
        let vigs = std::mem::take(&mut self.vigs);
        for vig in &vigs {
            if self.pending_job.is_some() || self.script_abort {
                break;
            }
            match self.evaluate_condition(&vig.condition) {
                Ok(true) => {
                    self.record_vig_trigger(&vig.name);
                    let _ = self.execute_block_job(&vig.body, &vig.script_file, &vig.name);
                }
                Ok(false) => {}
                Err(error) => {
                    self.script_errors.push(ScriptErrorRecord {
                        script: vig.script_file.clone(),
                        block: vig.name.clone(),
                        line: vig.line,
                        command: None,
                        message: error.message,
                    });
                }
            }
        }
        self.vigs = vigs;
    }

    fn evaluate_condition(&mut self, condition: &Expr) -> Result<bool, VmError> {
        let mut vm = std::mem::take(&mut self.vm);
        let result = {
            let mut host = SessionScriptHost::new(self);
            vm.evaluate(condition, &mut host)
        };
        self.active_script_variables = None;
        self.vm = vm;
        result
    }

    /// Run a named VIG body immediately (condition is not evaluated here,
    /// matching `RunS`). Returns `Ok(false)` when no such VIG is registered.
    pub fn run_vig_now(&mut self, name: &str) -> Result<bool, SessionError> {
        self.sync_script_index_for_active_map();
        let Some(vig) = self
            .vigs
            .iter()
            .find(|vig| vig.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return Ok(false);
        };
        self.record_vig_trigger(&vig.name);
        self.execute_block_job(&vig.body, &vig.script_file, &vig.name)?;
        Ok(true)
    }

    /// Run a VIG through `TryToRunS` semantics: evaluate its condition first.
    pub fn try_run_vig_now(&mut self, name: &str) -> Result<bool, SessionError> {
        self.sync_script_index_for_active_map();
        let Some(vig) = self
            .vigs
            .iter()
            .find(|vig| vig.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return Ok(false);
        };
        if !self.evaluate_condition(&vig.condition)? {
            return Ok(false);
        }
        self.record_vig_trigger(&vig.name);
        self.execute_block_job(&vig.body, &vig.script_file, &vig.name)?;
        Ok(true)
    }

    /// Execute a raw script action through the session host. Useful for tests
    /// and direct input; blocking outcomes are queued as the pending wait.
    pub fn execute_action(&mut self, command: &str, args: &[&str]) -> Result<(), SessionError> {
        let owned: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
        let outcome = self.dispatch_action_strings(command, &owned)?;
        if let ActionOutcome::Wait(wait) = outcome {
            self.pending_wait = Some(wait);
        }
        self.apply_pending_flag_sets();
        self.rebuild_script_index_if_dirty();
        self.sync_animations_from_world();
        self.audio.drain();
        Ok(())
    }

    fn consume_message_queue(&mut self) {
        let queued: Vec<String> = self.dialogue.message_queue().to_vec();
        let keep: Vec<String> = queued
            .iter()
            .filter(|message| {
                message.len() >= 2
                    && (message[..2].eq_ignore_ascii_case("t_")
                        || message[..2].eq_ignore_ascii_case("m_"))
            })
            .cloned()
            .collect();
        if keep.len() != queued.len() {
            self.dialogue.clear_message_queue();
            for message in keep {
                let _ = self.dialogue.post_message(&message);
            }
        }
    }

    fn process_pending_events(&mut self) {
        let pending = std::mem::take(&mut self.pending_events);
        if pending.is_empty() {
            return;
        }
        self.event_log.extend(pending);
        const MAX_EVENT_LOG: usize = 1024;
        if self.event_log.len() > MAX_EVENT_LOG {
            let drain = self.event_log.len() - MAX_EVENT_LOG;
            self.event_log.drain(0..drain);
        }
    }

    /// Script host execution helper kept public for examples/tests that need
    /// to drive a raw action list.
    pub fn execute_value_action(
        &mut self,
        command: &str,
        args: &[Value],
    ) -> Result<(), SessionError> {
        let owned: Vec<String> = args
            .iter()
            .map(|value| match value {
                Value::Int(int) => int.to_string(),
                Value::Word(text) | Value::Text(text) => text.clone(),
            })
            .collect();
        let outcome = self.dispatch_action_strings(command, &owned)?;
        if let ActionOutcome::Wait(wait) = outcome {
            self.pending_wait = Some(wait);
        }
        self.apply_pending_flag_sets();
        self.rebuild_script_index_if_dirty();
        self.sync_animations_from_world();
        self.audio.drain();
        Ok(())
    }
}

fn start_position(world: &WorldMap, start: &crate::world::PlayerStart) -> (WorldPosition, f32) {
    let x = start
        .x
        .saturating_add(i32::from(start.size_a) / 2)
        .clamp(0, i32::from(u16::MAX)) as u16;
    let y = start
        .y
        .saturating_add(i32::from(start.size_b) / 2)
        .clamp(0, i32::from(u16::MAX)) as u16;
    let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
    (WorldPosition::new(x, y, z), start.angle)
}

fn load_item_database(data_root: &Path) -> Result<ItemDatabase, SessionError> {
    let obj_path = find_data_file(data_root, "obj.dat");
    let Some(obj_path) = obj_path else {
        return ItemDatabase::parse_obj_str("").map_err(SessionError::ItemDatabase);
    };
    let iobjs_path = find_data_file(data_root, "iobjs.dat");
    match iobjs_path {
        Some(_) => ItemDatabase::load(data_root).map_err(SessionError::ItemDatabase),
        None => ItemDatabase::parse_obj_file(&obj_path).map_err(SessionError::ItemDatabase),
    }
}

fn find_data_file(root: &Path, file_name: &str) -> Option<PathBuf> {
    for base in [root.to_path_buf(), root.join("data")] {
        let direct = base.join(file_name);
        if direct.is_file() {
            return Some(direct);
        }
        if let Ok(entries) = fs::read_dir(&base) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.eq_ignore_ascii_case(file_name) && entry.path().is_file() {
                        return Some(entry.path());
                    }
                }
            }
        }
    }
    None
}

fn load_dialogue_data(data_root: &Path) -> (TextDictionary, ProfileRegistry) {
    let dictionary = load_stage1_dictionary(data_root).unwrap_or_else(|_| TextDictionary::new());
    let cinfo = find_data_file(data_root, "cinfo.dat");
    let profiles = cinfo
        .and_then(|path| ProfileRegistry::load_cinfo(&path).ok())
        .unwrap_or_else(ProfileRegistry::new);
    (dictionary, profiles)
}

fn find_script_path(data_root: &Path, file_name: &str) -> Option<PathBuf> {
    let script_dir = data_root.join("data").join("script");
    let direct = script_dir.join(file_name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(&script_dir).ok()?;
    for entry in entries.flatten() {
        if let Some(name) = entry.file_name().to_str() {
            if name.eq_ignore_ascii_case(file_name) && entry.path().is_file() {
                return Some(entry.path());
            }
        }
    }
    None
}

impl fmt::Display for GameSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "GameSnapshot(tick={}, map={:?}, entities={}/{}/{}, items={}, flags={}, ai_actors={}, combat_slots={})",
            self.tick,
            self.map.as_ref().map(|map| map.map_id.as_str()),
            self.entities.characters.len(),
            self.entities.objects.len(),
            self.entities.doors.len(),
            self.inventory.item_pool.slots.len(),
            self.flags.len(),
            self.ai.actors.len(),
            self.combat.actors.len()
        )
    }
}

/// True when a script statement list contains an 8-argument all-zero
/// `SetWeather` command. Original interior level scripts call this in
/// `SETUP`/`TempSetup` to clear weather on entry.
fn statements_clear_weather(statements: &[Statement]) -> bool {
    statements.iter().any(|statement| match statement {
        Statement::Command(command) => {
            command.name.eq_ignore_ascii_case("setweather")
                && command.args.len() == 8
                && command
                    .args
                    .iter()
                    .all(|argument| matches!(argument, crate::script::parser::Argument::Int(0)))
        }
        Statement::If {
            then_branch,
            else_branch,
            ..
        } => {
            statements_clear_weather(then_branch)
                || else_branch.as_deref().is_some_and(statements_clear_weather)
        }
        Statement::While { body, .. } => statements_clear_weather(body),
        Statement::Switch { cases, default, .. } => {
            cases
                .iter()
                .any(|case| statements_clear_weather(&case.body))
                || default
                    .as_ref()
                    .is_some_and(|default| statements_clear_weather(&default.body))
        }
    })
}

#[allow(dead_code)]
fn _keep_imports(
    _: &Script,
    _: &CharacterId,
    _: &ItemId,
    _: &SessionEntityContext<'_>,
    _: &VoicePartMap,
) {
}
