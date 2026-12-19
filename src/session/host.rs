//! Script host adapter and subsystem dispatch for `GameSession`.

use std::collections::{BTreeMap, HashMap};

use crate::ai::ControllerKind;
use crate::dialogue::{self, CommandOutcome as DialogueOutcome};
use crate::entity::{
    Alignment, EntityContext, EntityError, EntityMessage, NamedPosition, WorldPosition,
    handles_predicate as entity_handles_predicate,
};
use crate::inventory::{
    CommandHost, CommandOutcome as InventoryOutcome, CommandProcessor, InventoryError,
};
use crate::script::{ScriptHost, Value, VmError};
use crate::world::WorldMap;

use super::GameSession;
use super::error::SessionError;
use super::events::SessionEvent;
use super::presentation::{
    AmbientRecord, CameraMode, CaptureNotification, CaptureRecord, CartState, ControlSpec,
    ControllerStackState, CreditLineRecord, DelayedControlRecord, DoveState, EffectRecord,
    EquipmentTheftRecord, FilterControlRecord, FilterRecord, FireRecord, HudMessage,
    HudMessageRecord, InlineFilterRecord, LiquidState, McapOverride, MessagePumpState,
    QUEST_ACTIVE, QuestEntry, ScheduledNotification, SequenceMode, SequenceState, ShopPanelState,
    SightTriggerRecord, SpecialControlRecord, SpellPanelState, SwapRecord, TeleportMoveRecord,
    UiPanelState,
};
use super::state::{PendingWait, SessionInventoryState};

/// Result of one session-level script action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ActionOutcome {
    Continue,
    Wait(PendingWait),
}

/// Default duration in session ticks (100 ms each) for a bare `Capture`
/// command with no explicit duration argument. This is a deterministic
/// approximation until the original animation clip table is decoded.
const DEFAULT_CAPTURE_TICKS: u32 = 10;

/// Entity-context adapter backed by the active world and VM flag snapshot.
pub(crate) struct SessionEntityContext<'a> {
    pub world: Option<&'a WorldMap>,
    pub variables: Option<&'a HashMap<String, i64>>,
    pub carts: Option<&'a BTreeMap<i32, CartState>>,
    pub events: Vec<SessionEvent>,
}

impl<'a> SessionEntityContext<'a> {
    pub fn new(world: Option<&'a WorldMap>, variables: Option<&'a HashMap<String, i64>>) -> Self {
        Self {
            world,
            variables,
            carts: None,
            events: Vec::new(),
        }
    }

    pub fn with_carts(
        world: Option<&'a WorldMap>,
        variables: Option<&'a HashMap<String, i64>>,
        carts: Option<&'a BTreeMap<i32, CartState>>,
    ) -> Self {
        Self {
            world,
            variables,
            carts,
            events: Vec::new(),
        }
    }
}

pub(crate) fn world_named_position(world: &WorldMap, name: &str) -> Option<NamedPosition> {
    let find = |points: &[crate::world::NamedPoint]| {
        points
            .iter()
            .find(|point| point.id.eq_ignore_ascii_case(name))
            .map(|point| NamedPosition {
                name: point.id.clone(),
                x: point.x.clamp(0, i32::from(u16::MAX)) as u16,
                y: point.y.clamp(0, i32::from(u16::MAX)) as u16,
                angle: point.angle,
                size_a: point.size_a,
                size_b: point.size_b,
                linked_id: point.linked_id.clone(),
            })
    };
    find(&world.text().spos).or_else(|| find(&world.text().tele))
}

impl EntityContext for SessionEntityContext<'_> {
    fn current_map(&self) -> Option<&str> {
        self.world.map(|world| world.entry().level.as_str())
    }

    fn find_position(&self, name: &str) -> Option<NamedPosition> {
        let world = self.world?;
        world_named_position(world, name)
    }

    fn point_in_area(&self, area: &str, x: u16, y: u16) -> bool {
        let Some(world) = self.world else {
            return false;
        };
        let Some(area) = world
            .areas()
            .iter()
            .find(|candidate| candidate.name.eq_ignore_ascii_case(area))
        else {
            return false;
        };
        let x = i32::from(x);
        let y = i32::from(y);
        area.rectangles.iter().any(|rect| rect.contains(x, y))
    }

    fn terrain_height(&self, x: u16, y: u16) -> Option<i32> {
        self.world?.height_at(i32::from(x), i32::from(y))
    }

    fn cart_position(&self, cart_id: u32) -> Option<(u16, u16)> {
        let carts = self.carts?;
        let cart = carts.get(&(cart_id as i32))?;
        let (x, y) = cart.position?;
        Some((
            x.clamp(0, i32::from(u16::MAX)) as u16,
            y.clamp(0, i32::from(u16::MAX)) as u16,
        ))
    }

    fn script_flag_value(&self, name: &str) -> Option<i64> {
        let variables = self.variables?;
        Some(
            variables
                .get(&name.to_ascii_lowercase())
                .copied()
                .unwrap_or(0),
        )
    }

    fn message(&mut self, message: EntityMessage) {
        self.events.push(SessionEvent::Entity(message));
    }
}

/// Inventory `CommandHost` backed by session-owned inventories and shops.
pub(crate) struct SessionInventoryHost<'a> {
    pub state: &'a mut SessionInventoryState,
    pub current_map: String,
}

impl CommandHost for SessionInventoryHost<'_> {
    fn current_map_tag(&self) -> &str {
        &self.current_map
    }

    fn find_character(&self, name: &str) -> Option<usize> {
        self.state.find_index(name)
    }

    fn character(&self, index: usize) -> Option<&crate::inventory::CharacterInventory> {
        self.state
            .characters
            .get(index)
            .map(|entry| &entry.inventory)
    }

    fn character_mut(&mut self, index: usize) -> Option<&mut crate::inventory::CharacterInventory> {
        self.state
            .characters
            .get_mut(index)
            .map(|entry| &mut entry.inventory)
    }

    fn player_index(&self) -> Option<usize> {
        self.state.player_index()
    }

    fn is_player(&self, index: usize) -> bool {
        self.state.player_index() == Some(index)
    }

    fn grant_world_item(
        &mut self,
        pool: &mut crate::inventory::ItemPool,
        item: crate::inventory::ItemId,
    ) -> Result<(), InventoryError> {
        let map_tag = self.current_map.clone();
        let instance = pool.get_mut(item)?;
        if instance.tag == "new" || instance.tag.is_empty() {
            instance.tag = map_tag;
        }
        Ok(())
    }

    fn delete_world_items_with_id(
        &mut self,
        pool: &mut crate::inventory::ItemPool,
        db: &crate::inventory::ItemDatabase,
        object_id: &str,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let map_tag = self.current_map.clone();
        let ids: Vec<crate::inventory::ItemId> = pool
            .iter_active()
            .filter(|(_, instance)| {
                instance.def_ref == def_ref && instance.tag.eq_ignore_ascii_case(&map_tag)
            })
            .map(|(id, _)| id)
            .collect();
        for id in &ids {
            let instance = pool.get_mut(*id)?;
            instance.name = "Someone".to_owned();
            instance.mark_deleted();
            instance.clear_cell_link();
        }
        Ok(ids.len())
    }

    fn drop_item_to_world(
        &mut self,
        pool: &mut crate::inventory::ItemPool,
        _db: &crate::inventory::ItemDatabase,
        item: crate::inventory::ItemId,
    ) -> Result<(), InventoryError> {
        let map_tag = self.current_map.clone();
        let instance = pool.get_mut(item)?;
        instance.tag = map_tag;
        instance.slot_index = 0;
        Ok(())
    }

    fn find_world_container(
        &mut self,
        pool: &mut crate::inventory::ItemPool,
        db: &crate::inventory::ItemDatabase,
        container_id: &str,
        container_name: &str,
    ) -> Result<Option<crate::inventory::ItemId>, InventoryError> {
        let def_ref = db.resolve_ref(container_id)?;
        let map_tag = self.current_map.clone();
        let found = pool
            .iter_active()
            .find(|(_, instance)| {
                instance.def_ref == def_ref
                    && instance.capacity > 0
                    && instance.tag.eq_ignore_ascii_case(&map_tag)
                    && (container_name.is_empty()
                        || instance.name.eq_ignore_ascii_case(container_name))
            })
            .map(|(id, _)| id);
        Ok(found)
    }

    fn identify_world_item(
        &mut self,
        pool: &mut crate::inventory::ItemPool,
        db: &crate::inventory::ItemDatabase,
        object_id: &str,
        map_tag: &str,
    ) -> Result<usize, InventoryError> {
        let def_ref = db.resolve_ref(object_id)?;
        let found = pool
            .iter_active()
            .find(|(_, instance)| {
                instance.def_ref == def_ref
                    && (instance.tag.eq_ignore_ascii_case(map_tag)
                        || instance.name.eq_ignore_ascii_case(map_tag))
            })
            .map(|(id, _)| id);
        if let Some(id) = found {
            pool.get_mut(id)?.set_identified(true);
            return Ok(1);
        }
        Ok(0)
    }

    fn shop(&self, name: &str) -> Option<&crate::inventory::Shop> {
        self.state.shop(name)
    }

    fn shop_mut(&mut self, name: &str) -> Option<&mut crate::inventory::Shop> {
        self.state.shop_mut(name)
    }
}

/// `ScriptHost` implementation that borrows the live session while the VM is
/// temporarily moved out for execution.
pub(crate) struct SessionScriptHost<'a> {
    pub session: &'a mut GameSession,
    yield_requested: bool,
}

impl<'a> SessionScriptHost<'a> {
    pub fn new(session: &'a mut GameSession) -> Self {
        Self {
            session,
            yield_requested: false,
        }
    }
}

impl ScriptHost for SessionScriptHost<'_> {
    fn predicate(&mut self, atom: &str) -> Result<bool, VmError> {
        let empty = HashMap::new();
        let variables = &empty;
        self.session.predicate_with_variables(atom, variables)
    }

    fn predicate_with_variables(
        &mut self,
        atom: &str,
        variables: &HashMap<String, i64>,
    ) -> Result<bool, VmError> {
        self.session.predicate_with_variables(atom, variables)
    }

    fn sync_variables(&mut self, variables: &HashMap<String, i64>) {
        self.session.active_script_variables = Some(variables.clone());
    }

    fn action(&mut self, command: &str, args: &[Value]) -> Result<(), VmError> {
        let lower = command.to_ascii_lowercase();
        let args: Vec<String> = args
            .iter()
            .map(|value| match value {
                Value::Int(int) => int.to_string(),
                Value::Word(text) | Value::Text(text) => text.clone(),
            })
            .collect();
        match self.session.dispatch_action_strings(&lower, &args) {
            Ok(ActionOutcome::Continue) => Ok(()),
            Ok(ActionOutcome::Wait(wait)) => {
                self.session.pending_wait = Some(wait);
                self.yield_requested = true;
                Ok(())
            }
            Err(error) => Err(VmError::new(0, Some(&lower), error.to_string())),
        }
    }

    fn take_yield_request(&mut self) -> bool {
        let requested = self.yield_requested;
        self.yield_requested = false;
        requested
    }

    fn last_choice(&self) -> i64 {
        i64::from(self.session.dialogue.last_choice())
    }

    fn random_below(&mut self, upper: i64) -> Result<i64, VmError> {
        if upper <= 0 {
            return Err(VmError::at_line(
                0,
                format!("RAND bound must be positive, got {upper}"),
            ));
        }
        let raw = self.session.rng.next_u64();
        self.session.last_random = raw;
        Ok((raw % upper as u64) as i64)
    }
}

impl GameSession {
    /// Active level name, if a map is loaded.
    pub(crate) fn active_level(&self) -> Option<String> {
        self.world
            .as_ref()
            .map(|world| world.entry().level.clone())
            .or_else(|| self.active_map.clone())
    }

    pub(crate) fn predicate_with_variables(
        &mut self,
        atom: &str,
        variables: &HashMap<String, i64>,
    ) -> Result<bool, VmError> {
        let lower = atom.to_ascii_lowercase();
        match lower.as_str() {
            "onesec" => return Ok(self.timers.onesec),
            "halfsec" => return Ok(self.timers.halfsec),
            "tenthsec" => return Ok(self.timers.tenthsec),
            "tensec" => return Ok(self.timers.tensec),
            "fivesec" => return Ok(self.timers.fivesec),
            "onemin" => return Ok(self.timers.onemin),
            "speaking" => return Ok(self.dialogue.is_speaking()),
            "menuexit" => return Ok(self.dialogue.menu_exit()),
            "epchanged" => {
                let remembered = self.remembered_ep;
                let current = self
                    .entities
                    .find_character_by_name("P")
                    .map(|character| character.ep);
                return Ok(matches!((remembered, current), (Some(a), Some(b)) if a != b));
            }
            "creditspaused" => return Ok(self.presentation.epilogue.credits_paused),
            "creditsskip" => return Ok(self.presentation.epilogue.credits_skip),
            "hascrucibusrepairedsomething" => return Ok(self.presentation.crucibus_repaired),
            "incombat" => {
                self.sync_ai_from_entities();
                let result = self
                    .entities
                    .find_character_by_name("P")
                    .and_then(|character| self.ai_actor_for_character.get(&character.id))
                    .and_then(|actor_id| self.ai.actor(*actor_id))
                    .is_some_and(|actor| actor.in_combat());
                return Ok(result);
            }
            _ => {}
        }
        if let Some(name) = lower.strip_prefix("cc-") {
            return Ok(self.character_control_complete(name));
        }
        if let Some(name) = lower.strip_prefix("hsactive-") {
            return Ok(self.script_meta.hex_stones.is_active(name));
        }
        if let Some(name) = lower.strip_prefix("flying-") {
            return Ok(self
                .presentation
                .doves
                .get(&name.to_ascii_lowercase())
                .is_some_and(|dove| dove.flying));
        }
        if let Some(rest) = lower.strip_prefix("gotore-") {
            let needed = match rest.parse::<u32>() {
                Ok(value) => value,
                Err(_) => return Ok(false),
            };
            let Some(inventory) = self.inventory.find("P") else {
                return Ok(false);
            };
            let count = inventory
                .backpack
                .count_item_recursive(&self.items, &self.item_db, "diingot")
                .unwrap_or(0);
            return Ok(count >= needed);
        }
        if let Some(name) = lower.strip_prefix("isinvisible-") {
            return Ok(self
                .entities
                .find_character_by_name(name)
                .is_some_and(|character| !character.visible));
        }
        if let Some(rest) = lower.strip_prefix("cartxpastposid-") {
            return Ok(self.cart_past_posid(rest, true));
        }
        if let Some(rest) = lower.strip_prefix("cartypastposid-") {
            return Ok(self.cart_past_posid(rest, false));
        }
        if let Some(name) = lower.strip_prefix("cansee-") {
            return Ok(self
                .presentation
                .sight_of_player
                .contains(&name.to_ascii_lowercase()));
        }
        if lower.starts_with("isplaying-") {
            return self
                .audio
                .engine_mut()
                .handle_predicate(atom)
                .map_err(|error| VmError::at_line(0, format!("audio predicate error: {error}")));
        }
        if lower.starts_with("msg-") {
            return Ok(self.dialogue.matches_message_condition(atom));
        }
        if lower.starts_with("lang-") {
            let requested = atom.get(5..).unwrap_or("");
            return Ok(self.dialogue.language().eq_ignore_ascii_case(requested));
        }
        if lower.starts_with("damaged-")
            || lower.starts_with("isdead-")
            || lower.starts_with("incombat-")
        {
            return self
                .combat_predicate(atom, variables)
                .map_err(|error| VmError::at_line(0, error.to_string()));
        }
        if lower.starts_with("locked-")
            || lower.starts_with("canbehit-")
            || lower.starts_with("isfrozen-")
        {
            return self
                .ai_predicate(atom)
                .map_err(|error| VmError::at_line(0, error.to_string()));
        }
        if lower.starts_with("afford-")
            || lower.starts_with("isequiped-")
            || lower.starts_with("isinshop-")
            || lower.starts_with("isexamined-")
        {
            return self
                .inventory_predicate(atom)
                .map_err(|error| VmError::at_line(0, error.to_string()));
        }
        if lower.starts_with("pos-") {
            let mut entity_result = false;
            if entity_handles_predicate(atom) {
                let result = {
                    let world = self.world.as_ref();
                    let ctx = SessionEntityContext::with_carts(
                        world,
                        Some(variables),
                        Some(&self.presentation.carts),
                    );
                    self.entities.handle_predicate(atom, &ctx)
                };
                entity_result = result.map_err(|error| {
                    VmError::at_line(0, format!("entity predicate error: {error}"))
                })?;
            }
            if entity_result {
                return Ok(true);
            }
            return self
                .inventory_pos_predicate(atom)
                .map_err(|error| VmError::at_line(0, error.to_string()));
        }
        if entity_handles_predicate(atom) {
            let result = {
                let world = self.world.as_ref();
                let ctx = SessionEntityContext::with_carts(
                    world,
                    Some(variables),
                    Some(&self.presentation.carts),
                );
                self.entities.handle_predicate(atom, &ctx)
            };
            return result
                .map_err(|error| VmError::at_line(0, format!("entity predicate error: {error}")));
        }
        // Unknown atoms in the original VM read as absent CFlags entry -> false.
        Ok(false)
    }

    /// Complete pending `UUComplete` character controls whose actor is
    /// missing/dead or whose finite controller and capture timer finished.
    pub(crate) fn complete_finished_control_actions(&mut self) {
        let pending = self.dialogue.pending_control_names();
        for name in pending {
            let complete = match self.entities.find_character_by_name(&name) {
                None => true,
                Some(character) if !character.is_alive() => true,
                Some(_) => self.character_control_complete(&name),
            };
            if complete {
                self.complete_control_action(&name);
            }
        }
    }

    pub(crate) fn character_control_complete(&self, name: &str) -> bool {
        let Some(character) = self.entities.find_character_by_name(name) else {
            return false;
        };
        if !character.is_alive() {
            return false;
        }
        let key = name.to_ascii_lowercase();
        if self
            .presentation
            .active_captures
            .get(&key)
            .is_some_and(|remaining| *remaining > 0)
        {
            return false;
        }
        if let Some(actor_id) = self.ai_actor_for_character.get(&character.id) {
            if let Some(actor) = self.ai.actor(*actor_id) {
                // Finite `LookAt`/`LookAtTurn` controllers complete on the next
                // AI update, while persistent `LookAtTurnFollow` controllers
                // stay on the stack. `MeetBartIntro` (faith) and
                // `playerandskorn` (monex) leave persistent `LookAtTurnFollow`
                // controllers on P before `AddControl P LookAtTurn ...` and
                // `UUComplete P`, so a stack of only LookAt facing controllers
                // must not block UUComplete. Non-LookAt movement/attack/engage/
                // follow controllers still hold it.
                return actor.is_idle()
                    || actor
                        .controllers
                        .iter()
                        .all(|controller| matches!(controller.kind, ControllerKind::LookAt(_)));
            }
        }
        true
    }

    pub(crate) fn cart_past_posid(&self, rest: &str, x_axis: bool) -> bool {
        let Some((cart_text, posid)) = rest.split_once('-') else {
            return false;
        };
        let Ok(cart_id) = cart_text.parse::<i32>() else {
            return false;
        };
        let Some(cart) = self.presentation.carts.get(&cart_id) else {
            return false;
        };
        let Some((cx, cy)) = cart.position else {
            return false;
        };
        let Some(world) = self.world.as_ref() else {
            return false;
        };
        let Some(point) = world_named_position(world, posid) else {
            return false;
        };
        let (px, py) = point.center();
        if x_axis {
            cx >= i32::from(px)
        } else {
            cy >= i32::from(py)
        }
    }

    fn inventory_pos_predicate(&self, atom: &str) -> Result<bool, SessionError> {
        let rest = atom.get(4..).unwrap_or("");
        let Some((character_name, object_name)) = rest.split_once('-') else {
            return Ok(false);
        };
        if character_name.is_empty() || object_name.is_empty() {
            return Ok(false);
        }
        let Some(inventory) = self.inventory.find(character_name) else {
            return Ok(false);
        };
        let mut candidates = vec![object_name.to_owned()];
        if let Some((_key, placement)) = self.entities.placements().find_by_name(object_name) {
            if !placement.item_type.eq_ignore_ascii_case(object_name) {
                candidates.push(placement.item_type.clone());
            }
        }
        for candidate in candidates {
            if self.item_db.find_ref(&candidate).is_none() {
                continue;
            }
            if inventory
                .backpack
                .find_by_id_recursive(&self.items, &self.item_db, &candidate)?
                .is_some()
            {
                return Ok(true);
            }
            if let Some(held) = inventory.equipment.held {
                if self
                    .items
                    .get_active(held)
                    .ok()
                    .and_then(|instance| self.item_db.get(instance.def_ref))
                    .is_some_and(|def| def.id.eq_ignore_ascii_case(&candidate))
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn inventory_command(
        &mut self,
        tokens: &[String],
    ) -> Result<InventoryOutcome, SessionError> {
        let current_map = self.active_level().unwrap_or_default();
        let outcome = {
            let GameSession {
                item_db,
                items,
                inventory,
                ..
            } = self;
            let mut host = SessionInventoryHost {
                state: inventory,
                current_map,
            };
            let mut processor = CommandProcessor::new(item_db, items, &mut host);
            processor.handle_command(tokens)?
        };
        self.sync_inventory_gold_to_entities();
        Ok(outcome)
    }

    pub(crate) fn inventory_predicate(&mut self, atom: &str) -> Result<bool, SessionError> {
        let current_map = self.active_level().unwrap_or_default();
        let result = {
            let GameSession {
                item_db,
                items,
                inventory,
                ..
            } = self;
            let mut host = SessionInventoryHost {
                state: inventory,
                current_map,
            };
            let mut processor = CommandProcessor::new(item_db, items, &mut host);
            processor.handle_predicate(atom)?
        };
        Ok(result)
    }

    pub(crate) fn sync_inventory_gold_to_entities(&mut self) {
        for entry in &self.inventory.characters {
            if let Ok(character) = self.entities.character_by_name_mut(&entry.name) {
                character.gold = entry.inventory.gold;
            }
        }
    }

    pub(crate) fn ensure_inventory_for_character(&mut self, name: &str) {
        if self.inventory.find_index(name).is_some() {
            return;
        }
        let mut inventory = crate::inventory::CharacterInventory::new();
        if let Some(character) = self.entities.find_character_by_name(name) {
            inventory.gold = character.gold;
        }
        self.inventory.insert(name, inventory);
    }

    pub(crate) fn handle_entity_action(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Result<(), SessionError> {
        let (result, events) = {
            let world = self.world.as_ref();
            let mut ctx =
                SessionEntityContext::with_carts(world, None, Some(&self.presentation.carts));
            let result = self.entities.handle_command(name, args, &mut ctx);
            (result, ctx.events)
        };
        self.pending_events.extend(events);
        let result = result?;
        match &result {
            crate::entity::CommandResult::CharacterDefined { script_id, profile } => {
                let _ = self
                    .dialogue
                    .profiles_mut()
                    .register_character(script_id, profile);
            }
            crate::entity::CommandResult::CharacterPlaced { character_id, .. } => {
                self.mark_character_discontinuity(*character_id);
                let name_and_profile = self
                    .entities
                    .character(*character_id)
                    .ok()
                    .map(|character| (character.script_id.clone(), character.profile.clone()));
                if let Some((character_name, profile)) = name_and_profile {
                    self.ensure_inventory_for_character(&character_name);
                    if !profile.trim().is_empty() {
                        let _ = self
                            .dialogue
                            .profiles_mut()
                            .register_character(&character_name, &profile);
                    }
                }
            }
            crate::entity::CommandResult::CharacterRemoved { name, .. } => {
                self.inventory.remove(name);
            }
            _ => {}
        }
        self.sync_ai_after_entity_result(&result);
        Ok(())
    }

    pub(crate) fn dispatch_action_strings(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Result<ActionOutcome, SessionError> {
        let lower = name.to_ascii_lowercase();
        if is_script_audio_command(&lower) {
            return self.dispatch_audio_command(&lower, args);
        }
        if lower == "addcontrol" {
            self.record_control_command(args)?;
            if let Some(subcommand) = args.get(1) {
                if is_session_owned_control_subcommand(subcommand) {
                    return Ok(ActionOutcome::Continue);
                }
            }
        }
        if self.dispatch_ai_combat_action(&lower, args)? {
            return Ok(ActionOutcome::Continue);
        }
        if let Some(outcome) = self.dispatch_presentation_action(&lower, args)? {
            return Ok(outcome);
        }
        match lower.as_str() {
            "wait" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "Wait expects one argument".to_owned(),
                    ));
                }
                let value = args[0].parse::<i64>().map_err(|_| {
                    SessionError::InvalidState(format!("invalid Wait argument {:?}", args[0]))
                })?;
                if value <= 0 {
                    return Ok(ActionOutcome::Continue);
                }
                let duration_ms = Self::wait_duration_ms(value);
                if duration_ms == 0 {
                    return Ok(ActionOutcome::Continue);
                }
                let deadline_ms = self.script_clock_ms().saturating_add(duration_ms);
                return Ok(ActionOutcome::Wait(PendingWait::Clock { deadline_ms }));
            }
            "loadscript" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "LoadScript expects one script file".to_owned(),
                    ));
                }
                let Some(file_name) = self
                    .find_script_by_file(&args[0])
                    .map(|script| script.file_name.clone())
                else {
                    return Err(SessionError::MissingScript {
                        name: args[0].clone(),
                    });
                };
                self.loaded_script_files.insert(file_name.clone());
                self.current_script = Some(file_name);
                self.mark_script_index_dirty();
                return Ok(ActionOutcome::Continue);
            }
            "unloadscript" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "UnloadScript expects one script file".to_owned(),
                    ));
                }
                let Some(file_name) = self
                    .find_script_by_file(&args[0])
                    .map(|script| script.file_name.clone())
                else {
                    return Err(SessionError::MissingScript {
                        name: args[0].clone(),
                    });
                };
                self.loaded_script_files.remove(&file_name);
                if self.current_script.as_deref() == Some(file_name.as_str()) {
                    self.current_script = None;
                }
                self.mark_script_index_dirty();
                return Ok(ActionOutcome::Continue);
            }
            "runs" | "trytoruns" | "runsetup" => {
                return Err(SessionError::InvalidState(if lower == "runsetup" {
                    "RunSetup has no registered SETUP block".to_owned()
                } else {
                    format!(
                        "{} target is not registered: {}",
                        if lower == "runs" { "RunS" } else { "TryToRunS" },
                        args.first().map(String::as_str).unwrap_or("")
                    )
                }));
            }
            "logon" => {
                self.script_logon = true;
                return Ok(ActionOutcome::Continue);
            }
            "logoff" => {
                self.script_logon = false;
                return Ok(ActionOutcome::Continue);
            }
            "pause" => {
                self.script_paused = true;
                return Ok(ActionOutcome::Continue);
            }
            "unpause" => {
                self.script_paused = false;
                return Ok(ActionOutcome::Continue);
            }
            "abort" => {
                self.script_abort = true;
                return Ok(ActionOutcome::Continue);
            }
            "cancelabort" => {
                self.script_abort = false;
                return Ok(ActionOutcome::Continue);
            }
            "stepmode" | "swbp" => {
                self.record_script_command(&lower, args);
                return Ok(ActionOutcome::Continue);
            }
            "setpcmodel" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "SetPCModel expects one model name".to_owned(),
                    ));
                }
                self.player_model = Some(args[0].clone());
                self.presentation.player_model = Some(args[0].clone());
                self.animations.set_player_model(Some(args[0].as_str()));
                return Ok(ActionOutcome::Continue);
            }
            "addmacroentry" | "addmacroentryloop" => {
                self.script_hooks.macro_entries = self.script_hooks.macro_entries.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "addhexstone" => {
                self.script_hooks.hex_stones = self.script_hooks.hex_stones.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "hexcompass" | "dohexstone" | "activatehexstone" => {
                self.script_hooks.hex_compass_entries =
                    self.script_hooks.hex_compass_entries.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "qladd" | "qladdscroll" | "qldelete" | "qlremove" => {
                self.script_hooks.quest_log_entries =
                    self.script_hooks.quest_log_entries.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "setcharset" | "charset" => {
                if args.len() >= 2 {
                    self.script_hooks
                        .charsets
                        .insert(args[0].to_ascii_lowercase(), args[1].clone());
                }
                return Ok(ActionOutcome::Continue);
            }
            "addfilter" | "addfiltercompleteonsightofplayer" => {
                let character = args.first().cloned().unwrap_or_default();
                let filter = args.get(1).cloned().unwrap_or_default();
                self.script_hooks.filters.push((character, filter));
                return Ok(ActionOutcome::Continue);
            }
            "addcontrol"
            | "delaycontrol"
            | "pushcontrol"
            | "popcontrol"
            | "notificationcontrol"
            | "setscriptflagcontrol"
            | "switchonscriptflag"
            | "switchonsightofplayer"
            | "givesightofplayerto"
            | "toscriptstancecontrol"
            | "tostancecontrol"
            | "setlevelset"
            | "setgoodbad"
            | "setmcap" => {
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "waituntildamaged" => {
                self.script_hooks.deferred_waits =
                    self.script_hooks.deferred_waits.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "off" => {
                self.script_hooks.misc_commands = self.script_hooks.misc_commands.saturating_add(1);
                return Ok(ActionOutcome::Continue);
            }
            "messagesoff" => {
                self.messages_enabled = false;
                return Ok(ActionOutcome::Continue);
            }
            "messageson" => {
                self.messages_enabled = true;
                return Ok(ActionOutcome::Continue);
            }
            "message" | "messageid" => {
                expect_arg_range(&lower, args, 1, 2)?;
                let text = args[0].clone();
                let duration = args.get(1).and_then(|value| value.parse::<i64>().ok());
                if self.messages_enabled {
                    let remaining_ticks = duration.and_then(|value| {
                        if value > 0 {
                            Some((value as u32).saturating_mul(10))
                        } else {
                            None
                        }
                    });
                    self.presentation.hud_messages.push(HudMessage {
                        text: text.clone(),
                        duration,
                        remaining_ticks,
                    });
                    if self.presentation.hud_messages.len() > 64 {
                        let drain = self.presentation.hud_messages.len() - 64;
                        self.presentation.hud_messages.drain(0..drain);
                    }
                    self.presentation
                        .hud_message_history
                        .push(HudMessageRecord {
                            text: text.clone(),
                            duration,
                            suppressed: false,
                        });
                    if self.presentation.hud_message_history.len() > 256 {
                        let drain = self.presentation.hud_message_history.len() - 256;
                        self.presentation.hud_message_history.drain(0..drain);
                    }
                    self.pending_events
                        .push(SessionEvent::Message { text, duration });
                } else {
                    self.presentation.suppressed_message_count =
                        self.presentation.suppressed_message_count.saturating_add(1);
                    self.presentation
                        .hud_message_history
                        .push(HudMessageRecord {
                            text,
                            duration,
                            suppressed: true,
                        });
                    if self.presentation.hud_message_history.len() > 256 {
                        let drain = self.presentation.hud_message_history.len() - 256;
                        self.presentation.hud_message_history.drain(0..drain);
                    }
                }
                return Ok(ActionOutcome::Continue);
            }
            "clearmessage" => {
                self.dialogue.clear_message_queue();
                return Ok(ActionOutcome::Continue);
            }
            "changeprofile" => {
                expect_arg_range(&lower, args, 2, 2)?;
                let character = args[0].clone();
                let profile = args[1].clone();
                self.entities.set_character_profile(&character, &profile);
                let _ = self
                    .dialogue
                    .profiles_mut()
                    .register_character(&character, &profile);
                if self.dialogue.profiles().profile(&profile).is_none() {
                    self.dialogue
                        .profiles_mut()
                        .register_profile(crate::dialogue::Profile::new(
                            profile.clone(),
                            "",
                            Option::<String>::None,
                            Option::<String>::None,
                        ));
                }
                return Ok(ActionOutcome::Continue);
            }
            "changeprofiletoidentified" => {
                expect_arg_range(&lower, args, 1, 1)?;
                let profile = &args[0];
                self.dialogue
                    .profiles_mut()
                    .set_profile_identified(profile, true);
                self.script_meta
                    .profile_flags
                    .insert(profile.to_ascii_lowercase(), true);
                return Ok(ActionOutcome::Continue);
            }
            "changeprofiletonotidentified" => {
                expect_arg_range(&lower, args, 1, 1)?;
                let profile = &args[0];
                self.dialogue
                    .profiles_mut()
                    .set_profile_identified(profile, false);
                self.script_meta
                    .profile_flags
                    .insert(profile.to_ascii_lowercase(), false);
                return Ok(ActionOutcome::Continue);
            }
            "changeprofiletodestiny" => {
                expect_arg_range(&lower, args, 1, 1)?;
                let profile = &args[0];
                self.dialogue
                    .profiles_mut()
                    .set_profile_destiny(profile, true);
                self.script_meta
                    .profile_flags
                    .insert(format!("destiny:{}", profile.to_ascii_lowercase()), true);
                return Ok(ActionOutcome::Continue);
            }
            "changeprofiletonotdestiny" => {
                expect_arg_range(&lower, args, 1, 1)?;
                let profile = &args[0];
                self.dialogue
                    .profiles_mut()
                    .set_profile_destiny(profile, false);
                self.script_meta
                    .profile_flags
                    .insert(format!("destiny:{}", profile.to_ascii_lowercase()), false);
                return Ok(ActionOutcome::Continue);
            }
            "rememberep" => {
                expect_arg_range(&lower, args, 0, 1)?;
                let name = args.first().map(String::as_str).unwrap_or("P");
                if let Some(character) = self.entities.find_character_by_name(name) {
                    self.remembered_ep = Some(character.ep);
                }
                return Ok(ActionOutcome::Continue);
            }
            "resetstats" => {
                expect_arg_range(&lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "ResetStats expects a character name".to_owned(),
                    ));
                }
                self.entities.reset_character_stats(&args[0]);
                self.record_script_command(&lower, args);
                return Ok(ActionOutcome::Continue);
            }
            _ => {}
        }

        if dialogue::handles_command(&lower) {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            let outcome = self.dialogue.handle_command(&lower, &refs)?;
            if lower == "freezec" || lower == "unfreezec" {
                if let Some(character_name) = args.first() {
                    if let Ok(character) = self.entities.character_by_name_mut(character_name) {
                        character.ai.frozen = lower == "freezec";
                    }
                    self.sync_character_ai_flags(character_name);
                }
            }
            let wait = match outcome {
                DialogueOutcome::Completed | DialogueOutcome::Dropped => None,
                DialogueOutcome::WaitSpeech => Some(PendingWait::Speech),
                DialogueOutcome::WaitChoice => Some(PendingWait::Choice),
                DialogueOutcome::WaitCharacter {
                    char_id,
                    timeout_ticks,
                } => Some(PendingWait::Character {
                    char_id,
                    timeout_ticks,
                }),
            };
            return Ok(match wait {
                Some(wait) => ActionOutcome::Wait(wait),
                None => ActionOutcome::Continue,
            });
        }

        if is_inventory_command(&lower) {
            return self.dispatch_inventory_action(&lower, args);
        }

        if crate::entity::handles_command(&lower) {
            match self.handle_entity_action(&lower, args) {
                Ok(()) => {}
                Err(SessionError::Entity(
                    EntityError::DoorNameNotFound(_) | EntityError::AmbiguousDoorName(_),
                )) if is_door_command(&lower) => {
                    self.record_script_command(&lower, args);
                }
                Err(SessionError::Entity(EntityError::CharacterNameNotFound(_)))
                    if lower == "removec" || lower == "killc" || lower == "stopc" =>
                {
                    // `tpalace.s` `GuardsPeaceful` calls `StopC` unconditionally
                    // on characters that may be absent. Treat a missing-character
                    // `StopC` as a recorded no-op like missing `KillC`/`RemoveC`.
                    self.record_script_command(&lower, args);
                }
                Err(error) => return Err(error),
            }
            return Ok(ActionOutcome::Continue);
        }

        Err(SessionError::UnsupportedCommand { command: lower })
    }

    fn dispatch_audio_command(
        &mut self,
        lower: &str,
        args: &[String],
    ) -> Result<ActionOutcome, SessionError> {
        self.audio
            .handle(lower, args)
            .map(|_| ActionOutcome::Continue)
            .map_err(|error| {
                SessionError::InvalidState(format!("audio command '{lower}': {error}"))
            })
    }

    pub(crate) fn record_control_command(&mut self, args: &[String]) -> Result<(), SessionError> {
        if args.len() < 2 {
            return Err(SessionError::InvalidState(
                "AddControl expects <character> <subcommand> [args...]".to_owned(),
            ));
        }
        let character = args[0].clone();
        let subcommand = args[1].to_ascii_lowercase();
        let rest = &args[2..];
        let spec = ControlSpec {
            character: character.clone(),
            subcommand: subcommand.clone(),
            args: rest.to_vec(),
        };
        self.presentation
            .pending_control_sequences
            .entry(character.to_ascii_lowercase())
            .or_default()
            .push(spec);
        self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);

        match subcommand.as_str() {
            "capture" => {
                let animation = rest.first().ok_or_else(|| {
                    SessionError::InvalidState(
                        "AddControl Capture expects an animation name".to_owned(),
                    )
                })?;
                self.apply_capture(&character, animation, None, &rest[1..], "capture")?;
            }
            "tdcapture" | "tcapture" => {
                let animation = rest.first().ok_or_else(|| {
                    SessionError::InvalidState(
                        "AddControl TDCapture expects an animation name".to_owned(),
                    )
                })?;
                let position = rest.get(1).cloned();
                self.apply_capture(
                    &character,
                    animation,
                    position,
                    &rest[1..],
                    subcommand.as_str(),
                )?;
            }
            "filter" => {
                let mut timeout_seconds = None;
                let mut flag = None;
                let mut index = 0usize;
                while index < rest.len() {
                    if rest[index].eq_ignore_ascii_case("timeout") {
                        if let Some(token) = rest.get(index + 1) {
                            let value = parse_i32_arg("AddControl Filter", token)?;
                            if value < 0 {
                                return Err(SessionError::InvalidState(format!(
                                    "AddControl Filter timeout must not be negative: {value}"
                                )));
                            }
                            timeout_seconds = Some(value as u32);
                            index += 2;
                            continue;
                        }
                    }
                    if rest[index].eq_ignore_ascii_case("setscriptflagcontrol") {
                        if let Some(name) = rest.get(index + 1) {
                            flag = Some(name.clone());
                            index += 2;
                            continue;
                        }
                    }
                    index += 1;
                }
                let timeout_ticks = timeout_seconds.map(|seconds| seconds.saturating_mul(10));
                let sight_ready = self
                    .presentation
                    .sight_of_player
                    .contains(&character.to_ascii_lowercase());
                let requires_sight_of_player = !sight_ready
                    && self.presentation.filters.iter().any(|filter| {
                        filter.active
                            && filter.character.eq_ignore_ascii_case(&character)
                            && filter.kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
                    });
                let mut completed = false;
                if sight_ready {
                    completed = true;
                    if let Some(flag) = flag.clone() {
                        self.queue_flag_set(&flag, 0);
                    }
                }
                self.presentation.filter_controls.push(FilterControlRecord {
                    character,
                    flag,
                    timeout_ticks,
                    remaining_ticks: timeout_ticks,
                    nested: rest.to_vec(),
                    active: !completed,
                    completed,
                    requires_sight_of_player,
                });
            }
            "setscriptflagcontrol" => {
                if let Some(flag) = rest.first() {
                    self.queue_flag_set(flag, 0);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn apply_capture(
        &mut self,
        character: &str,
        animation: &str,
        position_id: Option<String>,
        tokens: &[String],
        command: &str,
    ) -> Result<(), SessionError> {
        let notifications = parse_capture_notifications(tokens)?;
        let duration_ms = tokens
            .iter()
            .take_while(|token| {
                !token.eq_ignore_ascii_case("notify") && !token.eq_ignore_ascii_case("notifies")
            })
            .find_map(|token| token.parse::<u32>().ok());
        let record = CaptureRecord {
            character: character.to_owned(),
            animation: animation.to_owned(),
            position_id,
            duration: duration_ms.map(|value| value as i32),
            mode: None,
            notifications: notifications.clone(),
            command: command.to_owned(),
        };
        let key = character.to_ascii_lowercase();
        self.presentation
            .captures
            .insert(key.clone(), animation.to_owned());
        self.presentation.last_capture = Some(record);
        self.note_script_touched_character(character);
        for notification in notifications {
            let due_ms = self
                .script_clock_ms()
                .saturating_add(u64::from(notification.delay_ms));
            self.presentation
                .scheduled_notifications
                .push(ScheduledNotification {
                    due_ms,
                    vig: notification.vig,
                    source_character: character.to_owned(),
                });
        }
        if self.cutscene_fast_forward {
            // Fast-forwarded cutscenes finish captures instantaneously: keep
            // the last-capture record and queued notifications, but leave no
            // active timer, controller wait, or scripted animation pose.
            return Ok(());
        }
        let duration_ticks = duration_ms
            .map(|ms| ms.div_ceil(100).max(1))
            .unwrap_or(DEFAULT_CAPTURE_TICKS);
        self.presentation
            .active_captures
            .insert(key, duration_ticks);
        let _ = self.dialogue.begin_control_action(character);
        self.animations
            .start_capture(character, animation, duration_ticks);
        if let Ok(entity) = self.entities.character_by_name_mut(character) {
            entity.ai.animation = Some(animation.to_owned());
        }
        Ok(())
    }

    fn dispatch_presentation_action(
        &mut self,
        lower: &str,
        args: &[String],
    ) -> Result<Option<ActionOutcome>, SessionError> {
        let continue_outcome = |outcome: ActionOutcome| Ok(Some(outcome));
        match lower {
            "palfade" => {
                expect_arg_range(lower, args, 0, 1)?;
                let target = match args.first().map(String::as_str) {
                    None => 100,
                    Some(token) if token.eq_ignore_ascii_case("black") => 100,
                    Some(token) if token.eq_ignore_ascii_case("rpg") => 0,
                    Some(token) => parse_i32_arg(lower, token)?,
                };
                self.presentation.fade.start(target, 1);
                continue_outcome(ActionOutcome::Continue)
            }
            "fade" => {
                expect_arg_range(lower, args, 2, 2)?;
                let target = parse_i32_arg(lower, &args[0])?;
                let duration = parse_i32_arg(lower, &args[1])?;
                if duration < 0 {
                    return Err(SessionError::InvalidState(format!(
                        "{lower} duration must not be negative: {duration}"
                    )));
                }
                self.presentation.fade.start(target, duration as u32);
                continue_outcome(ActionOutcome::Continue)
            }
            "uufade" => {
                expect_arg_range(lower, args, 0, 0)?;
                if self.presentation.fade.active {
                    continue_outcome(ActionOutcome::Wait(PendingWait::Fade))
                } else {
                    continue_outcome(ActionOutcome::Continue)
                }
            }
            "camcut" => {
                expect_arg_range(lower, args, 1, 3)?;
                self.presentation.camera.cut(args);
                continue_outcome(ActionOutcome::Continue)
            }
            "campan" => {
                expect_arg_range(lower, args, 1, 3)?;
                self.presentation.camera.pan(args);
                continue_outcome(ActionOutcome::Continue)
            }
            "camcentre" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation.camera.centre(&args[0]);
                continue_outcome(ActionOutcome::Continue)
            }
            "setcammoveconstant" => {
                expect_arg_range(lower, args, 0, 1)?;
                let value = match args.first() {
                    Some(token) => Some(parse_i32_arg(lower, token)?),
                    None => None,
                };
                self.presentation.camera.move_constant = value;
                continue_outcome(ActionOutcome::Continue)
            }
            "setcammovenormal" => {
                expect_arg_range(lower, args, 0, 1)?;
                let value = match args.first() {
                    Some(token) => Some(parse_i32_arg(lower, token)?),
                    None => None,
                };
                self.presentation.camera.set_move_normal(value);
                continue_outcome(ActionOutcome::Continue)
            }
            "freecam" => {
                expect_arg_range(lower, args, 0, 1)?;
                self.presentation.camera.mode = CameraMode::Free;
                continue_outcome(ActionOutcome::Continue)
            }
            "normalcam" => {
                expect_arg_range(lower, args, 0, 1)?;
                self.presentation.camera.normal_cam();
                continue_outcome(ActionOutcome::Continue)
            }
            "camnlock" => {
                expect_arg_range(lower, args, 0, 1)?;
                self.presentation.camera.mode = CameraMode::Locked;
                if let Some(token) = args.first() {
                    self.presentation.camera.lock_angle = Some(parse_i32_arg(lower, token)?);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "uucameracomplete" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.camera.camera_complete_count = self
                    .presentation
                    .camera
                    .camera_complete_count
                    .saturating_add(1);
                if self.presentation.camera.moving {
                    continue_outcome(ActionOutcome::Wait(PendingWait::Camera))
                } else {
                    continue_outcome(ActionOutcome::Continue)
                }
            }
            "photoon" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.photo_mode = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "photooff" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.photo_mode = false;
                continue_outcome(ActionOutcome::Continue)
            }
            "showteleportnames" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.teleport_names_visible = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "hideteleportnames" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.teleport_names_visible = false;
                continue_outcome(ActionOutcome::Continue)
            }
            "hidemouse" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.mouse_visible = false;
                continue_outcome(ActionOutcome::Continue)
            }
            "showmouse" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.ui_toggles.mouse_visible = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "pleasestevedontmesswiththelightingafterthisvignette" => {
                expect_arg_range(lower, args, 0, 0)?;
                continue_outcome(ActionOutcome::Continue)
            }
            "cuehail" | "cuemist" | "cuerain" | "cuesand" | "cuesnow" => {
                expect_arg_range(lower, args, 2, 2)?;
                let first = parse_i32_arg(lower, &args[0])?;
                let second = parse_i32_arg(lower, &args[1])?;
                let kind = &lower["cue".len()..];
                self.presentation.weather.cue_pair(kind, first, second);
                continue_outcome(ActionOutcome::Continue)
            }
            "cuewind" => {
                expect_arg_range(lower, args, 3, 3)?;
                let a = parse_i32_arg(lower, &args[0])?;
                let b = parse_i32_arg(lower, &args[1])?;
                let c = parse_i32_arg(lower, &args[2])?;
                self.presentation.weather.cue_wind((a, b, c));
                continue_outcome(ActionOutcome::Continue)
            }
            "setweather" => {
                expect_arg_range(lower, args, 8, 8)?;
                let mut values = [0i32; 8];
                for (index, token) in args.iter().enumerate() {
                    values[index] = parse_i32_arg(lower, token)?;
                }
                self.presentation.weather.set_weather = Some(values);
                continue_outcome(ActionOutcome::Continue)
            }
            "updateweather" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.weather.update();
                continue_outcome(ActionOutcome::Continue)
            }
            "setliquid" => {
                expect_arg_range(lower, args, 4, 4)?;
                let level = parse_i32_arg(lower, &args[1])?;
                let depth = parse_i32_arg(lower, &args[2])?;
                let anim = parse_i32_arg(lower, &args[3])?;
                let surface = args[0].clone();
                self.presentation.liquids.insert(
                    surface.to_ascii_lowercase(),
                    LiquidState {
                        surface,
                        level,
                        depth,
                        anim,
                        started_tick: self.tick,
                    },
                );
                continue_outcome(ActionOutcome::Continue)
            }
            "setwatertype" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation.water_type = Some(parse_i32_arg(lower, &args[0])?);
                continue_outcome(ActionOutcome::Continue)
            }
            "setwateranimspeed" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation.water_anim_speed = Some(parse_i32_arg(lower, &args[0])?);
                continue_outcome(ActionOutcome::Continue)
            }
            "addbigfire" => {
                expect_arg_range(lower, args, 2, 2)?;
                let x = parse_i32_arg(lower, &args[0])?;
                let y = parse_i32_arg(lower, &args[1])?;
                self.presentation.big_fires.push(FireRecord { x, y });
                continue_outcome(ActionOutcome::Continue)
            }
            "disableteleport" | "enableteleport" | "enablemover" => {
                expect_arg_range(lower, args, 1, 1)?;
                let name = args[0].to_ascii_lowercase();
                if lower == "enablemover" {
                    self.presentation.teleports.movers.insert(name, true);
                } else {
                    self.presentation
                        .teleports
                        .enabled
                        .insert(name, lower == "enableteleport");
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "movec_1tel" => {
                expect_arg_range(lower, args, 3, 4)?;
                let character = args[0].as_str();
                let teleport = args[1].clone();
                let posid = args[2].clone();
                let mode = args.get(3).cloned();
                let position = self.world.as_ref().and_then(|world| {
                    let point = world_named_position(world, &posid)?;
                    let (x, y) = point.center();
                    let z = world.height_at(i32::from(x), i32::from(y)).unwrap_or(0);
                    Some((WorldPosition::new(x, y, z), point.angle))
                });
                let mut applied = false;
                let mut moved_character_id = None;
                if let Some((position, angle)) = position {
                    if let Ok(entity) = self.entities.character_by_name_mut(character) {
                        entity.position = position;
                        entity.facing = angle;
                        moved_character_id = Some(entity.id);
                        applied = true;
                    }
                }
                if applied {
                    if let Some(character_id) = moved_character_id {
                        self.mark_character_discontinuity(character_id);
                    }
                    self.sync_ai_from_entities();
                }
                self.presentation.teleports.moves.push(TeleportMoveRecord {
                    character: character.to_owned(),
                    teleport,
                    posid,
                    mode,
                    applied,
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "movecart" => {
                expect_arg_range(lower, args, 2, 2)?;
                let id = parse_i32_arg(lower, &args[0])?;
                let direction = args[1].to_ascii_lowercase();
                if !matches!(direction.as_str(), "n" | "s" | "e" | "w") {
                    return Err(SessionError::InvalidState(format!(
                        "MoveCart direction must be n, s, e, or w; got {:?}",
                        args[1]
                    )));
                }
                let entry = self
                    .presentation
                    .carts
                    .entry(id)
                    .or_insert_with(|| CartState {
                        id,
                        last_direction: String::new(),
                        move_count: 0,
                        position: None,
                    });
                let (old_x, old_y) = entry.position.unwrap_or((0, 0));
                let (mut x, mut y) = (old_x, old_y);
                let step = crate::world::WORLD_CELL_SIZE as i32;
                match direction.as_str() {
                    "n" => y = y.saturating_sub(step),
                    "s" => y = y.saturating_add(step),
                    "e" => x = x.saturating_add(step),
                    "w" => x = x.saturating_sub(step),
                    _ => {}
                }
                let (new_x, new_y) = (x.max(0), y.max(0));
                entry.position = Some((new_x, new_y));
                entry.last_direction = direction;
                entry.move_count = entry.move_count.saturating_add(1);
                let moved = new_x != old_x || new_y != old_y;
                if moved && self.riding_cart == Some(id) {
                    self.sync_riding_cart_player(id);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "capture" => {
                expect_arg_range(lower, args, 2, 10)?;
                if args.len() > 2 && !has_capture_notification_marker(&args[2..]) {
                    return Err(SessionError::InvalidState(
                        "Capture extra arguments require notify/Notifies".to_owned(),
                    ));
                }
                self.apply_capture(&args[0], &args[1], None, &args[2..], "capture")?;
                continue_outcome(ActionOutcome::Continue)
            }
            "tdcapture" | "tcapture" => {
                expect_arg_range(lower, args, 2, 13)?;
                let position = args.get(2).cloned();
                let tokens = if args.len() > 2 { &args[2..] } else { &[] };
                self.apply_capture(&args[0], &args[1], position, tokens, lower)?;
                continue_outcome(ActionOutcome::Continue)
            }
            "sequencerandomlyselects" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.apply_sequence(&args[0], SequenceMode::Random);
                continue_outcome(ActionOutcome::Continue)
            }
            "sequenceloops" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.apply_sequence(&args[0], SequenceMode::Loop);
                continue_outcome(ActionOutcome::Continue)
            }
            "undrawswordremember" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.sword.set_drawn_and_remember(false);
                continue_outcome(ActionOutcome::Continue)
            }
            "drawswordremember" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.sword.set_drawn_and_remember(true);
                continue_outcome(ActionOutcome::Continue)
            }
            "undrawsword" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.sword.set_drawn(false);
                continue_outcome(ActionOutcome::Continue)
            }
            "drawsword" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.sword.set_drawn(true);
                continue_outcome(ActionOutcome::Continue)
            }
            "uudoorstill" => {
                expect_arg_range(lower, args, 1, 1)?;
                if self.door_still_wait_ready(&args[0]) {
                    continue_outcome(ActionOutcome::Continue)
                } else {
                    continue_outcome(ActionOutcome::Wait(PendingWait::DoorStill {
                        door: args[0].clone(),
                    }))
                }
            }
            "waituntildamaged" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation
                    .wait_until_damaged
                    .insert(args[0].to_ascii_lowercase());
                self.script_hooks.deferred_waits =
                    self.script_hooks.deferred_waits.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "addfilter" => {
                expect_arg_range(lower, args, 2, 6)?;
                let character = args[0].clone();
                let kind = args[1].clone();
                let filter_args = args[2..].to_vec();
                let remaining_ticks = if kind.eq_ignore_ascii_case("Timeout") {
                    let token = filter_args.first().ok_or_else(|| {
                        SessionError::InvalidState(
                            "AddFilter Timeout expects a timeout value".to_owned(),
                        )
                    })?;
                    let value = parse_i32_arg(lower, token)?;
                    if value < 0 {
                        return Err(SessionError::InvalidState(format!(
                            "AddFilter Timeout must not be negative: {value}"
                        )));
                    }
                    Some((value as u32).saturating_mul(10))
                } else {
                    None
                };
                let sight_ready = kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
                    && self
                        .presentation
                        .sight_of_player
                        .contains(&character.to_ascii_lowercase());
                self.script_hooks
                    .filters
                    .push((character.clone(), kind.clone()));
                self.presentation.filters.push(FilterRecord {
                    character,
                    kind,
                    args: filter_args,
                    active: !sight_ready,
                    completed: sight_ready,
                    remaining_ticks,
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "addfiltercompleteonsightofplayer" => {
                expect_arg_range(lower, args, 1, 6)?;
                let character = args[0].clone();
                let kind = args
                    .get(1)
                    .cloned()
                    .unwrap_or_else(|| "CompletesOnSightOfPlayer".to_owned());
                let sight_ready = kind.eq_ignore_ascii_case("CompletesOnSightOfPlayer")
                    && self
                        .presentation
                        .sight_of_player
                        .contains(&character.to_ascii_lowercase());
                self.script_hooks
                    .filters
                    .push((character.clone(), kind.clone()));
                self.presentation.filters.push(FilterRecord {
                    character,
                    kind,
                    args: args[2..].to_vec(),
                    active: !sight_ready,
                    completed: sight_ready,
                    remaining_ticks: None,
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "setscriptflagcontrol" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.queue_flag_set(&args[0], 0);
                continue_outcome(ActionOutcome::Continue)
            }
            "qladd" | "qladdscroll" => {
                expect_arg_range(lower, args, 1, 3)?;
                let field_b = u32::from(lower == "qladdscroll");
                let entry = QuestEntry::new(
                    args[0].clone(),
                    args.get(1).cloned().unwrap_or_default(),
                    args.get(2).cloned().unwrap_or_default(),
                    QUEST_ACTIVE,
                    field_b,
                );
                self.quest_log.add(entry);
                self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "qlremove" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.quest_log.complete(&args[0]);
                self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "qldelete" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.quest_log.delete(&args[0]);
                self.script_hooks.quest_log_entries = self.quest_log.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "addmacroentry" | "addmacroentryloop" => {
                expect_arg_range(lower, args, 2, 2)?;
                let animation = parse_i32_arg(lower, &args[1])?;
                self.script_meta.macros.add_entry(
                    &args[0],
                    animation,
                    lower == "addmacroentryloop",
                );
                self.script_hooks.macro_entries = self.script_meta.macros.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "addhexstone" => {
                expect_arg_range(lower, args, 6, 6)?;
                let coord_x = parse_i32_arg(lower, &args[2])?;
                let coord_y = parse_i32_arg(lower, &args[3])?;
                self.script_meta.hex_stones.add(
                    &args[0],
                    &args[1],
                    coord_x as u32,
                    coord_y.clamp(0, i32::from(u16::MAX)) as u16,
                    &args[4],
                    &args[5],
                );
                self.script_hooks.hex_stones = self.script_meta.hex_stones.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "activatehexstone" => {
                expect_arg_range(lower, args, 1, 1)?;
                let activated = self.script_meta.hex_stones.activate(&args[0]);
                if !activated {
                    self.presentation
                        .special_controls
                        .push(SpecialControlRecord {
                            character: args[0].clone(),
                            kind: "activatehexstone_missing".to_owned(),
                            args: args.to_vec(),
                        });
                }
                self.script_hooks.hex_compass_entries =
                    self.script_hooks.hex_compass_entries.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "dohexstone" => {
                expect_arg_range(lower, args, 1, 1)?;
                let done = self.script_meta.hex_stones.mark_done(&args[0]);
                if !done {
                    self.presentation
                        .special_controls
                        .push(SpecialControlRecord {
                            character: args[0].clone(),
                            kind: "dohexstone_missing".to_owned(),
                            args: args.to_vec(),
                        });
                }
                self.script_hooks.hex_compass_entries =
                    self.script_hooks.hex_compass_entries.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "hexcompass" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.script_meta.hex_compass.add(&args[0]);
                self.script_hooks.hex_compass_entries = self.script_meta.hex_compass.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "setcharset" | "charset" => {
                expect_arg_range(lower, args, 2, 2)?;
                self.script_meta.charsets.set(&args[0], &args[1]);
                self.script_hooks
                    .charsets
                    .insert(args[0].to_ascii_lowercase(), args[1].clone());
                continue_outcome(ActionOutcome::Continue)
            }
            "gainmp" => {
                expect_arg_range(lower, args, 2, 2)?;
                let amount = parse_i32_arg(lower, &args[1])?;
                let delta = amount.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
                if let Ok(character) = self.entities.character_by_name_mut(&args[0]) {
                    character.secondary[0] = character.secondary[0].saturating_add(delta);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "setmcap" => {
                expect_arg_range(lower, args, 4, 4)?;
                let value = parse_i32_arg(lower, &args[2])?;
                if args[3].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "SetMCap mode must not be empty".to_owned(),
                    ));
                }
                self.script_meta.mcap_overrides.insert(
                    args[0].to_ascii_lowercase(),
                    McapOverride {
                        character: args[0].clone(),
                        animation: args[1].clone(),
                        value,
                        mode: args[3].clone(),
                    },
                );
                self.animations
                    .set_mcap(&args[0], &args[1], value, &args[3]);
                continue_outcome(ActionOutcome::Continue)
            }
            "setgoodbad" => {
                expect_arg_range(lower, args, 1, 2)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "SetGoodBad character must not be empty".to_owned(),
                    ));
                }
                let alignment = match args.get(1) {
                    Some(token) => Alignment::parse(token).ok_or_else(|| {
                        SessionError::InvalidState(format!(
                            "SetGoodBad mode must be good, bad, or neutral; got {token:?}"
                        ))
                    })?,
                    None => Alignment::Good,
                };
                self.presentation
                    .factions
                    .insert(args[0].to_ascii_lowercase(), alignment);
                self.entities.set_character_alignment(&args[0], alignment);
                // `SetGoodBad` writes `1` (good) or `0` (bad) to the character
                // template entry `+0x18` (`0x673d20`), distinct from the cinfo
                // profile damage relation at `+0x20`.
                let template_value = match alignment {
                    Alignment::Good => 1,
                    Alignment::Bad | Alignment::Neutral => 0,
                };
                self.entities
                    .set_character_good_bad(&args[0], template_value);
                continue_outcome(ActionOutcome::Continue)
            }
            "filter" => {
                expect_arg_range(lower, args, 3, 12)?;
                if args[0].trim().is_empty() || args[1].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "Filter expects <character> <kind> <action...>".to_owned(),
                    ));
                }
                let character = args[0].clone();
                let kind = args[1].clone();
                let mut parse_args = Vec::new();
                let mut action_start = 2usize;
                let mut timeout_ticks = None;
                if kind.eq_ignore_ascii_case("Timeout") {
                    let value = parse_i32_arg(lower, &args[2])?;
                    if value < 0 {
                        return Err(SessionError::InvalidState(format!(
                            "Filter Timeout must not be negative: {value}"
                        )));
                    }
                    parse_args.push(args[2].clone());
                    timeout_ticks = Some((value as u32).saturating_mul(10));
                    action_start = 3;
                }
                let action_subcommand = args.get(action_start).cloned().ok_or_else(|| {
                    SessionError::InvalidState(
                        "Filter expects an action subcommand after the filter kind".to_owned(),
                    )
                })?;
                let action_args = args
                    .get(action_start + 1..)
                    .map(<[String]>::to_vec)
                    .unwrap_or_default();
                let immediate = timeout_ticks == Some(0);
                self.presentation.inline_filters.push(InlineFilterRecord {
                    character,
                    kind,
                    parse_args,
                    action_subcommand,
                    action_args,
                    remaining_ticks: timeout_ticks,
                    timeout_ticks,
                    active: !immediate,
                    completed: immediate,
                    failed: false,
                });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "delaycontrol" => {
                expect_arg_range(lower, args, 3, 3)?;
                let first = parse_i32_arg(lower, &args[1])?;
                let second = parse_i32_arg(lower, &args[2])?;
                self.presentation
                    .delayed_controls
                    .push(DelayedControlRecord {
                        character: args[0].clone(),
                        first,
                        second,
                        active: true,
                        completed_ticks: 0,
                    });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "pushcontrol" => {
                expect_arg_range(lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "PushControl expects a character".to_owned(),
                    ));
                }
                let key = args[0].to_ascii_lowercase();
                let frame = self
                    .presentation
                    .pending_control_sequences
                    .remove(&key)
                    .unwrap_or_default();
                let stack = self
                    .presentation
                    .controller_stacks
                    .entry(key)
                    .or_insert_with(|| ControllerStackState {
                        character: args[0].clone(),
                        ..Default::default()
                    });
                stack.frames.push(frame);
                stack.push_count = stack.push_count.saturating_add(1);
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "popcontrol" => {
                expect_arg_range(lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "PopControl expects a character".to_owned(),
                    ));
                }
                self.pop_control_stack(&args[0]);
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "switchonsightofplayer" => {
                expect_arg_range(lower, args, 2, 8)?;
                if args[0].trim().is_empty() || args[1].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "SwitchOnSightOfPlayer expects <character> <action...>".to_owned(),
                    ));
                }
                self.presentation.sight_triggers.push(SightTriggerRecord {
                    character: args[0].clone(),
                    subcommand: args[1].clone(),
                    args: args[2..].to_vec(),
                    triggered: false,
                    applied: false,
                    trigger_count: 0,
                });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "givesightofplayerto" => {
                expect_arg_range(lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "GiveSightOfPlayerTo expects a character".to_owned(),
                    ));
                }
                self.notify_sight_of_player(&args[0]);
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "notificationcontrol"
            | "switchonscriptflag"
            | "toscriptstancecontrol"
            | "tostancecontrol" => {
                expect_arg_range(lower, args, 1, 8)?;
                self.presentation
                    .special_controls
                    .push(SpecialControlRecord {
                        character: args[0].clone(),
                        kind: lower.to_owned(),
                        args: args[1..].to_vec(),
                    });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "synchronizewith" => {
                expect_arg_range(lower, args, 2, 2)?;
                self.presentation
                    .special_controls
                    .push(SpecialControlRecord {
                        character: args[0].clone(),
                        kind: "synchronizewith".to_owned(),
                        args: args[1..].to_vec(),
                    });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "aggressivespider" => {
                expect_arg_range(lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "AggressiveSpider expects a character".to_owned(),
                    ));
                }
                let key = args[0].to_ascii_lowercase();
                self.presentation.aggressive_spiders.insert(key.clone());
                self.presentation
                    .special_controls
                    .push(SpecialControlRecord {
                        character: args[0].clone(),
                        kind: "aggressivespider".to_owned(),
                        args: Vec::new(),
                    });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "runawayfrom" | "spiderattack" | "spideron" | "spiderbite" => {
                expect_arg_range(lower, args, 1, 3)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(format!(
                        "{lower} expects a character"
                    )));
                }
                self.presentation
                    .special_controls
                    .push(SpecialControlRecord {
                        character: args[0].clone(),
                        kind: lower.to_owned(),
                        args: args[1..].to_vec(),
                    });
                self.script_hooks.controls = self.script_hooks.controls.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "setlevelset" => {
                expect_arg_range(lower, args, 1, 2)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "SetLevelSet expects a level/set name".to_owned(),
                    ));
                }
                let enabled = match args.get(1).map(String::as_str) {
                    None => true,
                    Some(token) => match token.to_ascii_lowercase().as_str() {
                        "on" | "true" | "yes" => true,
                        "off" | "false" | "no" => false,
                        _ => parse_i32_arg(lower, token)? != 0,
                    },
                };
                self.presentation
                    .level_sets
                    .insert(args[0].to_ascii_lowercase(), enabled);
                continue_outcome(ActionOutcome::Continue)
            }
            "placefrog" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation.ambient_records.push(AmbientRecord {
                    kind: "frog".to_owned(),
                    name: args[0].clone(),
                    position: Some(args[0].clone()),
                    args: Vec::new(),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "placebflys" | "placefflys" => {
                expect_arg_range(lower, args, 2, 2)?;
                let x = parse_i32_arg(lower, &args[0])?;
                let y = parse_i32_arg(lower, &args[1])?;
                self.presentation.ambient_records.push(AmbientRecord {
                    kind: if lower == "placebflys" {
                        "blue_fly".to_owned()
                    } else {
                        "fire_fly".to_owned()
                    },
                    name: String::new(),
                    position: None,
                    args: vec![x.to_string(), y.to_string()],
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "placekraken" => {
                expect_arg_range(lower, args, 2, 2)?;
                self.presentation.ambient_records.push(AmbientRecord {
                    kind: "kraken".to_owned(),
                    name: args[0].clone(),
                    position: Some(args[1].clone()),
                    args: args[1..].to_vec(),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "placebeehive" => {
                expect_arg_range(lower, args, 2, 2)?;
                let count = parse_i32_arg(lower, &args[1])?;
                self.presentation.ambient_records.push(AmbientRecord {
                    kind: "beehive".to_owned(),
                    name: args[0].clone(),
                    position: Some(args[0].clone()),
                    args: vec![count.to_string()],
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "placedove" => {
                expect_arg_range(lower, args, 2, 2)?;
                if args[0].trim().is_empty() || args[1].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "PlaceDove expects <dove> <position>".to_owned(),
                    ));
                }
                let key = args[0].to_ascii_lowercase();
                let dove = self
                    .presentation
                    .doves
                    .entry(key)
                    .or_insert_with(|| DoveState {
                        name: args[0].clone(),
                        ..Default::default()
                    });
                dove.name = args[0].clone();
                dove.position = Some(args[1].clone());
                dove.target_position = None;
                dove.flying = false;
                dove.flight_remaining_ticks = 0;
                dove.circling_radius = None;
                dove.placed = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "movedove" => {
                expect_arg_range(lower, args, 2, 2)?;
                if args[0].trim().is_empty() || args[1].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "MoveDove expects <dove> <position>".to_owned(),
                    ));
                }
                let key = args[0].to_ascii_lowercase();
                let dove = self
                    .presentation
                    .doves
                    .entry(key)
                    .or_insert_with(|| DoveState {
                        name: args[0].clone(),
                        ..Default::default()
                    });
                dove.name = args[0].clone();
                dove.target_position = Some(args[1].clone());
                dove.flying = true;
                dove.flight_remaining_ticks = 5;
                dove.circling_radius = None;
                dove.moves = dove.moves.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "circledove" => {
                expect_arg_range(lower, args, 3, 3)?;
                let radius = parse_i32_arg(lower, &args[2])?;
                let key = args[0].to_ascii_lowercase();
                let dove = self
                    .presentation
                    .doves
                    .entry(key)
                    .or_insert_with(|| DoveState {
                        name: args[0].clone(),
                        ..Default::default()
                    });
                dove.name = args[0].clone();
                dove.position = Some(args[1].clone());
                dove.target_position = Some(args[1].clone());
                dove.flying = false;
                dove.flight_remaining_ticks = 0;
                dove.circling_radius = Some(radius);
                dove.placed = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "removedove" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation
                    .doves
                    .remove(&args[0].to_ascii_lowercase());
                continue_outcome(ActionOutcome::Continue)
            }
            "setinsidelightradius" | "setoutsidelightradius" => {
                expect_arg_range(lower, args, 1, 2)?;
                let value = parse_i32_arg(lower, &args[0])?;
                let mode = match args.get(1) {
                    Some(token) => Some(parse_i32_arg(lower, token)?),
                    None => None,
                };
                if lower == "setinsidelightradius" {
                    self.presentation.light_radii.inside_value = Some(value);
                    self.presentation.light_radii.inside_mode = mode;
                } else {
                    self.presentation.light_radii.outside_value = Some(value);
                    self.presentation.light_radii.outside_mode = mode;
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "restoreinsidelightradius" | "restoreoutsidelightradius" => {
                expect_arg_range(lower, args, 1, 1)?;
                let mode = parse_i32_arg(lower, &args[0])?;
                if lower == "restoreinsidelightradius" {
                    self.presentation.light_radii.inside_value = None;
                    self.presentation.light_radii.inside_mode = None;
                    self.presentation.light_radii.inside_restore_count = self
                        .presentation
                        .light_radii
                        .inside_restore_count
                        .saturating_add(1);
                    self.presentation.light_radii.last_inside_restore_mode = Some(mode);
                } else {
                    self.presentation.light_radii.outside_value = None;
                    self.presentation.light_radii.outside_mode = None;
                    self.presentation.light_radii.outside_restore_count = self
                        .presentation
                        .light_radii
                        .outside_restore_count
                        .saturating_add(1);
                    self.presentation.light_radii.last_outside_restore_mode = Some(mode);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "stealallplayersequipmentandplaceat" => {
                expect_arg_range(lower, args, 1, 1)?;
                if args[0].trim().is_empty() {
                    return Err(SessionError::InvalidState(
                        "StealAllPlayersEquipmentAndPlaceAt expects a position".to_owned(),
                    ));
                }
                let mut item_ids = Vec::new();
                let mut cleared = false;
                if let Some(inventory) = self.inventory.find_mut("P") {
                    if let Some(id) = inventory.equipment.held.take() {
                        item_ids.push(id.0);
                    }
                    if let Some(id) = inventory.equipment.equipped_mirror.take() {
                        item_ids.push(id.0);
                    }
                    if let Some(id) = inventory.equipment.left_hand.take() {
                        item_ids.push(id.0);
                    }
                    for slot in &mut inventory.equipment.slots {
                        if let Some(id) = slot.take() {
                            item_ids.push(id.0);
                        }
                    }
                    cleared = true;
                }
                self.presentation.equipment_theft = Some(EquipmentTheftRecord {
                    character: "P".to_owned(),
                    position: args[0].clone(),
                    item_ids,
                    cleared,
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "messagepumplonggreen"
            | "messagepumplongred"
            | "messagepumpshorgreen"
            | "messagepumpshortred" => {
                expect_arg_range(lower, args, 1, 1)?;
                let previous = self
                    .presentation
                    .message_pump
                    .as_ref()
                    .map(|pump| pump.request_count)
                    .unwrap_or(0);
                self.presentation.message_pump = Some(MessagePumpState {
                    kind: lower.to_owned(),
                    message_id: args[0].clone(),
                    active: true,
                    request_count: previous.saturating_add(1),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "gameover" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.game_over_requested = true;
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                self.record_script_command(lower, args);
                continue_outcome(ActionOutcome::Continue)
            }
            "sglcredit" => {
                expect_arg_range(lower, args, 3, 3)?;
                let duration = parse_i32_arg(lower, &args[1])?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                epilogue.credit_lines.push(CreditLineRecord {
                    align: args[0].clone(),
                    duration: i64::from(duration),
                    text_key: args[2].clone(),
                    active: true,
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "sglcreditclear" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.credit_lines.clear();
                epilogue.credit_clear_count = epilogue.credit_clear_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "creditsreset" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.credits_paused = false;
                epilogue.credits_skip = false;
                epilogue.credits_reset_count = epilogue.credits_reset_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "creditsunpause" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.credits_paused = false;
                epilogue.credits_unpause_count = epilogue.credits_unpause_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "creditspause" | "creditsspeed" => {
                expect_arg_range(lower, args, 0, 1)?;
                let epilogue = &mut self.presentation.epilogue;
                if lower == "creditspause" {
                    epilogue.credits_paused = true;
                } else {
                    epilogue.credits_skip = true;
                }
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epitext" => {
                expect_arg_range(lower, args, 1, 1)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.text_key = Some(args[0].clone());
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epialignleft" | "epialignright" | "epialigncentre" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.align_left = lower == "epialignleft";
                epilogue.align = Some(match lower {
                    "epialignleft" => "left".to_owned(),
                    "epialignright" => "right".to_owned(),
                    _ => "centre".to_owned(),
                });
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epishowleft" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.left_visible = true;
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epishowright" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.right_visible = true;
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epihideleft" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.epilogue.left_visible = false;
                self.presentation.epilogue.command_count =
                    self.presentation.epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epihideright" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.epilogue.right_visible = false;
                self.presentation.epilogue.command_count =
                    self.presentation.epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epiloadleft" => {
                expect_arg_range(lower, args, 1, 1)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.left_portrait = Some(args[0].clone());
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epiloadright" => {
                expect_arg_range(lower, args, 1, 1)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.right_portrait = Some(args[0].clone());
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epinextportleft" | "epinextportright" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.next_portrait_count = epilogue.next_portrait_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epiresetmouseclick" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.reset_mouse_click_count =
                    epilogue.reset_mouse_click_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "epitexthide" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.text_key = None;
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "uuepi" => {
                expect_arg_range(lower, args, 0, 0)?;
                let epilogue = &mut self.presentation.epilogue;
                epilogue.active = true;
                epilogue.uuepi_wait_count = epilogue.uuepi_wait_count.saturating_add(1);
                epilogue.command_count = epilogue.command_count.saturating_add(1);
                continue_outcome(ActionOutcome::Continue)
            }
            "shoppanel" => {
                expect_arg_range(lower, args, 5, 5)?;
                let factor_a = parse_i32_arg(lower, &args[1])?;
                let factor_b = parse_i32_arg(lower, &args[2])?;
                let previous = self
                    .presentation
                    .shop_panel
                    .as_ref()
                    .map(|panel| panel.request_count)
                    .unwrap_or(0);
                self.presentation.shop_panel = Some(ShopPanelState {
                    shop: args[0].clone(),
                    factor_a,
                    factor_b,
                    keeper: args[3].clone(),
                    mode: args[4].clone(),
                    active: true,
                    request_count: previous.saturating_add(1),
                });
                if let Some(shop) = self.inventory.shop_mut(&args[0]) {
                    shop.buy_factor = factor_a as f32 * 0.01;
                    shop.sell_factor = factor_b as f32 * 0.01;
                }
                self.presentation.ui_panel = Some(UiPanelState {
                    kind: "shoppanel".to_owned(),
                    fields: args.to_vec(),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "spellpanel" => {
                expect_arg_range(lower, args, 0, 4)?;
                let previous = self
                    .presentation
                    .spell_panel
                    .as_ref()
                    .map(|panel| panel.request_count)
                    .unwrap_or(0);
                self.presentation.spell_panel = Some(SpellPanelState {
                    school: args.first().cloned().unwrap_or_default(),
                    fields: args.to_vec(),
                    active: true,
                    request_count: previous.saturating_add(1),
                });
                self.presentation.ui_panel = Some(UiPanelState {
                    kind: "spellpanel".to_owned(),
                    fields: args.to_vec(),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "destroyhexcompass" => {
                expect_arg_range(lower, args, 1, 1)?;
                self.presentation.destroyed_hex_compass = Some(args[0].clone());
                self.presentation.hex_compass_destroy_count = self
                    .presentation
                    .hex_compass_destroy_count
                    .saturating_add(1);
                self.script_meta.hex_compass.remove(&args[0]);
                self.script_hooks.hex_compass_entries = self.script_meta.hex_compass.len() as u64;
                continue_outcome(ActionOutcome::Continue)
            }
            "swapobj" | "swapmodel" => {
                expect_arg_range(lower, args, 2, 2)?;
                self.presentation.swaps.push(SwapRecord {
                    command: lower.to_owned(),
                    from: args[0].clone(),
                    to: args[1].clone(),
                });
                if self.presentation.swaps.len() > 512 {
                    let drain = self.presentation.swaps.len() - 512;
                    self.presentation.swaps.drain(0..drain);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            "startrecord" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.recording = true;
                continue_outcome(ActionOutcome::Continue)
            }
            "stoprecord" => {
                expect_arg_range(lower, args, 0, 0)?;
                self.presentation.recording = false;
                continue_outcome(ActionOutcome::Continue)
            }
            "doaction" | "playchopcapture" => {
                expect_arg_range(lower, args, 0, 4)?;
                self.presentation.effects.push(EffectRecord {
                    name: lower.to_owned(),
                    args: args.to_vec(),
                });
                continue_outcome(ActionOutcome::Continue)
            }
            "addcontrol" => continue_outcome(ActionOutcome::Continue),
            _ if lower.starts_with("fx_")
                || matches!(
                    lower,
                    "slaverstoneeffect" | "minereffect" | "freeminereffect" | "docarteffects"
                ) =>
            {
                expect_arg_range(lower, args, 0, 8)?;
                self.presentation.effects.push(EffectRecord {
                    name: lower.to_owned(),
                    args: args.to_vec(),
                });
                if self.presentation.effects.len() > 512 {
                    let drain = self.presentation.effects.len() - 512;
                    self.presentation.effects.drain(0..drain);
                }
                continue_outcome(ActionOutcome::Continue)
            }
            _ => Ok(None),
        }
    }

    fn apply_sequence(&mut self, character: &str, mode: SequenceMode) {
        let key = character.to_ascii_lowercase();
        let previous = self.presentation.sequences.get(&key).cloned();
        let entries = self
            .presentation
            .pending_control_sequences
            .remove(&key)
            .filter(|entries| !entries.is_empty())
            .or_else(|| previous.as_ref().map(|state| state.entries.clone()))
            .unwrap_or_default();
        let selected = match mode {
            SequenceMode::Random if !entries.is_empty() => {
                let raw = self.rng.next_u64();
                self.last_random = raw;
                Some((raw % entries.len() as u64) as usize)
            }
            SequenceMode::Loop if !entries.is_empty() => Some(0),
            _ => None,
        };
        let activation_count = previous
            .map(|state| state.activation_count)
            .unwrap_or(0)
            .saturating_add(1);
        self.presentation.sequences.insert(
            key.clone(),
            SequenceState {
                character: character.to_owned(),
                mode,
                entries,
                selected,
                activation_count,
            },
        );
        if let Some(selected) = selected {
            let capture_entry = self
                .presentation
                .sequences
                .get(&key)
                .and_then(|state| state.entries.get(selected))
                .filter(|entry| entry.subcommand.eq_ignore_ascii_case("capture"))
                .and_then(|entry| {
                    entry
                        .args
                        .first()
                        .cloned()
                        .map(|anim| (anim, entry.args[1..].to_vec()))
                });
            if let Some((animation, tokens)) = capture_entry {
                let _ = self.apply_capture(character, &animation, None, &tokens, "capture");
            }
        }
    }

    fn dispatch_inventory_action(
        &mut self,
        name: &str,
        args: &[String],
    ) -> Result<ActionOutcome, SessionError> {
        match name {
            "awardob" => {
                if args.len() != 3 && args.len() != 4 {
                    return Err(SessionError::InvalidState(
                        "AwardOb expects <char> <id> <name> [count]".to_owned(),
                    ));
                }
                let mut tokens = vec![name.to_owned()];
                tokens.extend(args.iter().cloned());
                let resolved = self.resolve_inventory_id(&args[1]);
                if resolved.is_none() {
                    let id = args[1].clone();
                    return Err(SessionError::MissingItem { id });
                }
                tokens[2] = resolved.expect("checked above");
                let outcome = self.inventory_command(&tokens)?;
                self.record_inventory_outcome(name, &outcome);
                Ok(ActionOutcome::Continue)
            }
            "stock" | "restock" => {
                if let Some(shop_name) = args.first() {
                    self.inventory.ensure_shop(shop_name);
                }
                let mut tokens = vec![name.to_owned()];
                tokens.extend(args.iter().cloned());
                let outcome = self.inventory_command(&tokens)?;
                self.record_inventory_outcome(name, &outcome);
                Ok(ActionOutcome::Continue)
            }
            "deleteobjectsinworldwithid" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "DeleteObjectsInWorldWithID expects an id".to_owned(),
                    ));
                }
                let mut handled = false;
                if let Some(resolved) = self.resolve_inventory_id(&args[0]) {
                    let tokens = vec![name.to_owned(), resolved];
                    match self.inventory_command(&tokens) {
                        Ok(outcome) => {
                            self.record_inventory_outcome(name, &outcome);
                            handled = true;
                        }
                        Err(SessionError::Inventory(InventoryError::UnknownDefinition {
                            ..
                        })) => {}
                        Err(error) => return Err(error),
                    }
                }
                if self.entities.placements().key_for_name(&args[0]).is_some() {
                    self.handle_entity_action(name, args)?;
                    handled = true;
                }
                if !handled {
                    return Err(SessionError::MissingItem {
                        id: args[0].clone(),
                    });
                }
                Ok(ActionOutcome::Continue)
            }
            "deleteobjectsinbackpackwithid" => {
                if args.len() != 2 && args.len() != 3 {
                    return Err(SessionError::InvalidState(
                        "DeleteObjectsInBackpackWithID expects <char> <id> [count]".to_owned(),
                    ));
                }
                let Some(resolved) = self.resolve_inventory_id(&args[1]) else {
                    return Err(SessionError::MissingItem {
                        id: args[1].clone(),
                    });
                };
                let mut tokens = vec![name.to_owned(), args[0].clone(), resolved];
                if args.len() == 3 {
                    tokens.push(args[2].clone());
                }
                let outcome = self.inventory_command(&tokens)?;
                self.record_inventory_outcome(name, &outcome);
                Ok(ActionOutcome::Continue)
            }
            "identifyobject" => {
                if args.len() != 1 {
                    return Err(SessionError::InvalidState(
                        "IdentifyObject expects an id".to_owned(),
                    ));
                }
                let mut handled = false;
                if let Some(resolved) = self.resolve_inventory_id(&args[0]) {
                    let tokens = vec![name.to_owned(), resolved];
                    let outcome = self.inventory_command(&tokens)?;
                    self.record_inventory_outcome(name, &outcome);
                    handled = true;
                }
                if self.entities.placements().key_for_name(&args[0]).is_some() {
                    self.handle_entity_action(name, args)?;
                    handled = true;
                }
                if !handled {
                    return Err(SessionError::MissingItem {
                        id: args[0].clone(),
                    });
                }
                Ok(ActionOutcome::Continue)
            }
            _ => {
                let mut tokens = vec![name.to_owned()];
                tokens.extend(args.iter().cloned());
                let outcome = self.inventory_command(&tokens)?;
                self.record_inventory_outcome(name, &outcome);
                Ok(ActionOutcome::Continue)
            }
        }
    }

    fn resolve_inventory_id(&self, token: &str) -> Option<String> {
        if self.item_db.find_ref(token).is_some() {
            return Some(token.to_owned());
        }
        if let Some((_key, placement)) = self.entities.placements().find_by_name(token) {
            if self.item_db.find_ref(&placement.item_type).is_some() {
                return Some(placement.item_type.clone());
            }
        }
        None
    }

    fn record_script_command(&mut self, command: &str, args: &[String]) {
        self.pending_events.push(SessionEvent::ScriptCommand {
            command: command.to_owned(),
            args: args.to_vec(),
        });
    }

    fn record_inventory_outcome(&mut self, command: &str, outcome: &InventoryOutcome) {
        let summary = format!("{outcome:?}");
        self.pending_events.push(SessionEvent::InventoryCommand {
            command: command.to_owned(),
            summary,
        });
    }
}

fn is_door_command(name: &str) -> bool {
    matches!(
        name,
        "adddoorkey"
            | "idoorclosed"
            | "idoorlocked"
            | "idooropen"
            | "notadoor"
            | "rdoorclosed"
            | "rdoorlocked"
            | "rdooropen"
            | "setdoorspeed"
            | "setdoorspeedall"
    )
}

fn parse_i32_arg(command: &str, token: &str) -> Result<i32, SessionError> {
    token.parse::<i32>().map_err(|_| {
        SessionError::InvalidState(format!(
            "{command} argument '{token}' is not a valid integer"
        ))
    })
}

fn expect_arg_range(
    command: &str,
    args: &[String],
    min: usize,
    max: usize,
) -> Result<(), SessionError> {
    if args.len() < min || args.len() > max {
        let expected = if min == max {
            format!("{min}")
        } else {
            format!("{min}..={max}")
        };
        return Err(SessionError::InvalidState(format!(
            "{command} expects {expected} argument(s), got {}",
            args.len()
        )));
    }
    Ok(())
}

fn is_script_audio_command(lower: &str) -> bool {
    if !crate::audio::is_audio_command(lower) {
        return false;
    }
    !matches!(lower, "say" | "quicksay" | "unimportantsay" | "uusay")
}

fn is_session_owned_control_subcommand(subcommand: &str) -> bool {
    matches!(
        subcommand.to_ascii_lowercase().as_str(),
        "capture"
            | "tdcapture"
            | "tcapture"
            | "filter"
            | "delaycontrol"
            | "pushcontrol"
            | "popcontrol"
            | "notificationcontrol"
            | "setscriptflagcontrol"
            | "synchronizewith"
            | "movec_1tel"
            | "waituntildamaged"
            | "toscriptstancecontrol"
            | "tostancecontrol"
    )
}

fn has_capture_notification_marker(tokens: &[String]) -> bool {
    tokens
        .iter()
        .any(|token| token.eq_ignore_ascii_case("notify") || token.eq_ignore_ascii_case("notifies"))
}

fn parse_capture_notifications(
    tokens: &[String],
) -> Result<Vec<CaptureNotification>, SessionError> {
    let Some(position) = tokens.iter().position(|token| {
        token.eq_ignore_ascii_case("notify") || token.eq_ignore_ascii_case("notifies")
    }) else {
        return Ok(Vec::new());
    };
    let notifies = tokens[position].eq_ignore_ascii_case("notifies");
    let mut index = position + 1;
    let mut notifications = Vec::new();
    if notifies {
        let count_token = tokens.get(index).ok_or_else(|| {
            SessionError::InvalidState("Capture Notifies expects a count".to_owned())
        })?;
        let count = count_token.parse::<usize>().map_err(|_| {
            SessionError::InvalidState(format!(
                "Capture Notifies count '{count_token}' is not a valid integer"
            ))
        })?;
        index += 1;
        for _ in 0..count {
            let delay_token = tokens.get(index).ok_or_else(|| {
                SessionError::InvalidState("Capture Notifies entry missing delay".to_owned())
            })?;
            let delay = delay_token.parse::<u32>().map_err(|_| {
                SessionError::InvalidState(format!(
                    "Capture Notifies delay '{delay_token}' is not a valid integer"
                ))
            })?;
            let vig = tokens.get(index + 1).cloned().ok_or_else(|| {
                SessionError::InvalidState("Capture Notifies entry missing VIG name".to_owned())
            })?;
            notifications.push(CaptureNotification {
                delay_ms: delay,
                vig,
            });
            index += 2;
        }
    } else {
        let delay_token = tokens.get(index).ok_or_else(|| {
            SessionError::InvalidState("Capture notify expects a delay".to_owned())
        })?;
        let delay = delay_token.parse::<u32>().map_err(|_| {
            SessionError::InvalidState(format!(
                "Capture notify delay '{delay_token}' is not a valid integer"
            ))
        })?;
        let vig = tokens.get(index + 1).cloned().ok_or_else(|| {
            SessionError::InvalidState("Capture notify expects a VIG name".to_owned())
        })?;
        notifications.push(CaptureNotification {
            delay_ms: delay,
            vig,
        });
        index += 2;
    }
    if index != tokens.len() {
        return Err(SessionError::InvalidState(
            "Capture notification arguments have unexpected trailing tokens".to_owned(),
        ));
    }
    Ok(notifications)
}

fn is_inventory_command(name: &str) -> bool {
    matches!(
        name,
        "awardob"
            | "awardobjtocontainerinbackpack"
            | "awardobjtocontainerinworld"
            | "gold+"
            | "gold-"
            | "deleteobjectsinbackpackwithid"
            | "deleteobjectinbackpackwithidanddebstr"
            | "deleteobjectsinworldwithid"
            | "deleteobjectinworldwithidanddebstr"
            | "makeheld"
            | "getoutheldob"
            | "looseob"
            | "setobjinlefthand"
            | "setnoobjinlefthand"
            | "identify"
            | "identifyobject"
            | "damageiteminbackpackwithid"
            | "stock"
            | "restock"
            | "delstock"
    )
}
