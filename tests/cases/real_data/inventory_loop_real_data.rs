//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.

use crate::common::Fixture;
use opensoulbringer::app::input::{BindingMap, InputAction};
use opensoulbringer::app::inventory_view::InventoryViewOptions;
use opensoulbringer::app::screens::{
    InventoryActionOutcome, InventoryScreenAction, InventoryState, Screen, ScreenInput,
    ScreenStack, drop_selected_inventory_item, equip_selected_inventory_item,
    examine_selected_inventory_item, inventory_entry_count, inventory_view_from_session,
    refresh_inventory_state, screen_input_for_actions, unequip_selected_inventory_item,
    use_selected_inventory_item,
};
use opensoulbringer::config::QolSection;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::{
    EQUIP_SLOT_BODY, EQUIP_SLOT_HEAD, EQUIP_SLOT_HELD, EQUIP_SLOT_RING_1, EQUIP_SLOT_RING_2,
    ItemCategory,
};
use opensoulbringer::session::{GameSession, PlayerAttackOutcome, SessionConfig};
use opensoulbringer::text::{INVENTORY_ACTION_BUTTON_COUNT, inventory_action_button_rect};
use winit::keyboard::KeyCode;

fn award(session: &mut GameSession, object_id: &str, name: &str) {
    session
        .execute_action("AwardOb", &["P", object_id, name])
        .expect("award item");
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn real_data_equipped_armor_and_weapon_change_defense_and_damage() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(std::path::PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let make_session = |seed: u64| {
        let mut session =
            GameSession::new(SessionConfig::new(&root).with_seed(seed)).expect("real session");
        session.load_map("eriv").expect("load eriv");
        let player = session
            .entities()
            .find_character_by_name("P")
            .expect("player P")
            .clone();
        let player_position = player.position;
        let spawn = CharacterSpawn {
            script_id: "TARGET".to_owned(),
            profile: "TARGET".to_owned(),
            position: WorldPosition::new(
                player_position.x.saturating_add(40),
                player_position.y,
                player_position.z,
            ),
            hp: 100,
            max_hp: 100,
            ..CharacterSpawn::default()
        };
        session
            .entities_mut()
            .spawn_character(spawn)
            .expect("spawn target");
        session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P")
            .facing = 0.0;
        session
    };

    fn resolve_attack_damage(session: &mut GameSession) -> i32 {
        match session.player_attack_nearest() {
            PlayerAttackOutcome::Hit { damage, .. } => damage,
            PlayerAttackOutcome::Started { .. } => {
                let before = session
                    .entities()
                    .find_character_by_name("TARGET")
                    .expect("TARGET")
                    .hp;
                for _ in 0..10 {
                    session.tick();
                    let after = session
                        .entities()
                        .find_character_by_name("TARGET")
                        .expect("TARGET")
                        .hp;
                    if after < before {
                        return i32::from(before - after);
                    }
                }
                panic!("real attack active window did not damage TARGET");
            }
            other => panic!("expected real player attack, got {other:?}"),
        }
    }

    let mut baseline = make_session(11);
    let baseline_damage = resolve_attack_damage(&mut baseline);

    let mut equipped = make_session(11);
    award(&mut equipped, "ar_plt_hd_merc", "Merc Helm");
    award(&mut equipped, "longsword", "Longsword");
    for id in ["ar_plt_hd_merc", "longsword"] {
        let item = equipped
            .character_inventory("P")
            .expect("P inventory")
            .find_backpack_item(equipped.items(), equipped.item_db(), id)
            .expect("find item")
            .expect("item in backpack");
        equipped.equip_item("P", item).expect("equip");
    }
    let bonuses = equipped.equipment_bonuses("P").expect("bonuses");
    assert!(bonuses.effective_defense > 0, "helm must add defense");
    assert!(bonuses.weapon_damage_bonus > 0, "longsword must add damage");
    let equipped_damage = resolve_attack_damage(&mut equipped);
    assert!(
        equipped_damage > baseline_damage,
        "equipped longsword must increase damage: baseline={baseline_damage} equipped={equipped_damage}"
    );
}
