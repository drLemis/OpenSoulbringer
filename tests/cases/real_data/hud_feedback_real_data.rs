//! Ignored original-data checks for P8.1.4 HUD feedback.
//!
//! Run with:
//!   $env:SOULBRINGER_GAME_DIR='E:\SteamLibrary\steamapps\common\Soulbringer'
//!   cargo test --test hud_feedback_real_data -- --ignored --nocapture

use std::path::{Path, PathBuf};

use opensoulbringer::app::common::{
    compass_needle_from_session, enemy_health_from_session, hud_weapon_from_session,
};
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::render3d::{HudAssets, HudMessageState, HudState, HudWeaponKind, draw_hud};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::session::{GameSession, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn session_with_eriv(root: &Path) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(root).with_seed(0).without_scripts()).expect("session");
    session.load_map("eriv").expect("load eriv");
    session
}

fn create_weapon(session: &mut GameSession, object_id: &str) -> u32 {
    let def_ref = session
        .item_db()
        .resolve_ref(object_id)
        .unwrap_or_else(|error| panic!("original item definition {object_id}: {error}"));
    let db = session.item_db().clone();
    let item = session
        .items_mut()
        .create_from_def(&db, def_ref, object_id, 100)
        .expect("create original weapon");
    item.0
}

fn render_hud_state(renderer: &mut Renderer, assets: &HudAssets, state: &HudState) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    draw_hud(renderer, assets, state).expect("draw HUD");
    renderer.end_frame().expect("end frame").pixels().to_vec()
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_data_script_message_and_equipped_weapon_render_deterministically() {
    let root = game_root();
    let mut session = session_with_eriv(&root);
    let player = session
        .entities()
        .find_character_by_name("P")
        .expect("original eriv player P");
    assert!(player.facing.is_finite());
    assert!(compass_needle_from_session(&session).is_finite());

    // Original script Message text with duration 1 (10 ticks).
    session
        .execute_action(
            "Message",
            &["Use scroll on Hex Stone to enable gateway.", "1"],
        )
        .expect("original-data Message action");
    let with_message = hud_state_from_session(&session, None);
    assert_eq!(with_message.messages.len(), 1);
    assert_eq!(
        with_message.messages[0].text,
        "Use scroll on Hex Stone to enable gateway."
    );
    assert_eq!(with_message.messages[0].remaining_ticks, Some(10));
    assert_eq!(
        with_message
            .messages
            .iter()
            .map(|message| message.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Use scroll on Hex Stone to enable gateway."]
    );

    let renderer_config = RenderConfig::headless(640, 480);
    let mut renderer = Renderer::new(&renderer_config).expect("headless renderer");
    let assets = HudAssets::load(&mut renderer, &root).expect("load original HUD assets");
    assert_eq!(assets.localizer().resolve("e_opt0ng"), "New Game");

    // Localization key rendering matches the resolved literal text.
    let mut key_state = with_message.clone();
    key_state.messages = vec![HudMessageState::new("e_opt0ng", Some(10))];
    let mut literal_state = with_message.clone();
    literal_state.messages = vec![HudMessageState::new("New Game", Some(10))];
    let key_frame = render_hud_state(&mut renderer, &assets, &key_state);
    let literal_frame = render_hud_state(&mut renderer, &assets, &literal_state);
    assert_eq!(
        key_frame, literal_frame,
        "MessageId key must localize on draw"
    );

    let message_frame = render_hud_state(&mut renderer, &assets, &with_message);
    let repeat_frame = render_hud_state(&mut renderer, &assets, &with_message);
    assert_eq!(
        message_frame, repeat_frame,
        "HUD frame must be deterministic"
    );

    for _ in 0..9 {
        session.tick();
    }
    assert_eq!(hud_state_from_session(&session, None).messages.len(), 1);
    session.tick();
    let after_expiry = hud_state_from_session(&session, None);
    assert!(after_expiry.messages.is_empty());
    let base_frame = render_hud_state(&mut renderer, &assets, &after_expiry);
    assert_ne!(
        message_frame, base_frame,
        "active script message must be visible in the rendered HUD"
    );

    // Actual original weapon definitions drive the weapon box.
    let longsword = create_weapon(&mut session, "longsword");
    session
        .hold_item("P", Some(opensoulbringer::inventory::ItemId(longsword)))
        .expect("hold original longsword");
    let sword_state = hud_state_from_session(&session, None);
    let sword = sword_state.weapon.as_ref().expect("longsword HUD weapon");
    assert_eq!(sword.object_id, "longsword");
    assert_eq!(sword.kind, HudWeaponKind::Sword);
    assert_eq!(sword.name_key, "una014");
    assert_eq!(hud_weapon_from_session(&session).as_ref(), Some(sword));
    let sword_frame = render_hud_state(&mut renderer, &assets, &sword_state);
    let sword_repeat = render_hud_state(&mut renderer, &assets, &sword_state);
    assert_eq!(
        sword_frame, sword_repeat,
        "weapon frame must be deterministic"
    );

    let knife = create_weapon(&mut session, "knife");
    session
        .hold_item("P", Some(opensoulbringer::inventory::ItemId(knife)))
        .expect("hold original knife");
    let knife_state = hud_state_from_session(&session, None);
    let knife_weapon = knife_state.weapon.as_ref().expect("knife HUD weapon");
    assert_eq!(knife_weapon.object_id, "knife");
    assert_eq!(knife_weapon.kind, HudWeaponKind::Dagger);
    assert_eq!(knife_weapon.name_key, "una011");
    let knife_frame = render_hud_state(&mut renderer, &assets, &knife_state);
    assert_ne!(
        sword_frame, knife_frame,
        "equipping a different weapon must change the HUD weapon display"
    );

    // Original eriv entities exist; no enemy bar is active without engagement.
    assert_eq!(enemy_health_from_session(&session), None);

    assets.release(&mut renderer);
}
