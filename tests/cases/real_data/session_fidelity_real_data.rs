//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::fs;
use std::path::PathBuf;
use crate::common::Fixture;
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::dialogue::Profile;
use opensoulbringer::entity::{
    CharacterDefinition, CharacterId, CharacterSpawn, EP_LEVEL_THRESHOLDS, EntityStore,
    ObjectSpawn, WorldPosition, ep_level_threshold,
};
use opensoulbringer::session::{GameSession, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn spawn_character(
    session: &mut GameSession,
    name: &str,
    x: u16,
    y: u16,
    hp: i16,
    max_hp: i16,
) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn character_hp(session: &GameSession, name: &str) -> i16 {
    session
        .entities()
        .find_character_by_name(name)
        .expect("character")
        .hp
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_combat_shop_dialogue_scenario() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(7)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);

    // Combat through GameSession on a fresh synthetic target.
    spawn_character(&mut session, "FIDELITY_DUMMY", 300, 300, 100, 100);
    session
        .execute_action("NormalDamage", &["FIDELITY_DUMMY", "15"])
        .expect("normal damage");
    assert_eq!(character_hp(&session, "FIDELITY_DUMMY"), 85);
    let mut warded = Profile::new("Fidelity_Warded", "FW", Some("fw.bin"), Some("Warded"));
    warded.relation = 3;
    session
        .dialogue_mut()
        .profiles_mut()
        .register_profile(warded);
    session
        .dialogue_mut()
        .profiles_mut()
        .register_character("FIDELITY_DUMMY", "Fidelity_Warded")
        .expect("map profile");
    session
        .execute_action("NormalDamage", &["FIDELITY_DUMMY", "15"])
        .expect("blocked damage");
    assert_eq!(character_hp(&session, "FIDELITY_DUMMY"), 85);

    // EP progression and ChangeXP against the real cinfo profile table.
    {
        let p = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P");
        p.ep = 74;
        p.set_level(1);
    }
    session.set_flag("xp_fidelity", 1);
    let points = session.skill_points();
    session
        .execute_action("AwardEP", &["xp_fidelity"])
        .expect("AwardEP");
    let p = session.entities().find_character_by_name("P").expect("P");
    assert_eq!(p.ep, 75);
    assert_eq!(p.level(), 2);
    assert_eq!(session.skill_points(), points + 6);
    session
        .execute_action("ChangeXP", &["Scitizen_Ash", "xp_fidelity"])
        .expect("ChangeXP");
    assert_eq!(
        session
            .game_snapshot()
            .dialogue
            .profile_change_xp
            .get("scitizen_ash"),
        Some(&1)
    );

    // Shop loaded by eriv SETUP: HAMM_SHOP stock and pricing.
    let shop_id = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
        .expect("HAMM_SHOP")
        .id
        .clone();
    let stock_item = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case("HAMM_SHOP"))
        .and_then(|shop| shop.stock().first().copied())
        .expect("HAMM_SHOP stock");
    let instance = session
        .items()
        .get_active(stock_item)
        .expect("stock item active");
    let db = session.item_db();
    let shop = session
        .shops()
        .iter()
        .find(|shop| shop.id.eq_ignore_ascii_case(&shop_id))
        .unwrap();
    let sell = shop.sell_price(db, instance).expect("sell price");
    assert!(sell > 0, "HAMM_SHOP stock sell price should be positive");
    let buy = shop.buy_price(db, "knife").expect("buy price");
    assert!(buy > 0);
    assert!(shop.repair_price(db, instance).unwrap() >= 0);
    assert!(shop.identify_price_for_id(db, "knife").unwrap() >= 1);

    // Dialogue through GameSession: real dictionary/profile line, QuickSay
    // overwrite, and mouse-driven choice selection.
    session
        .execute_action("Say", &["ah0001"])
        .expect("Say ah0001");
    assert!(session.dialogue().is_speaking());
    let text = session
        .dialogue()
        .view()
        .current_text
        .expect("active line text");
    assert!(text.contains("Wake up"), "ah0001 = {text:?}");
    session
        .execute_action("QuickSay", &["ah0001"])
        .expect("QuickSay overwrite");
    let line = session
        .dialogue()
        .view()
        .current_line
        .expect("overwritten line");
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.part_index, 0);
    session.skip_speech();
    session
        .execute_action("ClearChoices", &[])
        .expect("ClearChoices");
    session
        .execute_action("AddChoice", &["1", "tx0001"])
        .expect("AddChoice 1");
    session
        .execute_action("AddChoice", &["0", "tx0003"])
        .expect("AddChoice 0");
    session
        .execute_action("GetChoice", &["P"])
        .expect("GetChoice");
    assert!(session.dialogue().menu_active());
    let row_y = session.dialogue().view().choices[0].y_top + 1;
    let selected = session
        .dialogue_mut()
        .click_choice_at(row_y)
        .expect("mouse choice");
    assert_eq!(selected, Some(1));
    assert_eq!(session.dialogue().last_choice(), 1);
    session.tick();
    assert_eq!(session.script_errors(), &[]);
}
