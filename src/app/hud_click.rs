//! HUD pointer routing: hit-test helpers, output-to-canvas mapping, and
//! session-side click dispatch for the original right-column/bottom-bar HUD
//! regions, live action sidebar, combo buttons, and combo editor.
//!
//! Window priority remains: open screens, dialogue choices/speech, then HUD,
//! then world interaction/click-to-move. [`hud_hit_test`] returns `Some` for
//! every HUD pixel (including non-interactive gauges and panel background), so
//! callers must consume the click and never forward it to world handlers.

use crate::app::common::cursor_to_canvas;
use crate::app::parity::{PanelScreen, SidebarCategory};
use crate::render3d::HudState;
use crate::render3d::hud::{HudClickAction, HudHit, hud_hit_test};
use crate::renderer::PresentOptions;
use crate::session::GameSession;

/// Window-facing result of one HUD click. The session mutations have already
/// been applied; `panel` asks the window to open a full-screen panel and
/// `feedback` asks it to show a HUD message.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HudClickResponse {
    pub panel: Option<PanelScreen>,
    pub feedback: Option<String>,
}

impl HudClickResponse {
    fn consumed() -> Self {
        Self::default()
    }

    fn open(panel: PanelScreen) -> Self {
        Self {
            panel: Some(panel),
            feedback: None,
        }
    }

    fn feedback(message: impl Into<String>) -> Self {
        Self {
            panel: None,
            feedback: Some(message.into()),
        }
    }
}

/// Hit-test a pointer reported in surface/output pixels by mapping it through
/// the presenter letterbox/integer-scale destination into the 640x480 canvas.
pub fn hud_hit_test_output(
    pointer: (f64, f64),
    source_size: (u32, u32),
    surface_size: (u32, u32),
    options: PresentOptions,
    state: Option<&HudState>,
) -> Option<HudHit> {
    let canvas = cursor_to_canvas(pointer, source_size, surface_size, options);
    hud_hit_test(canvas, state)
}

fn select_category_index(session: &mut GameSession, index: usize) -> bool {
    let selected = session
        .action_sidebar_mut()
        .select_category_index(index % SidebarCategory::ALL.len());
    if selected {
        session.sync_selected_sidebar_action();
    }
    selected
}

/// Apply one semantic HUD click to the session.
pub fn dispatch_hud_click(session: &mut GameSession, hit: HudHit) -> HudClickResponse {
    let HudHit::Action(action) = hit else {
        return HudClickResponse::consumed();
    };
    match action {
        HudClickAction::Compass => HudClickResponse::feedback("The compass is not stuck."),
        HudClickAction::HitPointsGauge
        | HudClickAction::ManaGauge
        | HudClickAction::EnemyGauge
        | HudClickAction::EnemyHitPointsGauge
        | HudClickAction::RightOrb => HudClickResponse::consumed(),
        HudClickAction::Inventory => HudClickResponse::open(PanelScreen::Inventory),
        HudClickAction::Character => HudClickResponse::open(PanelScreen::Character),
        HudClickAction::Options => HudClickResponse::open(PanelScreen::Options),
        HudClickAction::ComboEditor => HudClickResponse::open(PanelScreen::Combo),
        HudClickAction::WeaponPrev => {
            session.cycle_sidebar_object(-1);
            HudClickResponse::consumed()
        }
        HudClickAction::WeaponNext => {
            session.cycle_sidebar_object(1);
            HudClickResponse::consumed()
        }
        HudClickAction::WeaponBox => {
            let slot = session.action_sidebar().current_action_index().unwrap_or(0);
            let outcome = session.activate_sidebar_slot(slot);
            session.refresh_action_sidebar();
            HudClickResponse::feedback(outcome.message())
        }
        HudClickAction::Category(index) => {
            select_category_index(session, index);
            HudClickResponse::consumed()
        }
        HudClickAction::SidebarCategoryPrev => {
            let current = session.action_sidebar().selected_category().index();
            let count = SidebarCategory::ALL.len();
            select_category_index(session, (current + count - 1) % count);
            HudClickResponse::consumed()
        }
        HudClickAction::SidebarCategoryNext => {
            let current = session.action_sidebar().selected_category().index();
            let count = SidebarCategory::ALL.len();
            select_category_index(session, (current + 1) % count);
            HudClickResponse::consumed()
        }
        HudClickAction::SidebarObjectPrev => {
            session.cycle_sidebar_object(-1);
            HudClickResponse::consumed()
        }
        HudClickAction::SidebarObjectNext => {
            session.cycle_sidebar_object(1);
            HudClickResponse::consumed()
        }
        HudClickAction::ActionSlot(slot) => {
            let outcome = session.activate_sidebar_slot(slot);
            session.refresh_action_sidebar();
            HudClickResponse::feedback(outcome.message())
        }
        HudClickAction::ComboButton(button) => {
            let outcome = session.activate_combo_button(button);
            HudClickResponse::feedback(outcome.message())
        }
        HudClickAction::ComboEditorName => {
            if !session.combo_editor().is_renaming() {
                session.combo_editor_mut().begin_rename();
            }
            HudClickResponse::consumed()
        }
        HudClickAction::ComboEditorPrevCombo => {
            if session.combo_editor_mut().cycle_combo(-1) {
                let index = session.combo_editor().current_combo_index();
                session.action_sidebar_mut().select_combo(index);
            }
            HudClickResponse::consumed()
        }
        HudClickAction::ComboEditorNextCombo => {
            if session.combo_editor_mut().cycle_combo(1) {
                let index = session.combo_editor().current_combo_index();
                session.action_sidebar_mut().select_combo(index);
            }
            HudClickResponse::consumed()
        }
        HudClickAction::ComboEditorAction(index) => {
            session.combo_editor_mut().select_action(Some(index));
            HudClickResponse::consumed()
        }
        HudClickAction::ComboEditorLoop(index) => {
            match session.combo_editor_mut().toggle_loop_at(index) {
                Ok(true) => {
                    session.persist_combo_editor();
                    session.refresh_action_sidebar();
                    HudClickResponse::feedback(format!("Loop start: action {}", index + 1))
                }
                Ok(false) => {
                    session.persist_combo_editor();
                    session.refresh_action_sidebar();
                    HudClickResponse::feedback("Loop start cleared")
                }
                Err(error) => HudClickResponse::feedback(format!("Loop failed: {error}")),
            }
        }
    }
}
