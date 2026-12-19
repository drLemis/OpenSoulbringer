//! Phase 8 P8.9.2 cutscene/dialogue overlay suppression tests.
//!
//! Target markers, hover/selection brackets, and fallback character markers
//! must draw in normal gameplay and stay hidden while a cutscene, dialogue, or
//! `PlayerControl off` state owns presentation.

use std::fs;

use crate::common::{
    follow_view, render_scene, run_replay, session_with_demo, stderr, terrain_fixture,
};
use opensoulbringer::app::common::{hud_visible_from_session, world_markers_visible_from_session};
use opensoulbringer::app::terrain::TerrainView;
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::render3d::quantize_rgb565_buffer;
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{GameSession, LightRadiusState};

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16) -> CharacterId {
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, 0);
    spawn.facing = 0.0;
    spawn.hp = 100;
    spawn.max_hp = 100;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character")
}

fn move_player_to(session: &mut GameSession, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = WorldPosition::new(x, y, z);
}

fn render_indicators(
    renderer: &mut Renderer,
    view: &TerrainView,
    session: &GameSession,
    hovered: Option<CharacterId>,
    selected: Option<CharacterId>,
) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    view.draw_target_indicators(renderer, session, hovered, selected)
        .expect("draw target indicators");
    let frame = renderer.end_frame().expect("end frame");
    frame.pixels().to_vec()
}

fn render_scene_with_indicators(
    renderer: &mut Renderer,
    view: &mut TerrainView,
    session: &GameSession,
    hovered: Option<CharacterId>,
    selected: Option<CharacterId>,
) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    view.draw_scene(renderer, session, None)
        .expect("draw scene");
    view.draw_target_indicators(renderer, session, hovered, selected)
        .expect("draw target indicators");
    let frame = renderer.end_frame().expect("end frame");
    let quantized = quantize_rgb565_buffer(frame.pixels());
    RgbaFrame::new(frame.width(), frame.height(), quantized)
        .expect("quantized frame")
        .pixels()
        .to_vec()
}

fn count_pixels_matching(pixels: &[u8], expected: [u8; 3]) -> usize {
    pixels
        .chunks_exact(4)
        .filter(|pixel| pixel[0..3] == expected)
        .count()
}

#[test]
fn cutscene_and_dialogue_suppress_world_target_marker_but_gameplay_keeps_it() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    move_player_to(&mut session, 300, 380);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);

    // The demo fixture has a nearby non-container entity object; its marker is
    // the golden default target square.
    session.clear_world_interaction_state();
    let baseline = render_scene(&mut renderer, &mut view, &session);

    let target = session.refresh_world_target().expect("nearby target");
    assert_eq!(
        target.kind(),
        opensoulbringer::session::WorldTargetKind::Object
    );
    assert!(world_markers_visible_from_session(&session));
    let gameplay = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        baseline, gameplay,
        "normal gameplay must draw the world target marker"
    );

    // Widescreen cutscene: the target is still selected, but the marker is
    // suppressed so the Cutscene frame matches the no-marker frame.
    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    assert!(!hud_visible_from_session(&session));
    assert!(!world_markers_visible_from_session(&session));
    let cutscene_with_target = render_scene(&mut renderer, &mut view, &session);
    session.clear_world_interaction_state();
    let cutscene_without_target = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        cutscene_with_target, cutscene_without_target,
        "cutscene frames must not draw the golden world target marker"
    );

    // Restoring gameplay restores the marker.
    session
        .execute_action("Widescreen", &["FALSE"])
        .expect("Widescreen FALSE");
    session.refresh_world_target();
    assert_eq!(
        render_scene(&mut renderer, &mut view, &session),
        gameplay,
        "normal gameplay target marker must return after the cutscene"
    );

    // Dialogue speech hides the marker as well.
    session
        .dialogue_mut()
        .quick_say("as0001", None)
        .expect("quick say");
    assert!(session.dialogue().is_speaking());
    assert!(!world_markers_visible_from_session(&session));
    let dialogue_with_target = render_scene(&mut renderer, &mut view, &session);
    session.clear_world_interaction_state();
    let dialogue_without_target = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        dialogue_with_target, dialogue_without_target,
        "dialogue frames must not draw the golden world target marker"
    );
    session.skip_speech();
    session.refresh_world_target();
    assert_eq!(
        render_scene(&mut renderer, &mut view, &session),
        gameplay,
        "normal gameplay target marker must return after dialogue"
    );

    // PlayerControl off alone also suppresses the marker.
    session.clear_world_interaction_state();
    session
        .execute_action("PlayerControl", &["off"])
        .expect("PlayerControl off");
    session.refresh_world_target();
    let control_off = render_scene(&mut renderer, &mut view, &session);
    assert!(!world_markers_visible_from_session(&session));
    session.clear_world_interaction_state();
    assert_eq!(
        control_off,
        render_scene(&mut renderer, &mut view, &session)
    );
    session
        .execute_action("PlayerControl", &["on"])
        .expect("PlayerControl on");
    assert!(world_markers_visible_from_session(&session));

    view.release(&mut renderer);
}

#[test]
fn cutscene_and_dialogue_suppress_hover_and_selected_target_brackets() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let npc = spawn_character(&mut session, "ALLIS", 220, 282);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);

    // Hover bracket is parchment gold; selected bracket is warm red.
    let hovered = render_indicators(&mut renderer, &view, &session, Some(npc), None);
    assert!(
        count_pixels_matching(&hovered, [255, 238, 176]) > 0,
        "gameplay hover bracket must draw gold pixels"
    );
    let selected = render_indicators(&mut renderer, &view, &session, None, Some(npc));
    assert!(
        count_pixels_matching(&selected, [236, 96, 72]) > 0,
        "gameplay selected bracket must draw red pixels"
    );

    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    assert!(
        render_indicators(&mut renderer, &view, &session, Some(npc), Some(npc))
            .chunks_exact(4)
            .all(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "cutscene must not draw hover or selected target brackets"
    );

    session
        .execute_action("Widescreen", &["FALSE"])
        .expect("Widescreen FALSE");
    let gameplay =
        render_scene_with_indicators(&mut renderer, &mut view, &session, Some(npc), Some(npc));
    // render_scene applies RGB565 quantization: gold -> (255,239,181),
    // warm red -> (239,97,74).
    assert!(
        count_pixels_matching(&gameplay, [255, 239, 181]) > 0
            && count_pixels_matching(&gameplay, [239, 97, 74]) > 0,
        "gameplay draws both hover and selected brackets"
    );

    session
        .dialogue_mut()
        .quick_say("as0001", None)
        .expect("quick say");
    assert!(
        render_indicators(&mut renderer, &view, &session, Some(npc), Some(npc))
            .chunks_exact(4)
            .all(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "dialogue must not draw hover or selected target brackets"
    );
    session.skip_speech();
    assert_eq!(
        render_scene_with_indicators(&mut renderer, &mut view, &session, Some(npc), Some(npc)),
        gameplay,
        "target brackets return after dialogue"
    );

    view.release(&mut renderer);
}

#[test]
fn light_radius_state_draws_no_overlay_and_cutscene_suppresses_fallback_player_marker() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    session.clear_world_interaction_state();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);

    // Light-radius commands update session/predicate state only and draw no
    // helper overlay, in gameplay or cutscenes.
    let gameplay_baseline = render_scene(&mut renderer, &mut view, &session);
    session
        .execute_action("SetInsideLightRadius", &["1536", "0"])
        .expect("SetInsideLightRadius");
    let radii = &session.presentation().light_radii;
    assert_eq!(radii.inside_value, Some(1536));
    assert_eq!(radii.inside_mode, Some(0));
    let gameplay_with_light = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        gameplay_baseline, gameplay_with_light,
        "light-radius state must not draw a gameplay overlay"
    );

    // During a cutscene the missing-profile player fallback marker is
    // suppressed as well.
    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    let cutscene_with_light = render_scene(&mut renderer, &mut view, &session);
    session
        .execute_action("RestoreInsideLightRadius", &["0"])
        .expect("RestoreInsideLightRadius");
    let radii = &session.presentation().light_radii;
    assert_eq!(radii.inside_value, None);
    assert_eq!(radii.inside_restore_count, 1);
    assert_eq!(radii.last_inside_restore_mode, Some(0));
    let cutscene_without_light = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        cutscene_with_light, cutscene_without_light,
        "cutscene frames must not draw a golden light-radius square"
    );

    view.release(&mut renderer);

    // A missing-profile player fallback marker is visible in gameplay but not
    // during a cutscene. Compare fresh sessions so death/revival animation
    // state cannot affect the result.
    let render_fallback = |alive: bool, cutscene: bool| -> Vec<u8> {
        let fixture = terrain_fixture();
        let mut session = session_with_demo(&fixture.root);
        session.clear_world_interaction_state();
        if !alive {
            let player_id = session
                .entities()
                .find_character_by_name("P")
                .expect("player")
                .id;
            session
                .entities_mut()
                .character_mut(player_id)
                .expect("player mut")
                .set_hp(0);
        }
        if cutscene {
            session
                .execute_action("Widescreen", &["TRUE"])
                .expect("Widescreen TRUE");
        }
        let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
        let mut view = follow_view(&fixture, &mut renderer, &session);
        let frame = render_scene(&mut renderer, &mut view, &session);
        view.release(&mut renderer);
        frame
    };
    let alive_gameplay = render_fallback(true, false);
    let dead_gameplay = render_fallback(false, false);
    assert_ne!(
        dead_gameplay, alive_gameplay,
        "normal gameplay still draws the fallback player marker"
    );
    let alive_cutscene = render_fallback(true, true);
    let dead_cutscene = render_fallback(false, true);
    assert_eq!(
        alive_cutscene, dead_cutscene,
        "cutscene must not draw the fallback player marker"
    );
}

#[test]
fn skip_cutscene_clears_light_radius_state_without_drawing_marker() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    session.clear_world_interaction_state();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);

    let baseline = render_scene(&mut renderer, &mut view, &session);
    session
        .execute_action("SetInsideLightRadius", &["1536", "0"])
        .expect("SetInsideLightRadius");
    session
        .execute_action("SetOutsideLightRadius", &["1024", "0"])
        .expect("SetOutsideLightRadius");
    assert_eq!(session.presentation().light_radii.inside_value, Some(1536));
    assert_eq!(session.presentation().light_radii.outside_value, Some(1024));
    let with_light = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        baseline, with_light,
        "light-radius state must not draw a golden square"
    );

    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    assert!(session.skip_cutscene());
    assert_eq!(
        session.presentation().light_radii,
        LightRadiusState::default(),
        "skip_cutscene must clear light-radius state"
    );
    let after_skip = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        baseline, after_skip,
        "skipped cutscene leaves no light-radius marker and restores gameplay frames"
    );

    view.release(&mut renderer);
}

#[test]
fn replay_follow_frames_suppress_the_world_target_marker_during_cutscene() {
    let fixture = terrain_fixture();
    let gameplay_dir = fixture.path("replay_gameplay");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--camera",
            "follow",
            "--seed",
            "0",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            gameplay_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    // Add a SETUP cutscene flag to the same synthetic map; the replay target
    // refresh still finds the nearby object, but the marker must not draw.
    fixture.write_text("data/script/demo.s", "SETUP\n\tWidescreen TRUE\nEND\n");
    let cutscene_dir = fixture.path("replay_cutscene");
    let output = run_replay(
        &fixture,
        &[
            "--map",
            "demo",
            "--camera",
            "follow",
            "--seed",
            "0",
            "--ticks",
            "0",
            "--checkpoint-ticks",
            "0",
            "--frames-dir",
            cutscene_dir.to_str().unwrap(),
            "--quiet",
        ],
    );
    assert!(output.status.success(), "stderr: {}", stderr(&output));

    let gameplay = fs::read(gameplay_dir.join("frame_0.png")).expect("gameplay frame");
    let cutscene = fs::read(cutscene_dir.join("frame_0.png")).expect("cutscene frame");
    assert_ne!(
        gameplay, cutscene,
        "replay gameplay frame keeps the target marker; cutscene frame suppresses it"
    );
}
