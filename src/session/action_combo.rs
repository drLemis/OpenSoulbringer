//! Live action sidebar and combo editor/executor (issue #70).
//!
//! The sidebar is populated from the player's carried inventory plus the
//! decoded `actions.dat` records and the verified item-use table. The combo
//! editor reuses [`crate::app::parity::ComboEditorState`] and persists typed
//! combo rows into the existing [`crate::session::MacroStore`]. Combo
//! execution ticks with the session and stops on the documented conditions
//! (finish, target death/loss, player movement, or a new action/combo).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::app::input::InputAction;
use crate::app::parity::{
    ACTION_SLOT_COUNT, ActionMarker, ActionSidebarState, COMBO_BUTTON_COUNT, ComboAction,
    ComboDefinition, ComboEditorState, DamageMarker, MAX_ACTIONS_PER_OBJECT, MAX_COMBO_ACTIONS,
    MagicElement, SidebarAction, SidebarCategory, SidebarObject,
};
use crate::entity::{Character, CharacterId, WorldPosition};
use crate::inventory::{
    ActionKind, ActionRecord, ITEM_USE_OBJECT_IDS, ItemClass, ItemDef, ItemId, SpellElement,
    SpellSchool, item_use_spec,
};

use super::{GameSession, PlayerAttackOutcome, SpellCastOutcome};

/// Result of pressing one sidebar action slot (`Q/W/E/R/T`).
#[derive(Debug, Clone, PartialEq)]
pub enum SidebarSlotOutcome {
    /// No action exists at that slot in the selected object.
    NoAction,
    /// The action exists but is greyed out (for example insufficient mana).
    Disabled { name: String },
    /// An item-use action ran.
    UsedItem {
        name: String,
        object_id: String,
        applied: bool,
        consumed_units: u8,
    },
    /// A weapon or action attack started or resolved.
    Attack {
        name: String,
        outcome: PlayerAttackOutcome,
    },
    /// A named spell action cast through `GameSession::cast_spell`.
    CastSpell {
        name: String,
        outcome: SpellCastOutcome,
    },
    /// The action could not be resolved to decoded action data.
    Failed { name: String, message: String },
}

impl SidebarSlotOutcome {
    pub fn message(&self) -> String {
        match self {
            Self::NoAction => "No action in that slot".to_owned(),
            Self::Disabled { name } => format!("{name} is not available"),
            Self::UsedItem {
                name,
                applied: true,
                ..
            } => format!("Used {name}"),
            Self::UsedItem {
                name,
                applied: false,
                ..
            } => format!("{name} had no effect"),
            Self::Attack { name, outcome } => match outcome {
                PlayerAttackOutcome::Started { target_name, .. } => {
                    format!("{name}: attack started on {target_name}")
                }
                PlayerAttackOutcome::Hit {
                    target_name,
                    damage,
                    died,
                    ..
                } => {
                    if *died {
                        format!("{name}: hit {target_name} for {damage} (defeated)")
                    } else {
                        format!("{name}: hit {target_name} for {damage}")
                    }
                }
                PlayerAttackOutcome::NoTargetInRange { .. } => {
                    format!("{name}: no target in range")
                }
                PlayerAttackOutcome::TargetOutOfRange { target_name, .. } => {
                    format!("{name}: {target_name} is out of range")
                }
                PlayerAttackOutcome::Busy { .. } => format!("{name}: attack not ready"),
                PlayerAttackOutcome::Failed { message } => format!("{name}: {message}"),
                other => format!("{name}: {other:?}"),
            },
            Self::CastSpell { outcome, .. } => {
                format!("{}: {}", outcome.name_key, outcome.effect)
            }
            Self::Failed { name, message } => format!("{name}: {message}"),
        }
    }
}

/// Result of pressing a combo button (`1..=9, 0`).
#[derive(Debug, Clone, PartialEq)]
pub enum ComboButtonOutcome {
    Started(ComboRunSnapshot),
    NotInCombat,
    NoTarget,
    EmptyCombo,
    UnknownCombo,
    Failed(ComboStartError),
}

impl ComboButtonOutcome {
    pub fn message(&self) -> String {
        match self {
            Self::Started(snapshot) => {
                format!("Combo {}", snapshot.combo_name)
            }
            Self::NotInCombat => "Combos are only usable in combat".to_owned(),
            Self::NoTarget => "A target is required for a combo".to_owned(),
            Self::EmptyCombo => "Combo has no actions".to_owned(),
            Self::UnknownCombo => "No combo on that button".to_owned(),
            Self::Failed(error) => error.to_string(),
        }
    }
}

/// Error returned when a combo cannot start or one action cannot resolve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComboStartError {
    UnknownCombo { index: usize, count: usize },
    EmptyCombo,
    NotInCombat,
    NoTarget,
    ActionUnavailable { index: usize, message: String },
}

impl fmt::Display for ComboStartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownCombo { index, count } => {
                write!(f, "combo index {index} is out of range for {count} combos")
            }
            Self::EmptyCombo => write!(f, "combo has no actions"),
            Self::NotInCombat => write!(f, "combos are only usable in combat"),
            Self::NoTarget => write!(f, "a target is required for a combo"),
            Self::ActionUnavailable { index, message } => {
                write!(f, "combo action {} unavailable: {message}", index + 1)
            }
        }
    }
}

impl std::error::Error for ComboStartError {}

/// Documented combo stop conditions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComboStopReason {
    /// A non-looping combo reached its end.
    Finished,
    /// The target character died.
    TargetDied,
    /// The selected target was cleared, changed, or removed.
    TargetLost,
    /// The target moved after the combo started.
    TargetMoved,
    /// The player moved after the combo started.
    PlayerMoved,
    /// Another player action or combo started.
    NewAction,
    /// The player died or vanished.
    PlayerLost,
    /// An action could not be resolved or executed.
    ActionFailed { index: usize, message: String },
}

impl fmt::Display for ComboStopReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Finished => write!(f, "finished"),
            Self::TargetDied => write!(f, "target died"),
            Self::TargetLost => write!(f, "target lost"),
            Self::TargetMoved => write!(f, "target moved"),
            Self::PlayerMoved => write!(f, "player moved"),
            Self::NewAction => write!(f, "new action started"),
            Self::PlayerLost => write!(f, "player lost"),
            Self::ActionFailed { index, message } => {
                write!(f, "action {} failed: {message}", index + 1)
            }
        }
    }
}

/// Record of the most recent combo stop for HUD feedback and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboStopRecord {
    pub sequence: u64,
    pub combo_index: usize,
    pub combo_name: String,
    pub reason: ComboStopReason,
}

/// Read-only snapshot of an active combo run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComboRunSnapshot {
    pub combo_index: usize,
    pub combo_name: String,
    pub next_action_index: usize,
    pub loop_start: Option<usize>,
    pub target: CharacterId,
    pub waiting_for_attack: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ActiveCombo {
    combo_index: usize,
    combo_name: String,
    actions: Vec<ComboAction>,
    loop_start: Option<usize>,
    next_index: usize,
    target: CharacterId,
    player_start: WorldPosition,
    target_start: WorldPosition,
    waiting_for_attack: bool,
}

impl ActiveCombo {
    fn snapshot(&self) -> ComboRunSnapshot {
        ComboRunSnapshot {
            combo_index: self.combo_index,
            combo_name: self.combo_name.clone(),
            next_action_index: self.next_index.min(self.actions.len()),
            loop_start: self.loop_start,
            target: self.target,
            waiting_for_attack: self.waiting_for_attack,
        }
    }

    fn next_after(&self, index: usize) -> Option<usize> {
        if index + 1 < self.actions.len() {
            Some(index + 1)
        } else {
            self.loop_start
                .filter(|anchor| *anchor < self.actions.len())
        }
    }
}

fn is_item_use_action_id(action_id: i32) -> bool {
    (0..crate::inventory::ACTION_ITEM_USE_LIMIT).contains(&action_id)
}

fn element_from_text(text: &str) -> Option<MagicElement> {
    let lower = text.to_ascii_lowercase();
    MagicElement::ALL
        .into_iter()
        .find(|element| lower.contains(element.id()))
}

fn parity_magic_element(element: SpellElement) -> MagicElement {
    match element {
        SpellElement::Fire => MagicElement::Fire,
        SpellElement::Earth => MagicElement::Earth,
        SpellElement::Air => MagicElement::Air,
        SpellElement::Water => MagicElement::Water,
        SpellElement::Spirit => MagicElement::Spirit,
    }
}

fn damage_marker_for_weapon(def: Option<&ItemDef>, record: &ActionRecord) -> DamageMarker {
    if record.is_ranged_action()
        || def.is_some_and(|def| def.class == ItemClass::Bow || def.ammo_kind().raw() != 0)
    {
        return DamageMarker::Pierce;
    }
    match def.and_then(ItemDef::weapon_subtype) {
        Some(4) => DamageMarker::Crush,
        Some(5) => DamageMarker::Pierce,
        Some(_) => DamageMarker::Cut,
        None => match record.weapon_class_enum() {
            crate::inventory::WeaponClass::Missile => DamageMarker::Pierce,
            _ => DamageMarker::Cut,
        },
    }
}

fn action_markers_for_record(
    def: Option<&ItemDef>,
    record: &ActionRecord,
    item_spec: Option<&crate::inventory::ItemUseSpec>,
) -> Vec<ActionMarker> {
    let mut markers = Vec::new();
    match record.kind() {
        ActionKind::Weapon => {
            let damage = damage_marker_for_weapon(def, record);
            markers.push(ActionMarker::Damage(damage));
            if damage == DamageMarker::Pierce && record.is_ranged_action() {
                markers.push(ActionMarker::Targeted);
            }
        }
        ActionKind::AbilitySpell | ActionKind::Utility => {
            markers.push(ActionMarker::Targeted);
            if let Some(element) = record
                .spell_element()
                .map(parity_magic_element)
                .or_else(|| {
                    record
                        .spell_label
                        .as_deref()
                        .and_then(element_from_text)
                        .or_else(|| record.object_id.as_deref().and_then(element_from_text))
                        .or_else(|| element_from_text(&record.label))
                })
            {
                markers.push(ActionMarker::Element(element));
            }
        }
        ActionKind::ItemUse => {
            if item_spec.is_some_and(|spec| spec.key_door.is_some()) {
                markers.push(ActionMarker::Targeted);
            }
            if let Some(element) = item_spec
                .and_then(|spec| spec.spell.or(Some(spec.object_id)))
                .and_then(element_from_text)
                .or_else(|| record.object_id.as_deref().and_then(element_from_text))
            {
                markers.push(ActionMarker::Element(element));
            }
        }
    }
    markers
}

fn action_enabled(character: Option<&Character>, record: &ActionRecord) -> bool {
    if record.is_item_use() {
        return true;
    }
    let Some(character) = character else {
        return true;
    };
    let combat_skill = character.stats.get(8).copied().unwrap_or(0);
    let magic_skill = character.stats.get(9).copied().unwrap_or(0);
    record.usable_with(combat_skill, magic_skill, character.secondary[0])
}

fn action_label(
    record: &ActionRecord,
    item_spec: Option<&crate::inventory::ItemUseSpec>,
) -> String {
    if record.label.trim().is_empty() {
        item_spec
            .map(|spec| spec.object_id.to_owned())
            .or_else(|| record.object_id.clone())
            .unwrap_or_else(|| "Action".to_owned())
    } else {
        record.label.clone()
    }
}

impl GameSession {
    // ------------------------------------------------------------------
    // Action sidebar
    // ------------------------------------------------------------------

    /// Live action sidebar state (category, object, current action, combos).
    pub fn action_sidebar(&self) -> &ActionSidebarState {
        &self.action_sidebar
    }

    /// Mutable sidebar state for UI selection helpers.
    pub fn action_sidebar_mut(&mut self) -> &mut ActionSidebarState {
        &mut self.action_sidebar
    }

    /// Rebuild sidebar objects from the player's inventory and decoded
    /// actions while preserving the selected category/object/action.
    pub fn refresh_action_sidebar(&mut self) {
        self.sync_attuned_schools_from_flags("P");
        let objects = self.sidebar_objects_for_player();
        self.action_sidebar.replace_objects(objects);
        self.sync_selected_sidebar_action();
    }

    /// Build category maps for the player's carried action-bearing items.
    pub fn sidebar_objects_for_player(&self) -> BTreeMap<SidebarCategory, Vec<SidebarObject>> {
        let mut categories: BTreeMap<SidebarCategory, Vec<SidebarObject>> = BTreeMap::new();
        for category in SidebarCategory::ALL {
            categories.insert(category, Vec::new());
        }
        let Some(inventory) = self.character_inventory("P") else {
            return categories;
        };
        let character = self.entities.find_character_by_name("P");
        let mut item_ids: Vec<ItemId> = inventory
            .backpack
            .slots()
            .iter()
            .flatten()
            .copied()
            .collect();
        for extra in [
            inventory.equipment.held,
            inventory.equipment.equipped_mirror,
            inventory.equipment.left_hand,
        ]
        .into_iter()
        .flatten()
        {
            if !item_ids.contains(&extra) {
                item_ids.push(extra);
            }
        }
        let mut seen = BTreeSet::new();
        for item_id in item_ids {
            let Ok(instance) = self.items().get_active(item_id) else {
                continue;
            };
            let Some(def) = self.item_db().get(instance.def_ref) else {
                continue;
            };
            if !seen.insert(def.id.to_ascii_lowercase()) {
                continue;
            }
            let Some(category) = sidebar_category_for_def(def, self) else {
                continue;
            };
            let actions = self.sidebar_actions_for_def(def, character);
            if actions.is_empty() {
                continue;
            }
            let name = if instance.name.trim().is_empty() {
                def.id.clone()
            } else {
                instance.name.clone()
            };
            let mut object = SidebarObject::new(name);
            for action in actions.into_iter().take(MAX_ACTIONS_PER_OBJECT) {
                if object.add_action(action).is_err() {
                    break;
                }
            }
            categories.entry(category).or_default().push(object);
        }
        categories
    }

    fn sidebar_actions_for_def(
        &self,
        def: &ItemDef,
        character: Option<&Character>,
    ) -> Vec<SidebarAction> {
        if let Some(school) = magic_book_school(def) {
            let records = self.actions().spells_for_school(school);
            if !records.is_empty() {
                let character_name = character
                    .map(|character| character.script_id.clone())
                    .unwrap_or_else(|| "P".to_owned());
                let entries = self.spell_panel_entries(&character_name, school);
                let mut actions = Vec::new();
                for entry in entries.into_iter().take(MAX_ACTIONS_PER_OBJECT) {
                    let Some(record) = self.actions().spell_by_id(entry.action_id) else {
                        continue;
                    };
                    let markers = action_markers_for_record(Some(def), record, None);
                    let name = if entry.name_key.trim().is_empty() {
                        action_label(record, None)
                    } else {
                        entry.name_key.clone()
                    };
                    let object_id = record
                        .object_id
                        .clone()
                        .or_else(|| Some(def.id.clone()))
                        .unwrap_or_default();
                    actions.push(
                        SidebarAction::new(name)
                            .with_markers(markers)
                            .with_enabled(entry.enabled)
                            .with_action_id(entry.action_id)
                            .with_object_id(object_id),
                    );
                }
                return actions;
            }
            // Legacy synthetic fixture fallback: records bound directly to the
            // book object ID instead of a retail school token.
            let mut records: Vec<&ActionRecord> = self
                .actions()
                .records_for_object(&def.id)
                .into_iter()
                .filter(|record| {
                    matches!(
                        record.kind(),
                        ActionKind::AbilitySpell | ActionKind::Utility
                    )
                })
                .collect();
            if records.is_empty() {
                records = self
                    .actions()
                    .records_for_object(&def.id)
                    .into_iter()
                    .filter(|record| !record.is_item_use())
                    .collect();
            }
            return records
                .into_iter()
                .take(MAX_ACTIONS_PER_OBJECT)
                .map(|record| self.sidebar_action_for_record(Some(def), record, character, None))
                .collect();
        }
        if matches!(def.class, ItemClass::MeleeWeapon | ItemClass::Bow)
            || def.category == crate::inventory::ItemCategory::Weapon
        {
            let records = self.actions().weapon_actions_for_object(&def.id);
            if !records.is_empty() {
                return records
                    .into_iter()
                    .take(MAX_ACTIONS_PER_OBJECT)
                    .map(|record| {
                        self.sidebar_action_for_record(Some(def), record, character, None)
                    })
                    .collect();
            }
        }
        let mut item_actions: Vec<SidebarAction> = Vec::new();
        for record in self
            .actions()
            .records_for_object(&def.id)
            .into_iter()
            .filter(|record| record.is_item_use())
        {
            let spec = record.item_use_spec();
            item_actions.push(self.sidebar_action_for_record(
                Some(def),
                record,
                character,
                spec.as_ref(),
            ));
            if item_actions.len() >= MAX_ACTIONS_PER_OBJECT {
                return item_actions;
            }
        }
        if item_actions.is_empty() {
            let ids: Vec<i32> = ITEM_USE_OBJECT_IDS
                .iter()
                .enumerate()
                .filter(|(_, candidate)| candidate.eq_ignore_ascii_case(&def.id))
                .map(|(index, _)| index as i32)
                .collect();
            for id in ids.into_iter().take(MAX_ACTIONS_PER_OBJECT) {
                let spec = item_use_spec(id as u8);
                let markers = spec
                    .as_ref()
                    .map(|spec| {
                        let mut markers = Vec::new();
                        if spec.key_door.is_some() {
                            markers.push(ActionMarker::Targeted);
                        }
                        if let Some(element) = spec
                            .spell
                            .and_then(element_from_text)
                            .or_else(|| element_from_text(&def.id))
                        {
                            markers.push(ActionMarker::Element(element));
                        }
                        markers
                    })
                    .unwrap_or_default();
                let name = spec
                    .as_ref()
                    .and_then(|spec| spec.spell)
                    .map(str::to_owned)
                    .unwrap_or_else(|| "Use".to_owned());
                item_actions.push(
                    SidebarAction::new(name)
                        .with_markers(markers)
                        .with_enabled(true)
                        .with_action_id(id)
                        .with_object_id(def.id.clone()),
                );
            }
        }
        item_actions
    }

    fn sidebar_action_for_record(
        &self,
        def: Option<&ItemDef>,
        record: &ActionRecord,
        character: Option<&Character>,
        item_spec: Option<&crate::inventory::ItemUseSpec>,
    ) -> SidebarAction {
        let markers = action_markers_for_record(def, record, item_spec);
        let enabled = action_enabled(character, record);
        let object_id = record
            .object_id
            .clone()
            .or_else(|| def.map(|def| def.id.clone()))
            .or_else(|| item_spec.map(|spec| spec.object_id.to_owned()));
        SidebarAction::new(action_label(record, item_spec))
            .with_markers(markers)
            .with_enabled(enabled)
            .with_action_id(record.id)
            .with_object_id(object_id.unwrap_or_default())
    }

    /// Select a sidebar category from a manual category input action.
    pub fn select_sidebar_category(&mut self, action: InputAction) -> bool {
        if SidebarCategory::from_input_action(action).is_none() {
            return false;
        }
        self.action_sidebar.select_category_for_action(action);
        self.sync_selected_sidebar_action();
        true
    }

    /// Cycle objects in the selected category. Positive values move forward.
    pub fn cycle_sidebar_object(&mut self, delta: isize) -> bool {
        let changed = self.action_sidebar.cycle_object(delta);
        self.sync_selected_sidebar_action();
        changed
    }

    /// Select one of the five action rows in the current object.
    pub fn select_sidebar_action_index(&mut self, index: usize) -> bool {
        let selected = self.action_sidebar.select_action(index);
        if selected {
            self.sync_selected_sidebar_action();
        }
        selected
    }

    /// Feed the highlighted sidebar action into the #71 player action API.
    /// Item-use actions clear the attack selection so `F` keeps using the
    /// default weapon/ability.
    pub fn sync_selected_sidebar_action(&mut self) {
        let action_id = self
            .action_sidebar
            .current_action()
            .and_then(|action| action.action_id);
        self.select_action_for_player(action_id);
    }

    /// Select an attack action ID for player attacks. Item-use IDs clear the
    /// attack action selection instead of breaking default attacks.
    pub fn select_action_for_player(&mut self, action_id: Option<i32>) -> Option<i32> {
        let selected = action_id.filter(|id| {
            !is_item_use_action_id(*id)
                && self
                    .actions()
                    .get(*id)
                    .is_none_or(|record| record.kind() != ActionKind::ItemUse)
        });
        self.set_player_selected_action(selected);
        selected
    }

    /// True when the sidebar has an enabled action in `slot` for the current
    /// object. Used by the window to resolve Q/W/E/R/T key conflicts.
    pub fn sidebar_slot_ready(&self, slot: usize) -> bool {
        slot < ACTION_SLOT_COUNT
            && self
                .action_sidebar
                .current_actions()
                .get(slot)
                .is_some_and(|action| action.enabled)
    }

    /// Activate one of the five sidebar action slots. Selects the highlighted
    /// row, updates the player attack action selection, and invokes the action.
    pub fn activate_sidebar_slot(&mut self, slot: usize) -> SidebarSlotOutcome {
        let action = match self.action_sidebar.current_actions().get(slot).cloned() {
            Some(action) if slot < ACTION_SLOT_COUNT => action,
            _ => return SidebarSlotOutcome::NoAction,
        };
        let enabled = self.action_sidebar.activate_action_slot(slot);
        self.sync_selected_sidebar_action();
        if !enabled {
            return SidebarSlotOutcome::Disabled { name: action.name };
        }
        self.execute_sidebar_action(&action)
    }

    fn execute_sidebar_action(&mut self, action: &SidebarAction) -> SidebarSlotOutcome {
        self.cancel_combo_if_active(ComboStopReason::NewAction);
        let resolved = self.resolve_sidebar_action_backing(action);
        match resolved {
            Some(SidebarBacking::ItemUse { object_id }) => match self.use_item("P", &object_id) {
                Ok(Some(outcome)) => SidebarSlotOutcome::UsedItem {
                    name: action.name.clone(),
                    object_id,
                    applied: outcome.applied,
                    consumed_units: outcome.consumed_units,
                },
                Ok(None) => SidebarSlotOutcome::Failed {
                    name: action.name.clone(),
                    message: "item is not available".to_owned(),
                },
                Err(error) => SidebarSlotOutcome::Failed {
                    name: action.name.clone(),
                    message: error.to_string(),
                },
            },
            Some(SidebarBacking::Attack { action_id }) => {
                self.set_player_selected_action(Some(action_id));
                let outcome = self.perform_player_attack(None, Some(action_id));
                SidebarSlotOutcome::Attack {
                    name: action.name.clone(),
                    outcome,
                }
            }
            Some(SidebarBacking::CastSpell { action_id }) => {
                match self.cast_spell("P", action_id, None) {
                    Ok(outcome) => SidebarSlotOutcome::CastSpell {
                        name: action.name.clone(),
                        outcome,
                    },
                    Err(error) => SidebarSlotOutcome::Failed {
                        name: action.name.clone(),
                        message: error.to_string(),
                    },
                }
            }
            None => SidebarSlotOutcome::Failed {
                name: action.name.clone(),
                message: "no decoded action data".to_owned(),
            },
        }
    }

    fn resolve_sidebar_action_backing(&self, action: &SidebarAction) -> Option<SidebarBacking> {
        if let Some(action_id) = action.action_id {
            if is_item_use_action_id(action_id) {
                let object_id = action
                    .object_id
                    .clone()
                    .filter(|id| !id.is_empty())
                    .or_else(|| {
                        item_use_spec(action_id as u8).map(|spec| spec.object_id.to_owned())
                    })?;
                return Some(SidebarBacking::ItemUse { object_id });
            }
            if self.actions().contains_id(action_id) {
                if self
                    .actions()
                    .spell_by_id(action_id)
                    .is_some_and(|record| record.is_named_spell())
                {
                    return Some(SidebarBacking::CastSpell { action_id });
                }
                return Some(SidebarBacking::Attack { action_id });
            }
        }
        if let Some(object_id) = action.object_id.as_deref() {
            if crate::inventory::action_id_for_object_id(object_id).is_some() {
                return Some(SidebarBacking::ItemUse {
                    object_id: object_id.to_owned(),
                });
            }
            if let Some(record) = self.actions().weapon_actions_for_object(object_id).first() {
                return Some(SidebarBacking::Attack {
                    action_id: record.id,
                });
            }
        }
        None
    }

    // ------------------------------------------------------------------
    // Combo editor state / persistence
    // ------------------------------------------------------------------

    /// Combo editor state owned by the session.
    pub fn combo_editor(&self) -> &ComboEditorState {
        &self.combo_editor
    }

    /// Mutable combo editor for window/panel edits. Call
    /// [`GameSession::persist_combo_editor`] after mutations.
    pub fn combo_editor_mut(&mut self) -> &mut ComboEditorState {
        &mut self.combo_editor
    }

    /// Open or close the combo editor panel.
    pub fn set_combo_editor_open(&mut self, open: bool) {
        self.combo_editor.set_open(open);
    }

    /// Replace combo definitions and mirror their names to the sidebar.
    pub fn set_combo_definitions(&mut self, combos: Vec<ComboDefinition>) {
        let mut editor = ComboEditorState::new(combos);
        editor.set_open(self.combo_editor.open());
        self.combo_editor = editor;
        self.persist_combo_editor();
    }

    /// Persist the current editor combos into marked `CHAR_MACRO_MAN` rows
    /// and refresh sidebar combo names. Stops an active combo as a new action.
    pub fn persist_combo_editor(&mut self) {
        self.cancel_combo_if_active(ComboStopReason::NewAction);
        self.script_meta
            .macros
            .sync_combo_entries(self.combo_editor.combos());
        self.script_hooks.macro_entries = self.script_meta.macros.len() as u64;
        let names = self
            .combo_editor
            .combos()
            .iter()
            .map(|combo| combo.name.clone())
            .collect();
        self.action_sidebar.set_combos(names);
        if let Some(selected) = self.action_sidebar.selected_combo()
            && selected >= self.combo_editor.combo_count()
        {
            self.action_sidebar.select_combo(0);
        }
    }

    /// Load marked combo rows restored from a save into the editor.
    pub(crate) fn restore_combo_definitions_from_macros(&mut self) {
        let entries = self.script_meta.macros.combo_entries();
        if entries.is_empty() {
            self.action_sidebar.set_combos(
                self.combo_editor
                    .combos()
                    .iter()
                    .map(|combo| combo.name.clone())
                    .collect(),
            );
            return;
        }
        let mut combos = Vec::new();
        for (name, ids, loop_start) in entries {
            let mut combo = ComboDefinition::new(name);
            for action_id in ids.into_iter().take(MAX_COMBO_ACTIONS) {
                combo.actions.push(match action_id {
                    Some(id) => self.combo_action_from_id(id),
                    None => ComboAction::new("Action"),
                });
            }
            if let Some(index) = loop_start.filter(|index| *index < combo.actions.len()) {
                combo.loop_start = Some(index);
            }
            combos.push(combo);
        }
        let was_open = self.combo_editor.open();
        let mut editor = ComboEditorState::new(combos);
        editor.set_open(was_open);
        self.combo_editor = editor;
        let names = self
            .combo_editor
            .combos()
            .iter()
            .map(|combo| combo.name.clone())
            .collect();
        self.action_sidebar.set_combos(names);
    }

    fn combo_action_from_id(&self, action_id: i32) -> ComboAction {
        if let Some(record) = self.actions().get(action_id) {
            let def = record
                .object_id
                .as_deref()
                .and_then(|id| self.item_db().find(id));
            let spec = record.item_use_spec();
            let markers = action_markers_for_record(def, record, spec.as_ref());
            return ComboAction {
                name: action_label(record, spec.as_ref()),
                object_id: record
                    .object_id
                    .clone()
                    .or_else(|| def.map(|def| def.id.clone())),
                action_id: Some(action_id),
                markers,
            };
        }
        if is_item_use_action_id(action_id)
            && let Some(spec) = item_use_spec(action_id as u8)
        {
            let mut markers = Vec::new();
            if spec.key_door.is_some() {
                markers.push(ActionMarker::Targeted);
            }
            if let Some(element) = spec
                .spell
                .and_then(element_from_text)
                .or_else(|| element_from_text(spec.object_id))
            {
                markers.push(ActionMarker::Element(element));
            }
            return ComboAction {
                name: spec.object_id.to_owned(),
                object_id: Some(spec.object_id.to_owned()),
                action_id: Some(action_id),
                markers,
            };
        }
        ComboAction::new(format!("Action {action_id}")).with_action_id(action_id)
    }

    // ------------------------------------------------------------------
    // Combo execution
    // ------------------------------------------------------------------

    /// True when combo execution is allowed (a selected target or active
    /// player combat state).
    pub fn in_combat_for_combo(&self) -> bool {
        if self.combat_target().is_some() {
            return true;
        }
        let Some(player) = self.entities.find_character_by_name("P") else {
            return false;
        };
        if self
            .combat
            .attack_snapshot(player.id.0)
            .is_some_and(|slot| slot.busy)
        {
            return true;
        }
        self.ai
            .find_actor_by_name(&player.script_id)
            .and_then(|actor_id| self.ai.actor(actor_id))
            .is_some_and(|actor| actor.in_combat())
    }

    /// Active combo run snapshot, if any.
    pub fn active_combo(&self) -> Option<ComboRunSnapshot> {
        self.active_combo.as_ref().map(ActiveCombo::snapshot)
    }

    /// Most recent combo stop record.
    pub fn last_combo_stop(&self) -> Option<&ComboStopRecord> {
        self.last_combo_stop.as_ref()
    }

    /// Monotonic combo stop sequence used by the window for feedback.
    pub fn combo_stop_sequence(&self) -> u64 {
        self.combo_stop_sequence
    }

    /// Cancel the active combo, recording `reason`.
    pub fn cancel_combo(&mut self, reason: ComboStopReason) -> bool {
        self.cancel_combo_if_active(reason)
    }

    pub(crate) fn cancel_combo_if_active(&mut self, reason: ComboStopReason) -> bool {
        let Some(active) = self.active_combo.take() else {
            return false;
        };
        self.record_combo_stop(active.combo_index, active.combo_name, reason);
        true
    }

    fn record_combo_stop(
        &mut self,
        combo_index: usize,
        combo_name: String,
        reason: ComboStopReason,
    ) {
        self.combo_stop_sequence = self.combo_stop_sequence.saturating_add(1);
        self.last_combo_stop = Some(ComboStopRecord {
            sequence: self.combo_stop_sequence,
            combo_index,
            combo_name,
            reason,
        });
    }

    pub(crate) fn reset_combo_runtime(&mut self) {
        self.active_combo = None;
        self.last_combo_stop = None;
        self.combo_stop_sequence = 0;
    }

    /// Start combo `index`. Rejects outside combat, without a target, or for
    /// an empty combo. The first action is invoked immediately.
    pub fn start_combo(&mut self, index: usize) -> Result<ComboRunSnapshot, ComboStartError> {
        let count = self.combo_editor.combo_count();
        let combo = self
            .combo_editor
            .combos()
            .get(index)
            .cloned()
            .ok_or(ComboStartError::UnknownCombo { index, count })?;
        if combo.actions.is_empty() {
            return Err(ComboStartError::EmptyCombo);
        }
        if !self.in_combat_for_combo() {
            return Err(ComboStartError::NotInCombat);
        }
        let Some(target_id) = self.combat_target() else {
            return Err(ComboStartError::NoTarget);
        };
        let Some(target_character) = self.entities.find_character(target_id) else {
            return Err(ComboStartError::NoTarget);
        };
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Err(ComboStartError::NotInCombat);
        };
        let target_start = target_character.position;
        let player_start = player.position;
        self.cancel_combo_if_active(ComboStopReason::NewAction);
        self.action_sidebar.select_combo(index);
        let actions: Vec<ComboAction> = combo.actions.into_iter().take(MAX_COMBO_ACTIONS).collect();
        let started_snapshot = ComboRunSnapshot {
            combo_index: index,
            combo_name: combo.name.clone(),
            next_action_index: 0,
            loop_start: combo.loop_start,
            target: target_id,
            waiting_for_attack: false,
        };
        self.active_combo = Some(ActiveCombo {
            combo_index: index,
            combo_name: combo.name,
            actions,
            loop_start: combo.loop_start,
            next_index: 0,
            target: target_id,
            player_start,
            target_start,
            waiting_for_attack: false,
        });
        self.advance_combo()?;
        Ok(self
            .active_combo
            .as_ref()
            .map(ActiveCombo::snapshot)
            .unwrap_or(started_snapshot))
    }

    /// Activate a numeric combo button (`0..=9`, keys `1..9, 0`). Combos are
    /// combat-only.
    pub fn activate_combo_button(&mut self, button: usize) -> ComboButtonOutcome {
        if button >= COMBO_BUTTON_COUNT || button >= self.combo_editor.combo_count() {
            return ComboButtonOutcome::UnknownCombo;
        }
        let in_combat = self.in_combat_for_combo();
        if !self.action_sidebar.activate_combo(button, in_combat) {
            if !in_combat {
                return ComboButtonOutcome::NotInCombat;
            }
            return ComboButtonOutcome::UnknownCombo;
        }
        if self.combat_target().is_none() {
            return ComboButtonOutcome::NoTarget;
        }
        if self
            .combo_editor
            .combos()
            .get(button)
            .is_some_and(|combo| combo.actions.is_empty())
        {
            return ComboButtonOutcome::EmptyCombo;
        }
        match self.start_combo(button) {
            Ok(snapshot) => ComboButtonOutcome::Started(snapshot),
            Err(error) => ComboButtonOutcome::Failed(error),
        }
    }

    /// Combo executor tick phase (called from [`GameSession::tick`]).
    pub(crate) fn tick_combo_phase(&mut self) {
        if self.active_combo.is_some() {
            let _ = self.advance_combo();
        }
    }

    fn advance_combo(&mut self) -> Result<(), ComboStartError> {
        let Some(mut active) = self.active_combo.take() else {
            return Ok(());
        };
        if let Some(reason) = self.combo_stop_condition(&active) {
            self.record_combo_stop(active.combo_index, active.combo_name, reason);
            return Ok(());
        }
        let Some(player) = self.entities.find_character_by_name("P") else {
            self.record_combo_stop(
                active.combo_index,
                active.combo_name,
                ComboStopReason::PlayerLost,
            );
            return Ok(());
        };
        let player_id = player.id;
        if active.waiting_for_attack {
            let busy = self
                .combat
                .attack_snapshot(player_id.0)
                .is_some_and(|slot| slot.busy);
            if busy {
                self.active_combo = Some(active);
                return Ok(());
            }
            active.waiting_for_attack = false;
            if active.next_index >= active.actions.len() {
                self.record_combo_stop(
                    active.combo_index,
                    active.combo_name,
                    ComboStopReason::Finished,
                );
                return Ok(());
            }
        }
        if active.next_index >= active.actions.len() {
            self.record_combo_stop(
                active.combo_index,
                active.combo_name,
                ComboStopReason::Finished,
            );
            return Ok(());
        }
        let index = active.next_index;
        let action = active.actions[index].clone();
        let step = self.execute_combo_action(&action, &active);
        match step {
            ComboStepResult::Immediate => {
                if let Some(next) = active.next_after(index) {
                    active.next_index = next;
                    self.active_combo = Some(active);
                } else {
                    self.record_combo_stop(
                        active.combo_index,
                        active.combo_name,
                        ComboStopReason::Finished,
                    );
                }
                Ok(())
            }
            ComboStepResult::StartedAttack => {
                active.waiting_for_attack = true;
                active.next_index = active.next_after(index).unwrap_or(active.actions.len());
                self.active_combo = Some(active);
                Ok(())
            }
            ComboStepResult::Busy => {
                // Retry the same action on the next tick without advancing.
                self.active_combo = Some(active);
                Ok(())
            }
            ComboStepResult::Stop(reason) => {
                let error = match &reason {
                    ComboStopReason::ActionFailed { message, .. } => {
                        ComboStartError::ActionUnavailable {
                            index,
                            message: message.clone(),
                        }
                    }
                    other => ComboStartError::ActionUnavailable {
                        index,
                        message: other.to_string(),
                    },
                };
                self.record_combo_stop(active.combo_index, active.combo_name, reason);
                Err(error)
            }
        }
    }

    fn combo_stop_condition(&self, active: &ActiveCombo) -> Option<ComboStopReason> {
        let Some(player) = self.entities.find_character_by_name("P") else {
            return Some(ComboStopReason::PlayerLost);
        };
        if !player.is_alive() {
            return Some(ComboStopReason::PlayerLost);
        }
        if player.position != active.player_start {
            return Some(ComboStopReason::PlayerMoved);
        }
        let Some(target) = self.entities.find_character(active.target) else {
            return Some(ComboStopReason::TargetLost);
        };
        if !target.is_alive() {
            return Some(ComboStopReason::TargetDied);
        }
        if self.combat_target() != Some(active.target) {
            return Some(ComboStopReason::TargetLost);
        }
        if target.position != active.target_start {
            return Some(ComboStopReason::TargetMoved);
        }
        None
    }

    fn execute_combo_action(
        &mut self,
        action: &ComboAction,
        active: &ActiveCombo,
    ) -> ComboStepResult {
        let resolved = if let Some(action_id) = action.action_id {
            if is_item_use_action_id(action_id) {
                let object_id = action
                    .object_id
                    .clone()
                    .filter(|id| !id.is_empty())
                    .or_else(|| {
                        item_use_spec(action_id as u8).map(|spec| spec.object_id.to_owned())
                    });
                match object_id {
                    Some(object_id) => Some((action_id, Some(object_id))),
                    None => {
                        return ComboStepResult::Stop(ComboStopReason::ActionFailed {
                            index: active.next_index,
                            message: "item-use action has no object".to_owned(),
                        });
                    }
                }
            } else {
                Some((action_id, action.object_id.clone()))
            }
        } else if let Some(object_id) = action.object_id.as_deref() {
            if let Some(spec_id) = crate::inventory::action_id_for_object_id(object_id) {
                Some((i32::from(spec_id), Some(object_id.to_owned())))
            } else if let Some(record) = self.actions().weapon_actions_for_object(object_id).first()
            {
                Some((record.id, Some(object_id.to_owned())))
            } else {
                None
            }
        } else {
            None
        };
        let Some((action_id, object_id)) = resolved else {
            return ComboStepResult::Stop(ComboStopReason::ActionFailed {
                index: active.next_index,
                message: "combo action has no decoded action or object".to_owned(),
            });
        };
        if is_item_use_action_id(action_id) {
            let Some(object_id) = object_id else {
                return ComboStepResult::Stop(ComboStopReason::ActionFailed {
                    index: active.next_index,
                    message: "item-use action has no object".to_owned(),
                });
            };
            return match self.use_item_internal("P", &object_id) {
                Ok(Some(outcome)) if outcome.applied => ComboStepResult::Immediate,
                Ok(Some(_)) => ComboStepResult::Stop(ComboStopReason::ActionFailed {
                    index: active.next_index,
                    message: format!("{object_id} had no effect"),
                }),
                Ok(None) => ComboStepResult::Stop(ComboStopReason::ActionFailed {
                    index: active.next_index,
                    message: format!("{object_id} is not available"),
                }),
                Err(error) => ComboStepResult::Stop(ComboStopReason::ActionFailed {
                    index: active.next_index,
                    message: error.to_string(),
                }),
            };
        }
        if action
            .markers
            .iter()
            .any(|marker| matches!(marker, ActionMarker::Targeted))
            && self.combat_target().is_none()
        {
            return ComboStepResult::Stop(ComboStopReason::TargetLost);
        }
        match self.perform_player_attack(None, Some(action_id)) {
            PlayerAttackOutcome::Started { .. } => ComboStepResult::StartedAttack,
            PlayerAttackOutcome::Hit { .. } | PlayerAttackOutcome::Skipped { .. } => {
                ComboStepResult::Immediate
            }
            PlayerAttackOutcome::Busy { .. } => ComboStepResult::Busy,
            PlayerAttackOutcome::TargetDead { .. } => {
                ComboStepResult::Stop(ComboStopReason::TargetDied)
            }
            outcome => ComboStepResult::Stop(ComboStopReason::ActionFailed {
                index: active.next_index,
                message: combo_attack_outcome_message(&outcome),
            }),
        }
    }
}

enum SidebarBacking {
    ItemUse { object_id: String },
    Attack { action_id: i32 },
    CastSpell { action_id: i32 },
}

enum ComboStepResult {
    Immediate,
    StartedAttack,
    Busy,
    Stop(ComboStopReason),
}

fn combo_attack_outcome_message(outcome: &PlayerAttackOutcome) -> String {
    match outcome {
        PlayerAttackOutcome::NoTargetInRange { .. } => "no target in range".to_owned(),
        PlayerAttackOutcome::UnknownTarget { name } => format!("unknown target '{name}'"),
        PlayerAttackOutcome::TargetDead { target_name, .. } => {
            format!("{target_name} is dead")
        }
        PlayerAttackOutcome::TargetOutOfRange { target_name, .. } => {
            format!("{target_name} is out of range")
        }
        PlayerAttackOutcome::TargetOutOfLineOfSight { target_name, .. } => {
            format!("{target_name} is blocked")
        }
        PlayerAttackOutcome::TargetOutOfArc { target_name, .. } => {
            format!("{target_name} is outside the attack arc")
        }
        PlayerAttackOutcome::NoPlayer => "no player".to_owned(),
        PlayerAttackOutcome::PlayerDead => "player is dead".to_owned(),
        PlayerAttackOutcome::Failed { message } => message.clone(),
        other => format!("{other:?}"),
    }
}

fn magic_book_school(def: &ItemDef) -> Option<SpellSchool> {
    SpellSchool::ALL
        .into_iter()
        .find(|school| def.id.eq_ignore_ascii_case(school.book_object_id()))
}

fn sidebar_category_for_def(def: &ItemDef, session: &GameSession) -> Option<SidebarCategory> {
    if magic_book_school(def).is_some() {
        return Some(SidebarCategory::MagicBooks);
    }
    let class_category = SidebarCategory::from_item_class(def.class);
    if let Some(category) = class_category {
        return Some(category);
    }
    // Items without a sidebar item class (keys, books, misc action objects)
    // appear in Miscellaneous when they have decoded action data.
    let has_actions = session
        .actions()
        .records_for_object(&def.id)
        .into_iter()
        .any(|record| {
            matches!(
                record.kind(),
                ActionKind::Weapon | ActionKind::AbilitySpell | ActionKind::Utility
            )
        })
        || !session
            .actions()
            .weapon_actions_for_object(&def.id)
            .is_empty()
        || ITEM_USE_OBJECT_IDS
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&def.id));
    if has_actions && def.category == crate::inventory::ItemCategory::General {
        Some(SidebarCategory::Miscellaneous)
    } else if has_actions && def.category != crate::inventory::ItemCategory::Armor {
        Some(SidebarCategory::Miscellaneous)
    } else {
        None
    }
}
