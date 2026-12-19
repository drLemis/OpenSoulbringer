#![allow(clippy::approx_constant)]

#[path = "common/mod.rs"]
pub mod common;

#[path = "cases/core_session/action_combos.rs"]
mod action_combos;
#[path = "cases/core_session/character_failure_flow.rs"]
mod character_failure_flow;
#[path = "cases/core_session/debug_console.rs"]
mod debug_console;
#[path = "cases/core_session/hud_click.rs"]
mod hud_click;
#[path = "cases/core_session/qol.rs"]
mod qol;
#[path = "cases/core_session/qol_parity.rs"]
mod qol_parity;
#[path = "cases/core_session/save_hardening.rs"]
mod save_hardening;
#[path = "cases/core_session/save_live_state.rs"]
mod save_live_state;
#[path = "cases/core_session/save_module.rs"]
mod save_module;
#[path = "cases/core_session/session.rs"]
mod session;
#[path = "cases/core_session/session_ai_combat.rs"]
mod session_ai_combat;
#[path = "cases/core_session/session_closure.rs"]
mod session_closure;
#[path = "cases/core_session/session_closure_p1.rs"]
mod session_closure_p1;
#[path = "cases/core_session/session_fidelity.rs"]
mod session_fidelity;
#[path = "cases/core_session/session_hardening.rs"]
mod session_hardening;
#[path = "cases/core_session/session_integration.rs"]
mod session_integration;
#[path = "cases/core_session/session_item_effects.rs"]
mod session_item_effects;
#[path = "cases/core_session/session_magic.rs"]
mod session_magic;
#[path = "cases/core_session/shop_panel.rs"]
mod shop_panel;
#[path = "cases/core_session/traversal_wiring.rs"]
mod traversal_wiring;
#[path = "cases/core_session/vig_polling_fixes.rs"]
mod vig_polling_fixes;
