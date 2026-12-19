//! Phase 6 P6.1 game UI screen state machine.
//!
//! This module owns deterministic, renderer-independent screen state for the
//! load/save slot lists, editable options controls, view-only inventory, journal,
//! pause menu, credits/about, and message/error popups. It also contains the
//! save-slot listing and load/save integration helpers used by the windowed
//! loop. Headless replay and `play --headless` never call this module.
//!
//! Rendering lives in [`crate::text::screens`]; the pure layout rectangles
//! there are shared by the mouse hit-testing here so rendering and input stay
//! aligned.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::config::EffectiveSettings;
use crate::entity::{MAX_CHARACTER_LEVEL, ep_level_threshold};
use crate::inventory::{
    CharacterInventory, EQUIP_SLOT_HELD, InventoryError, ItemCategory, ItemId, Shop, SpellSchool,
    TradeError, list_identifiable, list_repairable, list_sellable, list_stock,
};
use crate::save::{
    QUICKSAVE_METADATA_FILE_NAME, QUICKSAVE_SLOT, QuickSaveMetadata, SAVE_DAT_SLOT_COUNT, SaveDat,
    SaveError, configured_quicksave_paths, configured_save_dat_path, configured_slot_paths,
    read_save_files_from_paths,
};
use crate::session::{GameOverRequest, GameSession, ShopPanelState, SpellPanelState};
use crate::text::{
    CHARACTER_STAT_ROW_COUNT, CharacterScreenView, CharacterStatRowView, CreditsScreenView,
    GAME_OVER_ITEM_COUNT, GameOverItemView, GameOverView, INVENTORY_ACTION_BUTTON_COUNT,
    INVENTORY_ACTION_LABELS, InventoryActionButtonView, InventoryRowView, InventoryScreenView,
    JournalEntryRowView, JournalScreenView, MESSAGE_OK_RECT, MessagePopupView, OptionsLineView,
    OptionsScreenView, PauseConfirmView, PauseMenuItemView, PauseScreenView, SHOP_GRID_COLUMNS,
    SHOP_VISIBLE_ROWS, SLOT_ROW_MAX, SPELL_BACK_RECT, SPELL_VISIBLE_ROWS, ShopActionButtonView,
    ShopRowView, ShopScreenView, SlotListRowView, SlotListScreenView, SlotNameEntryView,
    SlotStatusKind, SpellRowView, SpellScreenView, back_button_rect, character_stat_minus_rect_for,
    character_stat_plus_rect_for, character_stat_row_rect_for, game_over_item_rect_for,
    inventory_action_button_rect_for, inventory_row_rect_for, inventory_visible_rows,
    journal_entry_rect_for, journal_vanilla_back_rect, journal_vanilla_entry_rect_for,
    journal_visible_entries, message_ok_rect, options_line_rect_for, overlay_close_rect,
    overwrite_no_rect, overwrite_yes_rect, pause_menu_item_rect_for, pause_quit_no_rect,
    pause_quit_yes_rect, shop_action_button_rect_for, shop_grid_cell_rect_for, slot_row_rect_for,
    spell_row_rect_for, spell_visible_rows,
};

pub use crate::text::JournalLayout;

use super::common::AppContext;
use super::input::InputAction;
use super::inventory_view::{
    INVENTORY_VIEW_ROWS, InventoryViewEntry, InventoryViewOptions, build_inventory_view,
    character_has_equipped, equipped_item_lines, inventory_filter_label, inventory_row_label,
    item_tooltip_for_character,
};
use super::parity::{
    CharacterPanelCommit, CharacterPanelState, CharacterStat, OptionsControlId, OptionsValues,
};

/// Which save-slot list is being shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotListPurpose {
    LoadGame,
    SaveGame,
}

/// Validation state of one save slot entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotStatus {
    /// Metadata and all three save components exist and validate.
    Valid,
    /// The slot has no metadata row and no files.
    Empty,
    /// Some expected metadata or save component is missing.
    Missing(String),
    /// Metadata or a save component is malformed or unreadable.
    Corrupt(String),
}

impl SlotStatus {
    pub fn kind(&self) -> SlotStatusKind {
        match self {
            Self::Valid => SlotStatusKind::Valid,
            Self::Empty => SlotStatusKind::Empty,
            Self::Missing(_) => SlotStatusKind::Missing,
            Self::Corrupt(_) => SlotStatusKind::Corrupt,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Valid => "valid",
            Self::Empty => "empty",
            Self::Missing(_) => "missing",
            Self::Corrupt(_) => "corrupt",
        }
    }

    pub fn is_valid(&self) -> bool {
        matches!(self, Self::Valid)
    }

    pub fn detail(&self) -> Option<&str> {
        match self {
            Self::Missing(message) | Self::Corrupt(message) => Some(message.as_str()),
            _ => None,
        }
    }
}

/// One save slot row built from `save.dat` metadata and bundle validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveSlotInfo {
    /// Numeric slot (`0..=4`) or [`QUICKSAVE_SLOT`].
    pub slot: i32,
    /// True for the dedicated QoL quicksave slot.
    pub quicksave: bool,
    /// Display name from metadata (or a stable default).
    pub name: String,
    /// Unix timestamp from metadata (`0` when unknown).
    pub timestamp: u32,
    /// Saved area/level from the validated `HEADER` section.
    pub area: String,
    /// Saved world-map file from the validated `HEADER` section.
    pub map: String,
    /// Validation result.
    pub status: SlotStatus,
    /// True when any slot file or directory already exists.
    pub occupied: bool,
}

impl SaveSlotInfo {
    pub fn slot_label(&self) -> String {
        if self.quicksave {
            "Quicksave".to_owned()
        } else {
            format!("Slot {}", self.slot + 1)
        }
    }

    pub fn is_valid(&self) -> bool {
        self.status.is_valid()
    }

    pub fn error_text(&self) -> String {
        match &self.status {
            SlotStatus::Valid => String::new(),
            SlotStatus::Empty => "empty or missing save slot".to_owned(),
            SlotStatus::Missing(message) | SlotStatus::Corrupt(message) => message.clone(),
        }
    }

    pub fn details_text(&self) -> String {
        let stamp = format_timestamp(self.timestamp);
        if self.is_valid() {
            let area = if self.area.is_empty() {
                "<none>"
            } else {
                self.area.as_str()
            };
            let map = if self.map.is_empty() {
                "<none>"
            } else {
                self.map.as_str()
            };
            format!("{stamp}  area: {area}  map: {map}")
        } else if matches!(self.status, SlotStatus::Empty) {
            "(empty slot)".to_owned()
        } else {
            format!("{stamp}  (no valid save data)")
        }
    }
}

/// Format Unix seconds as `YYYY-MM-DD HH:MM UTC`, or `-` for zero.
pub fn format_timestamp(timestamp: u32) -> String {
    if timestamp == 0 {
        return "-".to_owned();
    }
    let days = i64::from(timestamp / 86_400);
    let secs = timestamp % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    let hour = secs / 3_600;
    let minute = (secs % 3_600) / 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn classify_save_error(error: SaveError) -> SlotStatus {
    match error {
        SaveError::EmptySlot { .. }
        | SaveError::MissingComponent { .. }
        | SaveError::MissingFile { .. } => SlotStatus::Missing(error.to_string()),
        other => SlotStatus::Corrupt(other.to_string()),
    }
}

fn slot_bundle_occupied(paths: &crate::save::SavePaths) -> bool {
    paths.main.is_file() || paths.script.is_file() || paths.ai.is_file() || paths.slot_dir.is_dir()
}

/// List save slots for the load or save screen. Menu slots `0..=4` come from
/// `<save.dat>` metadata and full hardened bundle validation. The load list
/// includes the dedicated quicksave slot only when `[save] quicksave = true`
/// and the quicksave either exists or has metadata.
pub fn list_save_slots(ctx: &AppContext, purpose: SlotListPurpose) -> Vec<SaveSlotInfo> {
    let override_dir = ctx.save_dir_override();
    let dat_path = configured_save_dat_path(&ctx.game_root, override_dir);
    let dat_result = SaveDat::read_or_default(&dat_path);
    let mut slots = Vec::new();
    for slot in 0..SAVE_DAT_SLOT_COUNT as i32 {
        let paths = configured_slot_paths(&ctx.game_root, override_dir, slot);
        let occupied = slot_bundle_occupied(&paths);
        let fallback_name = format!("Slot {}", slot + 1);
        let info = match &dat_result {
            Err(error) => SaveSlotInfo {
                slot,
                quicksave: false,
                name: fallback_name,
                timestamp: 0,
                area: String::new(),
                map: String::new(),
                status: SlotStatus::Corrupt(format!("save.dat: {error}")),
                occupied,
            },
            Ok(table) => match table.record(slot as usize) {
                Some(record) if record.is_empty() => SaveSlotInfo {
                    slot,
                    quicksave: false,
                    name: "(empty)".to_owned(),
                    timestamp: record.timestamp,
                    area: String::new(),
                    map: String::new(),
                    status: SlotStatus::Empty,
                    occupied,
                },
                Some(record) if record.slot != slot as u16 => SaveSlotInfo {
                    slot,
                    quicksave: false,
                    name: fallback_name,
                    timestamp: record.timestamp,
                    area: String::new(),
                    map: String::new(),
                    status: SlotStatus::Corrupt(format!(
                        "save.dat slot {slot} has validity field 0x{:04X}",
                        record.slot
                    )),
                    occupied,
                },
                Some(record) => {
                    let name = if record.name().trim().is_empty() {
                        fallback_name
                    } else {
                        record.name()
                    };
                    match read_save_files_from_paths(&paths) {
                        Ok(save) => SaveSlotInfo {
                            slot,
                            quicksave: false,
                            name,
                            timestamp: record.timestamp,
                            area: save.main.header.area.clone(),
                            map: save.main.header.world_map.clone(),
                            status: SlotStatus::Valid,
                            occupied: true,
                        },
                        Err(error) => SaveSlotInfo {
                            slot,
                            quicksave: false,
                            name,
                            timestamp: record.timestamp,
                            area: String::new(),
                            map: String::new(),
                            status: classify_save_error(error),
                            occupied: true,
                        },
                    }
                }
                None => SaveSlotInfo {
                    slot,
                    quicksave: false,
                    name: fallback_name,
                    timestamp: 0,
                    area: String::new(),
                    map: String::new(),
                    status: SlotStatus::Corrupt("save.dat has no record for slot".to_owned()),
                    occupied,
                },
            },
        };
        slots.push(info);
    }
    if purpose == SlotListPurpose::LoadGame && ctx.quicksave_enabled() {
        let paths = configured_quicksave_paths(&ctx.game_root, override_dir);
        let metadata_path = paths.slot_dir.join(QUICKSAVE_METADATA_FILE_NAME);
        let existing = slot_bundle_occupied(&paths) || metadata_path.is_file();
        if existing {
            let mut meta_error = None;
            let mut metadata = None;
            if metadata_path.is_file() {
                match std::fs::read(&metadata_path) {
                    Ok(bytes) => match QuickSaveMetadata::from_json(&bytes) {
                        Ok(value) => metadata = Some(value),
                        Err(error) => meta_error = Some(format!("quicksave metadata: {error}")),
                    },
                    Err(error) => meta_error = Some(format!("quicksave metadata: {error}")),
                }
            }
            let info = if let Some(message) = meta_error {
                SaveSlotInfo {
                    slot: QUICKSAVE_SLOT,
                    quicksave: true,
                    name: "Quicksave".to_owned(),
                    timestamp: metadata
                        .as_ref()
                        .map(|m| m.timestamp.min(u64::from(u32::MAX)) as u32)
                        .unwrap_or(0),
                    area: String::new(),
                    map: String::new(),
                    status: SlotStatus::Corrupt(message),
                    occupied: true,
                }
            } else {
                match read_save_files_from_paths(&paths) {
                    Ok(save) => {
                        let timestamp = metadata
                            .as_ref()
                            .map(|m| m.timestamp.min(u64::from(u32::MAX)) as u32)
                            .unwrap_or(0);
                        SaveSlotInfo {
                            slot: QUICKSAVE_SLOT,
                            quicksave: true,
                            name: "Quicksave".to_owned(),
                            timestamp,
                            area: metadata
                                .as_ref()
                                .map(|m| m.area.clone())
                                .filter(|area| !area.is_empty())
                                .unwrap_or_else(|| save.main.header.area.clone()),
                            map: metadata
                                .as_ref()
                                .map(|m| m.map.clone())
                                .filter(|map| !map.is_empty())
                                .unwrap_or_else(|| save.main.header.world_map.clone()),
                            status: SlotStatus::Valid,
                            occupied: true,
                        }
                    }
                    Err(error) => SaveSlotInfo {
                        slot: QUICKSAVE_SLOT,
                        quicksave: true,
                        name: "Quicksave".to_owned(),
                        timestamp: metadata
                            .as_ref()
                            .map(|m| m.timestamp.min(u64::from(u32::MAX)) as u32)
                            .unwrap_or(0),
                        area: metadata
                            .as_ref()
                            .map(|m| m.area.clone())
                            .unwrap_or_default(),
                        map: metadata.as_ref().map(|m| m.map.clone()).unwrap_or_default(),
                        status: classify_save_error(error),
                        occupied: true,
                    },
                }
            };
            slots.push(info);
        }
    }
    slots
}

/// Load a menu slot or the quicksave slot from the load screen.
///
/// Validation (metadata plus all three save components) completes before
/// [`GameSession::load_slot`] / [`GameSession::load_from_path`] can touch live
/// state, so a failed load leaves the session unchanged and returns a clear
/// message for the error popup.
pub fn load_save_slot(
    ctx: &AppContext,
    session: &mut GameSession,
    slot: i32,
) -> Result<String, String> {
    if slot == QUICKSAVE_SLOT {
        return ctx
            .load_quick_session(session)
            .map_err(|error| error.message);
    }
    if !(0..SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        return Err(format!("invalid save slot {slot}"));
    }
    match ctx.save_dir_override() {
        None => session
            .load_slot(slot)
            .map(|_| format!("slot {slot}"))
            .map_err(|error| format!("cannot load save slot {slot}: {error}")),
        Some(dir) => {
            let dat_path = configured_save_dat_path(&ctx.game_root, Some(dir));
            let table = match SaveDat::read(&dat_path) {
                Ok(table) => table,
                Err(SaveError::MissingFile { .. }) => {
                    return Err(format!(
                        "slot {slot}: empty or missing save slot ({})",
                        dat_path.display()
                    ));
                }
                Err(error) => {
                    return Err(format!(
                        "slot {slot}: cannot read save metadata {}: {error}",
                        dat_path.display()
                    ));
                }
            };
            let Some(record) = table.record(slot as usize) else {
                return Err(format!("slot {slot}: save.dat has no slot record"));
            };
            if record.is_empty() {
                return Err(format!(
                    "slot {slot}: empty or missing save slot ({})",
                    dat_path.display()
                ));
            }
            if record.slot != slot as u16 {
                return Err(format!(
                    "slot {slot}: save metadata has validity field 0x{:04X}",
                    record.slot
                ));
            }
            let paths = configured_slot_paths(&ctx.game_root, Some(dir), slot);
            read_save_files_from_paths(&paths).map_err(|error| {
                format!(
                    "cannot load save slot {slot} from {}: {error}",
                    paths.slot_dir.display()
                )
            })?;
            session.load_from_path(&paths.slot_dir).map_err(|error| {
                format!(
                    "cannot load save slot {slot} from {}: {error}",
                    paths.slot_dir.display()
                )
            })?;
            Ok(format!("slot {slot} ({})", paths.slot_dir.display()))
        }
    }
}

/// Default display name for a newly saved menu slot.
pub fn default_save_slot_name(session: &GameSession, slot: i32) -> String {
    match session.map() {
        Some(world) if !world.entry().level.trim().is_empty() => {
            format!("{} slot {}", world.entry().level, slot + 1)
        }
        _ => format!("Slot {}", slot + 1),
    }
}

/// Current Unix time in seconds, saturating into `u32` for save.dat metadata.
pub fn current_unix_timestamp() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs().min(u64::from(u32::MAX)) as u32)
        .unwrap_or(0)
}

/// Save the live session into menu slot `0..=4` using the hardened write
/// options and `save.dat` metadata update. Returns the written slot directory.
pub fn save_menu_slot(
    ctx: &AppContext,
    session: &mut GameSession,
    slot: i32,
    name: Option<&str>,
    timestamp: Option<u32>,
) -> Result<PathBuf, String> {
    if !(0..SAVE_DAT_SLOT_COUNT as i32).contains(&slot) {
        return Err(format!("invalid menu save slot {slot}"));
    }
    let name = name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| default_save_slot_name(session, slot));
    let timestamp = timestamp.unwrap_or_else(current_unix_timestamp);
    ctx.save_session_slot(session, slot, Some((&name, 0, timestamp)))
        .map_err(|error| error.message)
}

// -------------------------------------------------------------------------
// Options values and screen state
// -------------------------------------------------------------------------

/// One options screen line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionsLine {
    Heading(String),
    Item { label: String, value: String },
}

fn on_off(value: bool) -> &'static str {
    if value { "on" } else { "off" }
}

fn percent(value: f32) -> String {
    format!("{:.0}%", value * 100.0)
}

/// Build static summary lines from the resolved settings (diagnostics/credits).
pub fn options_lines_from_settings(effective: &EffectiveSettings) -> Vec<OptionsLine> {
    let item = |label: &str, value: String| OptionsLine::Item {
        label: label.to_owned(),
        value,
    };
    let mut lines = Vec::new();
    lines.push(OptionsLine::Heading("General".to_owned()));
    lines.push(item("Profile", effective.profile.clone()));
    lines.push(item("Schema version", effective.schema_version.to_string()));
    lines.push(OptionsLine::Heading("Display".to_owned()));
    lines.push(item(
        "Window mode",
        effective.display.mode.as_str().to_owned(),
    ));
    lines.push(item(
        "Window size",
        format!("{} x {}", effective.display.width, effective.display.height),
    ));
    lines.push(item(
        "Render size",
        format!("{} x {}", effective.render.width, effective.render.height),
    ));
    lines.push(item(
        "Renderer",
        effective.render.backend.as_str().to_owned(),
    ));
    lines.push(item("Output", effective.render.output.as_str().to_owned()));
    lines.push(item("VSync", on_off(effective.display.vsync).to_owned()));
    lines.push(item(
        "Frame limit",
        if effective.display.frame_limit == 0 {
            "uncapped".to_owned()
        } else {
            format!("{} fps", effective.display.frame_limit)
        },
    ));
    lines.push(item(
        "Keep aspect",
        on_off(effective.display.keep_aspect).to_owned(),
    ));
    lines.push(item(
        "Integer scale",
        on_off(effective.display.integer_scale).to_owned(),
    ));
    lines.push(item(
        "Sharp bilinear",
        on_off(effective.display.sharp_bilinear).to_owned(),
    ));
    lines.push(item(
        "Window persistence",
        on_off(effective.display.window_persist).to_owned(),
    ));
    lines.push(OptionsLine::Heading("Audio".to_owned()));
    lines.push(item("Master volume", percent(effective.audio.master)));
    lines.push(item("Music volume", percent(effective.audio.music)));
    lines.push(item("SFX volume", percent(effective.audio.sfx)));
    lines.push(item("Voice volume", percent(effective.audio.voice)));
    lines.push(item(
        "Mute on focus loss",
        on_off(effective.audio.mute_on_focus_loss).to_owned(),
    ));
    lines.push(OptionsLine::Heading(
        "QoL (defaults are original behavior)".to_owned(),
    ));
    lines.push(item(
        "Key rebinding",
        on_off(effective.qol.key_rebinding).to_owned(),
    ));
    lines.push(item(
        "Mouse sensitivity",
        format!("{:.2}", effective.qol.mouse_sensitivity),
    ));
    lines.push(item("Invert X", on_off(effective.qol.invert_x).to_owned()));
    lines.push(item("Invert Y", on_off(effective.qol.invert_y).to_owned()));
    lines.push(item(
        "Pointer capture",
        on_off(effective.qol.pointer_capture).to_owned(),
    ));
    lines.push(item(
        "Dialogue log",
        on_off(effective.qol.dialogue_log).to_owned(),
    ));
    lines.push(item(
        "Numbered choices",
        on_off(effective.qol.number_choices).to_owned(),
    ));
    lines.push(item(
        "Subtitle contrast",
        effective.qol.subtitle_contrast.as_str().to_owned(),
    ));
    lines.push(item(
        "Inventory sort",
        effective.qol.inventory_sort.as_str().to_owned(),
    ));
    lines.push(item(
        "Inventory filter",
        on_off(effective.qol.inventory_filter).to_owned(),
    ));
    lines.push(item(
        "Item tooltips",
        on_off(effective.qol.item_tooltips).to_owned(),
    ));
    lines.push(OptionsLine::Heading("Save and language".to_owned()));
    lines.push(item(
        "Save directory",
        if effective.save.dir.as_os_str().is_empty() {
            "(default data/save)".to_owned()
        } else {
            effective.save.dir.display().to_string()
        },
    ));
    lines.push(item(
        "Atomic writes",
        on_off(effective.save.atomic).to_owned(),
    ));
    lines.push(item(
        "Rolling backups",
        on_off(effective.save.backups).to_owned(),
    ));
    lines.push(item(
        "Quicksave slot",
        on_off(effective.save.quicksave).to_owned(),
    ));
    lines.push(item(
        "Language",
        effective.language.current.as_str().to_owned(),
    ));
    lines
}

/// Editable options screen state for the eight original controls.
///
/// The values mirror `[options]` (Blood, Effects, Tooltips, Text Display,
/// Always Run) and `[audio]` (Music, Sfx, Speech). Editing is screen-local;
/// callers apply changes through [`OptionsState::apply_to_effective`] and the
/// existing atomic config commit/save path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OptionsState {
    pub values: OptionsValues,
    pub selected: usize,
    pub hovered: Option<usize>,
}

impl OptionsState {
    pub fn from_settings(effective: &EffectiveSettings) -> Self {
        Self {
            values: OptionsValues::from_settings(effective),
            selected: 0,
            hovered: None,
        }
    }

    pub fn selected_index(&self) -> usize {
        self.selected.min(OptionsControlId::ALL.len() - 1)
    }

    pub fn selected_control(&self) -> OptionsControlId {
        OptionsControlId::ALL[self.selected_index()]
    }

    pub fn selected_label(&self) -> Option<&'static str> {
        Some(self.selected_control().label())
    }

    pub fn selected_value(&self) -> String {
        self.values.value_text(self.selected_control())
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = OptionsControlId::ALL.len() as isize;
        if len == 0 {
            return;
        }
        self.selected = (self.selected as isize + delta).rem_euclid(len) as usize;
    }

    pub fn adjust(&mut self, delta: i8) -> bool {
        self.values.adjust(self.selected_control(), delta)
    }

    pub fn adjust_left(&mut self) -> bool {
        self.adjust(-1)
    }

    pub fn adjust_right(&mut self) -> bool {
        self.adjust(1)
    }

    /// Activate the selected control (cycle/toggle/step right).
    pub fn activate(&mut self) -> bool {
        self.adjust_right()
    }

    fn control_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..OptionsControlId::ALL.len())
            .find(|&index| options_line_rect_for(scale, index).contains(x, y))
    }

    fn control_at_point(&self, x: f32, y: f32) -> Option<usize> {
        self.control_at_point_scaled(x, y, 1.0)
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.hovered = self.control_at_point(x, y);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.control_at_point_scaled(x, y, scale);
    }

    /// Click a visible control row: select it and step it right once.
    /// Returns `true` when the value changed.
    pub fn pointer_click(&mut self, x: f32, y: f32) -> bool {
        self.pointer_click_scaled(x, y, 1.0)
    }

    pub fn pointer_click_scaled(&mut self, x: f32, y: f32, scale: f32) -> bool {
        let Some(index) = self.control_at_point_scaled(x, y, scale) else {
            return false;
        };
        self.selected = index;
        self.hovered = Some(index);
        self.adjust_right()
    }

    /// Copy these control values into a cloned effective settings document.
    pub fn apply_to(&self, effective: &EffectiveSettings) -> EffectiveSettings {
        let mut edited = effective.clone();
        self.apply_to_effective(&mut edited);
        edited
    }

    /// Apply these control values to effective settings in place.
    /// Returns `true` when any value changed.
    pub fn apply_to_effective(&self, effective: &mut EffectiveSettings) -> bool {
        self.values.apply_to_effective(effective)
    }
}

/// Build the editable options screen view from the current control values.
pub fn options_screen_view(state: &OptionsState) -> OptionsScreenView {
    let selected = state.selected_index();
    let lines = OptionsControlId::ALL
        .iter()
        .enumerate()
        .map(|(index, control)| OptionsLineView {
            heading: false,
            label: control.label().to_owned(),
            value: state.values.value_text(*control),
            selected: index == selected,
            hovered: state.hovered == Some(index),
        })
        .collect();
    OptionsScreenView {
        title: "Options".to_owned(),
        subtitle: "Original controls: changes apply immediately and save to config.toml".to_owned(),
        lines,
        footer: "Up/Down: select  Left/Right or Enter: change  Esc/Back: return".to_owned(),
    }
}

// -------------------------------------------------------------------------
// Credits / about
// -------------------------------------------------------------------------

/// Credits/about screen state (static lines built from the resolved settings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditsState {
    pub lines: Vec<String>,
}

impl CreditsState {
    pub fn from_context(effective: &EffectiveSettings, game_root: &Path) -> Self {
        let save_root = match &effective.save.dir {
            dir if !dir.as_os_str().is_empty() => dir.display().to_string(),
            _ => format!("{}\\data\\save", game_root.display()),
        };
        Self {
            lines: vec![
                format!("OpenSoulbringer {}", crate::VERSION),
                "Clean-room Soulbringer engine reimplementation".to_owned(),
                "Phase 6 P6.1 UI screens".to_owned(),
                String::new(),
                format!(
                    "Profile: {} (schema {})",
                    effective.profile, effective.schema_version
                ),
                format!(
                    "Renderer: {} x {} ({}, backend {})",
                    effective.render.width,
                    effective.render.height,
                    effective.render.output.as_str(),
                    effective.render.backend.as_str()
                ),
                format!(
                    "Display: {} {} x {}",
                    effective.display.mode.as_str(),
                    effective.display.width,
                    effective.display.height
                ),
                format!("Language: {}", effective.language.current.as_str()),
                format!("Save root: {save_root}"),
                format!("Data root: {}", game_root.display()),
                String::new(),
                "Soulbringer is a trademark of its respective owner.".to_owned(),
                "Up/Down: none  Enter/Esc: back".to_owned(),
            ],
        }
    }
}

pub fn credits_screen_view(state: &CreditsState) -> CreditsScreenView {
    CreditsScreenView {
        title: "Credits & About".to_owned(),
        lines: state.lines.clone(),
        footer: "Enter/Esc: back".to_owned(),
    }
}

// -------------------------------------------------------------------------
// Slot list state
// -------------------------------------------------------------------------

/// Overwrite/load/save confirmation state on the slot list screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverwriteState {
    pub slot: i32,
    pub yes_selected: bool,
}

/// Editable save-name entry state on the save screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotNameEntryState {
    pub slot: i32,
    pub name: String,
}

impl SlotNameEntryState {
    pub fn new(slot: i32) -> Self {
        Self {
            slot,
            name: String::new(),
        }
    }

    pub fn trimmed_name(&self) -> &str {
        self.name.trim()
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        if ch.is_control() || self.name.chars().count() >= super::parity::MAX_SAVE_NAME_LEN {
            return false;
        }
        self.name.push(ch);
        true
    }

    pub fn type_text(&mut self, text: &str) -> bool {
        let mut changed = false;
        for ch in text.chars() {
            changed |= self.type_char(ch);
        }
        changed
    }

    pub fn backspace(&mut self) -> bool {
        self.name.pop().is_some()
    }
}

/// Load/save slot list screen state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotListState {
    pub slots: Vec<SaveSlotInfo>,
    pub selected: usize,
    pub hovered: Option<usize>,
    pub status_line: Option<String>,
    /// Active Yes/No confirmation prompt (load, save, or occupied overwrite).
    pub overwrite: Option<OverwriteState>,
    /// Active typed save-name entry for the Save screen.
    pub name_entry: Option<SlotNameEntryState>,
    /// Trimmed name submitted for the pending save confirmation.
    pub pending_name: Option<String>,
}

impl SlotListState {
    pub fn new(slots: Vec<SaveSlotInfo>, selected: usize) -> Self {
        let selected = if slots.is_empty() {
            0
        } else {
            selected.min(slots.len() - 1)
        };
        Self {
            slots,
            selected,
            hovered: None,
            status_line: None,
            overwrite: None,
            name_entry: None,
            pending_name: None,
        }
    }

    pub fn for_load(slots: Vec<SaveSlotInfo>) -> Self {
        let selected = slots.iter().position(SaveSlotInfo::is_valid).unwrap_or(0);
        Self::new(slots, selected)
    }

    pub fn for_save(slots: Vec<SaveSlotInfo>) -> Self {
        let selected = slots
            .iter()
            .position(|slot| !slot.occupied && matches!(slot.status, SlotStatus::Empty))
            .unwrap_or(0);
        Self::new(slots, selected)
    }

    pub fn refresh(&mut self, slots: Vec<SaveSlotInfo>) {
        let current_slot = self.selected_slot().map(|slot| slot.slot);
        self.slots = slots;
        self.selected = current_slot
            .and_then(|slot| self.slots.iter().position(|info| info.slot == slot))
            .unwrap_or_else(|| self.selected.min(self.slots.len().saturating_sub(1)));
        if let Some(overwrite) = &self.overwrite {
            if !self.slots.iter().any(|slot| slot.slot == overwrite.slot) {
                self.overwrite = None;
            }
        }
        if let Some(entry) = &self.name_entry {
            if !self.slots.iter().any(|slot| slot.slot == entry.slot) {
                self.name_entry = None;
            }
        }
        self.hovered = None;
    }

    pub fn selected_slot(&self) -> Option<&SaveSlotInfo> {
        self.slots.get(self.selected)
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.slots.is_empty() || self.overwrite.is_some() || self.name_entry.is_some() {
            return;
        }
        let len = self.slots.len();
        let current = self.selected as isize;
        self.selected = (((current + delta) % len as isize + len as isize) % len as isize) as usize;
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.slots.len() {
            self.selected = index;
        }
    }

    pub fn row_at_point(&self, x: f32, y: f32) -> Option<usize> {
        self.row_at_point_scaled(x, y, 1.0)
    }

    pub fn row_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..self.slots.len().min(SLOT_ROW_MAX))
            .find(|&index| slot_row_rect_for(scale, index).contains(x, y))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, 1.0);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        if self.overwrite.is_some() || self.name_entry.is_some() {
            self.hovered = None;
            return;
        }
        self.hovered = self.row_at_point_scaled(x, y, scale);
    }

    pub fn clear_overwrite(&mut self) {
        self.overwrite = None;
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status_line = status;
    }

    pub fn name_entry_active(&self) -> bool {
        self.name_entry.is_some()
    }

    pub fn type_text(&mut self, text: &str) -> bool {
        self.name_entry
            .as_mut()
            .is_some_and(|entry| entry.type_text(text))
    }

    pub fn type_char(&mut self, ch: char) -> bool {
        self.name_entry
            .as_mut()
            .is_some_and(|entry| entry.type_char(ch))
    }

    pub fn backspace_name(&mut self) -> bool {
        self.name_entry
            .as_mut()
            .is_some_and(SlotNameEntryState::backspace)
    }

    /// Submit the typed save name; blank names stay in name entry.
    /// Returns `true` when the Yes/No save confirmation opened.
    pub fn submit_name(&mut self) -> bool {
        let Some(entry) = self.name_entry.as_ref() else {
            return false;
        };
        let trimmed = entry.trimmed_name();
        if trimmed.is_empty() {
            self.status_line = Some("Enter a save name".to_owned());
            return false;
        }
        let slot = entry.slot;
        let name = trimmed.to_owned();
        self.pending_name = Some(name);
        self.overwrite = Some(OverwriteState {
            slot,
            yes_selected: true,
        });
        self.name_entry = None;
        self.status_line = None;
        true
    }

    /// Cancel name entry and return to row browsing.
    pub fn cancel_name_entry(&mut self) {
        self.name_entry = None;
        self.hovered = None;
    }

    pub fn take_pending_name(&mut self) -> Option<String> {
        self.pending_name.take()
    }
}

/// Build the rendered slot list view.
pub fn slot_list_screen_view(
    state: &SlotListState,
    purpose: SlotListPurpose,
) -> SlotListScreenView {
    let (title, subtitle, hint) = match purpose {
        SlotListPurpose::LoadGame => (
            "Load Game",
            "Select a save slot to load (Yes/No confirmation)",
            "Up/Down: select  Enter: confirm  Esc/Back: return",
        ),
        SlotListPurpose::SaveGame => (
            "Save Game",
            "Select a slot, type a save name, then confirm Yes/No",
            "Up/Down: select  Enter: choose slot  Esc/Back: return",
        ),
    };
    let rows = state
        .slots
        .iter()
        .take(SLOT_ROW_MAX)
        .enumerate()
        .map(|(index, slot)| SlotListRowView {
            slot_label: slot.slot_label(),
            name: slot.name.clone(),
            details: slot.details_text(),
            status: slot.status.label().to_owned(),
            status_kind: slot.status.kind(),
            selected: index == state.selected,
            hovered: state.hovered == Some(index),
        })
        .collect();
    let (footer, footer_warning) = if let Some(status) = &state.status_line {
        (status.clone(), false)
    } else if let Some(slot) = state.selected_slot() {
        if slot.is_valid() {
            (hint.to_owned(), false)
        } else {
            (
                format!("{}: {}", slot.slot_label(), slot.error_text()),
                true,
            )
        }
    } else {
        ("No save slots available".to_owned(), true)
    };
    let overwrite = state.overwrite.as_ref().map(|overwrite| {
        let slot = state
            .slots
            .iter()
            .find(|slot| slot.slot == overwrite.slot)
            .cloned();
        let slot_label = slot
            .as_ref()
            .map(SaveSlotInfo::slot_label)
            .unwrap_or_else(|| format!("Slot {}", overwrite.slot + 1));
        let prompt = match purpose {
            SlotListPurpose::LoadGame => format!("Load game from {slot_label}?"),
            SlotListPurpose::SaveGame => {
                let name = state
                    .pending_name
                    .as_deref()
                    .filter(|name| !name.trim().is_empty());
                let occupied = slot
                    .as_ref()
                    .is_some_and(|slot| slot.occupied || !matches!(slot.status, SlotStatus::Empty));
                match (occupied, name) {
                    (true, Some(name)) => format!("Overwrite {slot_label} with '{name}'?"),
                    (true, None) => format!("Overwrite save in {slot_label}?"),
                    (false, Some(name)) => format!("Save game '{name}'?"),
                    (false, None) => format!("Save game to {slot_label}?"),
                }
            }
        };
        crate::text::OverwriteConfirmView {
            prompt,
            yes_selected: overwrite.yes_selected,
        }
    });
    let name_entry = state.name_entry.as_ref().map(|entry| {
        let slot_label = state
            .slots
            .iter()
            .find(|slot| slot.slot == entry.slot)
            .map(SaveSlotInfo::slot_label)
            .unwrap_or_else(|| format!("Slot {}", entry.slot + 1));
        SlotNameEntryView {
            slot_label,
            name: entry.name.clone(),
            max_len: super::parity::MAX_SAVE_NAME_LEN,
        }
    });
    SlotListScreenView {
        title: title.to_owned(),
        subtitle: subtitle.to_owned(),
        rows,
        footer,
        footer_warning,
        overwrite,
        name_entry,
    }
}

// -------------------------------------------------------------------------
// Inventory state and view
// -------------------------------------------------------------------------

/// Cycle the view-only inventory filter category. Disabled filter ignores it.
pub fn next_inventory_filter_category(current: Option<ItemCategory>) -> Option<ItemCategory> {
    match current {
        None => Some(ItemCategory::General),
        Some(ItemCategory::General) => Some(ItemCategory::Weapon),
        Some(ItemCategory::Weapon) => Some(ItemCategory::Armor),
        Some(ItemCategory::Armor) => None,
    }
}

/// Inventory screen state: selection, scroll, filter category, the current
/// filtered row count, hovered action button, and the last action status.
/// Authoritative session mutations go through the selected-item action helpers
/// (`use_selected_inventory_item`, `equip_selected_inventory_item`, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryState {
    pub selected: usize,
    pub hovered: Option<usize>,
    pub scroll_top: usize,
    pub row_count: usize,
    pub filter_category: Option<ItemCategory>,
    /// Hovered clickable action button index.
    pub hovered_button: Option<usize>,
    /// Display-ready status of the last inventory action.
    pub status_line: Option<String>,
    /// UI text scale in permille (`1000` is the original 1.0 scale).
    pub text_scale_permille: u16,
}

impl InventoryState {
    pub fn new(filter_category: Option<ItemCategory>, row_count: usize) -> Self {
        Self {
            selected: 0,
            hovered: None,
            scroll_top: 0,
            row_count,
            filter_category,
            hovered_button: None,
            status_line: None,
            text_scale_permille: 1000,
        }
    }

    /// Set the UI text scale used for scrolling/viewport geometry.
    pub fn set_text_scale(&mut self, scale: f32) {
        let normalized = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        self.text_scale_permille = (normalized * 1000.0).round() as u16;
    }

    pub fn text_scale(&self) -> f32 {
        f32::from(self.text_scale_permille.max(1000)) / 1000.0
    }

    /// Number of inventory rows visible at the configured text scale.
    pub fn visible_rows(&self) -> usize {
        inventory_visible_rows(self.text_scale())
    }

    /// Set or clear the display-ready action status line.
    pub fn set_status(&mut self, status: Option<String>) {
        self.status_line = status;
    }

    /// Current action status line, when one is set.
    pub fn status(&self) -> Option<&str> {
        self.status_line.as_deref()
    }

    pub fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        if row_count == 0 {
            self.selected = 0;
            self.hovered = None;
            self.scroll_top = 0;
            return;
        }
        self.selected = self.selected.min(row_count - 1);
        if let Some(hovered) = self.hovered {
            self.hovered = (hovered < row_count).then_some(hovered);
        }
        self.adjust_scroll();
    }

    pub fn adjust_scroll(&mut self) {
        if self.row_count == 0 {
            self.scroll_top = 0;
            return;
        }
        let visible = self.visible_rows();
        if self.selected < self.scroll_top {
            self.scroll_top = self.selected;
        }
        if self.selected >= self.scroll_top + visible {
            self.scroll_top = self.selected + 1 - visible;
        }
        let max_scroll = self.row_count.saturating_sub(visible);
        self.scroll_top = self.scroll_top.min(max_scroll);
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.row_count == 0 {
            return;
        }
        let len = self.row_count as isize;
        let current = self.selected as isize;
        self.selected = (((current + delta) % len + len) % len) as usize;
        self.adjust_scroll();
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.row_count {
            self.selected = index;
            self.adjust_scroll();
        }
    }

    fn row_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        let visible = inventory_visible_rows(scale);
        for index in 0..visible {
            if inventory_row_rect_for(scale, index).contains(x, y) {
                let index = self.scroll_top + index;
                return (index < self.row_count).then_some(index);
            }
        }
        None
    }

    fn button_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..INVENTORY_ACTION_BUTTON_COUNT)
            .find(|&index| inventory_action_button_rect_for(scale, index).contains(x, y))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, self.text_scale());
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.row_at_point_scaled(x, y, scale);
        self.hovered_button = self.button_at_point_scaled(x, y, scale);
    }

    pub fn pointer_click(&mut self, x: f32, y: f32) {
        self.pointer_click_scaled(x, y, self.text_scale());
    }

    pub fn pointer_click_scaled(&mut self, x: f32, y: f32, scale: f32) {
        if let Some(index) = self.row_at_point_scaled(x, y, scale) {
            self.selected = index;
            self.hovered = Some(index);
            self.adjust_scroll();
        }
        self.hovered_button = self.button_at_point_scaled(x, y, scale);
    }

    pub fn cycle_filter(&mut self) -> Option<ItemCategory> {
        self.filter_category = next_inventory_filter_category(self.filter_category);
        self.filter_category
    }
}

fn player_inventory_snapshot<'a>(
    snapshot: &'a crate::session::GameSnapshot,
) -> Option<&'a crate::session::CharacterInventorySnapshot> {
    snapshot
        .inventory
        .characters
        .iter()
        .find(|character| character.name.eq_ignore_ascii_case("P"))
        .or_else(|| snapshot.inventory.characters.first())
}

fn inventory_view_options(
    options: &InventoryViewOptions,
    state: &InventoryState,
) -> InventoryViewOptions {
    let mut view_options = options.clone();
    view_options.filter.category = state.filter_category;
    if state.filter_category.is_some() {
        view_options.filter.enabled = true;
    }
    view_options
}

/// Number of entries currently visible in the view-only inventory list.
pub fn inventory_entry_count(
    session: &GameSession,
    state: &InventoryState,
    options: &InventoryViewOptions,
) -> usize {
    let snapshot = session.game_snapshot();
    let Some(character) = player_inventory_snapshot(&snapshot) else {
        return 0;
    };
    let view_options = inventory_view_options(options, state);
    build_inventory_view(&character.backpack, session.item_db(), &view_options)
        .entries
        .len()
}

/// Build the inventory screen view from a read-only session snapshot. The
/// detail panel lists verified fields for the selected item (or the hovered
/// item when `[qol] item_tooltips = true`).
pub fn inventory_view_from_session(
    session: &GameSession,
    state: &InventoryState,
    options: &InventoryViewOptions,
    show_tooltips: bool,
) -> InventoryScreenView {
    let snapshot = session.game_snapshot();
    let Some(character) = player_inventory_snapshot(&snapshot) else {
        return InventoryScreenView {
            title: "Inventory".to_owned(),
            subtitle: "no character inventory".to_owned(),
            rows: Vec::new(),
            detail_lines: vec!["(no item selected)".to_owned()],
            description: String::new(),
            equipped_lines: vec!["(nothing equipped)".to_owned()],
            action_buttons: Vec::new(),
            footer: "I/Esc: close".to_owned(),
            status_line: None,
        };
    };
    let view_options = inventory_view_options(options, state);
    let view = build_inventory_view(&character.backpack, session.item_db(), &view_options);
    let selected = state.selected.min(view.entries.len().saturating_sub(1));
    let visible_rows = state.visible_rows();
    let scroll_top = state.scroll_top.min(
        view.entries
            .len()
            .saturating_sub(visible_rows.min(INVENTORY_VIEW_ROWS)),
    );
    let rows = view
        .entries
        .iter()
        .enumerate()
        .skip(scroll_top)
        .take(visible_rows)
        .map(|(index, entry)| {
            let value_suffix = entry
                .value
                .map(|value| format!(" ({value})"))
                .unwrap_or_default();
            let equipped = character_has_equipped(character, entry.item.pool_index);
            InventoryRowView {
                label: inventory_row_label(entry),
                prefix: format!(
                    "#{:02}{}",
                    entry.slot_index + 1,
                    if equipped { "*" } else { "" }
                ),
                display_name: entry.display_name.clone(),
                suffix: format!("x{}{}", entry.item.stack_count, value_suffix),
                selected: index == selected && !view.entries.is_empty(),
                hovered: state.hovered == Some(index),
            }
        })
        .collect();
    let detail_index = if show_tooltips {
        state
            .hovered
            .filter(|&index| index < view.entries.len())
            .unwrap_or(selected)
    } else {
        selected
    };
    let detail_lines = match view.entries.get(detail_index) {
        Some(entry) => item_tooltip_for_character(
            &entry.item,
            character,
            &snapshot.inventory.item_pool,
            session.item_db(),
        )
        .lines(),
        None => vec!["(no item selected)".to_owned()],
    };
    let description = view
        .entries
        .get(detail_index)
        .and_then(|entry| session.item_db().get(entry.item.def_ref))
        .map(|def| def.identified_desc_key.trim().to_owned())
        .unwrap_or_default();
    let equipped_lines =
        equipped_item_lines(character, &snapshot.inventory.item_pool, session.item_db());
    let filter_label = if view_options.filter.enabled || view_options.filter.category.is_some() {
        inventory_filter_label(view_options.filter.category)
    } else {
        "off"
    };
    let defense = session
        .equipment_bonuses(&character.name)
        .map(|bonuses| bonuses.effective_defense)
        .unwrap_or(0);
    let subtitle = format!(
        "gold: {}  defense: {}  shown: {}/{}  sort: {}  filter: {}",
        character.gold,
        defense,
        view.entries.len(),
        character.backpack.capacity,
        options.sort.as_str(),
        filter_label
    );
    let action_buttons = INVENTORY_ACTION_LABELS
        .iter()
        .enumerate()
        .map(|(index, label)| InventoryActionButtonView {
            label: (*label).to_owned(),
            hovered: state.hovered_button == Some(index),
        })
        .collect();
    let footer = "Enter: use  E: equip  U: unequip  G: drop  X: examine  F: filter  Up/Down  Esc";
    InventoryScreenView {
        title: format!("Inventory - {}", character.name),
        subtitle,
        rows,
        detail_lines,
        description,
        equipped_lines,
        action_buttons,
        footer: footer.to_owned(),
        status_line: state.status_line.clone(),
    }
}

// -------------------------------------------------------------------------
// Inventory actions (use / equip)
// -------------------------------------------------------------------------

/// Logical inventory action requested by input. The window performs it with
/// session access; [`ScreenStack::handle_input`] only owns screen-local state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryScreenAction {
    /// Use the selected backpack item (`GameSession::use_item`).
    UseSelected,
    /// Equip the selected backpack item (`GameSession::equip_item`).
    EquipSelected,
    /// Unequip the selected item (`GameSession::unequip_item`).
    UnequipSelected,
    /// Drop the selected item (`GameSession::drop_item`).
    DropSelected,
    /// Examine the selected item (`GameSession::examine_item`).
    ExamineSelected,
    /// Advance the view-only filter category.
    CycleFilter,
}

impl InventoryScreenAction {
    /// Map a physical/logical screen input to an inventory action.
    pub fn for_screen_input(input: ScreenInput) -> Option<Self> {
        match input {
            ScreenInput::Use | ScreenInput::Confirm => Some(Self::UseSelected),
            ScreenInput::Equip => Some(Self::EquipSelected),
            ScreenInput::Unequip => Some(Self::UnequipSelected),
            ScreenInput::Drop => Some(Self::DropSelected),
            ScreenInput::Examine => Some(Self::ExamineSelected),
            ScreenInput::Filter => Some(Self::CycleFilter),
            _ => None,
        }
    }

    /// Action bound to one clickable inventory button.
    pub fn for_button(index: usize) -> Option<Self> {
        match index {
            0 => Some(Self::UseSelected),
            1 => Some(Self::EquipSelected),
            2 => Some(Self::UnequipSelected),
            3 => Some(Self::DropSelected),
            4 => Some(Self::ExamineSelected),
            5 => Some(Self::CycleFilter),
            _ => None,
        }
    }
}

/// Typed result of an inventory action with a display-ready status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InventoryActionOutcome {
    Used { item: String, status: String },
    Equipped { item: String, status: String },
    Unequipped { item: String, status: String },
    Dropped { item: String, status: String },
    Examined { item: String, status: String },
    Rejected { status: String },
}

impl InventoryActionOutcome {
    /// Display-ready status line for the inventory footer.
    pub fn status(&self) -> &str {
        match self {
            Self::Used { status, .. }
            | Self::Equipped { status, .. }
            | Self::Unequipped { status, .. }
            | Self::Dropped { status, .. }
            | Self::Examined { status, .. }
            | Self::Rejected { status } => status,
        }
    }

    /// True when the session inventory changed.
    pub fn changed(&self) -> bool {
        matches!(
            self,
            Self::Used { .. }
                | Self::Equipped { .. }
                | Self::Unequipped { .. }
                | Self::Dropped { .. }
                | Self::Examined { .. }
        )
    }

    /// Object ID of the acted-on item, when one was resolved.
    pub fn item(&self) -> Option<&str> {
        match self {
            Self::Used { item, .. }
            | Self::Equipped { item, .. }
            | Self::Unequipped { item, .. }
            | Self::Dropped { item, .. }
            | Self::Examined { item, .. } => Some(item),
            Self::Rejected { .. } => None,
        }
    }
}

/// Character name used by the inventory screen: `P` when present, otherwise
/// the first character in the snapshot (matching the view lookup).
pub fn inventory_player_name(session: &GameSession) -> Option<String> {
    let snapshot = session.game_snapshot();
    player_inventory_snapshot(&snapshot).map(|character| character.name.clone())
}

/// Selected filtered row mapped back to the authoritative backpack entry.
///
/// The returned [`InventoryViewEntry`] keeps the real unfiltered `slot_index`
/// and the item snapshot, so callers can resolve the object ID and pool ID even
/// when sorting or filtering changed the visible row order.
pub fn selected_inventory_entry(
    session: &GameSession,
    state: &InventoryState,
    options: &InventoryViewOptions,
) -> Option<InventoryViewEntry> {
    let snapshot = session.game_snapshot();
    let character = player_inventory_snapshot(&snapshot)?;
    let view_options = inventory_view_options(options, state);
    let view = build_inventory_view(&character.backpack, session.item_db(), &view_options);
    view.entries.get(state.selected).cloned()
}

/// Authoritative pool ID of the selected filtered row, when it resolves.
pub fn selected_inventory_item_id(
    session: &GameSession,
    state: &InventoryState,
    options: &InventoryViewOptions,
) -> Option<ItemId> {
    let entry = selected_inventory_entry(session, state, options)?;
    let name = inventory_player_name(session)?;
    let character = session.character_inventory(&name)?;
    character
        .backpack
        .slots()
        .get(entry.slot_index)
        .copied()
        .flatten()
}

/// Recompute the filtered row count and clamp selection, scroll, and hover.
/// Returns the new row count. Safe for empty backpacks and stale indices.
pub fn refresh_inventory_state(
    session: &GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> usize {
    let row_count = inventory_entry_count(session, state, options);
    state.set_row_count(row_count);
    row_count
}

fn inventory_reject(state: &mut InventoryState, status: String) -> InventoryActionOutcome {
    state.set_status(Some(status.clone()));
    InventoryActionOutcome::Rejected { status }
}

fn inventory_selection_status(
    session: &GameSession,
    state: &InventoryState,
    options: &InventoryViewOptions,
) -> String {
    if inventory_entry_count(session, state, options) == 0 {
        "Backpack is empty".to_owned()
    } else {
        "No item selected".to_owned()
    }
}

fn character_hp(session: &GameSession, name: &str) -> Option<i16> {
    session
        .entities()
        .find_character_by_name(name)
        .map(|character| character.hp)
}

fn character_mana(session: &GameSession, name: &str) -> Option<i16> {
    session
        .entities()
        .find_character_by_name(name)
        .map(|character| character.secondary[0])
}

fn use_status(
    object_id: &str,
    outcome: &crate::inventory::ItemUseOutcome,
    hp_before: Option<i16>,
    hp_after: Option<i16>,
    mana_before: Option<i16>,
    mana_after: Option<i16>,
) -> String {
    if !outcome.applied {
        return format!("Cannot use {object_id}: no effect");
    }
    if let (Some(before), Some(after)) = (hp_before, hp_after) {
        if before != after {
            return format!("Used {object_id}: HP {before} -> {after}");
        }
    }
    if let (Some(before), Some(after)) = (mana_before, mana_after) {
        if before != after {
            return format!("Used {object_id}: mana {before} -> {after}");
        }
    }
    if outcome.charge_consumed {
        return format!("Used {object_id}: wand charge spent");
    }
    if outcome.consumed_units > 0 {
        return format!("Used {object_id}: consumed {}", outcome.consumed_units);
    }
    format!("Used {object_id}")
}

/// Use the selected backpack item through `GameSession::use_item`.
///
/// Handles an empty backpack, an empty selection, missing characters, and
/// item-use errors without panicking. On success the state row count is
/// refreshed so selection/scroll stay inside the shrunken list.
pub fn use_selected_inventory_item(
    session: &mut GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> InventoryActionOutcome {
    let Some(entry) = selected_inventory_entry(session, state, options) else {
        let status = inventory_selection_status(session, state, options);
        return inventory_reject(state, status);
    };
    let object_id = entry.item.object_id.clone();
    let Some(name) = inventory_player_name(session) else {
        return inventory_reject(state, "No character inventory".to_owned());
    };
    let hp_before = character_hp(session, &name);
    let mana_before = character_mana(session, &name);
    match session.use_item(&name, &object_id) {
        Err(error) => inventory_reject(state, format!("Cannot use {object_id}: {error}")),
        Ok(None) => inventory_reject(state, format!("Cannot use {object_id}: no item-use action")),
        Ok(Some(outcome)) => {
            refresh_inventory_state(session, state, options);
            let status = use_status(
                &object_id,
                &outcome,
                hp_before,
                character_hp(session, &name),
                mana_before,
                character_mana(session, &name),
            );
            state.set_status(Some(status.clone()));
            if outcome.applied {
                InventoryActionOutcome::Used {
                    item: object_id,
                    status,
                }
            } else {
                InventoryActionOutcome::Rejected { status }
            }
        }
    }
}

/// Equip the selected backpack item through `GameSession::equip_item`.
///
/// Items that are not equipment, an empty backpack, and missing characters all
/// return a clear rejected status. The equipment slot is written by the
/// session; the backpack entry is unchanged, matching the existing model where
/// equipment slots reference pool items.
pub fn equip_selected_inventory_item(
    session: &mut GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> InventoryActionOutcome {
    let Some(entry) = selected_inventory_entry(session, state, options) else {
        let status = inventory_selection_status(session, state, options);
        return inventory_reject(state, status);
    };
    let object_id = entry.item.object_id.clone();
    let Some(item_id) = selected_inventory_item_id(session, state, options) else {
        return inventory_reject(
            state,
            format!("Cannot equip {object_id}: item is not in the backpack"),
        );
    };
    let Some(name) = inventory_player_name(session) else {
        return inventory_reject(state, "No character inventory".to_owned());
    };
    match session.equip_item(&name, item_id) {
        Ok(outcome) => {
            refresh_inventory_state(session, state, options);
            let displaced = outcome.displaced.and_then(|id| {
                let instance = session.items().get_active(id).ok()?;
                let def = session.item_db().get(instance.def_ref)?;
                Some(def.id.clone())
            });
            let status = match (outcome.slot == EQUIP_SLOT_HELD, displaced) {
                (true, Some(displaced)) => {
                    format!("Equipped {object_id} in hand (replaced {displaced})")
                }
                (true, None) => format!("Equipped {object_id} in hand"),
                (false, Some(displaced)) => {
                    format!("Equipped {object_id} (replaced {displaced})")
                }
                (false, None) => format!("Equipped {object_id}"),
            };
            state.set_status(Some(status.clone()));
            InventoryActionOutcome::Equipped {
                item: object_id,
                status,
            }
        }
        Err(crate::session::SessionError::Inventory(InventoryError::NotEquippable { .. })) => {
            inventory_reject(state, format!("Cannot equip {object_id}: not equipment"))
        }
        Err(error) => inventory_reject(state, format!("Cannot equip {object_id}: {error}")),
    }
}

/// Unequip the selected backpack item through `GameSession::unequip_item`.
pub fn unequip_selected_inventory_item(
    session: &mut GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> InventoryActionOutcome {
    let Some(entry) = selected_inventory_entry(session, state, options) else {
        let status = inventory_selection_status(session, state, options);
        return inventory_reject(state, status);
    };
    let object_id = entry.item.object_id.clone();
    let Some(item_id) = selected_inventory_item_id(session, state, options) else {
        return inventory_reject(
            state,
            format!("Cannot unequip {object_id}: item is not in the backpack"),
        );
    };
    let Some(name) = inventory_player_name(session) else {
        return inventory_reject(state, "No character inventory".to_owned());
    };
    match session.unequip_item(&name, item_id) {
        Ok(outcome) if outcome.changed() => {
            refresh_inventory_state(session, state, options);
            let status = format!("Unequipped {object_id}");
            state.set_status(Some(status.clone()));
            InventoryActionOutcome::Unequipped {
                item: object_id,
                status,
            }
        }
        Ok(_) => inventory_reject(state, format!("Cannot unequip {object_id}: not equipped")),
        Err(error) => inventory_reject(state, format!("Cannot unequip {object_id}: {error}")),
    }
}

/// Drop the selected item to the current map through `GameSession::drop_item`.
pub fn drop_selected_inventory_item(
    session: &mut GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> InventoryActionOutcome {
    let Some(entry) = selected_inventory_entry(session, state, options) else {
        let status = inventory_selection_status(session, state, options);
        return inventory_reject(state, status);
    };
    let object_id = entry.item.object_id.clone();
    let Some(item_id) = selected_inventory_item_id(session, state, options) else {
        return inventory_reject(
            state,
            format!("Cannot drop {object_id}: item is not in the backpack"),
        );
    };
    let Some(name) = inventory_player_name(session) else {
        return inventory_reject(state, "No character inventory".to_owned());
    };
    match session.drop_item(&name, item_id) {
        Ok(_) => {
            refresh_inventory_state(session, state, options);
            let status = format!("Dropped {object_id}");
            state.set_status(Some(status.clone()));
            InventoryActionOutcome::Dropped {
                item: object_id,
                status,
            }
        }
        Err(error) => inventory_reject(state, format!("Cannot drop {object_id}: {error}")),
    }
}

/// Examine the selected item through `GameSession::examine_item`.
pub fn examine_selected_inventory_item(
    session: &mut GameSession,
    state: &mut InventoryState,
    options: &InventoryViewOptions,
) -> InventoryActionOutcome {
    let Some(entry) = selected_inventory_entry(session, state, options) else {
        let status = inventory_selection_status(session, state, options);
        return inventory_reject(state, status);
    };
    let object_id = entry.item.object_id.clone();
    let Some(item_id) = selected_inventory_item_id(session, state, options) else {
        return inventory_reject(
            state,
            format!("Cannot examine {object_id}: item is not in the backpack"),
        );
    };
    let Some(name) = inventory_player_name(session) else {
        return inventory_reject(state, "No character inventory".to_owned());
    };
    match session.examine_item(&name, item_id) {
        Ok(description) => {
            refresh_inventory_state(session, state, options);
            let status = if description.trim().is_empty() {
                format!("Examined {object_id}")
            } else {
                format!("Examined {object_id}: {description}")
            };
            state.set_status(Some(status.clone()));
            InventoryActionOutcome::Examined {
                item: object_id,
                status,
            }
        }
        Err(error) => inventory_reject(state, format!("Cannot examine {object_id}: {error}")),
    }
}

// -------------------------------------------------------------------------
// Character panel state and view
// -------------------------------------------------------------------------

/// Build the character panel model from the live player entity.
pub fn character_panel_state_from_session(session: &GameSession) -> CharacterPanelState {
    let Some(player) = session.entities().find_character_by_name("P") else {
        return CharacterPanelState::new("P");
    };
    let name = player.script_id.clone();
    let level = player.level().clamp(1, MAX_CHARACTER_LEVEL);
    let next_level_experience = (level < MAX_CHARACTER_LEVEL).then(|| ep_level_threshold(level));
    let gold = session
        .character_inventory(&name)
        .map(|inventory| inventory.gold)
        .unwrap_or(player.gold);
    let defense = session
        .equipment_bonuses(&name)
        .map(|bonuses| bonuses.effective_defense)
        .unwrap_or(0);
    let points = session.skill_points();
    let mut panel = CharacterPanelState::new(name)
        .with_points(points)
        .with_stats(player.panel_stats())
        .with_vitals(
            i32::from(player.hp),
            i32::from(player.max_hp),
            i32::from(player.secondary[0]),
            i32::from(player.secondary[1]),
        );
    panel.defense = defense;
    panel.gold = gold;
    panel.level = level;
    panel.experience = player.ep;
    panel.next_level_experience = next_level_experience;
    panel.seculorum = None;
    panel.set_status((points > 0).then(|| format!("{points} advancement point(s) available")));
    panel
}

/// Build the renderer-independent character panel view from live state.
pub fn character_screen_view_from_state(state: &CharacterPanelState) -> CharacterScreenView {
    let selected = state.selected_index();
    let stat_rows = CharacterStat::ALL
        .iter()
        .take(CHARACTER_STAT_ROW_COUNT)
        .map(|stat| CharacterStatRowView {
            label: stat.label().to_owned(),
            value: state.stats[stat.index()],
            pending_spent: state.pending_spent(*stat),
            selected: stat.index() == selected,
            hovered: state.hovered_stat == Some(stat.index()),
            can_increment: state.can_increment(*stat),
            can_decrement: state.can_decrement(*stat),
            effect: stat.effect().to_owned(),
        })
        .collect();
    let level = state.level.min(MAX_CHARACTER_LEVEL);
    let experience_text = match state.next_level_experience {
        Some(next) if level < MAX_CHARACTER_LEVEL => format!("{} / {next}", state.experience),
        _ => format!("{} (max level)", state.experience),
    };
    let seculorum_text = state.seculorum.map(|values| {
        const ELEMENTS: [&str; 5] = ["Fire", "Earth", "Air", "Water", "Spirit"];
        ELEMENTS
            .iter()
            .zip(values.iter())
            .map(|(label, value)| format!("{label} {value}"))
            .collect::<Vec<_>>()
            .join("  ")
    });
    CharacterScreenView {
        title: "Character".to_owned(),
        subtitle: format!("{} - advancement and statistics", state.name),
        stat_rows,
        level_text: format!("{level}/{MAX_CHARACTER_LEVEL}"),
        experience_text,
        points_text: state.advancement_points.to_string(),
        hp_text: format!("{}/{}", state.hit_points, state.max_hit_points),
        mana_text: format!("{}/{}", state.mana_points, state.max_mana_points),
        defense: state.defense,
        gold: state.gold,
        seculorum_text,
        status_line: state.status_line.clone(),
        footer:
            "Left/Right or -/+: refund/spend  Up/Down: stat  Esc/Space: leave (locks spent points)"
                .to_owned(),
    }
}

// -------------------------------------------------------------------------
// Game-over prompt state and view
// -------------------------------------------------------------------------

/// Reason the visible game-over prompt opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameOverReason {
    PlayerDied,
    ScriptGameOver,
}

impl GameOverReason {
    pub fn from_request(request: GameOverRequest) -> Self {
        match request {
            GameOverRequest::PlayerDied => Self::PlayerDied,
            GameOverRequest::ScriptGameOver => Self::ScriptGameOver,
        }
    }

    pub const fn title(self) -> &'static str {
        "GAME OVER"
    }

    pub const fn body(self) -> &'static str {
        match self {
            Self::PlayerDied => "You have been defeated. Retry, load a saved game, or quit.",
            Self::ScriptGameOver => "The game has ended. Continue, load a saved game, or quit.",
        }
    }
}

/// Labels for the game-over prompt choices in display order.
pub const GAME_OVER_ITEMS: [&str; GAME_OVER_ITEM_COUNT] = ["Retry", "Load Game", "Quit"];

/// Visible game-over prompt state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameOverState {
    pub reason: GameOverReason,
    pub selected: usize,
    pub hovered: Option<usize>,
}

impl GameOverState {
    pub fn new(reason: GameOverReason) -> Self {
        Self {
            reason,
            selected: 0,
            hovered: None,
        }
    }

    pub fn from_request(request: GameOverRequest) -> Self {
        Self::new(GameOverReason::from_request(request))
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = GAME_OVER_ITEMS.len() as isize;
        let current = self.selected as isize;
        self.selected = (((current + delta) % len + len) % len) as usize;
    }

    pub fn select_index(&mut self, index: usize) {
        if index < GAME_OVER_ITEMS.len() {
            self.selected = index;
        }
    }

    pub fn item_at_point(&self, x: f32, y: f32) -> Option<usize> {
        self.item_at_point_scaled(x, y, 1.0)
    }

    pub fn item_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..GAME_OVER_ITEMS.len())
            .find(|&index| game_over_item_rect_for(scale, index).contains(x, y))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, 1.0);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.item_at_point_scaled(x, y, scale);
    }
}

pub fn game_over_view(state: &GameOverState) -> GameOverView {
    GameOverView {
        title: state.reason.title().to_owned(),
        body: state.reason.body().to_owned(),
        items: GAME_OVER_ITEMS
            .iter()
            .enumerate()
            .map(|(index, label)| GameOverItemView {
                label: (*label).to_owned(),
                selected: index == state.selected,
                hovered: state.hovered == Some(index),
            })
            .collect(),
        footer: "Up/Down: select  Enter: confirm".to_owned(),
    }
}

// -------------------------------------------------------------------------
// Journal state and view
// -------------------------------------------------------------------------

/// Journal/quest log screen state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalState {
    pub selected: usize,
    pub hovered: Option<usize>,
    pub scroll_top: usize,
    pub entry_count: usize,
    /// First visible wrapped body line (left/right keys scroll one line).
    pub body_scroll: usize,
    /// Maximum valid body scroll line index for the selected entry.
    pub body_max_scroll: usize,
    /// Active geometry for pointer hit-testing.
    pub layout: JournalLayout,
    /// UI text scale in permille (`1000` is the original 1.0 scale).
    pub text_scale_permille: u16,
}

impl JournalState {
    pub fn new(entry_count: usize) -> Self {
        Self {
            selected: 0,
            hovered: None,
            scroll_top: 0,
            entry_count,
            body_scroll: 0,
            body_max_scroll: 0,
            layout: JournalLayout::Fallback,
            text_scale_permille: 1000,
        }
    }

    /// Set the UI text scale used for visible row counts and hit-testing.
    pub fn set_text_scale(&mut self, scale: f32) {
        let normalized = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        self.text_scale_permille = (normalized * 1000.0).round() as u16;
    }

    pub fn text_scale(&self) -> f32 {
        f32::from(self.text_scale_permille.max(1000)) / 1000.0
    }

    /// Visible entry count for the active layout and configured text scale.
    pub fn visible_entries(&self) -> usize {
        journal_visible_entries(self.text_scale(), self.layout)
    }

    pub fn with_layout(entry_count: usize, layout: JournalLayout) -> Self {
        Self {
            layout,
            ..Self::new(entry_count)
        }
    }

    pub fn set_layout(&mut self, layout: JournalLayout) {
        self.layout = layout;
    }

    pub fn adjust_scroll(&mut self) {
        if self.entry_count == 0 {
            self.selected = 0;
            self.scroll_top = 0;
            return;
        }
        self.selected = self.selected.min(self.entry_count - 1);
        if self.selected < self.scroll_top {
            self.scroll_top = self.selected;
        }
        let visible = self.visible_entries();
        if self.selected >= self.scroll_top + visible {
            self.scroll_top = self.selected + 1 - visible;
        }
        let max_scroll = self.entry_count.saturating_sub(visible);
        self.scroll_top = self.scroll_top.min(max_scroll);
    }

    /// Clamp selection, visible window, hover, and body scroll to a live quest
    /// log length. Selection changes (including shrinking the log past the
    /// selected row) reset the detail scroll to the top.
    pub fn sync_entry_count(&mut self, entry_count: usize) {
        let previous_selected = self.selected;
        self.entry_count = entry_count;
        if entry_count == 0 {
            self.selected = 0;
            self.hovered = None;
            self.scroll_top = 0;
            self.body_scroll = 0;
            return;
        }
        self.hovered = self.hovered.filter(|&index| index < self.entry_count);
        self.selected = self.selected.min(entry_count - 1);
        if self.selected != previous_selected {
            self.body_scroll = 0;
        }
        self.adjust_scroll();
        self.body_scroll = self.body_scroll.min(self.body_max_scroll);
    }

    /// Update the measured body scroll limit and clamp the current offset.
    pub fn set_body_max_scroll(&mut self, max_scroll: usize) {
        self.body_max_scroll = max_scroll;
        self.body_scroll = self.body_scroll.min(max_scroll);
    }

    /// Set the first visible body line, clamped to the measured limit.
    pub fn set_body_scroll(&mut self, scroll: usize) {
        self.body_scroll = scroll.min(self.body_max_scroll);
    }

    /// Scroll the selected entry body by `delta` lines, clamped to
    /// `0..=body_max_scroll`.
    pub fn scroll_body(&mut self, delta: isize) {
        let current = self.body_scroll.min(self.body_max_scroll) as i64;
        let next = current.saturating_add(delta as i64);
        self.body_scroll = next.clamp(0, self.body_max_scroll as i64) as usize;
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.entry_count == 0 {
            return;
        }
        let len = self.entry_count as isize;
        let current = self.selected as isize;
        let next = (((current + delta) % len + len) % len) as usize;
        if next != self.selected {
            self.selected = next;
            self.body_scroll = 0;
        }
        self.adjust_scroll();
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.entry_count {
            if index != self.selected {
                self.body_scroll = 0;
            }
            self.selected = index;
            self.adjust_scroll();
        }
    }

    fn entry_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        let visible_count = journal_visible_entries(scale, self.layout);
        for visible in 0..visible_count {
            let rect = match self.layout {
                JournalLayout::Fallback => journal_entry_rect_for(scale, visible),
                JournalLayout::Vanilla => journal_vanilla_entry_rect_for(scale, visible),
            };
            if rect.contains(x, y) {
                let index = self.scroll_top + visible;
                return (index < self.entry_count).then_some(index);
            }
        }
        None
    }

    fn back_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> bool {
        match self.layout {
            JournalLayout::Fallback => overlay_close_rect(scale).contains(x, y),
            JournalLayout::Vanilla => journal_vanilla_back_rect(scale).contains(x, y),
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, self.text_scale());
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.entry_at_point_scaled(x, y, scale);
    }

    pub fn pointer_click(&mut self, x: f32, y: f32) {
        self.pointer_click_scaled(x, y, self.text_scale());
    }

    pub fn pointer_click_scaled(&mut self, x: f32, y: f32, scale: f32) {
        if let Some(index) = self.entry_at_point_scaled(x, y, scale) {
            self.selected = index;
            self.hovered = Some(index);
            self.body_scroll = 0;
            self.adjust_scroll();
        }
    }

    pub fn pointer_back(&self, x: f32, y: f32) -> bool {
        self.pointer_back_scaled(x, y, self.text_scale())
    }

    pub fn pointer_back_scaled(&self, x: f32, y: f32, scale: f32) -> bool {
        self.back_at_point_scaled(x, y, scale)
    }
}

/// Recompute the live quest entry count and clamp journal screen state.
pub fn sync_journal_state(session: &GameSession, state: &mut JournalState) {
    state.sync_entry_count(session.quest_log().len());
}

/// Build the journal view from the session's typed quest log.
pub fn journal_view_from_session(session: &GameSession, state: &JournalState) -> JournalScreenView {
    let quest_log = session.quest_log();
    let entries = quest_log.entries();
    let entry_count = entries.len();
    let selected = if entry_count == 0 {
        0
    } else {
        state.selected.min(entry_count - 1)
    };
    let visible_entries = state.visible_entries();
    let scroll_top = state
        .scroll_top
        .min(entry_count.saturating_sub(visible_entries));
    let rows = entries
        .iter()
        .enumerate()
        .skip(scroll_top)
        .take(visible_entries)
        .map(|(index, entry)| JournalEntryRowView {
            title: if entry.title.trim().is_empty() {
                entry.id.clone()
            } else {
                entry.title.clone()
            },
            completed: entry.is_completed(),
            selected: index == selected && !entries.is_empty(),
            hovered: state.hovered == Some(index),
        })
        .collect();
    let (body_title, body, body_completed) = match entries.get(selected) {
        Some(entry) => (
            if entry.title.trim().is_empty() {
                entry.id.clone()
            } else {
                entry.title.clone()
            },
            entry.body.clone(),
            entry.is_completed(),
        ),
        None => (String::new(), String::new(), false),
    };
    let area = session
        .map()
        .map(|world| world.entry().level.clone())
        .unwrap_or_else(|| "-".to_owned());
    JournalScreenView {
        title: "Journal".to_owned(),
        subtitle: format!(
            "area: {area}  entries: {entry_count}  active: {}  completed: {}",
            quest_log.active_count(),
            quest_log.completed_count()
        ),
        entries: rows,
        body_title,
        body,
        body_completed,
        body_scroll: state.body_scroll,
        footer: "Up/Down: select  Left/Right: scroll  J/Esc: close".to_owned(),
    }
}

// -------------------------------------------------------------------------
// Shop screen state, view, and actions
// -------------------------------------------------------------------------

/// Shop panel mode configured by the script `ShopPanel` request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopMode {
    BuySell,
    Repair,
    Identify,
    GiveTake,
}

impl ShopMode {
    /// Parse the panel mode argument case-insensitively; unknown modes fall
    /// back to [`ShopMode::BuySell`].
    pub fn from_panel_mode(mode: &str) -> Self {
        let mode = mode.trim();
        if mode.eq_ignore_ascii_case("REPAIR") {
            Self::Repair
        } else if mode.eq_ignore_ascii_case("IDENTIFY") {
            Self::Identify
        } else if mode.eq_ignore_ascii_case("GIVETAKE") {
            Self::GiveTake
        } else {
            Self::BuySell
        }
    }

    /// Pages available in this mode, in toggle order.
    pub fn pages(self) -> &'static [ShopPage] {
        match self {
            Self::BuySell => &[ShopPage::Buy, ShopPage::Sell],
            Self::Repair => &[ShopPage::Repair],
            Self::Identify => &[ShopPage::Identify],
            Self::GiveTake => &[ShopPage::Take, ShopPage::Give],
        }
    }

    /// Initial page when the shop opens.
    pub fn initial_page(self) -> ShopPage {
        self.pages()[0]
    }

    /// True when the page belongs to this mode.
    pub fn allows_page(self, page: ShopPage) -> bool {
        self.pages().contains(&page)
    }
}

/// One page of the shop screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopPage {
    Buy,
    Sell,
    Repair,
    Identify,
    Give,
    Take,
}

impl ShopPage {
    pub fn title(self) -> &'static str {
        match self {
            Self::Buy => "Buy",
            Self::Sell => "Sell",
            Self::Repair => "Repair",
            Self::Identify => "Identify",
            Self::Give => "Give",
            Self::Take => "Take",
        }
    }
}

/// Semantic action requested by input on the shop screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopScreenAction {
    /// Activate the currently selected row.
    ActivateSelectedRow,
    /// Activate an absolute row index.
    ActivateRow(usize),
    /// Activate an action button index.
    ActivateButton(usize),
}

/// Meaning of one clickable shop action button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShopButtonAction {
    /// Switch to another page in the current mode.
    Page(ShopPage),
    /// Run the selected-row action (Repair/Identify mode main button).
    SelectedRow,
    /// Close the shop screen.
    Exit,
}

/// Shared metadata for one shop action button. The view uses `label_key` and
/// `action` for highlighting; input and action execution use the same table so
/// buttons never drift apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShopActionButtonSpec {
    pub label_key: &'static str,
    pub action: ShopButtonAction,
}

const BUYSELL_SHOP_BUTTONS: [ShopActionButtonSpec; 3] = [
    ShopActionButtonSpec {
        label_key: "e_pan161",
        action: ShopButtonAction::Page(ShopPage::Buy),
    },
    ShopActionButtonSpec {
        label_key: "e_pan162",
        action: ShopButtonAction::Page(ShopPage::Sell),
    },
    ShopActionButtonSpec {
        label_key: "e_pan164",
        action: ShopButtonAction::Exit,
    },
];

const REPAIR_SHOP_BUTTONS: [ShopActionButtonSpec; 2] = [
    ShopActionButtonSpec {
        label_key: "e_pan165",
        action: ShopButtonAction::SelectedRow,
    },
    ShopActionButtonSpec {
        label_key: "e_pan164",
        action: ShopButtonAction::Exit,
    },
];

const IDENTIFY_SHOP_BUTTONS: [ShopActionButtonSpec; 2] = [
    ShopActionButtonSpec {
        label_key: "e_pan163",
        action: ShopButtonAction::SelectedRow,
    },
    ShopActionButtonSpec {
        label_key: "e_pan164",
        action: ShopButtonAction::Exit,
    },
];

const GIVETAKE_SHOP_BUTTONS: [ShopActionButtonSpec; 3] = [
    ShopActionButtonSpec {
        label_key: "e_pan170",
        action: ShopButtonAction::Page(ShopPage::Take),
    },
    ShopActionButtonSpec {
        label_key: "e_pan169",
        action: ShopButtonAction::Page(ShopPage::Give),
    },
    ShopActionButtonSpec {
        label_key: "e_pan164",
        action: ShopButtonAction::Exit,
    },
];

/// Action-button metadata for a shop mode, in button order.
pub fn shop_action_button_specs(mode: ShopMode) -> &'static [ShopActionButtonSpec] {
    match mode {
        ShopMode::BuySell => &BUYSELL_SHOP_BUTTONS,
        ShopMode::Repair => &REPAIR_SHOP_BUTTONS,
        ShopMode::Identify => &IDENTIFY_SHOP_BUTTONS,
        ShopMode::GiveTake => &GIVETAKE_SHOP_BUTTONS,
    }
}

/// Shop screen state: panel metadata, active mode/page, grid selection,
/// scroll window, hover state, row count, and last action status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopState {
    pub shop_id: String,
    pub keeper: String,
    pub portrait: Option<String>,
    pub mode: ShopMode,
    pub page: ShopPage,
    pub selected: usize,
    pub hovered: Option<usize>,
    pub hovered_button: Option<usize>,
    pub scroll_top: usize,
    pub row_count: usize,
    pub status: Option<String>,
    pub request_count: u64,
}

impl ShopState {
    /// Build shop state from a script panel request and resolved portrait.
    pub fn new(panel: &ShopPanelState, portrait: Option<String>) -> Self {
        let mode = ShopMode::from_panel_mode(&panel.mode);
        Self {
            shop_id: panel.shop.clone(),
            keeper: panel.keeper.clone(),
            portrait,
            mode,
            page: mode.initial_page(),
            selected: 0,
            hovered: None,
            hovered_button: None,
            scroll_top: 0,
            row_count: 0,
            status: None,
            request_count: panel.request_count,
        }
    }

    /// Build shop state from a script panel request, resolving the keeper
    /// portrait from the dialogue profile registry.
    pub fn from_session(session: &GameSession, panel: &ShopPanelState) -> Self {
        let portrait = session
            .dialogue()
            .profiles()
            .portrait_for_character(&panel.keeper)
            .map(str::to_owned);
        Self::new(panel, portrait)
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status = status;
    }

    /// Number of rows visible at once in the grid.
    pub fn visible_rows() -> usize {
        SHOP_VISIBLE_ROWS
    }

    fn reset_for_page_change(&mut self) {
        self.selected = 0;
        self.hovered = None;
        self.hovered_button = None;
        self.scroll_top = 0;
        self.row_count = 0;
        self.status = None;
    }

    /// Switch to a page allowed by the current mode. Returns false when the
    /// mode does not allow that page.
    pub fn set_page(&mut self, page: ShopPage) -> bool {
        if !self.mode.allows_page(page) {
            return false;
        }
        if self.page != page {
            self.page = page;
            self.reset_for_page_change();
        }
        true
    }

    /// Advance to the next page in the current mode. Modes with one page stay
    /// put. Returns the page after cycling.
    pub fn cycle_page(&mut self) -> Option<ShopPage> {
        let pages = self.mode.pages();
        if pages.len() <= 1 {
            return None;
        }
        let index = pages
            .iter()
            .position(|&page| page == self.page)
            .unwrap_or(0);
        let next = pages[(index + 1) % pages.len()];
        if next != self.page {
            self.page = next;
            self.reset_for_page_change();
        }
        Some(self.page)
    }

    pub fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        if row_count == 0 {
            self.selected = 0;
            self.hovered = None;
            self.scroll_top = 0;
            return;
        }
        self.selected = self.selected.min(row_count - 1);
        self.hovered = self.hovered.filter(|&index| index < row_count);
        self.adjust_scroll();
    }

    pub fn adjust_scroll(&mut self) {
        if self.row_count == 0 {
            self.scroll_top = 0;
            return;
        }
        if self.selected < self.scroll_top {
            self.scroll_top = self.selected;
        }
        if self.selected >= self.scroll_top + SHOP_VISIBLE_ROWS {
            self.scroll_top = self.selected + 1 - SHOP_VISIBLE_ROWS;
        }
        let max_scroll = self.row_count.saturating_sub(SHOP_VISIBLE_ROWS);
        self.scroll_top = self.scroll_top.min(max_scroll);
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.row_count {
            self.selected = index;
            self.adjust_scroll();
        }
    }

    pub fn move_left(&mut self) {
        if self.row_count == 0 {
            return;
        }
        let columns = SHOP_GRID_COLUMNS.max(1);
        if self.selected % columns > 0 {
            self.selected -= 1;
            self.adjust_scroll();
        }
    }

    pub fn move_right(&mut self) {
        if self.row_count == 0 {
            return;
        }
        let columns = SHOP_GRID_COLUMNS.max(1);
        let column = self.selected % columns;
        if column + 1 < columns && self.selected + 1 < self.row_count {
            self.selected += 1;
            self.adjust_scroll();
        }
    }

    pub fn move_up(&mut self) {
        if self.row_count == 0 {
            return;
        }
        let columns = SHOP_GRID_COLUMNS.max(1);
        if self.selected >= columns {
            self.selected -= columns;
            self.adjust_scroll();
        }
    }

    pub fn move_down(&mut self) {
        if self.row_count == 0 {
            return;
        }
        let columns = SHOP_GRID_COLUMNS.max(1);
        let next = self.selected.saturating_add(columns);
        if next < self.row_count {
            self.selected = next;
        } else {
            let current_row = self.selected / columns;
            let total_rows = self.row_count.div_ceil(columns);
            if current_row + 1 < total_rows {
                self.selected = self.row_count - 1;
            }
        }
        self.adjust_scroll();
    }

    fn row_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        for visible in 0..SHOP_VISIBLE_ROWS {
            if shop_grid_cell_rect_for(scale, visible).contains(x, y) {
                let index = self.scroll_top + visible;
                return (index < self.row_count).then_some(index);
            }
        }
        None
    }

    fn button_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..shop_action_button_specs(self.mode).len())
            .find(|&index| shop_action_button_rect_for(scale, index).contains(x, y))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, 1.0);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.row_at_point_scaled(x, y, scale);
        self.hovered_button = self.button_at_point_scaled(x, y, scale);
    }

    /// Select a visible cell or hovered button and return the resulting shop
    /// action. Returns `None` when the point hits nothing.
    pub fn pointer_click(&mut self, x: f32, y: f32) -> Option<ShopScreenAction> {
        self.pointer_click_scaled(x, y, 1.0)
    }

    pub fn pointer_click_scaled(&mut self, x: f32, y: f32, scale: f32) -> Option<ShopScreenAction> {
        if let Some(index) = self.row_at_point_scaled(x, y, scale) {
            self.selected = index;
            self.hovered = Some(index);
            self.hovered_button = None;
            self.adjust_scroll();
            return Some(ShopScreenAction::ActivateRow(index));
        }
        if let Some(index) = self.button_at_point_scaled(x, y, scale) {
            self.hovered = None;
            self.hovered_button = Some(index);
            return Some(ShopScreenAction::ActivateButton(index));
        }
        None
    }
}

/// Build shop state from a script panel request and session portrait registry.
pub fn shop_state_from_session(session: &GameSession, panel: &ShopPanelState) -> ShopState {
    ShopState::from_session(session, panel)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShopRowData {
    pool_index: u32,
    object_id: String,
    display_name: String,
    suffix: String,
    disabled: bool,
}

fn find_shop<'a>(session: &'a GameSession, shop_id: &str) -> Option<&'a Shop> {
    session
        .shops()
        .iter()
        .find(|shop| shop.id == shop_id)
        .or_else(|| {
            session
                .shops()
                .iter()
                .find(|shop| shop.id.eq_ignore_ascii_case(shop_id))
        })
}

fn shop_player_gold(session: &GameSession) -> u32 {
    inventory_player_name(session)
        .and_then(|name| {
            session
                .character_inventory(&name)
                .map(|character| character.gold)
        })
        .unwrap_or(0)
}

fn build_shop_rows(session: &GameSession, state: &ShopState) -> Option<Vec<ShopRowData>> {
    let shop = find_shop(session, &state.shop_id)?;
    let character_name = inventory_player_name(session)?;
    let character: &CharacterInventory = session.character_inventory(&character_name)?;
    let pool = session.items();
    let db = session.item_db();
    let rows = match state.page {
        ShopPage::Buy | ShopPage::Take => list_stock(shop, pool, db, character.gold)
            .into_iter()
            .map(|entry| ShopRowData {
                pool_index: entry.pool_index,
                object_id: entry.object_id,
                display_name: entry.display_name,
                suffix: format!("x{}  {}g", entry.count, entry.unit_price),
                disabled: !entry.affordable,
            })
            .collect(),
        ShopPage::Sell | ShopPage::Give => list_sellable(character, shop, pool, db)
            .into_iter()
            .map(|entry| ShopRowData {
                pool_index: entry.pool_index,
                object_id: entry.object_id,
                display_name: entry.display_name,
                suffix: format!("x{}  {}g", entry.count, entry.unit_price),
                disabled: false,
            })
            .collect(),
        ShopPage::Repair => list_repairable(character, shop, pool, db, character.gold)
            .into_iter()
            .map(|entry| {
                let suffix = if entry.max_durability > 0 {
                    format!(
                        "{}/{}  {}g",
                        entry.durability, entry.max_durability, entry.unit_price
                    )
                } else {
                    format!("{}g", entry.unit_price)
                };
                ShopRowData {
                    pool_index: entry.pool_index,
                    object_id: entry.object_id,
                    display_name: entry.display_name,
                    suffix,
                    disabled: !entry.affordable,
                }
            })
            .collect(),
        ShopPage::Identify => list_identifiable(character, shop, pool, db, character.gold)
            .into_iter()
            .map(|entry| ShopRowData {
                pool_index: entry.pool_index,
                object_id: entry.object_id,
                display_name: entry.display_name,
                suffix: format!("x{}  {}g", entry.count, entry.unit_price),
                disabled: !entry.affordable,
            })
            .collect(),
    };
    Some(rows)
}

fn shop_action_buttons_view(state: &ShopState) -> Vec<ShopActionButtonView> {
    shop_action_button_specs(state.mode)
        .iter()
        .enumerate()
        .map(|(index, spec)| {
            let selected = match spec.action {
                ShopButtonAction::Page(page) => page == state.page,
                ShopButtonAction::SelectedRow => {
                    matches!(state.page, ShopPage::Repair | ShopPage::Identify)
                }
                ShopButtonAction::Exit => false,
            };
            ShopActionButtonView {
                label: spec.label_key.to_owned(),
                selected,
                hovered: state.hovered_button == Some(index),
            }
        })
        .collect()
}

/// Build the render-ready shop view from the live session without mutating it.
/// Missing shops or characters produce an empty view with zero rows.
pub fn shop_screen_view_from_session(session: &GameSession, state: &ShopState) -> ShopScreenView {
    let title = if state.keeper.trim().is_empty() {
        "Shop".to_owned()
    } else {
        format!("Shop - {}", state.keeper)
    };
    let page_title = state.page.title().to_owned();
    let action_buttons = shop_action_buttons_view(state);
    let Some(row_data) = build_shop_rows(session, state) else {
        return ShopScreenView {
            title,
            page_title,
            gold: 0,
            portrait: state.portrait.clone(),
            rows: Vec::new(),
            action_buttons,
            status_line: state.status.clone(),
        };
    };
    let max_scroll = row_data.len().saturating_sub(SHOP_VISIBLE_ROWS);
    let scroll_top = state.scroll_top.min(max_scroll);
    let rows = row_data
        .iter()
        .enumerate()
        .skip(scroll_top)
        .take(SHOP_VISIBLE_ROWS)
        .map(|(index, row)| ShopRowView {
            display_name: row.display_name.clone(),
            suffix: row.suffix.clone(),
            selected: index == state.selected && !row_data.is_empty(),
            hovered: state.hovered == Some(index),
            disabled: row.disabled,
        })
        .collect();
    ShopScreenView {
        title,
        page_title,
        gold: shop_player_gold(session),
        portrait: state.portrait.clone(),
        rows,
        action_buttons,
        status_line: state.status.clone(),
    }
}

/// Recompute the current page row count and clamp selection, hover, and scroll.
/// The caller owns the status line; this helper never clears it.
pub fn sync_shop_state(session: &GameSession, state: &mut ShopState) {
    let row_count = build_shop_rows(session, state)
        .map(|rows| rows.len())
        .unwrap_or(0);
    state.set_row_count(row_count);
}

fn shop_trade_error_status(error: &TradeError) -> String {
    match error {
        TradeError::InsufficientGold { .. } => "e_trad01".to_owned(),
        TradeError::BackpackFull { .. } => "e_trad05".to_owned(),
        TradeError::StockFull { .. } => "e_trad06".to_owned(),
        TradeError::NotInStock { .. }
        | TradeError::NotInBackpack { .. }
        | TradeError::InsufficientItems { .. } => "e_trad02".to_owned(),
        other => other.to_string(),
    }
}

fn perform_shop_row_action(session: &mut GameSession, state: &mut ShopState, index: usize) {
    let Some(rows) = build_shop_rows(session, state) else {
        state.status = Some("Shop unavailable".to_owned());
        sync_shop_state(session, state);
        return;
    };
    let Some(row) = rows.get(index).cloned() else {
        sync_shop_state(session, state);
        return;
    };
    let Some(character) = inventory_player_name(session) else {
        state.status = Some("No character inventory".to_owned());
        sync_shop_state(session, state);
        return;
    };
    let pool_index = row.pool_index;
    let object_id = row.object_id;
    let display_name = row.display_name;
    let shop_id = state.shop_id.clone();
    let page = state.page;
    let gold_before = shop_player_gold(session);
    let status = match page {
        ShopPage::Buy => match session.shop_buy(&character, &shop_id, &object_id, 1) {
            Ok(outcome) => format!(
                "Bought {} for {} gold (gold: {})",
                display_name, outcome.total_price, outcome.gold_after
            ),
            Err(error) => shop_trade_error_status(&error),
        },
        ShopPage::Take => match session.shop_buy(&character, &shop_id, &object_id, 1) {
            Ok(outcome) => format!(
                "Took {} for {} gold (gold: {})",
                display_name, outcome.total_price, outcome.gold_after
            ),
            Err(error) => shop_trade_error_status(&error),
        },
        ShopPage::Sell => match session.shop_sell(&character, &shop_id, &object_id, 1) {
            Ok(outcome) => format!(
                "Sold {} for {} gold (gold: {})",
                display_name, outcome.total_price, outcome.gold_after
            ),
            Err(error) => shop_trade_error_status(&error),
        },
        ShopPage::Give => match session.shop_sell(&character, &shop_id, &object_id, 1) {
            Ok(outcome) => format!(
                "Gave {} for {} gold (gold: {})",
                display_name, outcome.total_price, outcome.gold_after
            ),
            Err(error) => shop_trade_error_status(&error),
        },
        ShopPage::Repair => {
            match session.shop_repair_item(&character, &shop_id, ItemId(pool_index)) {
                Ok(_) => {
                    let gold_after = shop_player_gold(session);
                    let cost = gold_before.saturating_sub(gold_after);
                    format!(
                        "Repaired {} for {} gold (gold: {})",
                        display_name, cost, gold_after
                    )
                }
                Err(error) => shop_trade_error_status(&error),
            }
        }
        ShopPage::Identify => {
            match session.shop_identify_item(&character, &shop_id, ItemId(pool_index)) {
                Ok(_) => {
                    let gold_after = shop_player_gold(session);
                    let cost = gold_before.saturating_sub(gold_after);
                    format!(
                        "Identified {} for {} gold (gold: {})",
                        display_name, cost, gold_after
                    )
                }
                Err(error) => shop_trade_error_status(&error),
            }
        }
    };
    state.status = Some(status);
    sync_shop_state(session, state);
}

/// Perform a shop screen action against the session. Returns true when the
/// shop screen should close (the Exit button).
pub fn perform_shop_action(
    session: &mut GameSession,
    state: &mut ShopState,
    action: ShopScreenAction,
) -> bool {
    match action {
        ShopScreenAction::ActivateSelectedRow => {
            sync_shop_state(session, state);
            if state.row_count > 0 {
                let index = state.selected.min(state.row_count - 1);
                state.selected = index;
                perform_shop_row_action(session, state, index);
            }
            false
        }
        ShopScreenAction::ActivateRow(index) => {
            perform_shop_row_action(session, state, index);
            false
        }
        ShopScreenAction::ActivateButton(index) => {
            let Some(spec) = shop_action_button_specs(state.mode).get(index).copied() else {
                return false;
            };
            match spec.action {
                ShopButtonAction::Page(page) => {
                    if state.set_page(page) {
                        sync_shop_state(session, state);
                    }
                    false
                }
                ShopButtonAction::SelectedRow => {
                    sync_shop_state(session, state);
                    if state.row_count == 0 {
                        state.status = Some("Select an item".to_owned());
                    } else {
                        let index = state.selected.min(state.row_count - 1);
                        state.selected = index;
                        perform_shop_row_action(session, state, index);
                    }
                    false
                }
                ShopButtonAction::Exit => true,
            }
        }
    }
}

// -------------------------------------------------------------------------
// Spell screen state, view, and actions
// -------------------------------------------------------------------------

/// Semantic action requested by input on the spell screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellScreenAction {
    /// Cast the currently selected spell.
    CastSelected,
}

/// Spell screen state driven by a script `SpellPanel` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellState {
    /// Script school label (for example `"Dreams"`).
    pub school: String,
    pub selected: usize,
    pub hovered: Option<usize>,
    /// First visible spell row in the five-row list window.
    pub scroll_top: usize,
    pub row_count: usize,
    pub status_line: Option<String>,
    /// Localization key of the last successfully cast spell for resolving the
    /// name shown in the spell screen status line.
    pub status_name_key: Option<String>,
    /// Raw spell label fallback for the last successful cast.
    pub status_name_fallback: Option<String>,
    pub request_count: u64,
    /// UI text scale in permille (`1000` is the original 1.0 scale).
    pub text_scale_permille: u16,
}

impl SpellState {
    pub fn new(panel: &SpellPanelState) -> Self {
        Self {
            school: panel.school.clone(),
            selected: 0,
            hovered: None,
            scroll_top: 0,
            row_count: 0,
            status_line: None,
            status_name_key: None,
            status_name_fallback: None,
            request_count: panel.request_count,
            text_scale_permille: 1000,
        }
    }

    /// Set the UI text scale used for the visible spell row window.
    pub fn set_text_scale(&mut self, scale: f32) {
        let normalized = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        self.text_scale_permille = (normalized * 1000.0).round() as u16;
        self.adjust_scroll();
    }

    pub fn text_scale(&self) -> f32 {
        f32::from(self.text_scale_permille.max(1000)) / 1000.0
    }

    /// Number of spell rows visible at the configured text scale.
    pub fn visible_rows(&self) -> usize {
        spell_visible_rows(self.text_scale())
    }

    pub fn from_session(session: &GameSession, panel: &SpellPanelState) -> Self {
        let mut state = Self::new(panel);
        sync_spell_state(session, &mut state);
        state
    }

    pub fn set_status(&mut self, status: Option<String>) {
        self.status_line = status;
        self.status_name_key = None;
        self.status_name_fallback = None;
    }

    fn adjust_scroll(&mut self) {
        if self.row_count == 0 {
            self.scroll_top = 0;
            return;
        }
        let visible = self.visible_rows().max(1);
        if self.selected < self.scroll_top {
            self.scroll_top = self.selected;
        }
        if self.selected >= self.scroll_top + visible {
            self.scroll_top = self.selected + 1 - visible;
        }
        let max_scroll = self.row_count.saturating_sub(visible);
        self.scroll_top = self.scroll_top.min(max_scroll);
    }

    pub fn set_row_count(&mut self, row_count: usize) {
        self.row_count = row_count;
        if row_count == 0 {
            self.selected = 0;
            self.hovered = None;
            self.scroll_top = 0;
            return;
        }
        self.selected = self.selected.min(row_count - 1);
        self.hovered = self.hovered.filter(|&index| index < row_count);
        self.adjust_scroll();
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.row_count == 0 {
            return;
        }
        let len = self.row_count as isize;
        let current = self.selected as isize;
        self.selected = (((current + delta) % len + len) % len) as usize;
        self.adjust_scroll();
    }

    pub fn select_index(&mut self, index: usize) {
        if index < self.row_count {
            self.selected = index;
            self.adjust_scroll();
        }
    }

    fn row_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        let visible_rows = spell_visible_rows(scale);
        (0..visible_rows)
            .find(|&visible| spell_row_rect_for(scale, visible).contains(x, y))
            .map(|visible| self.scroll_top + visible)
            .filter(|&index| index < self.row_count)
    }

    pub fn back_at_point(&self, x: f32, y: f32) -> bool {
        SPELL_BACK_RECT.contains(x, y)
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, self.text_scale());
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.hovered = self.row_at_point_scaled(x, y, scale);
    }

    /// Select a visible spell row and request a cast of it.
    pub fn pointer_click(&mut self, x: f32, y: f32) -> Option<SpellScreenAction> {
        self.pointer_click_scaled(x, y, self.text_scale())
    }

    pub fn pointer_click_scaled(
        &mut self,
        x: f32,
        y: f32,
        scale: f32,
    ) -> Option<SpellScreenAction> {
        let index = self.row_at_point_scaled(x, y, scale)?;
        self.selected = index;
        self.hovered = Some(index);
        self.adjust_scroll();
        Some(SpellScreenAction::CastSelected)
    }
}

fn resolved_spell_school(session: &GameSession, school_label: &str) -> Option<SpellSchool> {
    let label = school_label.trim();
    if !label.is_empty() {
        return SpellSchool::from_label(label);
    }
    let character = inventory_player_name(session)?;
    session
        .spellbook(&character)
        .attuned_schools
        .into_iter()
        .next()
}

fn spell_row_count_for_school(session: &GameSession, school_label: &str) -> usize {
    let Some(school) = resolved_spell_school(session, school_label) else {
        return 0;
    };
    let Some(character) = inventory_player_name(session) else {
        return 0;
    };
    session.spell_panel_entries(&character, school).len()
}

/// Recompute the current school spell count and clamp selection/hover.
/// The caller owns the status line; this helper never clears it.
pub fn sync_spell_state(session: &GameSession, state: &mut SpellState) {
    let row_count = spell_row_count_for_school(session, &state.school);
    state.set_row_count(row_count);
}

/// Build spell state from a script panel request and the live session.
pub fn spell_state_from_session(session: &GameSession, panel: &SpellPanelState) -> SpellState {
    SpellState::from_session(session, panel)
}

fn spell_footer_text() -> String {
    "Up/Down: select  Enter: cast  Esc/Back: close".to_owned()
}

fn empty_spell_view(
    title: String,
    school: String,
    subtitle: String,
    status_line: Option<String>,
) -> SpellScreenView {
    SpellScreenView {
        title,
        school,
        subtitle,
        rows: Vec::new(),
        selected_name: String::new(),
        element: String::new(),
        target: String::new(),
        description: String::new(),
        cost_line: String::new(),
        status_line,
        status_name_key: None,
        status_name_fallback: None,
        footer: spell_footer_text(),
    }
}

/// Build the spell screen view from the live session without mutating it.
/// Unknown or empty school labels produce a clear empty view with a status
/// message instead of panicking. Rows and enabled flags are derived from the
/// session on every call so mana changes are reflected immediately.
pub fn spell_screen_view_from_session(
    session: &GameSession,
    state: &SpellState,
) -> SpellScreenView {
    let school_label = state.school.trim();
    let Some(school) = resolved_spell_school(session, school_label) else {
        let title = if school_label.is_empty() {
            "Spell".to_owned()
        } else {
            school_label.to_owned()
        };
        let status = state.status_line.clone().or_else(|| {
            Some(if school_label.is_empty() {
                "No spell school selected".to_owned()
            } else {
                format!("Unknown spell school '{school_label}'")
            })
        });
        return empty_spell_view(
            title,
            school_label.to_owned(),
            "No spell book selected".to_owned(),
            status,
        );
    };
    let title = school.title_key().to_owned();
    let school_text = school.label().to_owned();
    let Some(character) = inventory_player_name(session) else {
        return empty_spell_view(
            title,
            school_text,
            "No character inventory".to_owned(),
            state
                .status_line
                .clone()
                .or_else(|| Some("No character inventory".to_owned())),
        );
    };
    let entries = session.spell_panel_entries(&character, school);
    let selected = if entries.is_empty() {
        0
    } else {
        state.selected.min(entries.len() - 1)
    };
    let visible_rows = state.visible_rows();
    let max_scroll = entries.len().saturating_sub(visible_rows);
    let mut scroll_top = state.scroll_top.min(max_scroll);
    if !entries.is_empty() {
        if selected < scroll_top {
            scroll_top = selected;
        }
        if selected >= scroll_top + visible_rows {
            scroll_top = selected + 1 - visible_rows;
        }
        scroll_top = scroll_top.min(max_scroll);
    }
    let rows = entries
        .iter()
        .enumerate()
        .skip(scroll_top)
        .take(visible_rows)
        .map(|(index, entry)| SpellRowView {
            action_id: entry.action_id,
            name: entry.name_key.clone(),
            cost: entry.mana_cost,
            learned: entry.learned,
            enabled: entry.enabled,
            selected: index == selected && !entries.is_empty(),
            hovered: state.hovered == Some(index),
        })
        .collect();
    let learned_count = entries.iter().filter(|entry| entry.learned).count();
    let subtitle = format!(
        "book: {}  spells: {}  learned: {}",
        school.book_object_id(),
        entries.len(),
        learned_count
    );
    let Some(entry) = entries.get(selected) else {
        return empty_spell_view(
            title,
            school_text,
            subtitle,
            state
                .status_line
                .clone()
                .or_else(|| Some("No spells in this school".to_owned())),
        );
    };
    SpellScreenView {
        title,
        school: school_text,
        subtitle,
        rows,
        selected_name: entry.name_key.clone(),
        element: entry
            .element
            .map(|element| element.label_key().to_owned())
            .unwrap_or_default(),
        target: entry.target.clone(),
        description: entry.description_key.clone().unwrap_or_default(),
        cost_line: format!(
            "Mana cost: {}  Magic requirement: {}",
            entry.mana_cost, entry.magic_requirement
        ),
        status_line: state.status_line.clone(),
        status_name_key: state.status_name_key.clone(),
        status_name_fallback: state.status_name_fallback.clone(),
        footer: spell_footer_text(),
    }
}

/// Perform a spell screen action against the session. Casts the selected
/// panel entry and updates `state.status_line` with the deterministic outcome
/// or error. Returns `true` when the screen should close (never for casting).
pub fn perform_spell_action(
    session: &mut GameSession,
    state: &mut SpellState,
    action: SpellScreenAction,
) -> bool {
    match action {
        SpellScreenAction::CastSelected => {
            let school = resolved_spell_school(session, &state.school);
            let Some(school) = school else {
                let label = state.school.trim();
                let message = if label.is_empty() {
                    "No spell school selected".to_owned()
                } else {
                    format!("Unknown spell school '{label}'")
                };
                state.set_status(Some(message));
                state.set_row_count(0);
                return false;
            };
            let Some(character) = inventory_player_name(session) else {
                state.set_status(Some("No character inventory".to_owned()));
                state.set_row_count(0);
                return false;
            };
            let (row_count, action) = {
                let entries = session.spell_panel_entries(&character, school);
                let action = if entries.is_empty() {
                    None
                } else {
                    let entry = &entries[state.selected.min(entries.len() - 1)];
                    Some((entry.action_id, entry.name_key.clone()))
                };
                (entries.len(), action)
            };
            state.set_row_count(row_count);
            let Some((action_id, name_key)) = action else {
                state.set_status(Some("No spells in this school".to_owned()));
                return false;
            };
            match session.cast_spell(&character, action_id, None) {
                Ok(outcome) => {
                    let target = outcome
                        .target
                        .as_deref()
                        .filter(|target| !target.trim().is_empty())
                        .map(|target| format!(" on {target}"))
                        .unwrap_or_default();
                    let raw_name = if outcome.spell.trim().is_empty() {
                        name_key.clone()
                    } else {
                        outcome.spell.clone()
                    };
                    state.status_line = Some(format!(
                        "Cast {}{} for {} mana ({} -> {}): {}",
                        raw_name,
                        target,
                        outcome.mana_cost,
                        outcome.mana_before,
                        outcome.mana_after,
                        outcome.effect
                    ));
                    let status_key = if outcome.name_key.trim().is_empty() {
                        name_key
                    } else {
                        outcome.name_key.clone()
                    };
                    state.status_name_key = Some(status_key);
                    state.status_name_fallback = Some(raw_name);
                }
                Err(error) => {
                    state.set_status(Some(format!("Spell failed: {error}")));
                }
            }
            sync_spell_state(session, state);
            false
        }
    }
}

// -------------------------------------------------------------------------
// Pause, message, and screen stack
// -------------------------------------------------------------------------

/// Pause menu item labels in display order.
pub const PAUSE_MENU_ITEMS: [&str; 6] = [
    "Resume",
    "Save Game",
    "Load Game",
    "Options",
    "Credits",
    "Quit Game",
];

/// Pause screen state, including the quit confirmation sub-prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PauseState {
    pub selected: usize,
    pub hovered: Option<usize>,
    pub confirm_quit: bool,
    pub confirm_yes: bool,
}

impl PauseState {
    pub fn new() -> Self {
        Self {
            selected: 0,
            hovered: None,
            confirm_quit: false,
            confirm_yes: true,
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.confirm_quit {
            if delta != 0 {
                self.confirm_yes = !self.confirm_yes;
            }
            return;
        }
        let len = PAUSE_MENU_ITEMS.len() as isize;
        let current = self.selected as isize;
        self.selected = (((current + delta) % len + len) % len) as usize;
    }

    pub fn start_quit_confirm(&mut self) {
        self.confirm_quit = true;
        self.confirm_yes = true;
    }

    pub fn item_at_point(&self, x: f32, y: f32) -> Option<usize> {
        self.item_at_point_scaled(x, y, 1.0)
    }

    pub fn item_at_point_scaled(&self, x: f32, y: f32, scale: f32) -> Option<usize> {
        (0..PAUSE_MENU_ITEMS.len())
            .find(|&index| pause_menu_item_rect_for(scale, index).contains(x, y))
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.pointer_move_scaled(x, y, 1.0);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        if self.confirm_quit {
            self.hovered = None;
        } else {
            self.hovered = self.item_at_point_scaled(x, y, scale);
        }
    }
}

pub fn pause_screen_view(state: &PauseState) -> PauseScreenView {
    PauseScreenView {
        title: "PAUSED".to_owned(),
        items: PAUSE_MENU_ITEMS
            .iter()
            .enumerate()
            .map(|(index, label)| PauseMenuItemView {
                label: (*label).to_owned(),
                selected: index == state.selected,
                hovered: state.hovered == Some(index),
            })
            .collect(),
        footer: "Up/Down: select  Enter: activate  Esc: resume".to_owned(),
        confirm_quit: state.confirm_quit.then(|| PauseConfirmView {
            prompt: "Save and quit?".to_owned(),
            yes_selected: state.confirm_yes,
        }),
    }
}

/// Message/error popup state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageState {
    pub title: String,
    pub body: String,
    pub ok_hovered: bool,
}

impl MessageState {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            ok_hovered: false,
        }
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.ok_hovered = MESSAGE_OK_RECT.contains(x, y);
    }

    pub fn pointer_move_scaled(&mut self, x: f32, y: f32, scale: f32) {
        self.ok_hovered = message_ok_rect(scale).contains(x, y);
    }
}

pub fn message_popup_view(state: &MessageState) -> MessagePopupView {
    MessagePopupView {
        title: state.title.clone(),
        body: state.body.clone(),
        ok_label: "Ok".to_owned(),
        ok_hovered: state.ok_hovered,
    }
}

/// One screen in the modal screen stack.
#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    LoadGame(SlotListState),
    SaveGame(SlotListState),
    Options(OptionsState),
    Inventory(InventoryState),
    Character(CharacterPanelState),
    Journal(JournalState),
    Pause(PauseState),
    GameOver(GameOverState),
    Credits(CreditsState),
    Shop(ShopState),
    Spell(SpellState),
    Message(MessageState),
}

/// Logical input delivered to the top screen of the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenInput {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    Digit(u8),
    Yes,
    No,
    Toggle,
    /// Use the selected inventory item (session action).
    Use,
    /// Equip the selected inventory item (session action).
    Equip,
    /// Unequip the selected inventory item (session action).
    Unequip,
    /// Drop the selected inventory item (session action).
    Drop,
    /// Examine the selected inventory item (session action).
    Examine,
    /// Advance the inventory filter category.
    Filter,
}

/// Map physical-action semantics to one logical screen input.
///
/// Escape is bound to both `Back` and `Pause`; `Back` wins while a screen is
/// open. Arrow keys are bound to menu movement and `PauseToggle`; direction
/// wins for menu navigation and Tab alone maps to `Toggle`.
pub fn screen_input_for_actions(actions: &[InputAction]) -> Option<ScreenInput> {
    if actions.is_empty() {
        return None;
    }
    if actions.contains(&InputAction::PauseYes) {
        return Some(ScreenInput::Yes);
    }
    if actions.contains(&InputAction::PauseNo) {
        return Some(ScreenInput::No);
    }
    if actions.contains(&InputAction::Back) {
        return Some(ScreenInput::Back);
    }
    if actions.contains(&InputAction::Confirm) {
        return Some(ScreenInput::Confirm);
    }
    if actions.contains(&InputAction::InventoryEquip) {
        return Some(ScreenInput::Equip);
    }
    if actions.contains(&InputAction::InventoryUnequip) {
        return Some(ScreenInput::Unequip);
    }
    if actions.contains(&InputAction::InventoryDrop) {
        return Some(ScreenInput::Drop);
    }
    if actions.contains(&InputAction::InventoryExamine) {
        return Some(ScreenInput::Examine);
    }
    if actions.contains(&InputAction::InventoryFilterCycle) {
        return Some(ScreenInput::Filter);
    }
    if let Some(InputAction::ChoiceRow(row)) = actions
        .iter()
        .find(|action| matches!(action, InputAction::ChoiceRow(_)))
    {
        return Some(ScreenInput::Digit(row + 1));
    }
    if actions.contains(&InputAction::MenuUp) || actions.contains(&InputAction::MoveUp) {
        return Some(ScreenInput::Up);
    }
    if actions.contains(&InputAction::MenuDown) || actions.contains(&InputAction::MoveDown) {
        return Some(ScreenInput::Down);
    }
    if actions.contains(&InputAction::MenuLeft) || actions.contains(&InputAction::MoveLeft) {
        return Some(ScreenInput::Left);
    }
    if actions.contains(&InputAction::MenuRight) || actions.contains(&InputAction::MoveRight) {
        return Some(ScreenInput::Right);
    }
    if actions.contains(&InputAction::PauseToggle) {
        return Some(ScreenInput::Toggle);
    }
    None
}

/// Screens that the window loop can open in response to a screen command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenOpen {
    LoadGame,
    SaveGame,
    Options,
    Credits,
}

/// Semantic result of input on the screen stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScreenOutcome {
    None,
    Closed,
    LoadSlot(i32),
    SaveSlot(i32),
    OpenScreen(ScreenOpen),
    QuitConfirmed,
    /// Character panel left via Back/Close with its locked/carried commit.
    CharacterPanelClosed(CharacterPanelCommit),
    /// Game-over Retry confirmed; the caller restores safe alive state.
    PlayerRespawn,
    /// Shop input action; the caller executes it with `&mut GameSession`.
    ShopAction(ShopScreenAction),
    /// Spell input action; the caller executes it with `&mut GameSession`.
    SpellAction(SpellScreenAction),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TopTag {
    LoadGame,
    SaveGame,
    Options,
    Inventory,
    Character,
    Journal,
    Pause,
    GameOver,
    Credits,
    Shop,
    Spell,
    Message,
}

/// Stack of modal screens. All transitions and hit tests are deterministic
/// and independent of the renderer/session; the window loop converts
/// [`ScreenOutcome`] values into load/save/open/quit side effects.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenStack {
    stack: Vec<Screen>,
    /// UI text scale used for pointer hit-testing and scroll windows.
    text_scale: f32,
}

impl Default for ScreenStack {
    fn default() -> Self {
        Self {
            stack: Vec::new(),
            text_scale: 1.0,
        }
    }
}

impl ScreenStack {
    pub fn new() -> Self {
        Self::default()
    }

    /// Configure the UI text scale used by screen hit-testing and scroll
    /// windows. Default `1.0` keeps original geometry.
    pub fn set_text_scale(&mut self, scale: f32) {
        self.text_scale = if scale.is_finite() {
            scale.clamp(1.0, 2.0)
        } else {
            1.0
        };
        self.sync_state_scales();
    }

    pub fn text_scale(&self) -> f32 {
        self.text_scale
    }

    fn apply_scale_to_screen(screen: &mut Screen, scale: f32) {
        match screen {
            Screen::Inventory(state) => state.set_text_scale(scale),
            Screen::Journal(state) => state.set_text_scale(scale),
            Screen::Spell(state) => state.set_text_scale(scale),
            _ => {}
        }
    }

    fn sync_state_scales(&mut self) {
        let scale = self.text_scale;
        for screen in &mut self.stack {
            Self::apply_scale_to_screen(screen, scale);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    pub fn len(&self) -> usize {
        self.stack.len()
    }

    pub fn stack(&self) -> &[Screen] {
        &self.stack
    }

    pub fn top(&self) -> Option<&Screen> {
        self.stack.last()
    }

    pub fn top_mut(&mut self) -> Option<&mut Screen> {
        self.stack.last_mut()
    }

    pub fn push(&mut self, mut screen: Screen) {
        Self::apply_scale_to_screen(&mut screen, self.text_scale);
        self.stack.push(screen);
    }

    pub fn pop(&mut self) -> Option<Screen> {
        self.stack.pop()
    }

    pub fn clear(&mut self) {
        self.stack.clear();
    }

    pub fn push_message(&mut self, title: impl Into<String>, body: impl Into<String>) {
        self.stack
            .push(Screen::Message(MessageState::new(title, body)));
    }

    fn top_tag(&self) -> Option<TopTag> {
        self.stack.last().map(|screen| match screen {
            Screen::LoadGame(_) => TopTag::LoadGame,
            Screen::SaveGame(_) => TopTag::SaveGame,
            Screen::Options(_) => TopTag::Options,
            Screen::Inventory(_) => TopTag::Inventory,
            Screen::Character(_) => TopTag::Character,
            Screen::Journal(_) => TopTag::Journal,
            Screen::Pause(_) => TopTag::Pause,
            Screen::GameOver(_) => TopTag::GameOver,
            Screen::Credits(_) => TopTag::Credits,
            Screen::Shop(_) => TopTag::Shop,
            Screen::Spell(_) => TopTag::Spell,
            Screen::Message(_) => TopTag::Message,
        })
    }

    /// Deliver logical input to the top screen.
    pub fn handle_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        self.sync_state_scales();
        let Some(tag) = self.top_tag() else {
            return ScreenOutcome::None;
        };
        match tag {
            TopTag::Message => {
                if matches!(
                    input,
                    ScreenInput::Confirm | ScreenInput::Back | ScreenInput::Yes
                ) {
                    self.stack.pop();
                    ScreenOutcome::Closed
                } else {
                    ScreenOutcome::None
                }
            }
            TopTag::Pause => self.handle_pause_input(input),
            TopTag::LoadGame => self.handle_slot_input(input, true),
            TopTag::SaveGame => self.handle_slot_input(input, false),
            TopTag::Options => self.handle_options_input(input),
            TopTag::Inventory => self.handle_inventory_input(input),
            TopTag::Character => self.handle_character_input(input),
            TopTag::Journal => self.handle_journal_input(input),
            TopTag::GameOver => self.handle_game_over_input(input),
            TopTag::Shop => self.handle_shop_input(input),
            TopTag::Spell => self.handle_spell_input(input),
            TopTag::Credits => match input {
                ScreenInput::Confirm | ScreenInput::Back => {
                    self.stack.pop();
                    ScreenOutcome::Closed
                }
                _ => ScreenOutcome::None,
            },
        }
    }

    fn handle_pause_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        let Some(Screen::Pause(state)) = self.stack.last_mut() else {
            return ScreenOutcome::None;
        };
        if state.confirm_quit {
            return match input {
                ScreenInput::Left
                | ScreenInput::Right
                | ScreenInput::Up
                | ScreenInput::Down
                | ScreenInput::Toggle => {
                    state.confirm_yes = !state.confirm_yes;
                    ScreenOutcome::None
                }
                ScreenInput::Yes => ScreenOutcome::QuitConfirmed,
                ScreenInput::Confirm => {
                    if state.confirm_yes {
                        ScreenOutcome::QuitConfirmed
                    } else {
                        state.confirm_quit = false;
                        ScreenOutcome::None
                    }
                }
                ScreenInput::Back => {
                    state.confirm_quit = false;
                    ScreenOutcome::None
                }
                ScreenInput::No => {
                    state.confirm_quit = false;
                    self.stack.pop();
                    ScreenOutcome::Closed
                }
                _ => ScreenOutcome::None,
            };
        }
        match input {
            ScreenInput::Up => {
                state.move_selection(-1);
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                state.move_selection(1);
                ScreenOutcome::None
            }
            ScreenInput::Confirm => {
                let selected = state.selected;
                self.activate_pause_item(selected)
            }
            ScreenInput::Digit(digit) if (1..=PAUSE_MENU_ITEMS.len() as u8).contains(&digit) => {
                let index = usize::from(digit - 1);
                if let Some(Screen::Pause(state)) = self.stack.last_mut() {
                    state.selected = index;
                }
                self.activate_pause_item(index)
            }
            ScreenInput::Yes => ScreenOutcome::QuitConfirmed,
            ScreenInput::No | ScreenInput::Back => {
                self.stack.pop();
                ScreenOutcome::Closed
            }
            _ => ScreenOutcome::None,
        }
    }

    fn activate_pause_item(&mut self, index: usize) -> ScreenOutcome {
        match index {
            0 => {
                self.stack.pop();
                ScreenOutcome::Closed
            }
            1 => ScreenOutcome::OpenScreen(ScreenOpen::SaveGame),
            2 => ScreenOutcome::OpenScreen(ScreenOpen::LoadGame),
            3 => ScreenOutcome::OpenScreen(ScreenOpen::Options),
            4 => ScreenOutcome::OpenScreen(ScreenOpen::Credits),
            _ => {
                if let Some(Screen::Pause(state)) = self.stack.last_mut() {
                    state.start_quit_confirm();
                }
                ScreenOutcome::None
            }
        }
    }

    fn handle_slot_input(&mut self, input: ScreenInput, is_load: bool) -> ScreenOutcome {
        let mut pop = false;
        let action = {
            let Some(screen) = self.stack.last_mut() else {
                return ScreenOutcome::None;
            };
            let state = match screen {
                Screen::LoadGame(state) | Screen::SaveGame(state) => state,
                _ => return ScreenOutcome::None,
            };
            if state.name_entry.is_some() {
                match input {
                    ScreenInput::Back => {
                        state.cancel_name_entry();
                        SlotActionLocal::None
                    }
                    ScreenInput::Confirm | ScreenInput::Yes => {
                        state.submit_name();
                        SlotActionLocal::None
                    }
                    _ => SlotActionLocal::None,
                }
            } else if state.overwrite.is_some() {
                match input {
                    ScreenInput::Left
                    | ScreenInput::Right
                    | ScreenInput::Up
                    | ScreenInput::Down
                    | ScreenInput::Toggle => {
                        if let Some(overwrite) = state.overwrite.as_mut() {
                            overwrite.yes_selected = !overwrite.yes_selected;
                        }
                        SlotActionLocal::None
                    }
                    ScreenInput::Confirm => {
                        if state
                            .overwrite
                            .as_ref()
                            .is_some_and(|overwrite| overwrite.yes_selected)
                        {
                            confirm_slot_prompt(state, is_load)
                        } else {
                            state.overwrite = None;
                            state.pending_name = None;
                            SlotActionLocal::None
                        }
                    }
                    ScreenInput::Yes => {
                        if let Some(overwrite) = state.overwrite.as_mut() {
                            overwrite.yes_selected = true;
                        }
                        confirm_slot_prompt(state, is_load)
                    }
                    ScreenInput::No => {
                        state.overwrite = None;
                        state.pending_name = None;
                        SlotActionLocal::None
                    }
                    ScreenInput::Back => {
                        state.overwrite = None;
                        state.pending_name = None;
                        SlotActionLocal::None
                    }
                    _ => SlotActionLocal::None,
                }
            } else {
                match input {
                    ScreenInput::Up => {
                        state.move_selection(-1);
                        SlotActionLocal::None
                    }
                    ScreenInput::Down => {
                        state.move_selection(1);
                        SlotActionLocal::None
                    }
                    ScreenInput::Confirm => activate_slot_state(state, is_load),
                    ScreenInput::Digit(digit) if digit >= 1 => {
                        let index = usize::from(digit - 1);
                        if index < state.slots.len() {
                            state.selected = index;
                            activate_slot_state(state, is_load)
                        } else {
                            SlotActionLocal::None
                        }
                    }
                    ScreenInput::Back => {
                        pop = true;
                        SlotActionLocal::None
                    }
                    _ => SlotActionLocal::None,
                }
            }
        };
        if pop {
            self.stack.pop();
            return ScreenOutcome::Closed;
        }
        match action {
            SlotActionLocal::None => ScreenOutcome::None,
            SlotActionLocal::Load(slot) => ScreenOutcome::LoadSlot(slot),
            SlotActionLocal::Save(slot) => ScreenOutcome::SaveSlot(slot),
            SlotActionLocal::Message(title, body) => {
                self.push_message(title, body);
                ScreenOutcome::None
            }
        }
    }

    fn handle_options_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        match input {
            ScreenInput::Back => {
                self.stack.pop();
                ScreenOutcome::Closed
            }
            ScreenInput::Up => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.move_selection(-1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.move_selection(1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Left => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.adjust_left();
                }
                ScreenOutcome::None
            }
            ScreenInput::Right | ScreenInput::Confirm => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.adjust_right();
                }
                ScreenOutcome::None
            }
            ScreenInput::Toggle => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.activate();
                }
                ScreenOutcome::None
            }
            _ => ScreenOutcome::None,
        }
    }

    /// Current editable options values when the Options screen is on top.
    pub fn options_values(&self) -> Option<OptionsValues> {
        match self.top() {
            Some(Screen::Options(state)) => Some(state.values.clone()),
            _ => None,
        }
    }

    /// True while the Save screen is accepting a typed save name.
    pub fn name_entry_active(&self) -> bool {
        matches!(self.top(), Some(Screen::SaveGame(state)) if state.name_entry_active())
    }

    /// Type characters into the active save-name buffer.
    pub fn type_name_text(&mut self, text: &str) -> bool {
        match self.top_mut() {
            Some(Screen::SaveGame(state)) => state.type_text(text),
            _ => false,
        }
    }

    /// Delete the last character in the active save-name buffer.
    pub fn backspace_name(&mut self) -> bool {
        match self.top_mut() {
            Some(Screen::SaveGame(state)) => state.backspace_name(),
            _ => false,
        }
    }

    /// Cancel the active save-name entry back to the slot list.
    pub fn cancel_name_entry(&mut self) -> bool {
        match self.top_mut() {
            Some(Screen::SaveGame(state)) if state.name_entry_active() => {
                state.cancel_name_entry();
                true
            }
            _ => false,
        }
    }

    /// Take the trimmed save name submitted for the pending save outcome.
    pub fn take_pending_save_name(&mut self) -> Option<String> {
        match self.top_mut() {
            Some(Screen::SaveGame(state)) => state.take_pending_name(),
            _ => None,
        }
    }

    /// Map a logical input to an inventory action when the inventory screen is
    /// on top.
    ///
    /// The window performs the returned action with `&mut GameSession` (see
    /// [`use_selected_inventory_item`] / [`equip_selected_inventory_item`]) and
    /// then refreshes the state with [`refresh_inventory_state`]. Confirm is
    /// treated as "use", matching the footer hint. Returns `None` for every
    /// other screen or input.
    pub fn inventory_action(&self, input: ScreenInput) -> Option<InventoryScreenAction> {
        if !matches!(self.top(), Some(Screen::Inventory(_))) {
            return None;
        }
        InventoryScreenAction::for_screen_input(input)
    }

    /// Map a click inside the inventory action button row to an inventory
    /// action. Returns `None` when the inventory is not on top or the point is
    /// not on a button.
    pub fn inventory_pointer_action(&self, x: f32, y: f32) -> Option<InventoryScreenAction> {
        if !matches!(self.top(), Some(Screen::Inventory(_))) {
            return None;
        }
        let index = (0..INVENTORY_ACTION_BUTTON_COUNT).find(|&index| {
            inventory_action_button_rect_for(self.text_scale, index).contains(x, y)
        })?;
        InventoryScreenAction::for_button(index)
    }

    fn handle_inventory_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        match input {
            ScreenInput::Back => {
                self.stack.pop();
                ScreenOutcome::Closed
            }
            ScreenInput::Up => {
                if let Some(Screen::Inventory(state)) = self.stack.last_mut() {
                    state.move_selection(-1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                if let Some(Screen::Inventory(state)) = self.stack.last_mut() {
                    state.move_selection(1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Filter => {
                if let Some(Screen::Inventory(state)) = self.stack.last_mut() {
                    state.cycle_filter();
                }
                ScreenOutcome::None
            }
            // Session actions need `&mut GameSession`, which this stack does not
            // own. The window calls `inventory_action` and then the helpers above.
            ScreenInput::Use
            | ScreenInput::Equip
            | ScreenInput::Unequip
            | ScreenInput::Drop
            | ScreenInput::Examine => ScreenOutcome::None,
            _ => ScreenOutcome::None,
        }
    }

    fn handle_character_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        let mut commit = None;
        {
            let Some(Screen::Character(state)) = self.stack.last_mut() else {
                return ScreenOutcome::None;
            };
            match input {
                ScreenInput::Back => commit = Some(state.leave_panel()),
                ScreenInput::Up => state.move_selection(-1),
                ScreenInput::Down => state.move_selection(1),
                ScreenInput::Left => {
                    let stat = state.selected_stat();
                    if state.decrement_selected() {
                        state.set_status(Some(format!(
                            "Refunded 1 point from {} ({} remaining)",
                            stat.label(),
                            state.advancement_points
                        )));
                    }
                }
                ScreenInput::Right | ScreenInput::Confirm | ScreenInput::Toggle => {
                    let stat = state.selected_stat();
                    if state.increment_selected() {
                        state.set_status(Some(format!(
                            "Spent 1 point on {} ({} remaining)",
                            stat.label(),
                            state.advancement_points
                        )));
                    } else {
                        state.set_status(Some("No advancement points available".to_owned()));
                    }
                }
                ScreenInput::Digit(digit)
                    if (1..=CHARACTER_STAT_ROW_COUNT as u8).contains(&digit) =>
                {
                    state.select_index(usize::from(digit - 1));
                }
                _ => {}
            }
        }
        if let Some(commit) = commit {
            self.stack.pop();
            return ScreenOutcome::CharacterPanelClosed(commit);
        }
        ScreenOutcome::None
    }

    fn handle_game_over_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        match input {
            ScreenInput::Up => {
                if let Some(Screen::GameOver(state)) = self.stack.last_mut() {
                    state.move_selection(-1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                if let Some(Screen::GameOver(state)) = self.stack.last_mut() {
                    state.move_selection(1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Confirm | ScreenInput::Yes => {
                let selected = match self.stack.last() {
                    Some(Screen::GameOver(state)) => state.selected,
                    _ => return ScreenOutcome::None,
                };
                self.activate_game_over_item(selected)
            }
            ScreenInput::Digit(digit) if (1..=GAME_OVER_ITEM_COUNT as u8).contains(&digit) => {
                self.activate_game_over_item(usize::from(digit - 1))
            }
            _ => ScreenOutcome::None,
        }
    }

    fn activate_game_over_item(&mut self, index: usize) -> ScreenOutcome {
        match index {
            0 => {
                self.stack.pop();
                ScreenOutcome::PlayerRespawn
            }
            1 => ScreenOutcome::OpenScreen(ScreenOpen::LoadGame),
            2 => ScreenOutcome::QuitConfirmed,
            _ => ScreenOutcome::None,
        }
    }

    fn handle_shop_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        if matches!(input, ScreenInput::Back) {
            self.stack.pop();
            return ScreenOutcome::Closed;
        }
        let Some(Screen::Shop(state)) = self.stack.last_mut() else {
            return ScreenOutcome::None;
        };
        match input {
            ScreenInput::Up => {
                state.move_up();
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                state.move_down();
                ScreenOutcome::None
            }
            ScreenInput::Left => {
                state.move_left();
                ScreenOutcome::None
            }
            ScreenInput::Right => {
                state.move_right();
                ScreenOutcome::None
            }
            ScreenInput::Toggle => {
                state.cycle_page();
                ScreenOutcome::None
            }
            ScreenInput::Confirm | ScreenInput::Yes => {
                if state.row_count > 0 {
                    ScreenOutcome::ShopAction(ShopScreenAction::ActivateSelectedRow)
                } else {
                    ScreenOutcome::None
                }
            }
            ScreenInput::Digit(digit) if (1..=4).contains(&digit) => {
                let index = usize::from(digit - 1);
                if index < shop_action_button_specs(state.mode).len() {
                    ScreenOutcome::ShopAction(ShopScreenAction::ActivateButton(index))
                } else {
                    ScreenOutcome::None
                }
            }
            _ => ScreenOutcome::None,
        }
    }

    fn handle_journal_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        match input {
            ScreenInput::Back => {
                self.stack.pop();
                ScreenOutcome::Closed
            }
            ScreenInput::Up => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.move_selection(-1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.move_selection(1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Left => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.scroll_body(-1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Right => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.scroll_body(1);
                }
                ScreenOutcome::None
            }
            ScreenInput::Toggle => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    let page = 4usize.min(state.body_max_scroll);
                    state.scroll_body(page as isize);
                }
                ScreenOutcome::None
            }
            _ => ScreenOutcome::None,
        }
    }

    fn handle_spell_input(&mut self, input: ScreenInput) -> ScreenOutcome {
        if matches!(input, ScreenInput::Back) {
            self.stack.pop();
            return ScreenOutcome::Closed;
        }
        let Some(Screen::Spell(state)) = self.stack.last_mut() else {
            return ScreenOutcome::None;
        };
        match input {
            ScreenInput::Up => {
                state.move_selection(-1);
                ScreenOutcome::None
            }
            ScreenInput::Down => {
                state.move_selection(1);
                ScreenOutcome::None
            }
            ScreenInput::Confirm | ScreenInput::Yes => {
                if state.row_count > 0 {
                    ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
                } else {
                    ScreenOutcome::None
                }
            }
            ScreenInput::Digit(digit) if (1..=SPELL_VISIBLE_ROWS as u8).contains(&digit) => {
                state.select_index(usize::from(digit - 1));
                ScreenOutcome::None
            }
            _ => ScreenOutcome::None,
        }
    }

    /// Update hover state of the top screen for a canvas pointer position.
    pub fn pointer_move(&mut self, x: f32, y: f32) {
        self.sync_state_scales();
        let scale = self.text_scale;
        let Some(tag) = self.top_tag() else {
            return;
        };
        match tag {
            TopTag::Message => {
                if let Some(Screen::Message(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Pause => {
                if let Some(Screen::Pause(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::LoadGame | TopTag::SaveGame => {
                if let Some(screen) = self.stack.last_mut() {
                    match screen {
                        Screen::LoadGame(state) | Screen::SaveGame(state) => {
                            state.pointer_move_scaled(x, y, scale);
                        }
                        _ => {}
                    }
                }
            }
            TopTag::Options => {
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Inventory => {
                if let Some(Screen::Inventory(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Character => {
                if let Some(Screen::Character(state)) = self.stack.last_mut() {
                    let hovered = (0..CharacterStat::ALL.len())
                        .find(|&index| character_stat_row_rect_for(scale, index).contains(x, y));
                    state.hover_stat(hovered);
                }
            }
            TopTag::Journal => {
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::GameOver => {
                if let Some(Screen::GameOver(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Shop => {
                if let Some(Screen::Shop(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Spell => {
                if let Some(Screen::Spell(state)) = self.stack.last_mut() {
                    state.pointer_move_scaled(x, y, scale);
                }
            }
            TopTag::Credits => {}
        }
    }

    /// Handle a left click at a canvas pointer position.
    pub fn pointer_click(&mut self, x: f32, y: f32) -> ScreenOutcome {
        self.sync_state_scales();
        let scale = self.text_scale;
        let Some(tag) = self.top_tag() else {
            return ScreenOutcome::None;
        };
        match tag {
            TopTag::Message => {
                if message_ok_rect(scale).contains(x, y) {
                    self.stack.pop();
                    ScreenOutcome::Closed
                } else {
                    ScreenOutcome::None
                }
            }
            TopTag::Pause => self.pointer_click_pause(x, y),
            TopTag::LoadGame => self.pointer_click_slot(x, y, true),
            TopTag::SaveGame => self.pointer_click_slot(x, y, false),
            TopTag::Options => {
                if back_button_rect(scale).contains(x, y) {
                    self.stack.pop();
                    return ScreenOutcome::Closed;
                }
                if let Some(Screen::Options(state)) = self.stack.last_mut() {
                    state.pointer_click_scaled(x, y, scale);
                }
                ScreenOutcome::None
            }
            TopTag::Inventory => {
                if overlay_close_rect(scale).contains(x, y) {
                    self.stack.pop();
                    return ScreenOutcome::Closed;
                }
                if let Some(Screen::Inventory(state)) = self.stack.last_mut() {
                    state.pointer_click_scaled(x, y, scale);
                }
                ScreenOutcome::None
            }
            TopTag::Character => {
                if overlay_close_rect(scale).contains(x, y) {
                    let commit = match self.stack.last_mut() {
                        Some(Screen::Character(state)) => Some(state.leave_panel()),
                        _ => None,
                    };
                    self.stack.pop();
                    return commit
                        .map(ScreenOutcome::CharacterPanelClosed)
                        .unwrap_or(ScreenOutcome::Closed);
                }
                if let Some(Screen::Character(state)) = self.stack.last_mut() {
                    for index in 0..CharacterStat::ALL.len() {
                        if character_stat_row_rect_for(scale, index).contains(x, y) {
                            state.select_index(index);
                            state.hover_stat(Some(index));
                            let stat = CharacterStat::ALL[index];
                            if character_stat_minus_rect_for(scale, index).contains(x, y) {
                                if state.decrement(stat) {
                                    state.set_status(Some(format!(
                                        "Refunded 1 point from {} ({} remaining)",
                                        stat.label(),
                                        state.advancement_points
                                    )));
                                }
                            } else if character_stat_plus_rect_for(scale, index).contains(x, y) {
                                if state.increment(stat) {
                                    state.set_status(Some(format!(
                                        "Spent 1 point on {} ({} remaining)",
                                        stat.label(),
                                        state.advancement_points
                                    )));
                                } else {
                                    state.set_status(Some(
                                        "No advancement points available".to_owned(),
                                    ));
                                }
                            }
                            break;
                        }
                    }
                }
                ScreenOutcome::None
            }
            TopTag::Journal => {
                let back = match self.stack.last() {
                    Some(Screen::Journal(state)) => state.pointer_back_scaled(x, y, scale),
                    _ => overlay_close_rect(scale).contains(x, y),
                };
                if back {
                    self.stack.pop();
                    return ScreenOutcome::Closed;
                }
                if let Some(Screen::Journal(state)) = self.stack.last_mut() {
                    state.pointer_click_scaled(x, y, scale);
                }
                ScreenOutcome::None
            }
            TopTag::GameOver => {
                let clicked = match self.stack.last() {
                    Some(Screen::GameOver(state)) => state.item_at_point_scaled(x, y, scale),
                    _ => None,
                };
                if let Some(index) = clicked {
                    if let Some(Screen::GameOver(state)) = self.stack.last_mut() {
                        state.select_index(index);
                        state.hovered = Some(index);
                    }
                    self.activate_game_over_item(index)
                } else {
                    ScreenOutcome::None
                }
            }
            TopTag::Credits => {
                if back_button_rect(scale).contains(x, y) {
                    self.stack.pop();
                    ScreenOutcome::Closed
                } else {
                    ScreenOutcome::None
                }
            }
            TopTag::Shop => {
                let action = match self.stack.last_mut() {
                    Some(Screen::Shop(state)) => state.pointer_click_scaled(x, y, scale),
                    _ => None,
                };
                action
                    .map(ScreenOutcome::ShopAction)
                    .unwrap_or(ScreenOutcome::None)
            }
            TopTag::Spell => {
                let back = match self.stack.last() {
                    Some(Screen::Spell(state)) => state.back_at_point(x, y),
                    _ => false,
                };
                if back {
                    self.stack.pop();
                    return ScreenOutcome::Closed;
                }
                let action = match self.stack.last_mut() {
                    Some(Screen::Spell(state)) => state.pointer_click_scaled(x, y, scale),
                    _ => None,
                };
                action
                    .map(ScreenOutcome::SpellAction)
                    .unwrap_or(ScreenOutcome::None)
            }
        }
    }

    fn pointer_click_pause(&mut self, x: f32, y: f32) -> ScreenOutcome {
        enum PauseClick {
            None,
            Quit,
            Activate(usize),
            CancelConfirm,
        }
        let scale = self.text_scale;
        let click = {
            let Some(Screen::Pause(state)) = self.stack.last_mut() else {
                return ScreenOutcome::None;
            };
            if state.confirm_quit {
                if pause_quit_yes_rect(scale).contains(x, y) {
                    PauseClick::Quit
                } else if pause_quit_no_rect(scale).contains(x, y) {
                    PauseClick::CancelConfirm
                } else {
                    PauseClick::None
                }
            } else if let Some(index) = state.item_at_point_scaled(x, y, scale) {
                state.selected = index;
                state.hovered = Some(index);
                PauseClick::Activate(index)
            } else {
                PauseClick::None
            }
        };
        match click {
            PauseClick::None => ScreenOutcome::None,
            PauseClick::Quit => ScreenOutcome::QuitConfirmed,
            PauseClick::Activate(index) => self.activate_pause_item(index),
            PauseClick::CancelConfirm => {
                if let Some(Screen::Pause(state)) = self.stack.last_mut() {
                    state.confirm_quit = false;
                }
                ScreenOutcome::None
            }
        }
    }

    fn pointer_click_slot(&mut self, x: f32, y: f32, is_load: bool) -> ScreenOutcome {
        let mut close = false;
        let scale = self.text_scale;
        let action = {
            let Some(screen) = self.stack.last_mut() else {
                return ScreenOutcome::None;
            };
            let state = match screen {
                Screen::LoadGame(state) | Screen::SaveGame(state) => state,
                _ => return ScreenOutcome::None,
            };
            let back_rect = back_button_rect(scale);
            if state.name_entry.is_some() {
                if back_rect.contains(x, y) {
                    state.cancel_name_entry();
                }
                SlotActionLocal::None
            } else if state.overwrite.is_some() {
                if overwrite_yes_rect(scale).contains(x, y) {
                    if let Some(overwrite) = state.overwrite.as_mut() {
                        overwrite.yes_selected = true;
                    }
                    confirm_slot_prompt(state, is_load)
                } else if overwrite_no_rect(scale).contains(x, y) {
                    state.overwrite = None;
                    state.pending_name = None;
                    SlotActionLocal::None
                } else if back_rect.contains(x, y) {
                    state.overwrite = None;
                    state.pending_name = None;
                    SlotActionLocal::None
                } else {
                    SlotActionLocal::None
                }
            } else if back_rect.contains(x, y) {
                close = true;
                SlotActionLocal::None
            } else if let Some(index) = state.row_at_point_scaled(x, y, scale) {
                state.selected = index;
                state.hovered = Some(index);
                activate_slot_state(state, is_load)
            } else {
                SlotActionLocal::None
            }
        };
        if close {
            self.stack.pop();
            return ScreenOutcome::Closed;
        }
        match action {
            SlotActionLocal::None => ScreenOutcome::None,
            SlotActionLocal::Load(slot) => ScreenOutcome::LoadSlot(slot),
            SlotActionLocal::Save(slot) => ScreenOutcome::SaveSlot(slot),
            SlotActionLocal::Message(title, body) => {
                self.push_message(title, body);
                ScreenOutcome::None
            }
        }
    }
}

enum SlotActionLocal {
    None,
    Load(i32),
    Save(i32),
    Message(String, String),
}

/// Confirm the open Yes/No prompt. Load validates again before emitting;
/// save keeps the submitted pending name for the caller to take.
fn confirm_slot_prompt(state: &mut SlotListState, is_load: bool) -> SlotActionLocal {
    let Some(confirm) = state.overwrite.take() else {
        return SlotActionLocal::None;
    };
    if !confirm.yes_selected {
        state.pending_name = None;
        return SlotActionLocal::None;
    }
    if is_load {
        let Some(info) = state
            .slots
            .iter()
            .find(|info| info.slot == confirm.slot)
            .cloned()
        else {
            state.pending_name = None;
            return SlotActionLocal::Message(
                "Error loading game!".to_owned(),
                format!("slot {}: missing save slot", confirm.slot),
            );
        };
        if info.is_valid() {
            SlotActionLocal::Load(info.slot)
        } else {
            state.pending_name = None;
            SlotActionLocal::Message(
                "Error loading game!".to_owned(),
                format!("{}: {}", info.slot_label(), info.error_text()),
            )
        }
    } else {
        SlotActionLocal::Save(confirm.slot)
    }
}

fn activate_slot_state(state: &mut SlotListState, is_load: bool) -> SlotActionLocal {
    let Some(slot_info) = state.selected_slot().cloned() else {
        return SlotActionLocal::None;
    };
    if is_load {
        if !slot_info.is_valid() {
            state.pending_name = None;
            return SlotActionLocal::Message(
                "Error loading game!".to_owned(),
                format!("{}: {}", slot_info.slot_label(), slot_info.error_text()),
            );
        }
        state.pending_name = None;
        state.overwrite = Some(OverwriteState {
            slot: slot_info.slot,
            yes_selected: true,
        });
        SlotActionLocal::None
    } else {
        state.overwrite = None;
        state.pending_name = None;
        state.status_line = None;
        state.name_entry = Some(SlotNameEntryState::new(slot_info.slot));
        SlotActionLocal::None
    }
}
