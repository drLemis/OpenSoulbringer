#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::entity::{Alignment, CharacterSpawn, WorldPosition};
use opensoulbringer::session::{
    GameSession, PendingWaitSnapshot, SessionConfig, SessionError, SessionEvent,
};

fn make_session(fixture: &Fixture, seed: u64) -> GameSession {
    GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session")
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16) {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn eval_condition(session: &mut GameSession, condition: &str) -> bool {
    let source = format!("VIG P1Probe {condition}\n Add gg_p1_probe\nEND\n");
    session
        .load_script_source("p1_probe.s", &source)
        .expect("probe script");
    session.remove_flag("gg_p1_probe");
    session.try_run_vig_now("P1Probe").expect("probe condition")
}

fn obj_line(
    bucket: u8,
    id: &str,
    class: u16,
    durability: i32,
    weight: i32,
    value: i32,
    max_stack: u8,
    body_slot: u8,
    armor_rating: i32,
) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[4] = "0".to_owned();
    tokens[5] = "0".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = weight.to_string();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[31] = "25".to_owned();
    tokens[32] = body_slot.to_string();
    tokens[33] = "0".to_owned();
    tokens[36] = armor_rating.to_string();
    tokens[37] = "1.0".to_owned();
    tokens[38] = "0.6".to_owned();
    tokens[39] = "0.2".to_owned();
    tokens[121] = "0".to_owned();
    tokens[122] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn write_diingot_object(fixture: &Fixture) {
    let obj = [
        obj_line(1, "diingot", 0, 1000, 1, 3, 200, 0, 0),
        obj_line(1, "apple", 2, 100, 1, 3, 10, 0, 0),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
}

#[test]
fn p1_g1_quest_progression_profiles_and_messages_are_typed() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 21);
    session.load_map("demo").expect("load demo");

    // Quest log add/update/remove/delete is already typed and observable in
    // the snapshot.
    session
        .execute_action("QLAdd", &["ql101", "qlt101", "qlb101"])
        .expect("QLAdd");
    session
        .execute_action("QLAdd", &["ql101", "qlt101b", "qlb101b"])
        .expect("QLAdd update");
    session
        .execute_action("QLAdd", &["ql102", "qlt102", "qlb102"])
        .expect("QLAdd second");
    assert_eq!(session.quest_log().len(), 2);
    assert_eq!(session.quest_log().get("ql101").unwrap().title, "qlt101b");
    session
        .execute_action("QLRemove", &["ql101"])
        .expect("QLRemove");
    session
        .execute_action("QLDelete", &["ql102"])
        .expect("QLDelete");
    assert!(session.game_snapshot().quest_log.is_empty());

    // Character definition, ChangeProfile, and ResetStats.
    session
        .execute_action("AddCharacter", &["DUMMY", "dummy_profile"])
        .expect("AddCharacter");
    session
        .execute_action("PlaceC", &["DUMMY", "DM_start"])
        .expect("PlaceC");
    session
        .execute_action("ChangeProfile", &["DUMMY", "new_profile"])
        .expect("ChangeProfile");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("DUMMY")
            .unwrap()
            .profile,
        "new_profile"
    );
    assert_eq!(
        session.entities().definition("DUMMY").unwrap().profile,
        "new_profile"
    );
    assert!(
        session
            .dialogue()
            .profiles()
            .profile("new_profile")
            .is_some()
    );
    {
        let character = session
            .entities_mut()
            .character_by_name_mut("DUMMY")
            .expect("DUMMY");
        character.hp = 7;
        character.unknown_a8 = 1;
        character.ep = 55;
    }
    session
        .execute_action("ResetStats", &["DUMMY"])
        .expect("ResetStats");
    let character = session
        .entities()
        .find_character_by_name("DUMMY")
        .expect("DUMMY");
    assert_eq!(character.hp, character.max_hp);
    assert_eq!(character.ep, 0);
    assert_eq!(character.unknown_a8, 0);
    assert_eq!(
        session.entities().definition("DUMMY").unwrap().default_ep,
        0
    );

    // Profile registry identification/destiny flags.
    session
        .execute_action("ChangeProfileToIdentified", &["Mcitizen_AllisHam"])
        .expect("identified");
    assert!(
        session
            .dialogue()
            .profiles()
            .profile("Mcitizen_AllisHam")
            .expect("profile")
            .identified
    );
    session
        .execute_action("ChangeProfileToNotDestiny", &["Mcitizen_AllisHam"])
        .expect("not destiny");
    let profile = session
        .dialogue()
        .profiles()
        .profile("Mcitizen_AllisHam")
        .expect("profile");
    assert!(profile.identified);
    assert!(!profile.destiny);
    session
        .execute_action("ChangeProfileToNotIdentified", &["Mcitizen_AllisHam"])
        .expect("not identified");
    session
        .execute_action("ChangeProfileToDestiny", &["Mcitizen_AllisHam"])
        .expect("destiny");
    let profile = session
        .dialogue()
        .profiles()
        .profile("Mcitizen_AllisHam")
        .expect("profile");
    assert!(!profile.identified);
    assert!(profile.destiny);
    let flags = &session.game_snapshot().script_meta.profile_flags;
    assert_eq!(flags.get("mcitizen_allisham"), Some(&false));
    assert_eq!(flags.get("destiny:mcitizen_allisham"), Some(&true));

    // AwardEP mutates Character.ep (+0x34) and level progression; ChangeXP
    // writes only the matched cinfo profile +0x4c. Both still emit reward hooks.
    session.set_flag("xp_p1", 40);
    session
        .execute_action("AwardEP", &["xp_p1"])
        .expect("AwardEP");
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().ep,
        40
    );
    session
        .execute_action("ChangeXP", &["P", "xp_p1"])
        .expect("ChangeXP");
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().ep,
        40
    );
    assert_eq!(session.pending_rewards().len(), 2);
    let _ = session.take_pending_rewards();
    session
        .execute_action("RememberEP", &[])
        .expect("RememberEP");
    assert!(!eval_condition(&mut session, "EPCHANGED"));
    session
        .execute_action("AwardEP", &["xp_p1"])
        .expect("AwardEP again");
    assert!(eval_condition(&mut session, "EPCHANGED"));
    session
        .execute_action("RememberEP", &[])
        .expect("RememberEP 2");
    assert!(!eval_condition(&mut session, "EPCHANGED"));

    // HUD messages are gated by MessagesOff/On and expire after their
    // duration (10 ticks per duration unit).
    let _ = session.take_pending_events();
    session
        .execute_action("Message", &["hello", "2"])
        .expect("Message");
    assert_eq!(session.presentation().hud_messages.len(), 1);
    assert!(
        session
            .pending_events()
            .iter()
            .any(|event| matches!(event, SessionEvent::Message { text, .. } if text == "hello"))
    );
    for _ in 0..19 {
        session.tick();
    }
    assert_eq!(session.presentation().hud_messages.len(), 1);
    session.tick();
    assert!(session.presentation().hud_messages.is_empty());
    let _ = session.take_pending_events();
    session.execute_action("MessagesOff", &[]).expect("off");
    session
        .execute_action("Message", &["hidden", "1"])
        .expect("hidden message");
    assert!(session.presentation().hud_messages.is_empty());
    assert_eq!(session.presentation().suppressed_message_count, 1);
    assert!(
        !session
            .pending_events()
            .iter()
            .any(|event| matches!(event, SessionEvent::Message { .. }))
    );
    session.execute_action("MessagesOn", &[]).expect("on");
    session
        .execute_action("Message", &["shown", "1"])
        .expect("shown message");
    assert_eq!(session.presentation().hud_messages.len(), 1);
    assert!(
        session
            .pending_events()
            .iter()
            .any(|event| matches!(event, SessionEvent::Message { text, .. } if text == "shown"))
    );

    // Invalid argument shapes stay explicit errors.
    assert!(matches!(
        session.execute_action("QLAdd", &[]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("ChangeProfile", &["DUMMY"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("ResetStats", &[]),
        Err(SessionError::InvalidState(_))
    ));
}

#[test]
fn p1_g2_macros_hex_charset_mcap_gainmp_and_save_sections() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 22);
    session.load_map("demo").expect("load demo");

    session
        .execute_action("AddMacroEntryLoop", &["M_SHORTSWORD", "586"])
        .expect("macro loop");
    session
        .execute_action("AddMacroEntry", &["M_SHORTSWORD", "587"])
        .expect("macro entry");
    let macro_entry = session
        .macros()
        .get("M_SHORTSWORD")
        .expect("macro entry")
        .clone();
    assert_eq!(macro_entry.field_a, 586);
    assert_eq!(macro_entry.field_b, 2);
    assert_eq!(macro_entry.animation_ids(), vec![586, 587]);

    session
        .execute_action(
            "AddHexStone",
            &["FAITH", "earth", "278", "404", "hs0001", "FS_HEXSTONE"],
        )
        .expect("AddHexStone");
    assert!(!eval_condition(&mut session, "HSACTIVE-FAITH"));
    session
        .execute_action("ActivateHexStone", &["FAITH"])
        .expect("ActivateHexStone");
    assert!(eval_condition(&mut session, "HSACTIVE-FAITH"));
    session
        .execute_action("DoHexStone", &["FAITH"])
        .expect("DoHexStone");
    let stone = session.hex_stones().get("FAITH").expect("stone");
    assert!(stone.is_active());
    assert_eq!(stone.state_u16, 1);
    assert_eq!(stone.position, "FS_HEXSTONE");

    session
        .execute_action("HexCompass", &["FS_HEXSTONE"])
        .expect("HexCompass 1");
    session
        .execute_action("HexCompass", &["NX_HEXSTONE"])
        .expect("HexCompass 2");
    session
        .execute_action("HexCompass", &["FS_HEXSTONE"])
        .expect("HexCompass duplicate");
    assert_eq!(session.hex_compass().len(), 2);
    session
        .execute_action("DestroyHexCompass", &["NX_HEXSTONE"])
        .expect("DestroyHexCompass");
    assert_eq!(session.hex_compass().len(), 1);
    assert!(!session.hex_compass().contains("NX_HEXSTONE"));
    assert_eq!(
        session.presentation().destroyed_hex_compass.as_deref(),
        Some("NX_HEXSTONE")
    );

    session
        .execute_action("SetCharSet", &["demo", "DM1"])
        .expect("SetCharSet");
    session
        .execute_action("SetCharSet", &["demo", "DM2"])
        .expect("SetCharSet update");
    session
        .execute_action("SetCharSet", &["thard", "TD1"])
        .expect("SetCharSet second");
    assert_eq!(session.charsets().len(), 2);
    assert_eq!(session.charsets().get("demo"), Some("DM2"));

    session
        .execute_action("SetMCap", &["P", "cM_RISE_LIKE_ZOMBIE3", "1", "run"])
        .expect("SetMCap");
    let mcap = session
        .script_meta()
        .mcap_overrides
        .get("p")
        .expect("mcap override");
    assert_eq!(mcap.animation, "cM_RISE_LIKE_ZOMBIE3");
    assert_eq!((mcap.value, mcap.mode.as_str()), (1, "run"));

    let before_mp = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .secondary[0];
    session
        .execute_action("GainMP", &["P", "1000"])
        .expect("GainMP");
    let after_mp = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .secondary[0];
    assert_eq!(after_mp, before_mp.saturating_add(1000));

    // Typed save sections round-trip through s_script.sav.
    session
        .execute_action("QLAdd", &["ql201", "qlt201", "qlb201"])
        .expect("QLAdd");
    let save_dir = fixture.path("save_p1_g2");
    let before_quest = session.quest_log().clone();
    let before_macros = session.macros().clone();
    let before_hex = session.hex_stones().clone();
    let before_compass = session.hex_compass().clone();
    let before_charsets = session.charsets().clone();
    session
        .save_to_path(&save_dir)
        .expect("save typed sections");
    let mut reloaded = make_session(&fixture, 23);
    reloaded
        .load_from_path(&save_dir)
        .expect("load typed sections");
    assert_eq!(reloaded.quest_log(), &before_quest);
    assert_eq!(reloaded.macros(), &before_macros);
    assert_eq!(reloaded.hex_stones(), &before_hex);
    assert_eq!(reloaded.hex_compass(), &before_compass);
    assert_eq!(reloaded.charsets(), &before_charsets);
    assert_eq!(
        reloaded.quest_log().get("ql201").expect("quest").title,
        "qlt201"
    );
    assert_eq!(reloaded.macros().len(), 1);
    assert_eq!(
        reloaded
            .macros()
            .get("M_SHORTSWORD")
            .expect("macro")
            .animation_ids(),
        vec![586, 587]
    );
    assert_eq!(reloaded.hex_stones().len(), 1);
    assert!(reloaded.hex_stones().is_active("FAITH"));
    assert_eq!(reloaded.hex_compass().len(), 1);
    assert!(reloaded.hex_compass().contains("FS_HEXSTONE"));
    assert_eq!(reloaded.charsets().get("demo"), Some("DM2"));
}

#[test]
fn p1_g6_ui_panels_message_pump_epilogue_and_credits_state() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 24);
    session.load_map("demo").expect("load demo");

    session
        .execute_action(
            "ShopPanel",
            &["HAMM_SHOP", "100", "65", "HAMMER", "BUYSELL"],
        )
        .expect("ShopPanel");
    let shop = session
        .presentation()
        .shop_panel
        .as_ref()
        .expect("shop panel");
    assert_eq!(shop.shop, "HAMM_SHOP");
    assert_eq!((shop.factor_a, shop.factor_b), (100, 65));
    assert_eq!(shop.keeper, "HAMMER");
    assert_eq!(shop.mode, "BUYSELL");
    assert_eq!(
        session
            .presentation()
            .ui_panel
            .as_ref()
            .map(|panel| panel.kind.as_str()),
        Some("shoppanel")
    );

    session
        .execute_action("SpellPanel", &["DREAMS"])
        .expect("SpellPanel");
    assert_eq!(
        session
            .presentation()
            .spell_panel
            .as_ref()
            .map(|panel| panel.school.as_str()),
        Some("DREAMS")
    );

    session
        .execute_action("MessagePumpLongGreen", &["223"])
        .expect("MessagePumpLongGreen");
    let pump = session
        .presentation()
        .message_pump
        .as_ref()
        .expect("message pump");
    assert_eq!(pump.kind, "messagepumplonggreen");
    assert_eq!(pump.message_id, "223");
    assert!(pump.active);

    session
        .execute_action("sglcredit", &["centre", "4000", "theend"])
        .expect("sglcredit");
    assert_eq!(session.presentation().epilogue.credit_lines.len(), 1);
    session
        .execute_action("creditspause", &[])
        .expect("creditspause");
    assert!(eval_condition(&mut session, "CREDITSPAUSED"));
    assert!(!eval_condition(&mut session, "CREDITSSKIP"));
    session
        .execute_action("creditsspeed", &[])
        .expect("creditsspeed");
    assert!(eval_condition(&mut session, "CREDITSSKIP"));
    session
        .execute_action("creditsreset", &[])
        .expect("creditsreset");
    assert!(!eval_condition(&mut session, "CREDITSPAUSED"));
    assert!(!eval_condition(&mut session, "CREDITSSKIP"));
    session
        .execute_action("creditsunpause", &[])
        .expect("creditsunpause");
    assert_eq!(session.presentation().epilogue.credits_unpause_count, 1);

    for (command, args) in [
        ("epiloadleft", vec!["hammer.bin"]),
        ("epiloadright", vec!["hammer5.bin"]),
        ("epishowleft", vec![]),
        ("epishowright", vec![]),
        ("epitext", vec!["eplog1"]),
        ("epialignright", vec![]),
        ("epialignleft", vec![]),
        ("epinextportleft", vec![]),
        ("epinextportright", vec![]),
        ("epiresetmouseclick", vec![]),
    ] {
        session.execute_action(command, &args).expect(command);
    }
    let epilogue = &session.presentation().epilogue;
    assert_eq!(epilogue.left_portrait.as_deref(), Some("hammer.bin"));
    assert_eq!(epilogue.right_portrait.as_deref(), Some("hammer5.bin"));
    assert!(epilogue.left_visible && epilogue.right_visible);
    assert_eq!(epilogue.text_key.as_deref(), Some("eplog1"));
    assert_eq!(epilogue.align.as_deref(), Some("left"));
    assert_eq!(epilogue.next_portrait_count, 2);
    assert_eq!(epilogue.reset_mouse_click_count, 1);
    session
        .execute_action("epihideleft", &[])
        .expect("hide left");
    session
        .execute_action("epihideright", &[])
        .expect("hide right");
    assert!(!session.presentation().epilogue.left_visible);
    assert!(!session.presentation().epilogue.right_visible);
    session
        .execute_action("epitexthide", &[])
        .expect("epitexthide");
    assert!(session.presentation().epilogue.text_key.is_none());
    session.execute_action("uuepi", &[]).expect("uuepi");
    assert_eq!(session.presentation().epilogue.uuepi_wait_count, 1);
    session
        .execute_action("sglcreditclear", &[])
        .expect("sglcreditclear");
    assert!(session.presentation().epilogue.credit_lines.is_empty());
    session.execute_action("gameover", &[]).expect("gameover");
    assert!(session.presentation().epilogue.game_over_requested);
    session
        .execute_action("PalFade", &["BLACK"])
        .expect("PalFade BLACK");
    assert_eq!(session.presentation().fade.target, 100);

    assert!(matches!(
        session.execute_action("ShopPanel", &["SHOP", "100", "65", "KEEPER"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("sglcredit", &["centre", "bad", "key"]),
        Err(SessionError::InvalidState(_))
    ));
}

#[test]
fn p1_g7_world_props_doves_lights_effects_and_theft_state() {
    let fixture = Fixture::new();
    let mut session = make_session(&fixture, 25);
    session.load_map("demo").expect("load demo");

    for (command, args) in [
        ("PlaceFrog", vec!["pFrog1"]),
        ("PlaceBFlys", vec!["30250", "21850"]),
        ("PlaceFFlys", vec!["13696", "24500"]),
        ("PlaceKraken", vec!["K1", "pKRAKEN1"]),
        ("PlaceBeehive", vec!["pHIVE1", "300"]),
    ] {
        session.execute_action(command, &args).expect(command);
    }
    assert_eq!(session.presentation().ambient_records.len(), 5);
    assert_eq!(session.presentation().ambient_records[0].kind, "frog");
    assert_eq!(session.presentation().ambient_records[1].kind, "blue_fly");
    assert_eq!(session.presentation().ambient_records[2].kind, "fire_fly");
    assert_eq!(session.presentation().ambient_records[3].kind, "kraken");
    assert_eq!(session.presentation().ambient_records[4].kind, "beehive");

    session
        .execute_action("PlaceDove", &["DOVE", "pDOVE_START"])
        .expect("PlaceDove");
    assert!(!eval_condition(&mut session, "FLYING-DOVE"));
    session
        .execute_action("MoveDove", &["DOVE", "pDOVE_LAND"])
        .expect("MoveDove");
    assert!(eval_condition(&mut session, "FLYING-DOVE"));
    for _ in 0..4 {
        session.tick();
        assert!(eval_condition(&mut session, "FLYING-DOVE"));
    }
    session.tick();
    assert!(!eval_condition(&mut session, "FLYING-DOVE"));
    let dove = session.presentation().doves.get("dove").expect("dove");
    assert_eq!(dove.position.as_deref(), Some("pDOVE_LAND"));
    assert_eq!(dove.moves, 1);
    session
        .execute_action("CircleDove", &["DOVE", "pDOVE_CIRCLE", "256"])
        .expect("CircleDove");
    assert_eq!(
        session
            .presentation()
            .doves
            .get("dove")
            .unwrap()
            .circling_radius,
        Some(256)
    );
    session
        .execute_action("RemoveDove", &["DOVE"])
        .expect("RemoveDove");
    assert!(session.presentation().doves.is_empty());

    session
        .execute_action("SetInsideLightRadius", &["512", "0"])
        .expect("inside");
    session
        .execute_action("SetOutsideLightRadius", &["1024", "0"])
        .expect("outside");
    assert_eq!(session.presentation().light_radii.inside_value, Some(512));
    assert_eq!(session.presentation().light_radii.outside_value, Some(1024));
    session
        .execute_action("RestoreInsideLightRadius", &["5"])
        .expect("restore inside");
    session
        .execute_action("RestoreOutsideLightRadius", &["0"])
        .expect("restore outside");
    assert_eq!(session.presentation().light_radii.inside_value, None);
    assert_eq!(session.presentation().light_radii.outside_value, None);
    assert_eq!(session.presentation().light_radii.inside_restore_count, 1);
    assert_eq!(session.presentation().light_radii.outside_restore_count, 1);

    session
        .execute_action("StealAllPlayersEquipmentAndPlaceAt", &["pEQUIP"])
        .expect("StealAll");
    let theft = session
        .presentation()
        .equipment_theft
        .as_ref()
        .expect("theft");
    assert_eq!(theft.position, "pEQUIP");
    assert!(theft.cleared);

    session
        .execute_action("FX_Torch", &["1", "2", "3"])
        .expect("FX_Torch");
    session
        .execute_action(
            "FX_SkornDiesInAShowerOfGoreAndMulitcolouredSpiritsAndHisSoulIsSuckedInToTheHeartForever",
            &["SKORN"],
        )
        .expect("FX Skorn");
    assert_eq!(session.presentation().effects.len(), 2);
    assert!(matches!(
        session.execute_action("PlaceBFlys", &["bad", "2"]),
        Err(SessionError::InvalidState(_))
    ));
}

#[test]
fn p1_g8_g9_filters_sight_controls_cart_and_special_predicates() {
    let fixture = Fixture::new();
    fixture.write_text(
        "levels/demo/rtr.dat",
        "100,100,ewcart\r\ncart1\r\n;\r\n800,800,ewcart\r\ncart2\r\n;\r\n",
    );
    write_diingot_object(&fixture);
    let mut session = make_session(&fixture, 26);
    session.load_map("demo").expect("load demo");
    spawn_character(&mut session, "TARGET", 220, 282);

    assert!(eval_condition(&mut session, "CARTINAREA-1-outside"));
    assert!(!eval_condition(&mut session, "CARTINAREA-2-outside"));
    assert_eq!(
        session
            .presentation()
            .carts
            .get(&1)
            .and_then(|c| c.position),
        Some((100, 100))
    );
    session
        .execute_action("MoveCart", &["2", "w"])
        .expect("MoveCart");
    assert_eq!(
        session
            .presentation()
            .carts
            .get(&2)
            .and_then(|c| c.position),
        Some((544, 800))
    );
    session
        .execute_action("MoveCart", &["2", "n"])
        .expect("MoveCart n");
    assert!(eval_condition(&mut session, "CARTINAREA-2-outside"));

    session
        .execute_action("Filter", &["TARGET", "Timeout", "1", "AttackDemo2"])
        .expect("Filter timeout");
    {
        let filter = session
            .presentation()
            .inline_filters
            .last()
            .expect("inline filter");
        assert_eq!(filter.kind, "Timeout");
        assert_eq!(filter.remaining_ticks, Some(10));
        assert_eq!(filter.action_subcommand, "AttackDemo2");
        assert!(filter.active);
    }
    for _ in 0..10 {
        session.tick();
    }
    assert!(
        session
            .presentation()
            .inline_filters
            .last()
            .unwrap()
            .completed
    );
    session
        .execute_action("Filter", &["TARGET", "CompletesOnDamaged", "Wander"])
        .expect("Filter damaged");
    session
        .execute_action("NormalDamage", &["TARGET", "5"])
        .expect("NormalDamage");
    session.tick();
    let filter = session.presentation().inline_filters.last().unwrap();
    assert!(filter.completed);
    assert_eq!(filter.kind, "CompletesOnDamaged");

    session
        .execute_action("DelayControl", &["TARGET", "1", "2"])
        .expect("DelayControl");
    assert_eq!(session.presentation().delayed_controls.len(), 1);
    session
        .execute_action("PushControl", &["TARGET"])
        .expect("PushControl");
    assert_eq!(
        session
            .presentation()
            .controller_stacks
            .get("target")
            .unwrap()
            .push_count,
        1
    );
    session
        .execute_action("PopControl", &["TARGET"])
        .expect("PopControl");
    assert_eq!(
        session
            .presentation()
            .controller_stacks
            .get("target")
            .unwrap()
            .pop_count,
        1
    );
    session
        .execute_action(
            "SwitchOnSightOfPlayer",
            &["TARGET", "SetScriptFlagControl", "gg_sight_seen"],
        )
        .expect("SwitchOnSightOfPlayer");
    session
        .execute_action("GiveSightOfPlayerTo", &["TARGET"])
        .expect("GiveSightOfPlayerTo");
    assert_eq!(session.flag("gg_sight_seen"), Some(0));
    let trigger = session
        .presentation()
        .sight_triggers
        .last()
        .expect("trigger");
    assert!(trigger.triggered && trigger.applied);
    assert!(session.presentation().sight_of_player.contains("target"));

    session
        .execute_action("AggressiveSpider", &["TARGET"])
        .expect("AggressiveSpider");
    assert!(session.presentation().aggressive_spiders.contains("target"));
    session
        .execute_action("SynchronizeWith", &["TARGET", "P"])
        .expect("SynchronizeWith");
    session
        .execute_action("RunAwayFrom", &["TARGET", "P"])
        .expect("RunAwayFrom");
    session
        .execute_action("SpiderAttack", &["TARGET"])
        .expect("SpiderAttack");
    assert!(
        session
            .presentation()
            .special_controls
            .iter()
            .any(|record| record.kind == "synchronizewith")
    );
    assert!(
        session
            .presentation()
            .special_controls
            .iter()
            .any(|record| record.kind == "runawayfrom")
    );
    assert!(
        session
            .presentation()
            .special_controls
            .iter()
            .any(|record| record.kind == "spiderattack")
    );

    session
        .execute_action("SetGoodBad", &["TARGET", "bad"])
        .expect("SetGoodBad bad");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .unwrap()
            .ai
            .alignment,
        Some(Alignment::Bad)
    );
    assert_eq!(
        session.presentation().factions.get("target"),
        Some(&Alignment::Bad)
    );
    session
        .execute_action("SetGoodBad", &["TARGET"])
        .expect("SetGoodBad default");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .unwrap()
            .ai
            .alignment,
        Some(Alignment::Good)
    );

    // CC- reports control completion: capture and active AI controllers block.
    session
        .execute_action("Capture", &["TARGET", "cM_POINT"])
        .expect("Capture");
    assert!(!eval_condition(&mut session, "CC-TARGET"));
    assert!(session.dialogue().has_pending_control("TARGET"));
    session
        .execute_action("UUComplete", &["TARGET"])
        .expect("UUComplete capture");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Character {
            char_id: "TARGET".to_owned(),
            timeout_ticks: None,
        })
    );
    for _ in 0..9 {
        session.tick();
        assert!(session.dialogue().has_pending_control("TARGET"));
        assert!(
            session
                .presentation()
                .active_captures
                .contains_key("target")
        );
    }
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Character {
            char_id: "TARGET".to_owned(),
            timeout_ticks: None,
        })
    );
    session.tick();
    assert!(!session.dialogue().has_pending_control("TARGET"));
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    assert!(eval_condition(&mut session, "CC-TARGET"));

    session
        .execute_action("MoveC", &["TARGET", "DM_start"])
        .expect("MoveC");
    assert!(!eval_condition(&mut session, "CC-TARGET"));
    assert!(session.dialogue().has_pending_control("TARGET"));
    session
        .execute_action("UUComplete", &["TARGET"])
        .expect("UUComplete MoveC");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Character {
            char_id: "TARGET".to_owned(),
            timeout_ticks: None,
        })
    );
    session.execute_action("StopC", &["TARGET"]).expect("StopC");
    session.tick();
    assert!(!session.dialogue().has_pending_control("TARGET"));
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);
    assert!(eval_condition(&mut session, "CC-TARGET"));

    // GOTORE- counts diingot in the player backpack.
    assert!(!eval_condition(&mut session, "GOTORE-100"));
    session
        .execute_action("AwardOb", &["P", "diingot", "Ore", "100"])
        .expect("AwardOb ore");
    assert!(eval_condition(&mut session, "GOTORE-100"));
    session
        .execute_action("DeleteObjectsInBackpackWithID", &["P", "diingot", "100"])
        .expect("delete ore");
    assert!(!eval_condition(&mut session, "GOTORE-100"));

    // Visibility predicate and level-set state.
    session
        .execute_action("MakeInvisible", &["P"])
        .expect("MakeInvisible");
    assert!(eval_condition(&mut session, "ISINVISIBLE-P"));
    session
        .execute_action("MakeVisible", &["P"])
        .expect("MakeVisible");
    assert!(!eval_condition(&mut session, "ISINVISIBLE-P"));
    session
        .execute_action("SetLevelSet", &["demo_sets", "on"])
        .expect("SetLevelSet");
    assert_eq!(
        session.presentation().level_sets.get("demo_sets"),
        Some(&true)
    );

    assert!(matches!(
        session.execute_action("Filter", &["TARGET", "Timeout", "bad", "Wander"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("SetGoodBad", &["TARGET", "sideways"]),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(
        session.execute_action("GainMP", &["P"]),
        Err(SessionError::InvalidState(_))
    ));
}
