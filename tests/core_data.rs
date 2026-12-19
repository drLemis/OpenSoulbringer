#![allow(clippy::approx_constant)]

#[path = "common/mod.rs"]
pub mod common;

#[path = "cases/core_data/ai_collision.rs"]
mod ai_collision;
#[path = "cases/core_data/ai_engine.rs"]
mod ai_engine;
#[path = "cases/core_data/ai_nav.rs"]
mod ai_nav;
#[path = "cases/core_data/ai_script.rs"]
mod ai_script;
#[path = "cases/core_data/animation.rs"]
mod animation;
#[path = "cases/core_data/collision_doors.rs"]
mod collision_doors;
#[path = "cases/core_data/combat.rs"]
mod combat;
#[path = "cases/core_data/combat_action_timing.rs"]
mod combat_action_timing;
#[path = "cases/core_data/combat_loop.rs"]
mod combat_loop;
#[path = "cases/core_data/combat_targeting.rs"]
mod combat_targeting;
#[path = "cases/core_data/combat_timing.rs"]
mod combat_timing;
#[path = "cases/core_data/config.rs"]
mod config;
#[path = "cases/core_data/config_root.rs"]
mod config_root;
#[path = "cases/core_data/dialogue.rs"]
mod dialogue;
#[path = "cases/core_data/dialogue_script.rs"]
mod dialogue_script;
#[path = "cases/core_data/entity.rs"]
mod entity;
#[path = "cases/core_data/entity_save.rs"]
mod entity_save;
#[path = "cases/core_data/inventory.rs"]
mod inventory;
#[path = "cases/core_data/inventory_effects.rs"]
mod inventory_effects;
#[path = "cases/core_data/inventory_loop.rs"]
mod inventory_loop;
#[path = "cases/core_data/playable_core.rs"]
mod playable_core;
#[path = "cases/core_data/script_commands.rs"]
mod script_commands;
#[path = "cases/core_data/shop_trade.rs"]
mod shop_trade;
#[path = "cases/core_data/spell_catalog.rs"]
mod spell_catalog;
#[path = "cases/core_data/world.rs"]
mod world;
#[path = "cases/core_data/world_interaction.rs"]
mod world_interaction;
