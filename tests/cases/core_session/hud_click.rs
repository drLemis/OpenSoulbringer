//! HUD hit-testing, click dispatch, consumption, and scaling tests (#125).

use crate::common::Fixture;
use opensoulbringer::app::hud_click::{HudClickResponse, dispatch_hud_click, hud_hit_test_output};
use opensoulbringer::app::input::InputAction;
use opensoulbringer::app::parity::{ComboDefinition, PanelScreen, SidebarCategory};
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::render3d::{
    HUD_SIDEBAR_PANEL, HudClickAction, HudHit, hud_combo_button_rects,
    hud_combo_editor_action_row_rect, hud_combo_editor_loop_rect, hud_combo_editor_name_rect,
    hud_combo_editor_names_rect, hud_hit_test,
};
use opensoulbringer::renderer::{PresentOptions, present_rect};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::UI_LAYOUT;

fn obj_line(bucket: u8, id: &str, class: u16, subtype: u16, max_stack: u8) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = format!("na_{id}");
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[17] = subtype.to_string();
    tokens[18] = "100".to_owned();
    tokens[26] = "1".to_owned();
    tokens[27] = "10".to_owned();
    tokens[28] = max_stack.to_string();
    tokens[31] = "25".to_owned();
    tokens[32] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "0".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

#[allow(clippy::too_many_arguments)]
fn action_line(
    id: i32,
    object: &str,
    label: &str,
    weapon: &str,
    param5: i32,
    frame: u16,
    capture: &str,
    resource: i32,
    execution: u16,
    requirement: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} {label} ad0000 {param5} 0 0 0 0 0 0 0 0 {weapon} {frame} {capture} {resource} {execution} {requirement} {spell} 0 0 0 0 END"
    )
}

fn fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        obj_line(1, "apple", 2, 0, 1),
        obj_line(1, "bread", 2, 0, 1),
        obj_line(5, "knife", 3, 2, 1),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
    let actions = [
        action_line(0, "apple", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(1, "bread", "eat", "#", 0, 1, "#", 0, 0, 0, "#"),
        action_line(512, "knife", "cut", "M1H", 0, 1, "#", 0, 0, 0, "#"),
    ]
    .join("\n");
    fixture.write_text("data/actions.dat", &actions);
    fixture
}

fn session(fixture: &Fixture, items: &[&str]) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(710)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    for item in items {
        session
            .execute_action("AwardOb", &["P", item, item, "1"])
            .expect("award item");
    }
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.secondary[0] = 100;
        player.max_hp = 100;
        player.hp = 50;
    }
    session.refresh_action_sidebar();
    session
}

fn center(rect: opensoulbringer::renderer::Rect) -> (f32, f32) {
    (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
}

#[test]
fn bottom_bar_buttons_open_panels_and_noninteractive_areas_are_consumed() {
    let fixture = fixture();
    let mut session = session(&fixture, &["apple"]);
    let state = hud_state_from_session(&session, None);
    let hud = UI_LAYOUT.hud;

    for (rect, expected_panel) in [
        (hud.hit_inventory, PanelScreen::Inventory),
        (hud.hit_character, PanelScreen::Character),
        (hud.hit_options, PanelScreen::Options),
    ] {
        let hit = hud_hit_test(center(rect), Some(&state)).expect("HUD hit");
        let response = dispatch_hud_click(&mut session, hit);
        assert_eq!(
            response,
            HudClickResponse {
                panel: Some(expected_panel),
                feedback: None,
            }
        );
    }

    // Compass is an original clickable button; with no stuck state model the
    // click is still consumed with visible feedback.
    let compass = hud_hit_test(center(hud.hit_compass), Some(&state)).expect("compass");
    assert_eq!(compass, HudHit::Action(HudClickAction::Compass));
    let response = dispatch_hud_click(&mut session, compass);
    assert!(response.panel.is_none());
    assert!(response.feedback.is_some());
    assert!(hud_hit_test(center(hud.hit_right_orb), Some(&state)).is_some());

    // Non-interactive gauges and panel background are HUD hits that consume the
    // click without changing session state or requesting a screen.
    let before = hud_state_from_session(&session, None);
    for pointer in [
        center(hud.hit_hit_points),
        center(hud.hit_mana),
        center(hud.hit_enemy),
        center(hud.hit_enemy_hp),
        (636.0, 250.0),
        (250.0, 478.0),
        (150.0, 450.0),
    ] {
        let hit = hud_hit_test(pointer, Some(&state)).expect("HUD region must consume");
        let response = dispatch_hud_click(&mut session, hit);
        assert_eq!(response, HudClickResponse::default());
    }
    assert_eq!(hud_state_from_session(&session, None), before);

    // World area outside HUD returns None so only these clicks reach world
    // routing. Right-column/bottom-bar edges follow the source coarse test.
    for pointer in [
        (100.0, 100.0),
        (320.0, 240.0),
        (530.0, 200.0),
        (100.0, 415.0),
    ] {
        assert_eq!(hud_hit_test(pointer, Some(&state)), None, "{pointer:?}");
    }
    assert_eq!(
        hud_hit_test((534.0, 200.0), Some(&state)),
        Some(HudHit::Consumed)
    );
    assert_eq!(
        hud_hit_test((5.0, 460.0), Some(&state)),
        Some(HudHit::Consumed)
    );
}

#[test]
fn sidebar_category_object_and_action_slot_clicks_trigger_actions() {
    let fixture = fixture();
    let mut session = session(&fixture, &["apple", "bread", "knife"]);
    let state = hud_state_from_session(&session, None);
    let hud = UI_LAYOUT.hud;

    // Category icons select the matching sidebar category.
    let hit = hud_hit_test(center(hud.hit_icons[4]), Some(&state)).expect("food icon");
    assert_eq!(hit, HudHit::Action(HudClickAction::Category(4)));
    dispatch_hud_click(&mut session, hit);
    assert_eq!(
        session.action_sidebar().selected_category(),
        SidebarCategory::Food
    );
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("apple")
    );

    // Weapon selector arrows cycle objects in the selected category.
    let next = hud_hit_test(center(hud.hit_weapon[2]), Some(&state)).expect("next arrow");
    assert_eq!(next, HudHit::Action(HudClickAction::WeaponNext));
    dispatch_hud_click(&mut session, next);
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("bread")
    );
    let prev = hud_hit_test(center(hud.hit_weapon[0]), Some(&state)).expect("prev arrow");
    dispatch_hud_click(&mut session, prev);
    assert_eq!(
        session
            .action_sidebar()
            .current_object()
            .map(|o| o.name.as_str()),
        Some("apple")
    );

    // Clicking the first action row activates that slot.
    let state = hud_state_from_session(&session, None);
    let slot_hit = hud_hit_test(center(hud.hit_move_slots[0]), Some(&state)).expect("action row");
    assert_eq!(slot_hit, HudHit::Action(HudClickAction::ActionSlot(0)));
    let response = dispatch_hud_click(&mut session, slot_hit);
    assert_eq!(
        response.feedback.as_deref(),
        Some("Used eat"),
        "clicking the apple action slot must invoke item use"
    );
    let hp = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .hp;
    assert_eq!(hp, 70);

    // The weapon box activates the currently highlighted action.
    session.select_sidebar_category(InputAction::SelectMeleeWeapons);
    let state = hud_state_from_session(&session, None);
    let weapon_hit = hud_hit_test(center(hud.hit_weapon[1]), Some(&state)).expect("weapon box");
    assert_eq!(weapon_hit, HudHit::Action(HudClickAction::WeaponBox));
    let response = dispatch_hud_click(&mut session, weapon_hit);
    assert!(response.feedback.is_some());
}

#[test]
fn combo_buttons_and_combo_editor_clicks_dispatch_without_world_fallthrough() {
    let fixture = fixture();
    let mut session = session(&fixture, &["knife"]);
    session.select_sidebar_category(InputAction::SelectMeleeWeapons);
    session.select_sidebar_action_index(0);
    let action = session
        .action_sidebar()
        .current_action()
        .expect("knife action")
        .clone();
    session
        .combo_editor_mut()
        .add_action(action.to_combo_action())
        .expect("add action");
    session
        .combo_editor_mut()
        .add_combo(ComboDefinition::new("Combo2"));
    session.persist_combo_editor();

    // Live top-center combo buttons and source lower-slot rows both activate
    // the matching combo button (combat-only rejection is surfaced).
    let state = hud_state_from_session(&session, None);
    let live_button = center(hud_combo_button_rects(2)[0]);
    let hit = hud_hit_test(live_button, Some(&state)).expect("live combo button");
    assert_eq!(hit, HudHit::Action(HudClickAction::ComboButton(0)));
    let response = dispatch_hud_click(&mut session, hit);
    assert_eq!(
        response.feedback.as_deref(),
        Some("Combos are only usable in combat")
    );

    let source_slot = center(UI_LAYOUT.hud.hit_slots[1]);
    let hit = hud_hit_test(source_slot, Some(&state)).expect("source combo slot");
    assert_eq!(hit, HudHit::Action(HudClickAction::ComboButton(1)));
    assert_eq!(
        dispatch_hud_click(&mut session, hit).feedback.as_deref(),
        Some("Combos are only usable in combat")
    );

    // The source COMBO row opens the combo editor panel.
    let combo_row =
        hud_hit_test(center(UI_LAYOUT.hud.hit_combo), Some(&state)).expect("combo editor button");
    assert_eq!(combo_row, HudHit::Action(HudClickAction::ComboEditor));
    assert_eq!(
        dispatch_hud_click(&mut session, combo_row).panel,
        Some(PanelScreen::Combo)
    );

    // Modal editor overlay: all pixels are consumed; rows/name/loop/combos act.
    session.set_combo_editor_open(true);
    let state = hud_state_from_session(&session, None);

    let name_hit =
        hud_hit_test(center(hud_combo_editor_name_rect()), Some(&state)).expect("combo name");
    assert_eq!(name_hit, HudHit::Action(HudClickAction::ComboEditorName));
    dispatch_hud_click(&mut session, name_hit);
    assert!(session.combo_editor().is_renaming());
    session.combo_editor_mut().cancel_rename();

    let row_hit = hud_hit_test(center(hud_combo_editor_action_row_rect(0)), Some(&state))
        .expect("combo action row");
    assert_eq!(
        row_hit,
        HudHit::Action(HudClickAction::ComboEditorAction(0))
    );
    dispatch_hud_click(&mut session, row_hit);
    assert_eq!(session.combo_editor().selected_action_index(), Some(0));

    let loop_hit = hud_hit_test(center(hud_combo_editor_loop_rect(0)), Some(&state))
        .expect("combo loop marker");
    assert_eq!(loop_hit, HudHit::Action(HudClickAction::ComboEditorLoop(0)));
    let response = dispatch_hud_click(&mut session, loop_hit);
    assert_eq!(session.combo_editor().loop_start(), Some(0));
    assert_eq!(response.feedback.as_deref(), Some("Loop start: action 1"));
    assert_eq!(session.combo_editor().current_combo().actions.len(), 1);

    let names = hud_combo_editor_names_rect();
    let next_combo = hud_hit_test(
        (names.x + names.width * 0.75, names.y + names.height * 0.5),
        Some(&state),
    )
    .expect("combo names");
    assert_eq!(
        next_combo,
        HudHit::Action(HudClickAction::ComboEditorNextCombo)
    );
    dispatch_hud_click(&mut session, next_combo);
    assert_eq!(session.combo_editor().current_combo_index(), 1);

    // Clicking outside the editor panel is still consumed (modal overlay).
    let outside = hud_hit_test((10.0, 10.0), Some(&state)).expect("modal consume");
    assert_eq!(outside, HudHit::Consumed);
    assert_eq!(
        dispatch_hud_click(&mut session, outside),
        HudClickResponse::default()
    );
}

#[test]
fn hud_hit_testing_tracks_output_scaling_and_present_mapping() {
    let fixture = fixture();
    let session = session(&fixture, &["apple"]);
    let state = hud_state_from_session(&session, None);
    let inventory_center = center(UI_LAYOUT.hud.hit_inventory);
    let world_point = (100.0f32, 100.0f32);

    let cases = [
        (
            (640u32, 480u32),
            (640u32, 480u32),
            PresentOptions::default(),
        ),
        ((640, 480), (1024, 768), PresentOptions::default()),
        ((640, 480), (1024, 600), PresentOptions::default()),
        (
            (640, 480),
            (1024, 768),
            PresentOptions {
                keep_aspect: true,
                ..PresentOptions::default()
            },
        ),
        (
            (640, 480),
            (1024, 600),
            PresentOptions {
                integer_scale: true,
                ..PresentOptions::default()
            },
        ),
    ];

    for (source, surface, options) in cases {
        let rect = present_rect(source.0, source.1, surface.0, surface.1, options);
        let map = |point: (f32, f32)| -> (f64, f64) {
            (
                f64::from(rect.x) + f64::from(point.0) / 640.0 * f64::from(rect.width),
                f64::from(rect.y) + f64::from(point.1) / 480.0 * f64::from(rect.height),
            )
        };
        let hit = hud_hit_test_output(
            map(inventory_center),
            source,
            surface,
            options,
            Some(&state),
        );
        assert_eq!(
            hit,
            Some(HudHit::Action(HudClickAction::Inventory)),
            "inventory hit at {surface:?} with {options:?}"
        );
        let gauge = center(UI_LAYOUT.hud.hit_hit_points);
        assert_eq!(
            hud_hit_test_output(map(gauge), source, surface, options, Some(&state)),
            Some(HudHit::Action(HudClickAction::HitPointsGauge)),
            "gauge consume at {surface:?} with {options:?}"
        );
        assert_eq!(
            hud_hit_test_output(map(world_point), source, surface, options, Some(&state)),
            None,
            "world click must stay outside HUD at {surface:?} with {options:?}"
        );
    }

    // The live sidebar panel is entirely inside the coarse HUD region at all
    // sizes; a blank panel point must consume and not return a world click.
    let blank = (HUD_SIDEBAR_PANEL.x + 41.0, HUD_SIDEBAR_PANEL.y + 59.0);
    let rect = present_rect(640, 480, 1024, 600, PresentOptions::default());
    let output_point = (
        f64::from(rect.x) + f64::from(blank.0) / 640.0 * f64::from(rect.width),
        f64::from(rect.y) + f64::from(blank.1) / 480.0 * f64::from(rect.height),
    );
    assert_eq!(
        hud_hit_test_output(
            output_point,
            (640, 480),
            (1024, 600),
            PresentOptions::default(),
            Some(&state)
        ),
        Some(HudHit::Consumed)
    );
}
