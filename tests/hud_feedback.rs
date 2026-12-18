#[path = "world_common.rs"]
mod common;

use common::Fixture;
use opensoulbringer::app::common::{
    active_hud_message_from_session, compass_needle_from_session, enemy_health_from_session,
    hud_messages_from_session, hud_view_from_session, hud_weapon_from_session,
};
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::render3d::{CURSOR_DEST, HudMessageState, HudWeaponKind};
use opensoulbringer::session::{GameSession, PlayerAttackOutcome, SessionConfig, SessionEvent};

fn weapon_line(bucket: u8, id: &str, name_key: &str, class: u16, subtype: u8) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = name_key.to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[4] = "1".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[12] = "1".to_owned();
    tokens[17] = subtype.to_string();
    tokens[18] = "100".to_owned();
    tokens[26] = "1".to_owned();
    tokens[27] = "10".to_owned();
    tokens[28] = "1".to_owned();
    tokens[31] = "0".to_owned();
    tokens[32] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "0".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    format!("{}\n", tokens.join(" "))
}

fn hud_fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        weapon_line(5, "longsword", "na_longsword", 3, 0),
        weapon_line(5, "greatsword", "na_greatsword", 3, 0),
        weapon_line(5, "knife", "una_knife", 3, 2),
        weapon_line(5, "mace", "na_mace", 3, 4),
        weapon_line(5, "bow", "na_bow", 5, 5),
    ]
    .join("");
    fixture.write_text("data/obj.dat", &obj);
    fixture
}

fn session_with_demo(fixture: &Fixture) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(7)).expect("session");
    session.load_map("demo").expect("load demo map");
    session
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
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn create_item(session: &mut GameSession, object_id: &str, name: &str) -> u32 {
    let def_ref = session
        .item_db()
        .resolve_ref(object_id)
        .expect("synthetic item definition");
    let db = session.item_db().clone();
    let item = session
        .items_mut()
        .create_from_def(&db, def_ref, name, 100)
        .expect("create item");
    item.0
}

#[test]
fn script_messages_drive_hud_state_and_expire_on_ticks() {
    let fixture = hud_fixture();
    let mut session = session_with_demo(&fixture);
    session.take_pending_events();

    session
        .execute_action("Message", &["Pick up the key.", "2"])
        .expect("Message");
    let expected = vec![HudMessageState::new("Pick up the key.", Some(20))];
    assert_eq!(hud_messages_from_session(&session), expected);
    assert_eq!(
        active_hud_message_from_session(&session).as_deref(),
        Some("Pick up the key.")
    );
    assert_eq!(
        hud_view_from_session(&session).message.as_deref(),
        Some("Pick up the key.")
    );
    let state = hud_state_from_session(&session, Some(CURSOR_DEST));
    assert_eq!(state.messages, expected);

    for _ in 0..19 {
        session.tick();
    }
    assert_eq!(
        hud_state_from_session(&session, None).messages,
        vec![HudMessageState::new("Pick up the key.", Some(1))]
    );
    session.tick();
    assert!(hud_state_from_session(&session, None).messages.is_empty());
    assert_eq!(hud_view_from_session(&session).message, None);

    // MessageId uses the same presentation path; localization is resolved by
    // the HUD/text asset localizer at draw time.
    session
        .execute_action("MessageId", &["e_opt0ng", "1"])
        .expect("MessageId");
    let state = hud_state_from_session(&session, None);
    assert_eq!(
        state.messages,
        vec![HudMessageState::new("e_opt0ng", Some(10))]
    );
    for _ in 0..10 {
        session.tick();
    }
    assert!(hud_state_from_session(&session, None).messages.is_empty());

    // Windowed feedback messages share the expiry path and do not emit script
    // message events.
    session.take_pending_events();
    session.push_hud_message("Attack ready", 2);
    assert_eq!(
        hud_state_from_session(&session, None).messages,
        vec![HudMessageState::new("Attack ready", Some(2))]
    );
    assert!(
        !session
            .pending_events()
            .iter()
            .any(|event| matches!(event, SessionEvent::Message { .. }))
    );
    session.tick();
    session.tick();
    assert!(hud_state_from_session(&session, None).messages.is_empty());
}

#[test]
fn enemy_bar_tracks_target_attack_and_death() {
    let fixture = hud_fixture();
    let mut session = session_with_demo(&fixture);
    assert_eq!(
        hud_state_from_session(&session, None).enemy_health,
        None,
        "no engaged enemy at rest"
    );

    let target = spawn_character(&mut session, "TARGET", 220, 282, 100, 100);
    let outcome = session.player_attack("TARGET");
    let (hp_after, damage) = match outcome {
        PlayerAttackOutcome::Hit {
            target_name,
            damage,
            hp_after,
            ..
        } => {
            assert_eq!(target_name, "TARGET");
            (f32::from(hp_after), damage)
        }
        other => panic!("expected hit, got {other:?}"),
    };
    assert!(damage > 0);
    let expected = hp_after / 100.0;
    let state = hud_state_from_session(&session, None);
    let enemy = state.enemy_health.expect("enemy bar after attacking");
    assert!(
        (enemy - expected).abs() < 1e-5,
        "bar {enemy} should match target HP fraction {expected}"
    );
    assert!(enemy < 1.0);

    // Explicit combat target selection updates the bar without an attack.
    let second = spawn_character(&mut session, "SECOND", 240, 282, 40, 100);
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.ai.target = Some(second);
    }
    let state = hud_state_from_session(&session, None);
    assert_eq!(state.enemy_health, Some(0.4));
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.ai.target = Some(target);
    }
    assert_eq!(
        hud_state_from_session(&session, None).enemy_health,
        Some(expected)
    );
    assert_eq!(enemy_health_from_session(&session), Some(expected));

    // Killing the target clears the bar once no living engaged enemy remains.
    session
        .entities_mut()
        .character_mut(second)
        .expect("second")
        .set_hp(0);
    session
        .entities_mut()
        .character_mut(target)
        .expect("target")
        .set_hp(0);
    let state = hud_state_from_session(&session, None);
    assert_eq!(state.enemy_health, None);
}

#[test]
fn equipped_weapon_changes_weapon_box_state() {
    let fixture = hud_fixture();
    let mut session = session_with_demo(&fixture);
    let initial = hud_state_from_session(&session, None);
    assert!(initial.weapon.is_none());
    // The legacy drawn-sword silhouette stays visible until a script sword
    // command changes `SwordState` or an equipped weapon replaces it.
    assert!(initial.weapon_sword);
    assert!(hud_weapon_from_session(&session).is_none());

    let longsword = create_item(&mut session, "longsword", "Longsword");
    session
        .hold_item("P", Some(opensoulbringer::inventory::ItemId(longsword)))
        .expect("hold longsword");
    let sword_state = hud_state_from_session(&session, None);
    let sword = sword_state.weapon.as_ref().expect("longsword weapon");
    assert_eq!(sword.object_id, "longsword");
    assert_eq!(sword.name_key, "na_longsword");
    assert_eq!(sword.kind, HudWeaponKind::Sword);
    assert!(sword.held);
    assert!(sword_state.weapon_sword);

    let knife_id = create_item(&mut session, "knife", "Knife");
    session
        .hold_item("P", Some(opensoulbringer::inventory::ItemId(knife_id)))
        .expect("hold knife");
    let knife_state = hud_state_from_session(&session, None);
    let knife = knife_state.weapon.as_ref().expect("knife weapon");
    assert_eq!(knife.object_id, "knife");
    assert_eq!(knife.kind, HudWeaponKind::Dagger);
    assert_ne!(knife_state.weapon, sword_state.weapon);

    // Same-family weapons carry distinct shape variants.
    let greatsword = create_item(&mut session, "greatsword", "Greatsword");
    session
        .hold_item("P", Some(opensoulbringer::inventory::ItemId(greatsword)))
        .expect("hold greatsword");
    let greatsword_state = hud_state_from_session(&session, None);
    let greatsword_weapon = greatsword_state.weapon.as_ref().expect("greatsword");
    assert_eq!(greatsword_weapon.kind, HudWeaponKind::Sword);
    assert_ne!(greatsword_state.weapon, sword_state.weapon);

    // The equipped/drawn mirror is used when no right-hand item is held.
    session
        .character_inventory_mut("P")
        .expect("P inventory")
        .equipment
        .make_held(None);
    let mirror = session
        .character_inventory_mut("P")
        .expect("P inventory")
        .equipment
        .equipped_mirror;
    if mirror.is_none() {
        let id = opensoulbringer::inventory::ItemId(knife_id);
        session
            .character_inventory_mut("P")
            .expect("P inventory")
            .equipment
            .equipped_mirror = Some(id);
    }
    let mirror_state = hud_state_from_session(&session, None);
    let mirror_weapon = mirror_state.weapon.as_ref().expect("mirror weapon");
    assert!(!mirror_weapon.held);
}

#[test]
fn compass_needle_follows_player_facing() {
    let fixture = hud_fixture();
    let mut session = session_with_demo(&fixture);
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.facing = -std::f32::consts::FRAC_PI_2;
    }
    let north = hud_state_from_session(&session, None);
    assert!(north.compass);
    assert!(north.compass_needle.abs() < 1e-5);
    assert!(compass_needle_from_session(&session).abs() < 1e-5);
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.facing = 0.0;
    }
    let east = hud_state_from_session(&session, None);
    assert!((east.compass_needle - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    assert_ne!(
        north.compass_needle.to_bits(),
        east.compass_needle.to_bits()
    );
}
