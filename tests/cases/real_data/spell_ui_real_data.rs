//! Ignored real-data tests for issue #76 original spell (`spel`) tile screen,
//! one-shot `SpellPanel` request flow, UI cast action path, and HUD feedback.

use std::path::{Path, PathBuf};

use opensoulbringer::app::common::hud_view_from_session;
use opensoulbringer::app::screens::{
    Screen, ScreenInput, ScreenOutcome, ScreenStack, SpellScreenAction, perform_spell_action,
    spell_screen_view_from_session, spell_state_from_session,
};
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{CharacterSpawn, WorldPosition};
use opensoulbringer::inventory::SpellSchool;
use opensoulbringer::renderer::{Color, Quad, Rect, RenderConfig, Renderer, RgbaFrame, UvRect};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{
    TextUiAssets, TileBackground, draw_hud_screen, draw_spell_screen, resolved_spell_status_line,
};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

fn game_data_dir(root: &Path) -> PathBuf {
    let data = root.join("data");
    if data.is_dir() {
        data
    } else {
        root.to_path_buf()
    }
}

fn render_frame(
    renderer: &mut Renderer,
    draw: impl FnOnce(&mut Renderer) -> Result<(), opensoulbringer::text::TextError>,
) -> RgbaFrame {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw(renderer).expect("draw frame");
    renderer.end_frame().expect("end frame")
}

fn non_black_pixels(frame: &RgbaFrame) -> usize {
    frame
        .pixels()
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[0] > 8 || pixel[1] > 8 || pixel[2] > 8)
        .count()
}

fn player_mana(session: &GameSession) -> i16 {
    session
        .entities()
        .find_character_by_name("P")
        .expect("P entity")
        .secondary[0]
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
fn real_spell_ui_panel_request_cast_flow_and_render() {
    let root = game_root();
    let data_dir = game_data_dir(&root);
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(76)).expect("session");
    session.load_map("eriv").expect("load eriv");
    assert_eq!(session.script_errors(), &[]);

    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P entity");
        player.stats[9] = 20;
        player.secondary[0] = 100;
        player.secondary[1] = 100;
        player.max_hp = 100;
        player.set_hp(50);
    }
    assert!(session.attune_school("P", SpellSchool::Dreams));

    // Spawn a nearby living target so Fire Bolt's automatic target selection
    // deterministically resolves TARGET instead of a map NPC.
    let target_id = {
        let player_position = session
            .entities()
            .find_character_by_name("P")
            .expect("P entity")
            .position;
        let mut spawn = CharacterSpawn::new("TARGET", "target");
        spawn.position = WorldPosition::new(
            player_position.x.saturating_add(1),
            player_position.y.saturating_add(1),
            player_position.z,
        );
        spawn.hp = 500;
        spawn.max_hp = 500;
        session
            .entities_mut()
            .spawn_character(spawn)
            .expect("spawn TARGET")
    };
    let hud_before_casts = hud_view_from_session(&session);
    assert!((hud_before_casts.health - 0.5).abs() < 1.0e-4);
    assert!((hud_before_casts.mana - 1.0).abs() < 1.0e-4);

    // Trigger the script SpellPanel request and consume it exactly once.
    session
        .execute_action("SpellPanel", &["DREAMS"])
        .expect("SpellPanel");
    let panel = session
        .take_spell_panel_request()
        .expect("first take returns SpellPanel request");
    assert_eq!(panel.school, "DREAMS");
    assert!(panel.active);
    assert_eq!(panel.request_count, 1);
    assert!(session.take_spell_panel_request().is_none());
    assert_eq!(
        session
            .presentation()
            .spell_panel
            .as_ref()
            .map(|panel| panel.active),
        Some(false)
    );

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let assets = TextUiAssets::load(&mut renderer, &data_dir).expect("load real UI assets");
    let spell_texture = assets
        .tile_background(&mut renderer, TileBackground::Spell)
        .expect("spell tile lookup")
        .expect("original spel tiles compose a background texture");
    assert!(
        assets.spell_examine_sheet(&mut renderer).is_some(),
        "original SPELLEX.BIN sheet decodes and uploads"
    );

    let expected_entries = session.spell_panel_entries("P", SpellSchool::Dreams).len();
    assert!(expected_entries >= 3, "Dreams should list its real spells");
    let state = spell_state_from_session(&session, &panel);
    assert_eq!(state.row_count, expected_entries);
    let view = spell_screen_view_from_session(&session, &state);
    assert_eq!(view.title, "e_txsp09");
    assert_eq!(view.school, "Dreams");
    assert!(
        view.subtitle
            .contains(&format!("spells: {expected_entries}")),
        "subtitle = {}",
        view.subtitle
    );
    assert_eq!(view.rows.len(), expected_entries);
    let fire_index = view
        .rows
        .iter()
        .position(|row| row.name == "e_act044")
        .expect("Dreams lists Fire Bolt e_act044");
    let heal_index = view
        .rows
        .iter()
        .position(|row| row.name == "e_act077")
        .expect("Dreams lists Minor Heal e_act077");
    assert!(view.rows[fire_index].learned && view.rows[fire_index].enabled);
    assert_eq!(view.rows[fire_index].cost, 15);
    assert!(view.rows[heal_index].learned && view.rows[heal_index].enabled);
    assert_eq!(view.rows[heal_index].cost, 20);

    // Vanilla spell screen uses the real tile background without dim overlay.
    let background_frame = render_frame(&mut renderer, |r| {
        let quad =
            Quad::textured(spell_texture, Rect::new(0.0, 0.0, 640.0, 480.0)).with_uv(UvRect::FULL);
        r.draw_ui_quad(&quad)
            .map_err(|error| opensoulbringer::text::TextError::Renderer(error.to_string()))
    });
    let first = render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view));
    assert_eq!(
        first,
        render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &view))
    );
    assert_eq!((first.width(), first.height()), (640, 480));
    assert!(non_black_pixels(&first) > 10_000);
    assert_eq!(
        first.pixel(0, 0),
        background_frame.pixel(0, 0),
        "vanilla spell frame keeps the original spel background visible"
    );

    // Fire Bolt via the ScreenStack Confirm -> SpellAction -> session path.
    let mut stack = ScreenStack::new();
    stack.push(Screen::Spell(state));
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell screen");
    };
    state.select_index(fire_index);
    let outcome = stack.handle_input(ScreenInput::Confirm);
    assert_eq!(
        outcome,
        ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
    );
    let ScreenOutcome::SpellAction(action) = outcome else {
        panic!("spell action");
    };
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell screen");
    };
    let target_hp_before = character_hp(&session, "TARGET");
    assert!(!perform_spell_action(&mut session, state, action));
    assert_eq!(player_mana(&session), 85);
    assert!(
        character_hp(&session, "TARGET") < target_hp_before,
        "Fire Bolt must damage TARGET through the UI action path"
    );
    assert!(session.recent_combat_events().iter().any(|event| {
        matches!(
            event,
            CombatEvent::DamageApplied { target, .. } if *target == target_id.0
        )
    }));
    let fire_status = state.status_line.clone().expect("fire bolt status");
    assert!(fire_status.contains("act044"), "status = {fire_status}");
    assert!(fire_status.contains("15 mana"), "status = {fire_status}");
    assert!(fire_status.contains("100 -> 85"), "status = {fire_status}");
    let fire_view = spell_screen_view_from_session(&session, state);
    assert_eq!(fire_view.status_line.as_deref(), Some(fire_status.as_str()));
    assert_eq!(fire_view.status_name_key.as_deref(), Some("e_act044"));
    let fire_display =
        resolved_spell_status_line(&assets, &fire_view).expect("localized fire status");
    assert!(
        fire_display.contains("Fire Bolt"),
        "status = {fire_display}"
    );
    assert!(!fire_display.contains("act044"), "status = {fire_display}");
    assert!(fire_view.rows.iter().all(|row| row.enabled));
    let fire_frame = render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &fire_view));
    assert_ne!(first, fire_frame);

    // Minor Heal on self from the screen action path.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("P entity");
        player.set_hp(50);
    }
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell screen");
    };
    state.select_index(heal_index);
    let outcome = stack.handle_input(ScreenInput::Confirm);
    assert_eq!(
        outcome,
        ScreenOutcome::SpellAction(SpellScreenAction::CastSelected)
    );
    let ScreenOutcome::SpellAction(action) = outcome else {
        panic!("spell action");
    };
    let Some(Screen::Spell(state)) = stack.top_mut() else {
        panic!("spell screen");
    };
    assert!(!perform_spell_action(&mut session, state, action));
    assert_eq!(player_mana(&session), 65);
    assert_eq!(character_hp(&session, "P"), 75);
    let heal_status = state.status_line.clone().expect("heal status");
    assert!(heal_status.contains("act077"), "status = {heal_status}");
    assert!(heal_status.contains("20 mana"), "status = {heal_status}");
    assert!(heal_status.contains("85 -> 65"), "status = {heal_status}");
    let heal_view = spell_screen_view_from_session(&session, state);
    assert_eq!(heal_view.status_line.as_deref(), Some(heal_status.as_str()));
    assert_eq!(heal_view.status_name_key.as_deref(), Some("e_act077"));
    let heal_display =
        resolved_spell_status_line(&assets, &heal_view).expect("localized heal status");
    assert!(
        heal_display.contains("Minor Heal"),
        "status = {heal_display}"
    );
    assert!(!heal_display.contains("act077"), "status = {heal_display}");
    assert!(heal_view.rows.iter().all(|row| row.enabled));
    let heal_frame = render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &heal_view));
    assert_ne!(fire_frame, heal_frame);
    assert_eq!(
        heal_frame,
        render_frame(&mut renderer, |r| draw_spell_screen(r, &assets, &heal_view))
    );

    // Closing the screen leaves the one-shot request consumed (no reopen).
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::Closed);
    assert!(stack.is_empty());
    assert!(session.take_spell_panel_request().is_none());

    // Session-derived HUD state reflects the casts: health 75/100, mana 65/100,
    // damaged living TARGET as the enemy bar, and the localized cast status.
    let mut hud_after_casts = hud_view_from_session(&session);
    assert!(
        (hud_after_casts.health - 0.75).abs() < 1.0e-4,
        "hud health = {}",
        hud_after_casts.health
    );
    assert!(
        (hud_after_casts.mana - 0.65).abs() < 1.0e-4,
        "hud mana = {}",
        hud_after_casts.mana
    );
    hud_after_casts.message = Some(heal_display.clone());

    let before_hud = render_frame(&mut renderer, |r| {
        draw_hud_screen(r, &assets, &hud_before_casts)
    });
    let after_hud = render_frame(&mut renderer, |r| {
        draw_hud_screen(r, &assets, &hud_after_casts)
    });
    assert_ne!(
        before_hud, after_hud,
        "session-derived HUD must show changed HP/mana/enemy health/status"
    );
    assert_eq!(
        after_hud,
        render_frame(&mut renderer, |r| {
            draw_hud_screen(r, &assets, &hud_after_casts)
        })
    );

    assets.release(&mut renderer);
    assert_eq!(renderer.texture_count(), 0);
}
