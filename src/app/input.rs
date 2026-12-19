//! Action-based input mapping for the windowed game loop (QoL first batch).
//!
//! Default bindings follow the manual where it specifies a key: arrows/WASD
//! for menu and movement, Enter to confirm, Escape/Backspace for screen back,
//! Space for speech skip and panel back, F5/F6 for save/load screens, Escape
//! for options, and digits/numpad keys for choices. Shared keys are resolved
//! by `screen_shortcut_for_actions` and `screen_input_for_actions`. Optional
//! rebinding loads from the documented `[qol.bindings]` table (stored in the
//! preserved `[qol]` extra map) only when `qol.key_rebinding` is true.
//! Replay and headless paths never read this module.
//!
//! Mouse helpers provide pure sensitivity/invert math and pointer-capture
//! state transitions. Pointer capture is active only while the option is on,
//! the window is focused, the game is unpaused, and the right mouse button is
//! dragging the camera.

use std::collections::{BTreeMap, HashSet};

use winit::keyboard::KeyCode;

use crate::config::QolSection;

/// Logical input action consumed by the window loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputAction {
    /// Main-menu selection up.
    MenuUp,
    /// Main-menu selection down.
    MenuDown,
    /// Main-menu left/right (quit prompt toggle).
    MenuLeft,
    /// Main-menu right.
    MenuRight,
    /// Confirm/activate.
    Confirm,
    /// Cancel/back.
    Back,
    /// Pause toggle.
    Pause,
    /// Pause prompt Yes (save and quit).
    PauseYes,
    /// Pause prompt No (resume).
    PauseNo,
    /// Toggle pause prompt Yes/No.
    PauseToggle,
    /// Skip the active dialogue speech line.
    SkipSpeech,
    /// Move left.
    MoveLeft,
    /// Move right.
    MoveRight,
    /// Move up.
    MoveUp,
    /// Move down.
    MoveDown,
    /// Attack the nearest living character in range (also left click).
    Attack,
    /// Talk/interact with the nearest living character, object, container,
    /// door, or loose item in range.
    Interact,
    /// Examine the nearest interactable target in range.
    Examine,
    /// Take all items from the currently searched container.
    TakeAll,
    /// Use a matching key on the nearest locked door.
    UseKey,
    /// Drop the first backpack item at the player's position.
    Drop,
    /// Toggle the windowed inventory overlay.
    ToggleInventory,
    /// Toggle the read-only journal/quest log overlay.
    ToggleJournal,
    /// Cycle the view-only inventory category filter.
    InventoryFilterCycle,
    /// Equip the selected inventory item (weapon to held, armor/ring to slot).
    InventoryEquip,
    /// Unequip the selected inventory item from its slot or hand pointer.
    InventoryUnequip,
    /// Drop the selected inventory item to the current map.
    InventoryDrop,
    /// Examine the selected inventory item (mark examined and show description).
    InventoryExamine,
    /// Save to the current slot (or auto slot).
    Save,
    /// Save to the dedicated QoL quicksave slot.
    Quicksave,
    /// Load from the dedicated QoL quicksave slot.
    Quickload,
    /// Toggle the dialogue history overlay.
    ToggleDialogueLog,
    /// Select dialogue choice row `0..=8` (keys 1..=9).
    ChoiceRow(u8),
    /// Hold to run while moving (left or right Shift).
    Run,
    /// Toggle always-run (CapsLock).
    ToggleAlwaysRun,
    /// Zoom the camera on the player while held.
    ZoomCamera,
    /// Skip the entire active cutscene (`.`).
    SkipCutscene,
    /// Select the potions/scrolls sidebar category.
    SelectPotionsScrolls,
    /// Select the magic-books sidebar category.
    SelectMagicBooks,
    /// Select the ranged-weapons sidebar category.
    SelectRangedWeapons,
    /// Select the melee-weapons sidebar category.
    SelectMeleeWeapons,
    /// Select the food sidebar category.
    SelectFood,
    /// Select the miscellaneous sidebar category.
    SelectMiscellaneous,
    /// Cycle objects forward within the active sidebar category.
    CycleActionForward,
    /// Cycle objects backward within the active sidebar category.
    CycleActionBackward,
    /// Activate one of the five action slots (`0..=4`, top to bottom).
    ActivateActionSlot(u8),
    /// Activate one of the ten combo buttons (`0..=9`, keys 1..9 then 0).
    ActivateCombo(u8),
    /// Spin the camera left around the player.
    CameraSpinLeft,
    /// Spin the camera right around the player.
    CameraSpinRight,
    /// Place the camera in front of the character.
    CameraFront,
    /// Place the camera behind the character.
    CameraBehind,
    /// Adjust gamma correction (F2/F3; direction unspecified by the manual).
    AdjustGamma,
    /// Cancel the current combat target.
    TargetCancel,
    /// Target the nearest combat enemy.
    TargetNearest,
    /// Cycle the combat target to an enemy on the left.
    TargetLeft,
    /// Cycle the combat target to an enemy on the right.
    TargetRight,
    /// Open or toggle the character panel.
    ToggleCharacter,
    /// Open or toggle the combo panel.
    ToggleCombo,
    /// Open the save-game screen (not a direct quicksave).
    OpenSaveScreen,
    /// Open the load-game screen.
    OpenLoadScreen,
    /// Open the options screen (Escape).
    OpenOptions,
    /// Return from an open panel to gameplay (Space while a panel is open).
    PanelBack,
}

/// Whether a logical action has a live consumer or is intentionally
/// unsupported in this build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionSupport {
    /// A live window, screen, dialogue, or session handler consumes the action.
    Handled(&'static str),
    /// The action stays bound for forward compatibility but has no backing
    /// system yet; the window reports this instead of silently ignoring it.
    Unsupported(&'static str),
}

impl ActionSupport {
    /// True when the action has a live consumer.
    pub const fn is_handled(self) -> bool {
        matches!(self, Self::Handled(_))
    }

    /// Explanatory text for audit reports and status messages.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Handled(reason) | Self::Unsupported(reason) => reason,
        }
    }
}

impl InputAction {
    /// Support status for this action in the current tree.
    ///
    /// Every action in [`InputAction::all`] must return explicitly classified
    /// support so no bound key is silently ignored.
    pub const fn support_status(self) -> ActionSupport {
        match self {
            Self::MenuUp
            | Self::MenuDown
            | Self::MenuLeft
            | Self::MenuRight
            | Self::Confirm
            | Self::Back
            | Self::Pause
            | Self::PauseYes
            | Self::PauseNo
            | Self::PauseToggle
            | Self::ChoiceRow(_) => ActionSupport::Handled("menus, dialogue, or screen stack"),
            Self::SkipSpeech => ActionSupport::Handled("dialogue speech skip"),
            Self::SkipCutscene => ActionSupport::Handled("scripted cutscene skip"),
            Self::MoveLeft
            | Self::MoveRight
            | Self::MoveUp
            | Self::MoveDown
            | Self::Run
            | Self::ToggleAlwaysRun => ActionSupport::Handled("windowed movement and run state"),
            Self::Attack
            | Self::Interact
            | Self::Examine
            | Self::TakeAll
            | Self::UseKey
            | Self::Drop => ActionSupport::Handled("world interaction and combat"),
            Self::ToggleInventory
            | Self::ToggleJournal
            | Self::InventoryFilterCycle
            | Self::InventoryEquip
            | Self::InventoryUnequip
            | Self::InventoryDrop
            | Self::InventoryExamine => ActionSupport::Handled("inventory and journal screens"),
            Self::Save
            | Self::Quicksave
            | Self::Quickload
            | Self::OpenSaveScreen
            | Self::OpenLoadScreen => ActionSupport::Handled("save/load systems"),
            Self::ToggleDialogueLog => ActionSupport::Handled("dialogue history overlay"),
            Self::ZoomCamera
            | Self::CameraSpinLeft
            | Self::CameraSpinRight
            | Self::CameraFront
            | Self::CameraBehind => ActionSupport::Handled("camera arbiter controls"),
            Self::AdjustGamma => ActionSupport::Handled("present gamma control"),
            Self::TargetCancel | Self::TargetNearest | Self::TargetLeft | Self::TargetRight => {
                ActionSupport::Handled("combat target selection")
            }
            Self::OpenOptions | Self::PanelBack => ActionSupport::Handled("screen stack routing"),
            Self::ToggleCharacter => {
                ActionSupport::Handled("character panel and advancement spending")
            }
            Self::ToggleCombo => ActionSupport::Handled("combo editor panel"),
            Self::SelectPotionsScrolls
            | Self::SelectMagicBooks
            | Self::SelectRangedWeapons
            | Self::SelectMeleeWeapons
            | Self::SelectFood
            | Self::SelectMiscellaneous
            | Self::CycleActionForward
            | Self::CycleActionBackward
            | Self::ActivateActionSlot(_)
            | Self::ActivateCombo(_) => {
                ActionSupport::Handled("action sidebar and combo execution")
            }
        }
    }

    /// All actions in stable order, including choice rows `1..=9`.
    pub fn all() -> Vec<Self> {
        let mut actions = vec![
            Self::MenuUp,
            Self::MenuDown,
            Self::MenuLeft,
            Self::MenuRight,
            Self::Confirm,
            Self::Back,
            Self::Pause,
            Self::PauseYes,
            Self::PauseNo,
            Self::PauseToggle,
            Self::SkipSpeech,
            Self::MoveLeft,
            Self::MoveRight,
            Self::MoveUp,
            Self::MoveDown,
            Self::Attack,
            Self::Interact,
            Self::Examine,
            Self::TakeAll,
            Self::UseKey,
            Self::Drop,
            Self::ToggleInventory,
            Self::ToggleJournal,
            Self::InventoryFilterCycle,
            Self::InventoryEquip,
            Self::InventoryUnequip,
            Self::InventoryDrop,
            Self::InventoryExamine,
            Self::Save,
            Self::Quicksave,
            Self::Quickload,
            Self::ToggleDialogueLog,
        ];
        actions.extend((0..9u8).map(Self::ChoiceRow));
        actions.extend([
            Self::Run,
            Self::ToggleAlwaysRun,
            Self::ZoomCamera,
            Self::SkipCutscene,
            Self::SelectPotionsScrolls,
            Self::SelectMagicBooks,
            Self::SelectRangedWeapons,
            Self::SelectMeleeWeapons,
            Self::SelectFood,
            Self::SelectMiscellaneous,
            Self::CycleActionForward,
            Self::CycleActionBackward,
        ]);
        actions.extend((0..5u8).map(Self::ActivateActionSlot));
        actions.extend((0..10u8).map(Self::ActivateCombo));
        actions.extend([
            Self::CameraSpinLeft,
            Self::CameraSpinRight,
            Self::CameraFront,
            Self::CameraBehind,
            Self::AdjustGamma,
            Self::TargetCancel,
            Self::TargetNearest,
            Self::TargetLeft,
            Self::TargetRight,
            Self::ToggleCharacter,
            Self::ToggleCombo,
            Self::OpenSaveScreen,
            Self::OpenLoadScreen,
            Self::OpenOptions,
            Self::PanelBack,
        ]);
        actions
    }

    /// Stable configuration name for this action.
    pub fn name(self) -> String {
        match self {
            Self::MenuUp => "menu_up".to_owned(),
            Self::MenuDown => "menu_down".to_owned(),
            Self::MenuLeft => "menu_left".to_owned(),
            Self::MenuRight => "menu_right".to_owned(),
            Self::Confirm => "confirm".to_owned(),
            Self::Back => "back".to_owned(),
            Self::Pause => "pause".to_owned(),
            Self::PauseYes => "pause_yes".to_owned(),
            Self::PauseNo => "pause_no".to_owned(),
            Self::PauseToggle => "pause_toggle".to_owned(),
            Self::SkipSpeech => "skip_speech".to_owned(),
            Self::MoveLeft => "move_left".to_owned(),
            Self::MoveRight => "move_right".to_owned(),
            Self::MoveUp => "move_up".to_owned(),
            Self::MoveDown => "move_down".to_owned(),
            Self::Attack => "attack".to_owned(),
            Self::Interact => "interact".to_owned(),
            Self::Examine => "examine".to_owned(),
            Self::TakeAll => "take_all".to_owned(),
            Self::UseKey => "use_key".to_owned(),
            Self::Drop => "drop".to_owned(),
            Self::ToggleInventory => "toggle_inventory".to_owned(),
            Self::ToggleJournal => "toggle_journal".to_owned(),
            Self::InventoryFilterCycle => "inventory_filter_cycle".to_owned(),
            Self::InventoryEquip => "inventory_equip".to_owned(),
            Self::InventoryUnequip => "inventory_unequip".to_owned(),
            Self::InventoryDrop => "inventory_drop".to_owned(),
            Self::InventoryExamine => "inventory_examine".to_owned(),
            Self::Save => "save".to_owned(),
            Self::Quicksave => "quicksave".to_owned(),
            Self::Quickload => "quickload".to_owned(),
            Self::ToggleDialogueLog => "toggle_dialogue_log".to_owned(),
            Self::ChoiceRow(row) => format!("choice_{}", row + 1),
            Self::Run => "run".to_owned(),
            Self::ToggleAlwaysRun => "toggle_always_run".to_owned(),
            Self::ZoomCamera => "zoom_camera".to_owned(),
            Self::SkipCutscene => "skip_cutscene".to_owned(),
            Self::SelectPotionsScrolls => "select_potions_scrolls".to_owned(),
            Self::SelectMagicBooks => "select_magic_books".to_owned(),
            Self::SelectRangedWeapons => "select_ranged_weapons".to_owned(),
            Self::SelectMeleeWeapons => "select_melee_weapons".to_owned(),
            Self::SelectFood => "select_food".to_owned(),
            Self::SelectMiscellaneous => "select_miscellaneous".to_owned(),
            Self::CycleActionForward => "cycle_action_forward".to_owned(),
            Self::CycleActionBackward => "cycle_action_backward".to_owned(),
            Self::ActivateActionSlot(slot) => format!("action_slot_{}", slot + 1),
            Self::ActivateCombo(button) => format!("combo_{}", button + 1),
            Self::CameraSpinLeft => "camera_spin_left".to_owned(),
            Self::CameraSpinRight => "camera_spin_right".to_owned(),
            Self::CameraFront => "camera_front".to_owned(),
            Self::CameraBehind => "camera_behind".to_owned(),
            Self::AdjustGamma => "adjust_gamma".to_owned(),
            Self::TargetCancel => "target_cancel".to_owned(),
            Self::TargetNearest => "target_nearest".to_owned(),
            Self::TargetLeft => "target_left".to_owned(),
            Self::TargetRight => "target_right".to_owned(),
            Self::ToggleCharacter => "toggle_character".to_owned(),
            Self::ToggleCombo => "toggle_combo".to_owned(),
            Self::OpenSaveScreen => "open_save_screen".to_owned(),
            Self::OpenLoadScreen => "open_load_screen".to_owned(),
            Self::OpenOptions => "open_options".to_owned(),
            Self::PanelBack => "panel_back".to_owned(),
        }
    }

    /// Parse an action name from `[qol.bindings]`.
    pub fn parse_name(name: &str) -> Option<Self> {
        let normalized = name.trim().to_ascii_lowercase();
        let action = match normalized.as_str() {
            "menu_up" | "up" => Self::MenuUp,
            "menu_down" | "down" => Self::MenuDown,
            "menu_left" | "left" => Self::MenuLeft,
            "menu_right" | "right" => Self::MenuRight,
            "confirm" | "accept" => Self::Confirm,
            "back" | "cancel" => Self::Back,
            "pause" => Self::Pause,
            "pause_yes" | "quit_yes" => Self::PauseYes,
            "pause_no" | "quit_no" => Self::PauseNo,
            "pause_toggle" => Self::PauseToggle,
            "skip_speech" | "skip" => Self::SkipSpeech,
            "move_left" | "left_move" => Self::MoveLeft,
            "move_right" | "right_move" => Self::MoveRight,
            "move_up" | "up_move" => Self::MoveUp,
            "move_down" | "down_move" => Self::MoveDown,
            "attack" | "attack_nearest" => Self::Attack,
            "interact" | "talk" | "use" => Self::Interact,
            "examine" | "examine_nearest" | "inspect" => Self::Examine,
            "take_all" | "takeall" | "loot" => Self::TakeAll,
            "use_key" | "unlock" | "unlock_door" => Self::UseKey,
            "drop" | "drop_item" => Self::Drop,
            "toggle_inventory" | "inventory" => Self::ToggleInventory,
            "toggle_journal" | "journal" | "quest_log" => Self::ToggleJournal,
            "inventory_filter_cycle" | "cycle_inventory_filter" => Self::InventoryFilterCycle,
            "inventory_equip" | "equip_selected" => Self::InventoryEquip,
            "inventory_unequip" | "unequip_selected" => Self::InventoryUnequip,
            "inventory_drop" | "drop_selected" => Self::InventoryDrop,
            "inventory_examine" | "examine_selected" => Self::InventoryExamine,
            "save" => Self::Save,
            "quicksave" | "quick_save" => Self::Quicksave,
            "quickload" | "quick_load" => Self::Quickload,
            "toggle_dialogue_log" | "dialogue_log" => Self::ToggleDialogueLog,
            "run" | "hold_run" | "sprint" => Self::Run,
            "toggle_always_run" | "always_run" => Self::ToggleAlwaysRun,
            "zoom_camera" | "zoom" => Self::ZoomCamera,
            "skip_cutscene" | "skip_entire_cutscene" => Self::SkipCutscene,
            "select_potions_scrolls" | "potions_scrolls" | "select_potions" => {
                Self::SelectPotionsScrolls
            }
            "select_magic_books" | "magic_books" | "select_spells" => Self::SelectMagicBooks,
            "select_ranged_weapons" | "ranged_weapons" => Self::SelectRangedWeapons,
            "select_melee_weapons" | "melee_weapons" => Self::SelectMeleeWeapons,
            "select_food" | "food" => Self::SelectFood,
            "select_miscellaneous" | "miscellaneous" | "select_misc" => Self::SelectMiscellaneous,
            "cycle_action_forward" | "cycle_forward" | "cycle_items_forward" => {
                Self::CycleActionForward
            }
            "cycle_action_backward" | "cycle_backward" | "cycle_items_backward" => {
                Self::CycleActionBackward
            }
            "camera_spin_left" | "camera_left" => Self::CameraSpinLeft,
            "camera_spin_right" | "camera_right" => Self::CameraSpinRight,
            "camera_front" | "camera_front_of_character" => Self::CameraFront,
            "camera_behind" | "camera_behind_character" => Self::CameraBehind,
            "adjust_gamma" | "gamma" | "gamma_correction" => Self::AdjustGamma,
            "target_cancel" | "cancel_target" => Self::TargetCancel,
            "target_nearest" | "nearest_enemy" | "target_closest" => Self::TargetNearest,
            "target_left" | "target_enemy_left" => Self::TargetLeft,
            "target_right" | "target_enemy_right" => Self::TargetRight,
            "toggle_character" | "character" | "character_screen" => Self::ToggleCharacter,
            "toggle_combo" | "combo" | "combo_screen" | "combo_editor" => Self::ToggleCombo,
            "open_save_screen" | "save_screen" | "save_game_screen" => Self::OpenSaveScreen,
            "open_load_screen" | "load_screen" | "load_game_screen" => Self::OpenLoadScreen,
            "open_options" | "options" | "options_screen" => Self::OpenOptions,
            "panel_back" | "back_to_game" | "close_panel" => Self::PanelBack,
            other => {
                if let Some(slot) = other
                    .strip_prefix("action_slot_")
                    .or_else(|| other.strip_prefix("slot_"))
                    .and_then(|suffix| suffix.parse::<u8>().ok())
                    .filter(|slot| (1..=5).contains(slot))
                {
                    return Some(Self::ActivateActionSlot(slot - 1));
                }
                if let Some(button) = other
                    .strip_prefix("combo_")
                    .and_then(|suffix| suffix.parse::<u8>().ok())
                {
                    if (1..=10).contains(&button) {
                        return Some(Self::ActivateCombo(button - 1));
                    }
                    if button == 0 {
                        return Some(Self::ActivateCombo(9));
                    }
                }
                let row = other
                    .strip_prefix("choice_")
                    .or_else(|| other.strip_prefix("choice_row_"))
                    .or_else(|| other.strip_prefix("choice"))
                    .and_then(|suffix| suffix.parse::<u8>().ok())
                    .filter(|row| (1..=9).contains(row))?;
                Self::ChoiceRow(row - 1)
            }
        };
        Some(action)
    }
}

/// Physical-key binding map for logical actions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingMap {
    bindings: BTreeMap<InputAction, Vec<KeyCode>>,
}

impl Default for BindingMap {
    fn default() -> Self {
        Self::original()
    }
}

impl BindingMap {
    /// Original hard-coded controls.
    pub fn original() -> Self {
        let mut map = Self {
            bindings: BTreeMap::new(),
        };
        map.bind(InputAction::MenuUp, KeyCode::ArrowUp);
        map.add_binding(InputAction::MenuUp, KeyCode::KeyW);
        map.bind(InputAction::MenuDown, KeyCode::ArrowDown);
        map.add_binding(InputAction::MenuDown, KeyCode::KeyS);
        map.bind(InputAction::MenuLeft, KeyCode::ArrowLeft);
        map.add_binding(InputAction::MenuLeft, KeyCode::KeyA);
        map.bind(InputAction::MenuRight, KeyCode::ArrowRight);
        map.add_binding(InputAction::MenuRight, KeyCode::KeyD);
        map.bind(InputAction::Confirm, KeyCode::Enter);
        map.add_binding(InputAction::Confirm, KeyCode::NumpadEnter);
        map.bind(InputAction::Back, KeyCode::Escape);
        map.add_binding(InputAction::Back, KeyCode::Backspace);
        // Preview convenience pause key. The manual assigns Escape to the
        // options screen, so Pause does not also claim Escape.
        map.bind(InputAction::Pause, KeyCode::KeyP);
        map.bind(InputAction::PauseYes, KeyCode::KeyY);
        map.bind(InputAction::PauseNo, KeyCode::KeyN);
        for key in [
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::Tab,
        ] {
            map.bind(InputAction::PauseToggle, key);
        }
        map.bind(InputAction::SkipSpeech, KeyCode::Space);
        map.bind(InputAction::MoveLeft, KeyCode::ArrowLeft);
        map.add_binding(InputAction::MoveLeft, KeyCode::KeyA);
        map.bind(InputAction::MoveRight, KeyCode::ArrowRight);
        map.add_binding(InputAction::MoveRight, KeyCode::KeyD);
        map.bind(InputAction::MoveUp, KeyCode::ArrowUp);
        map.add_binding(InputAction::MoveUp, KeyCode::KeyW);
        map.bind(InputAction::MoveDown, KeyCode::ArrowDown);
        map.add_binding(InputAction::MoveDown, KeyCode::KeyS);
        map.bind(InputAction::Attack, KeyCode::KeyF);
        map.bind(InputAction::Interact, KeyCode::KeyE);
        map.bind(InputAction::Examine, KeyCode::KeyX);
        map.bind(InputAction::TakeAll, KeyCode::KeyG);
        map.bind(InputAction::UseKey, KeyCode::KeyQ);
        map.bind(InputAction::Drop, KeyCode::KeyB);
        map.bind(InputAction::ToggleInventory, KeyCode::KeyI);
        map.bind(InputAction::ToggleJournal, KeyCode::KeyJ);
        map.bind(InputAction::InventoryFilterCycle, KeyCode::KeyF);
        map.bind(InputAction::InventoryEquip, KeyCode::KeyE);
        map.bind(InputAction::InventoryUnequip, KeyCode::KeyU);
        map.bind(InputAction::InventoryDrop, KeyCode::KeyG);
        map.bind(InputAction::InventoryExamine, KeyCode::KeyX);
        // Manual defaults: F5 opens the save screen and F6 opens the load
        // screen. Direct Save and Quicksave remain as actions for explicit
        // `[qol.bindings]` rebinding but do not shadow the manual keys.
        map.bind(InputAction::Quickload, KeyCode::F9);
        map.bind(InputAction::ToggleDialogueLog, KeyCode::KeyL);
        let rows = [
            (0u8, KeyCode::Digit1, KeyCode::Numpad1),
            (1u8, KeyCode::Digit2, KeyCode::Numpad2),
            (2u8, KeyCode::Digit3, KeyCode::Numpad3),
            (3u8, KeyCode::Digit4, KeyCode::Numpad4),
            (4u8, KeyCode::Digit5, KeyCode::Numpad5),
            (5u8, KeyCode::Digit6, KeyCode::Numpad6),
            (6u8, KeyCode::Digit7, KeyCode::Numpad7),
            (7u8, KeyCode::Digit8, KeyCode::Numpad8),
            (8u8, KeyCode::Digit9, KeyCode::Numpad9),
        ];
        for (row, digit, numpad) in rows {
            map.bind(InputAction::ChoiceRow(row), digit);
            map.add_binding(InputAction::ChoiceRow(row), numpad);
        }

        // Manual general, action, camera, and panel shortcuts. Space maps to
        // both SkipSpeech and PanelBack and is resolved by context
        // (`screen_shortcut_for_actions`). W/E/Q double as action slots and
        // gameplay movement/interaction; the window selects the live context.
        map.bind(InputAction::Run, KeyCode::ShiftLeft);
        map.add_binding(InputAction::Run, KeyCode::ShiftRight);
        map.bind(InputAction::ToggleAlwaysRun, KeyCode::CapsLock);
        map.bind(InputAction::ZoomCamera, KeyCode::KeyZ);
        map.bind(InputAction::SkipCutscene, KeyCode::Period);

        map.bind(InputAction::SelectPotionsScrolls, KeyCode::Insert);
        map.bind(InputAction::SelectMagicBooks, KeyCode::Home);
        map.bind(InputAction::SelectRangedWeapons, KeyCode::PageUp);
        map.bind(InputAction::SelectMeleeWeapons, KeyCode::Delete);
        map.bind(InputAction::SelectFood, KeyCode::End);
        map.bind(InputAction::SelectMiscellaneous, KeyCode::PageDown);
        map.bind(InputAction::CycleActionForward, KeyCode::Equal);
        map.bind(InputAction::CycleActionBackward, KeyCode::Minus);
        for (slot, key) in [
            KeyCode::KeyQ,
            KeyCode::KeyW,
            KeyCode::KeyE,
            KeyCode::KeyR,
            KeyCode::KeyT,
        ]
        .into_iter()
        .enumerate()
        {
            map.bind(InputAction::ActivateActionSlot(slot as u8), key);
        }
        for (button, key) in [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
            KeyCode::Digit0,
        ]
        .into_iter()
        .enumerate()
        {
            map.bind(InputAction::ActivateCombo(button as u8), key);
        }

        map.bind(InputAction::CameraSpinLeft, KeyCode::Numpad4);
        map.bind(InputAction::CameraSpinRight, KeyCode::Numpad6);
        map.bind(InputAction::CameraFront, KeyCode::Numpad8);
        map.bind(InputAction::CameraBehind, KeyCode::Numpad2);
        map.bind(InputAction::AdjustGamma, KeyCode::F2);
        map.add_binding(InputAction::AdjustGamma, KeyCode::F3);

        map.bind(InputAction::ToggleCharacter, KeyCode::KeyC);
        map.bind(InputAction::ToggleCombo, KeyCode::KeyM);
        map.bind(InputAction::OpenSaveScreen, KeyCode::F5);
        map.bind(InputAction::OpenLoadScreen, KeyCode::F6);
        map.bind(InputAction::OpenOptions, KeyCode::Escape);
        map.bind(InputAction::PanelBack, KeyCode::Space);

        // Combat target arrows are intentionally unbound here: pages 12 and
        // 18 of the manual contradict each other for Up/Down. Callers choose a
        // documented mapping with `apply_target_arrow_policy`.
        map
    }

    /// Keys bound to `action`.
    pub fn keys_for(&self, action: InputAction) -> &[KeyCode] {
        self.bindings.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    /// True when `key` is bound to `action`.
    pub fn is_bound(&self, action: InputAction, key: KeyCode) -> bool {
        self.keys_for(action).contains(&key)
    }

    /// All actions bound to `key`, in stable action order.
    pub fn actions_for_key(&self, key: KeyCode) -> Vec<InputAction> {
        self.bindings
            .iter()
            .filter(|(_, keys)| keys.contains(&key))
            .map(|(action, _)| *action)
            .collect()
    }

    /// Replace all keys for `action` with `key`.
    pub fn bind(&mut self, action: InputAction, key: KeyCode) {
        self.bindings.insert(action, vec![key]);
    }

    /// Add a key to `action` without removing existing keys.
    pub fn add_binding(&mut self, action: InputAction, key: KeyCode) {
        let keys = self.bindings.entry(action).or_default();
        if !keys.contains(&key) {
            keys.push(key);
        }
    }

    /// Reset every action to the original hard-coded binding.
    pub fn reset_defaults(&mut self) {
        *self = Self::original();
    }

    /// Add the combat target-arrow bindings for an explicitly selected manual
    /// mapping. The manual contradicts itself on Up/Down, so [`Self::original`]
    /// does not guess; movement/menu bindings on the arrow keys are preserved
    /// and the target actions are added alongside them.
    pub fn apply_target_arrow_policy(&mut self, policy: TargetArrowPolicy) {
        for key in [
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ] {
            if let Some(action) = policy.action_for(key) {
                self.add_binding(action, key);
            }
        }
    }

    /// Other actions currently bound to `key`.
    pub fn conflicts(&self, action: InputAction, key: KeyCode) -> Vec<InputAction> {
        self.actions_for_key(key)
            .into_iter()
            .filter(|candidate| *candidate != action)
            .collect()
    }

    /// Apply bindings from a `[qol.bindings]` table. Each key is an action name
    /// (for example `confirm` or `choice_1`) and each value is a key name or
    /// array of key names (for example `"Space"` or `["ArrowUp", "W"]`).
    /// Returns human-readable warnings for unknown actions/keys.
    pub fn apply_custom_table(&mut self, table: &toml::Table) -> Vec<String> {
        let mut warnings = Vec::new();
        for (action_name, value) in table {
            let Some(action) = InputAction::parse_name(action_name) else {
                warnings.push(format!(
                    "qol.bindings: unknown action '{action_name}' ignored"
                ));
                continue;
            };
            let key_names: Vec<String> = match value {
                toml::Value::String(name) => vec![name.clone()],
                toml::Value::Array(items) => items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect(),
                _ => {
                    warnings.push(format!(
                        "qol.bindings.{action_name}: expected a key name or array of key names"
                    ));
                    continue;
                }
            };
            let mut keys = Vec::new();
            for key_name in key_names {
                match parse_key_name(&key_name) {
                    Some(key) => keys.push(key),
                    None => warnings.push(format!(
                        "qol.bindings.{action_name}: unknown key '{key_name}' ignored"
                    )),
                }
            }
            if keys.is_empty() {
                warnings.push(format!(
                    "qol.bindings.{action_name}: no valid keys; keeping default binding"
                ));
                continue;
            }
            self.bindings.insert(action, keys);
        }
        warnings
    }

    /// Build the binding map from a resolved `[qol]` section. Custom bindings
    /// are loaded from `[qol.bindings]` only when `qol.key_rebinding` is true;
    /// with the default `false` the original bindings are always used.
    pub fn from_qol(qol: &QolSection) -> (Self, Vec<String>) {
        let mut map = Self::original();
        let mut warnings = Vec::new();
        if qol.key_rebinding {
            match qol.extra.get("bindings") {
                Some(toml::Value::Table(table)) => {
                    warnings.extend(map.apply_custom_table(table));
                }
                Some(_) => warnings
                    .push("qol.bindings: expected a table of action = key bindings".to_owned()),
                None => {}
            }
        }
        (map, warnings)
    }

    /// Resolve held movement keys into raw input `(right, down)`.
    ///
    /// `MoveLeft`/`MoveRight` produce `-1`/`+1` on the first component.
    /// `MoveUp`/`MoveDown` produce `-1`/`+1` on the second component.
    /// Opposite keys cancel to zero.
    pub fn movement_input(&self, held_keys: &HashSet<KeyCode>) -> (f32, f32) {
        let mut left = false;
        let mut right = false;
        let mut up = false;
        let mut down = false;
        for &key in held_keys {
            if self.is_bound(InputAction::MoveLeft, key) {
                left = true;
            }
            if self.is_bound(InputAction::MoveRight, key) {
                right = true;
            }
            if self.is_bound(InputAction::MoveUp, key) {
                up = true;
            }
            if self.is_bound(InputAction::MoveDown, key) {
                down = true;
            }
        }
        let dx = (if right { 1.0f32 } else { 0.0 }) - (if left { 1.0f32 } else { 0.0 });
        let dy = (if down { 1.0f32 } else { 0.0 }) - (if up { 1.0f32 } else { 0.0 });
        (dx, dy)
    }
}

/// Contextual priority for the manual `Q/W/E/R/T` action slots when a key is
/// shared with an existing gameplay binding.
///
/// - `Q` (slot 0) has no movement conflict, so a ready action wins.
/// - `W` (slot 1) keeps movement priority unless a combat target is selected.
/// - `E` (slot 2) keeps interact priority when a nearby world target exists.
/// - `R`/`T` (slots 3/4) have no conflicting gameplay binding.
pub const fn action_slot_takes_priority(
    slot: usize,
    slot_ready: bool,
    has_combat_target: bool,
    has_world_target: bool,
) -> bool {
    if !slot_ready || slot >= 5 {
        return false;
    }
    match slot {
        0 => true,
        1 => has_combat_target,
        2 => !has_world_target,
        _ => true,
    }
}

/// Which printed source to follow for the contradictory combat target arrows.
///
/// - [`TargetArrowPolicy::ShortcutTable`] follows the printed shortcut table
///   on page 12: Up cancels the target, Down selects the nearest enemy.
/// - [`TargetArrowPolicy::CombatProse`] follows the combat chapter prose on
///   page 18: Up selects the nearest enemy, Down cancels the target.
///
/// Left/Right always cycle the target to the left/right enemy. The original
/// executable behavior is not yet captured. [`Self::DEFAULT`] follows the
/// page-12 shortcut table because the manual quick-start route also says to
/// press Down Arrow to target the brigand. `BindingMap::original` still leaves
/// target arrows unbound so callers choose the policy explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetArrowPolicy {
    /// Printed shortcut table (page 12).
    ShortcutTable,
    /// Printed combat chapter prose (page 18).
    CombatProse,
}

impl Default for TargetArrowPolicy {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Semantic target-arrow command from the manual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetArrowCommand {
    CancelTarget,
    NearestEnemy,
    EnemyLeft,
    EnemyRight,
}

impl TargetArrowCommand {
    /// Logical input action for this command.
    pub const fn action(self) -> InputAction {
        match self {
            Self::CancelTarget => InputAction::TargetCancel,
            Self::NearestEnemy => InputAction::TargetNearest,
            Self::EnemyLeft => InputAction::TargetLeft,
            Self::EnemyRight => InputAction::TargetRight,
        }
    }
}

impl TargetArrowPolicy {
    /// Preferred in-game policy: the printed shortcut table (page 12).
    pub const DEFAULT: Self = Self::ShortcutTable;

    /// Physical key mapped to the command under this policy.
    pub fn keys_for(self, command: TargetArrowCommand) -> &'static [KeyCode] {
        match (self, command) {
            (_, TargetArrowCommand::EnemyLeft) => &[KeyCode::ArrowLeft],
            (_, TargetArrowCommand::EnemyRight) => &[KeyCode::ArrowRight],
            (Self::ShortcutTable, TargetArrowCommand::CancelTarget) => &[KeyCode::ArrowUp],
            (Self::ShortcutTable, TargetArrowCommand::NearestEnemy) => &[KeyCode::ArrowDown],
            (Self::CombatProse, TargetArrowCommand::NearestEnemy) => &[KeyCode::ArrowUp],
            (Self::CombatProse, TargetArrowCommand::CancelTarget) => &[KeyCode::ArrowDown],
        }
    }

    /// Command for one physical arrow key under this policy.
    pub fn command_for(self, key: KeyCode) -> Option<TargetArrowCommand> {
        match key {
            KeyCode::ArrowLeft => Some(TargetArrowCommand::EnemyLeft),
            KeyCode::ArrowRight => Some(TargetArrowCommand::EnemyRight),
            KeyCode::ArrowUp => Some(match self {
                Self::ShortcutTable => TargetArrowCommand::CancelTarget,
                Self::CombatProse => TargetArrowCommand::NearestEnemy,
            }),
            KeyCode::ArrowDown => Some(match self {
                Self::ShortcutTable => TargetArrowCommand::NearestEnemy,
                Self::CombatProse => TargetArrowCommand::CancelTarget,
            }),
            _ => None,
        }
    }

    /// Logical input action for one physical arrow key under this policy.
    pub fn action_for(self, key: KeyCode) -> Option<InputAction> {
        self.command_for(key).map(TargetArrowCommand::action)
    }
}

/// Parse a human-readable key name (`Space`, `ArrowUp`, `W`, `Digit1`, `F5`,
/// `NumpadEnter`, `CapsLock`, `ShiftLeft`, `PageUp`, `Equal`, `Minus`, ...)
/// into a winit physical key code.
pub fn parse_key_name(name: &str) -> Option<KeyCode> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed == "-" {
        return Some(KeyCode::Minus);
    }
    let compact: String = trimmed
        .chars()
        .filter(|ch| !matches!(ch, ' ' | '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();
    let code = match compact.as_str() {
        "arrowup" | "up" => KeyCode::ArrowUp,
        "arrowdown" | "down" => KeyCode::ArrowDown,
        "arrowleft" | "left" => KeyCode::ArrowLeft,
        "arrowright" | "right" => KeyCode::ArrowRight,
        "enter" | "return" => KeyCode::Enter,
        "numpadenter" | "numenter" => KeyCode::NumpadEnter,
        "escape" | "esc" => KeyCode::Escape,
        "backspace" | "back" => KeyCode::Backspace,
        "space" | "spacebar" => KeyCode::Space,
        "tab" => KeyCode::Tab,
        "capslock" | "caps" => KeyCode::CapsLock,
        "shift" | "shiftleft" | "lshift" => KeyCode::ShiftLeft,
        "shiftright" | "rshift" => KeyCode::ShiftRight,
        "period" | "." | "dot" => KeyCode::Period,
        "equal" | "=" | "equals" => KeyCode::Equal,
        "minus" | "-" | "hyphen" => KeyCode::Minus,
        "insert" | "ins" => KeyCode::Insert,
        "home" => KeyCode::Home,
        "pageup" | "pgup" => KeyCode::PageUp,
        "delete" | "del" => KeyCode::Delete,
        "end" => KeyCode::End,
        "pagedown" | "pgdn" => KeyCode::PageDown,
        "f1" => KeyCode::F1,
        "f2" => KeyCode::F2,
        "f3" => KeyCode::F3,
        "f4" => KeyCode::F4,
        "f5" => KeyCode::F5,
        "f6" => KeyCode::F6,
        "f7" => KeyCode::F7,
        "f8" => KeyCode::F8,
        "f9" => KeyCode::F9,
        "f10" => KeyCode::F10,
        "f11" => KeyCode::F11,
        "f12" => KeyCode::F12,
        "digit0" | "0" => KeyCode::Digit0,
        "digit1" | "1" => KeyCode::Digit1,
        "digit2" | "2" => KeyCode::Digit2,
        "digit3" | "3" => KeyCode::Digit3,
        "digit4" | "4" => KeyCode::Digit4,
        "digit5" | "5" => KeyCode::Digit5,
        "digit6" | "6" => KeyCode::Digit6,
        "digit7" | "7" => KeyCode::Digit7,
        "digit8" | "8" => KeyCode::Digit8,
        "digit9" | "9" => KeyCode::Digit9,
        "numpad0" | "num0" => KeyCode::Numpad0,
        "numpad1" | "num1" => KeyCode::Numpad1,
        "numpad2" | "num2" => KeyCode::Numpad2,
        "numpad3" | "num3" => KeyCode::Numpad3,
        "numpad4" | "num4" => KeyCode::Numpad4,
        "numpad5" | "num5" => KeyCode::Numpad5,
        "numpad6" | "num6" => KeyCode::Numpad6,
        "numpad7" | "num7" => KeyCode::Numpad7,
        "numpad8" | "num8" => KeyCode::Numpad8,
        "numpad9" | "num9" => KeyCode::Numpad9,
        "a" | "keya" => KeyCode::KeyA,
        "b" | "keyb" => KeyCode::KeyB,
        "c" | "keyc" => KeyCode::KeyC,
        "d" | "keyd" => KeyCode::KeyD,
        "e" | "keye" => KeyCode::KeyE,
        "f" | "keyf" => KeyCode::KeyF,
        "g" | "keyg" => KeyCode::KeyG,
        "h" | "keyh" => KeyCode::KeyH,
        "i" | "keyi" => KeyCode::KeyI,
        "j" | "keyj" => KeyCode::KeyJ,
        "k" | "keyk" => KeyCode::KeyK,
        "l" | "keyl" => KeyCode::KeyL,
        "m" | "keym" => KeyCode::KeyM,
        "n" | "keyn" => KeyCode::KeyN,
        "o" | "keyo" => KeyCode::KeyO,
        "p" | "keyp" => KeyCode::KeyP,
        "q" | "keyq" => KeyCode::KeyQ,
        "r" | "keyr" => KeyCode::KeyR,
        "s" | "keys" => KeyCode::KeyS,
        "t" | "keyt" => KeyCode::KeyT,
        "u" | "keyu" => KeyCode::KeyU,
        "v" | "keyv" => KeyCode::KeyV,
        "w" | "keyw" => KeyCode::KeyW,
        "x" | "keyx" => KeyCode::KeyX,
        "y" | "keyy" => KeyCode::KeyY,
        "z" | "keyz" => KeyCode::KeyZ,
        _ => return None,
    };
    Some(code)
}

/// Mouse sensitivity and invert settings mapped from `[qol]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MouseSettings {
    /// Relative motion multiplier (`0.1..=10.0`; default `1.0`).
    pub sensitivity: f32,
    /// Invert horizontal relative motion.
    pub invert_x: bool,
    /// Invert vertical relative motion.
    pub invert_y: bool,
}

impl Default for MouseSettings {
    fn default() -> Self {
        Self {
            sensitivity: 1.0,
            invert_x: false,
            invert_y: false,
        }
    }
}

impl MouseSettings {
    /// Build sanitized mouse settings from the resolved `[qol]` section.
    pub fn from_qol(qol: &QolSection) -> Self {
        let sensitivity =
            if qol.mouse_sensitivity.is_finite() && (0.1..=10.0).contains(&qol.mouse_sensitivity) {
                qol.mouse_sensitivity
            } else {
                1.0
            };
        Self {
            sensitivity,
            invert_x: qol.invert_x,
            invert_y: qol.invert_y,
        }
    }

    /// True for the original 1.0 / non-inverted behavior.
    pub fn is_default(&self) -> bool {
        (self.sensitivity - 1.0).abs() < f32::EPSILON && !self.invert_x && !self.invert_y
    }

    /// Scale relative mouse motion by sensitivity and invert X and Y
    /// independently. Default settings return the input delta unchanged.
    pub fn apply_delta(&self, delta: (f32, f32)) -> (f32, f32) {
        let mut dx = delta.0 * self.sensitivity;
        let mut dy = delta.1 * self.sensitivity;
        if self.invert_x {
            dx = -dx;
        }
        if self.invert_y {
            dy = -dy;
        }
        (dx, dy)
    }
}

/// Pointer capture state for `qol.pointer_capture`.
///
/// Capture is active only while enabled, focused, unpaused, in game, and the
/// right mouse button is dragging the camera. With the option off (default)
/// it is never active and the window makes no cursor-grab calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerCaptureState {
    enabled: bool,
    active: bool,
}

impl PointerCaptureState {
    /// Create state with the option flag.
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            active: false,
        }
    }

    /// Whether the option is enabled.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Whether capture should currently be applied.
    pub fn active(&self) -> bool {
        self.active
    }

    /// Recompute active capture from window state and return the new value.
    pub fn update(
        &mut self,
        focused: bool,
        dragging_camera: bool,
        in_game: bool,
        paused: bool,
    ) -> bool {
        self.active = self.enabled && focused && dragging_camera && in_game && !paused;
        self.active
    }

    /// Release capture immediately (focus loss, pause, menu).
    pub fn release(&mut self) -> bool {
        let was_active = self.active;
        self.active = false;
        was_active
    }
}

/// Outcome of one winit cursor-position update.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CursorMoveOutcome {
    /// Whether the mapped canvas position should replace the software cursor.
    pub applied: bool,
    /// Physical cursor position to restore while the RMB drag is active.
    pub warp_to: Option<(f64, f64)>,
}

/// Software cursor position tracker with original RMB-drag freezing.
///
/// The original game keeps the cursor block fixed while the right mouse
/// button drags the camera (`SetCursorPos` restores the pre-update X/Y on
/// every frame where button byte 1 is held). The relative `DeviceEvent`
/// mouse motion still drives camera yaw/pitch. This tracker mirrors that
/// behavior: cursor moves are ignored while RMB is held, and the OS pointer
/// is warped back to the anchor captured on RMB press so releasing the drag
/// does not make the software cursor jump to a moved OS pointer.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CursorDragState {
    rmb_dragging: bool,
    last_physical: Option<(f64, f64)>,
    anchor_physical: Option<(f64, f64)>,
}

impl CursorDragState {
    /// Initial state: no drag, no known physical position.
    pub const fn new() -> Self {
        Self {
            rmb_dragging: false,
            last_physical: None,
            anchor_physical: None,
        }
    }

    /// True while RMB camera dragging freezes the software cursor.
    pub const fn rmb_dragging(&self) -> bool {
        self.rmb_dragging
    }

    /// Physical position recorded on RMB press, used to warp the OS pointer.
    pub const fn rmb_anchor_physical(&self) -> Option<(f64, f64)> {
        self.anchor_physical
    }

    /// Last physical position reported by a cursor event.
    pub const fn last_physical(&self) -> Option<(f64, f64)> {
        self.last_physical
    }

    /// Set RMB drag state. Pressing captures the last known physical cursor
    /// position as the warp anchor; releasing clears the anchor but keeps the
    /// frozen software cursor position untouched.
    pub fn set_rmb_down(&mut self, down: bool) -> bool {
        if down {
            if !self.rmb_dragging {
                self.rmb_dragging = true;
                self.anchor_physical = self.last_physical;
            }
        } else if self.rmb_dragging {
            self.rmb_dragging = false;
            self.anchor_physical = None;
        }
        self.rmb_dragging
    }

    /// Release drag state on focus loss, screen open, or scene transition.
    pub fn cancel_drag(&mut self) {
        self.rmb_dragging = false;
        self.anchor_physical = None;
    }

    /// Process one cursor move. `physical` is the window position and
    /// `mapped_canvas` is the result of mapping it through `cursor_to_canvas`.
    ///
    /// While RMB drag is active the canvas position is left unchanged and the
    /// returned `warp_to` asks the window to restore the physical anchor.
    pub fn on_cursor_moved(
        &mut self,
        physical: (f64, f64),
        mapped_canvas: (f32, f32),
    ) -> CursorMoveOutcome {
        self.last_physical = Some(physical);
        if self.rmb_dragging {
            let warp_to = self.anchor_physical.and_then(|anchor| {
                let moved =
                    (anchor.0 - physical.0).abs() > 0.5 || (anchor.1 - physical.1).abs() > 0.5;
                moved.then_some(anchor)
            });
            return CursorMoveOutcome {
                applied: false,
                warp_to,
            };
        }
        let applied = mapped_canvas.0.is_finite() && mapped_canvas.1.is_finite();
        CursorMoveOutcome {
            applied,
            warp_to: None,
        }
    }
}

/// Desired OS/system cursor visibility for the windowed game.
///
/// The software cursor is the only cursor drawn during focused gameplay.
/// Menus, dialogue/cutscene HUD-hidden states, blocking screens, fallback
/// rendering, and `HideMouse` restore the OS cursor so the player still has a
/// pointer. Focus loss always restores the OS cursor; active pointer capture
/// always hides it per the QoL option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorVisibilityState {
    visible: bool,
}

impl Default for CursorVisibilityState {
    fn default() -> Self {
        Self::new()
    }
}

impl CursorVisibilityState {
    /// Initial window state: the OS cursor is visible.
    pub const fn new() -> Self {
        Self { visible: true }
    }

    /// Current applied visibility.
    pub const fn visible(&self) -> bool {
        self.visible
    }

    /// Pure visibility rule for one frame/event.
    pub const fn desired(
        focused: bool,
        software_cursor_drawn: bool,
        pointer_capture_active: bool,
    ) -> bool {
        if !focused {
            true
        } else if pointer_capture_active {
            false
        } else {
            !software_cursor_drawn
        }
    }

    /// Recompute visibility. Returns `Some(new_visibility)` only when a
    /// window `set_cursor_visible` call is needed.
    pub fn update(
        &mut self,
        focused: bool,
        software_cursor_drawn: bool,
        pointer_capture_active: bool,
    ) -> Option<bool> {
        let next = Self::desired(focused, software_cursor_drawn, pointer_capture_active);
        if next == self.visible {
            None
        } else {
            self.visible = next;
            Some(next)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_bindings_match_original_controls() {
        let map = BindingMap::original();
        assert!(map.is_bound(InputAction::MenuUp, KeyCode::ArrowUp));
        assert!(map.is_bound(InputAction::MenuUp, KeyCode::KeyW));
        assert!(map.is_bound(InputAction::MenuDown, KeyCode::KeyS));
        assert!(map.is_bound(InputAction::MenuLeft, KeyCode::KeyA));
        assert!(map.is_bound(InputAction::MenuRight, KeyCode::KeyD));
        assert!(map.is_bound(InputAction::Confirm, KeyCode::Enter));
        assert!(map.is_bound(InputAction::Confirm, KeyCode::NumpadEnter));
        assert!(map.is_bound(InputAction::Back, KeyCode::Escape));
        assert!(map.is_bound(InputAction::Back, KeyCode::Backspace));
        assert!(map.is_bound(InputAction::Pause, KeyCode::KeyP));
        assert!(!map.is_bound(InputAction::Pause, KeyCode::Escape));
        assert!(map.is_bound(InputAction::OpenOptions, KeyCode::Escape));
        assert!(map.is_bound(InputAction::OpenSaveScreen, KeyCode::F5));
        assert!(map.is_bound(InputAction::OpenLoadScreen, KeyCode::F6));
        assert!(!map.is_bound(InputAction::Quicksave, KeyCode::F5));
        assert!(!map.is_bound(InputAction::Save, KeyCode::F6));
        assert!(map.is_bound(InputAction::PanelBack, KeyCode::Space));
        assert!(map.is_bound(InputAction::SkipCutscene, KeyCode::Period));
        assert!(map.is_bound(InputAction::Run, KeyCode::ShiftLeft));
        assert!(map.is_bound(InputAction::Run, KeyCode::ShiftRight));
        assert!(map.is_bound(InputAction::ToggleAlwaysRun, KeyCode::CapsLock));
        assert!(map.is_bound(InputAction::PauseYes, KeyCode::KeyY));
        assert!(map.is_bound(InputAction::PauseNo, KeyCode::KeyN));
        assert!(map.is_bound(InputAction::PauseToggle, KeyCode::Tab));
        assert!(map.is_bound(InputAction::SkipSpeech, KeyCode::Space));
        assert!(map.is_bound(InputAction::MoveLeft, KeyCode::ArrowLeft));
        assert!(map.is_bound(InputAction::MoveLeft, KeyCode::KeyA));
        assert!(map.is_bound(InputAction::MoveDown, KeyCode::KeyS));
        assert!(map.is_bound(InputAction::MoveUp, KeyCode::KeyW));
        assert!(map.is_bound(InputAction::MoveRight, KeyCode::KeyD));
        let digits = [
            KeyCode::Digit1,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::Digit4,
            KeyCode::Digit5,
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ];
        let numpads = [
            KeyCode::Numpad1,
            KeyCode::Numpad2,
            KeyCode::Numpad3,
            KeyCode::Numpad4,
            KeyCode::Numpad5,
            KeyCode::Numpad6,
            KeyCode::Numpad7,
            KeyCode::Numpad8,
            KeyCode::Numpad9,
        ];
        for row in 0..9u8 {
            assert!(map.is_bound(InputAction::ChoiceRow(row), digits[row as usize]));
            assert!(map.is_bound(InputAction::ChoiceRow(row), numpads[row as usize]));
        }
        assert!(map.is_bound(InputAction::ChoiceRow(0), KeyCode::Digit1));
        assert!(map.is_bound(InputAction::ChoiceRow(8), KeyCode::Digit9));
        assert!(map.is_bound(InputAction::ChoiceRow(0), KeyCode::Numpad1));
        assert!(map.is_bound(InputAction::ChoiceRow(8), KeyCode::Numpad9));
        assert!(
            map.actions_for_key(KeyCode::Digit1)
                .contains(&InputAction::ChoiceRow(0))
        );
        // Escape maps to Back and the manual options shortcut. Each context
        // consumes the action it handles through `screen_shortcut_for_actions`
        // or `screen_input_for_actions`.
        let escape = map.actions_for_key(KeyCode::Escape);
        assert!(escape.contains(&InputAction::Back));
        assert!(escape.contains(&InputAction::OpenOptions));
        assert!(!escape.contains(&InputAction::Pause));
        assert_eq!(
            map.conflicts(InputAction::OpenOptions, KeyCode::Escape),
            vec![InputAction::Back]
        );
        // Space stays bound for both speech skip and panel back.
        let space = map.actions_for_key(KeyCode::Space);
        assert!(space.contains(&InputAction::SkipSpeech));
        assert!(space.contains(&InputAction::PanelBack));
    }

    #[test]
    fn every_action_has_explicit_support_status() {
        for action in InputAction::all() {
            let status = action.support_status();
            assert!(
                !status.reason().trim().is_empty(),
                "{action:?} support reason must be explicit"
            );
            assert!(
                status.is_handled(),
                "unexpected unsupported action {action:?}"
            );
        }
    }

    #[test]
    fn custom_rebinding_loads_only_when_enabled() {
        let table: toml::Table =
            toml::from_str("confirm = \"Space\"\nmove_up = [\"ArrowUp\", \"I\"]\nchoice_1 = \"Numpad1\"\nunknown_action = \"X\"\nconfirm_bad = 3\n").expect("table");
        let mut map = BindingMap::original();
        let warnings = map.apply_custom_table(&table);
        assert_eq!(map.keys_for(InputAction::Confirm), &[KeyCode::Space]);
        assert_eq!(
            map.keys_for(InputAction::MoveUp),
            &[KeyCode::ArrowUp, KeyCode::KeyI]
        );
        assert_eq!(map.keys_for(InputAction::ChoiceRow(0)), &[KeyCode::Numpad1]);
        assert!(warnings.iter().any(|w| w.contains("unknown_action")));
        assert!(warnings.iter().any(|w| w.contains("confirm_bad")));

        let mut qol = QolSection::default();
        qol.key_rebinding = true;
        qol.extra
            .insert("bindings".to_owned(), toml::Value::Table(table.clone()));
        let (custom, warnings) = BindingMap::from_qol(&qol);
        assert!(warnings.iter().any(|w| w.contains("unknown_action")));
        assert_eq!(custom.keys_for(InputAction::Confirm), &[KeyCode::Space]);

        let mut disabled = qol.clone();
        disabled.key_rebinding = false;
        let (original, warnings) = BindingMap::from_qol(&disabled);
        assert!(warnings.is_empty());
        assert_eq!(
            original.keys_for(InputAction::Confirm),
            &[KeyCode::Enter, KeyCode::NumpadEnter]
        );
    }

    #[test]
    fn mouse_sensitivity_and_invert_math() {
        let original = MouseSettings::default();
        assert!(original.is_default());
        assert_eq!(original.apply_delta((10.0, -4.0)), (10.0, -4.0));

        let invert_x = MouseSettings {
            invert_x: true,
            ..MouseSettings::default()
        };
        assert!(!invert_x.is_default());
        assert_eq!(invert_x.apply_delta((10.0, -4.0)), (-10.0, -4.0));

        let invert_y = MouseSettings {
            invert_y: true,
            ..MouseSettings::default()
        };
        assert!(!invert_y.is_default());
        assert_eq!(invert_y.apply_delta((10.0, -4.0)), (10.0, 4.0));

        let both = MouseSettings {
            invert_x: true,
            invert_y: true,
            ..MouseSettings::default()
        };
        assert_eq!(both.apply_delta((10.0, -4.0)), (-10.0, 4.0));

        let scaled = MouseSettings {
            sensitivity: 2.5,
            invert_x: false,
            invert_y: false,
        };
        assert_eq!(scaled.apply_delta((10.0, -4.0)), (25.0, -10.0));

        let scaled_inverted = MouseSettings {
            sensitivity: 2.5,
            invert_x: true,
            invert_y: true,
        };
        assert_eq!(scaled_inverted.apply_delta((10.0, -4.0)), (-25.0, 10.0));

        let partial = MouseSettings {
            sensitivity: 0.5,
            invert_x: true,
            invert_y: false,
        };
        assert_eq!(partial.apply_delta((10.0, -4.0)), (-5.0, -2.0));

        let mut qol = QolSection::default();
        qol.mouse_sensitivity = 3.0;
        qol.invert_x = true;
        qol.invert_y = true;
        let settings = MouseSettings::from_qol(&qol);
        assert_eq!(settings.sensitivity, 3.0);
        assert!(settings.invert_x);
        assert!(settings.invert_y);
        assert_eq!(settings.apply_delta((10.0, -4.0)), (-30.0, 12.0));
        qol.mouse_sensitivity = f32::NAN;
        let sanitized = MouseSettings::from_qol(&qol);
        assert_eq!(sanitized.sensitivity, 1.0);
        assert!(sanitized.invert_x);
        assert!(sanitized.invert_y);
    }

    #[test]
    fn pointer_capture_is_only_active_when_enabled_focused_and_dragging() {
        let mut disabled = PointerCaptureState::new(false);
        assert!(!disabled.update(true, true, true, false));
        assert!(!disabled.active());

        let mut enabled = PointerCaptureState::new(true);
        assert!(enabled.update(true, true, true, false));
        assert!(enabled.active());
        assert!(!enabled.update(false, true, true, false));
        assert!(!enabled.active());
        assert!(!enabled.update(true, false, true, false));
        assert!(!enabled.update(true, true, true, true));
        assert!(!enabled.update(true, true, false, false));
        assert!(enabled.update(true, true, true, false));
        assert!(enabled.release());
        assert!(!enabled.active());
        assert!(!enabled.release());
    }

    #[test]
    fn cursor_drag_freezes_canvas_and_reports_warp_anchor() {
        let mut drag = CursorDragState::new();
        let first = drag.on_cursor_moved((100.0, 120.0), (200.0, 210.0));
        assert!(first.applied);
        assert_eq!(first.warp_to, None);
        assert_eq!(drag.last_physical(), Some((100.0, 120.0)));

        assert!(drag.set_rmb_down(true));
        let moved = drag.on_cursor_moved((180.0, 240.0), (360.0, 420.0));
        assert!(!moved.applied, "RMB drag must freeze the software cursor");
        assert_eq!(moved.warp_to, Some((100.0, 120.0)));
        assert_eq!(drag.rmb_anchor_physical(), Some((100.0, 120.0)));

        // The synthetic warp event back to the anchor must not request
        // another warp and must still leave the canvas position frozen.
        let at_anchor = drag.on_cursor_moved((100.0, 120.0), (200.0, 210.0));
        assert!(!at_anchor.applied);
        assert_eq!(at_anchor.warp_to, None);

        assert!(!drag.set_rmb_down(false));
        assert_eq!(drag.rmb_anchor_physical(), None);
        let after = drag.on_cursor_moved((104.0, 124.0), (208.0, 218.0));
        assert!(after.applied);
        assert_eq!(after.warp_to, None);
    }

    #[test]
    fn cursor_visibility_prefers_software_cursor_and_restores_os_cursor() {
        let mut visibility = CursorVisibilityState::new();
        assert!(visibility.visible());

        // Focused gameplay with the software cursor drawn hides the OS cursor.
        assert_eq!(visibility.update(true, true, false), Some(false));
        assert_eq!(visibility.update(true, true, false), None);
        assert!(!visibility.visible());

        // Focus loss always restores it, as do menus/dialogue where the
        // software cursor is hidden.
        assert_eq!(visibility.update(false, true, false), Some(true));
        assert_eq!(visibility.update(true, false, false), None);
        assert_eq!(visibility.update(true, true, true), Some(false));
        assert_eq!(visibility.update(true, false, false), Some(true));
        assert_eq!(CursorVisibilityState::desired(false, true, true), true);
        assert_eq!(CursorVisibilityState::desired(true, true, true), false);
    }

    #[test]
    fn key_name_parser_covers_default_and_custom_keys() {
        assert_eq!(parse_key_name("Space"), Some(KeyCode::Space));
        assert_eq!(parse_key_name("arrow-up"), Some(KeyCode::ArrowUp));
        assert_eq!(parse_key_name("F5"), Some(KeyCode::F5));
        assert_eq!(parse_key_name("NumpadEnter"), Some(KeyCode::NumpadEnter));
        assert_eq!(parse_key_name("KeyW"), Some(KeyCode::KeyW));
        assert_eq!(parse_key_name("Digit1"), Some(KeyCode::Digit1));
        assert_eq!(parse_key_name("NotAKey"), None);
        for action in InputAction::all() {
            assert_eq!(
                InputAction::parse_name(&action.name()),
                Some(action),
                "action name round trip for {:?}",
                action
            );
        }
    }
}
