use std::collections::BTreeMap;

use crate::common::{
    Fixture, area_record, follow_view, render_scene, session_with_demo, terrain_fixture,
};
use opensoulbringer::app::presentation::{
    cart_visual_states, door_visual_states, draw_world_presentation_markers,
    effective_object_placements, rain_streaks, snow_options_for_session, weather_visual_state,
};
use opensoulbringer::app::terrain::{
    CameraPreference, TerrainView, follow_camera_for_session, project_world_position,
};
use opensoulbringer::entity::{DoorComponent, DoorSpawn, DoorState, WorldPosition};
use opensoulbringer::render3d::default_camera;
use opensoulbringer::renderer::{Color, Rect, RenderConfig, Renderer, output_to_ui_point};
use opensoulbringer::session::{GameSession, ScriptToggles, SessionConfig};

const CRATE_OB: &str = "\
SJLOBFILEV1.0\r\n\
\r\n\
VTXS 4\r\n\
OBJS 1\r\n\
POLY4 1\r\n\
POLY3 0\r\n\
FACE4 0\r\n\
\r\n\
VTXS\r\n\
\r\n\
-128,-128,0\r\n\
128,-128,0\r\n\
128,128,0\r\n\
-128,128,256\r\n\
\r\n\
OBJS\r\n\
\r\n\
4,1,0,0,0,0,0,0\r\n\
\r\n\
POLY4\r\n\
\r\n\
0,1,2,3\r\n\
0,64,64,0,0,0,64,64\r\n\
0\r\n\
0\r\n\
\r\n\
POLY3\r\n\
\r\n\
FACE4\r\n\
";

const TREE_OB: &str = "\
SJLOBFILEV1.0\r\n\
\r\n\
VTXS 3\r\n\
OBJS 1\r\n\
POLY4 0\r\n\
POLY3 1\r\n\
FACE4 0\r\n\
\r\n\
VTXS\r\n\
\r\n\
-64,0,0\r\n\
64,0,0\r\n\
0,0,256\r\n\
\r\n\
OBJS\r\n\
\r\n\
3,1,0,0,0,0,0,0\r\n\
\r\n\
POLY4\r\n\
\r\n\
POLY3\r\n\
\r\n\
0,1,2\r\n\
0,128,64,0,0,0\r\n\
1\r\n\
3\r\n\
\r\n\
FACE4\r\n\
";

fn static_view(fixture: &Fixture, renderer: &mut Renderer, session: &GameSession) -> TerrainView {
    let world = session.map().expect("world");
    TerrainView::prepare(
        renderer,
        &fixture.root,
        world,
        None,
        CameraPreference::Default,
    )
    .expect("prepare static view")
}

#[test]
fn cue_snow_off_and_on_changes_snow_visibility() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = static_view(&fixture, &mut renderer, &session);

    let legacy = weather_visual_state(&session);
    assert!(!legacy.explicit);
    assert!(legacy.snow_enabled);
    assert_eq!(legacy.snow_count, 110);
    let baseline = render_scene(&mut renderer, &mut view, &session);

    session
        .execute_action("CueSnow", &["0", "0"])
        .expect("CueSnow off");
    let off = weather_visual_state(&session);
    assert!(off.explicit);
    assert!(!off.snow_enabled);
    assert_eq!(off.snow_count, 0);
    assert!(!snow_options_for_session(&session).enabled);
    let off_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(baseline, off_frame, "CueSnow 0 0 must remove visible snow");

    session
        .execute_action("CueSnow", &["4", "50"])
        .expect("CueSnow on");
    let on = weather_visual_state(&session);
    assert!(on.explicit);
    assert!(on.snow_enabled);
    assert!(on.snow_count > 0);
    let snow = snow_options_for_session(&session);
    assert!(snow.enabled);
    assert_eq!(snow.tick, session.tick_count());
    view.release(&mut renderer);
}

#[test]
fn indoor_areas_suppress_snow_and_outdoor_areas_keep_it() {
    let fixture = terrain_fixture();
    // Player start center is (182, 282) in the synthetic demo map.
    let areas = area_record("int", &[(0, 0, 640, 640)]);
    fixture.write("levels/demo/areas.dat", &areas);

    let mut session = session_with_demo(&fixture.root);
    assert!(session.player_in_indoor_area());
    assert!(session.player_is_indoors());
    let indoor = weather_visual_state(&session);
    assert!(indoor.indoors);
    assert!(!indoor.snow_enabled);
    assert_eq!(indoor.snow_count, 0);
    let indoor_snow = snow_options_for_session(&session);
    assert!(!indoor_snow.enabled);
    assert_eq!(indoor_snow.count, 0);

    // Move the player outside the indoor `int` rectangle.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.position = WorldPosition::new(1000, 1000, 0);
    }
    assert!(!session.player_in_indoor_area());
    assert!(!session.player_is_indoors());
    let outdoor = weather_visual_state(&session);
    assert!(!outdoor.indoors);
    assert!(outdoor.snow_enabled);
    assert_eq!(outdoor.snow_count, 110);
    let outdoor_snow = snow_options_for_session(&session);
    assert!(outdoor_snow.enabled);
    assert_eq!(outdoor_snow.tick, session.tick_count());
}

#[test]
fn indoor_area_names_from_original_data_suppress_snow() {
    for area_name in ["int", "intwind", "justinside"] {
        let fixture = terrain_fixture();
        let areas = area_record(area_name, &[(0, 0, 640, 640)]);
        fixture.write("levels/demo/areas.dat", &areas);
        let session = session_with_demo(&fixture.root);
        let weather = weather_visual_state(&session);
        assert!(
            weather.indoors && !weather.snow_enabled,
            "area {area_name} must suppress snow indoors"
        );
        assert!(!snow_options_for_session(&session).enabled);
    }
}

#[test]
fn level_script_weather_clear_suppresses_legacy_snow_without_runtime_state() {
    let fixture = terrain_fixture();
    fixture.write_text(
        "data/script/demo.s",
        "VIG TempSetup FALSE\n\tSetWeather 0 0 0 0 0 0 0 0\nEND\n",
    );
    // Load and parse the level script, but skip setup/hook execution so the
    // runtime weather state stays empty (same as an original save without a
    // live-state sidecar).
    let toggles = ScriptToggles {
        enabled: true,
        run_global_setup: false,
        run_level_setup: false,
        poll_vigs: false,
        ..ScriptToggles::default()
    };
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_script_toggles(toggles))
            .expect("session");
    session.load_map("demo").expect("load demo map");
    assert!(session.presentation().weather.set_weather.is_none());
    assert!(session.presentation().weather.snow.is_none());
    assert!(session.active_level_clears_weather());
    assert!(session.player_is_indoors());
    let weather = weather_visual_state(&session);
    assert!(weather.indoors);
    assert!(!weather.explicit);
    assert!(!weather.snow_enabled);
    assert_eq!(weather.snow_count, 0);
    assert!(!snow_options_for_session(&session).enabled);
}

#[test]
fn opening_door_changes_closed_ratio_visible_state_and_frame() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut spawn = DoorSpawn::new("door_test", "demo");
    spawn.state = DoorState::Closed;
    spawn.speed = 0.25;
    spawn.closed_ratio = Some(1.0);
    spawn.components = vec![DoorComponent {
        object_index: 0,
        // Serialized door component order is (x, height, y).
        closed_position: [300, 120, 200],
        open_position: [360, 120, 200],
        angle_1: 0.0,
        angle_2: 1.0,
    }];
    session.entities_mut().add_door(spawn).expect("door");

    let world = session.map().expect("world");
    let closed_state = door_visual_states(&session, world)
        .into_iter()
        .find(|door| door.name == "door_test")
        .expect("door visual state");
    assert_eq!(closed_state.state, DoorState::Closed);
    assert_eq!(closed_state.closed_ratio, 1.0);
    assert_eq!(closed_state.matched_object_indices, vec![0]);

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);
    let closed_frame = render_scene(&mut renderer, &mut view, &session);

    session
        .execute_action("IDoorOpen", &["door_test"])
        .expect("IDoorOpen");
    let world = session.map().expect("world");
    let open_state = door_visual_states(&session, world)
        .into_iter()
        .find(|door| door.name == "door_test")
        .expect("door visual state");
    assert_eq!(open_state.state, DoorState::Open);
    assert_eq!(open_state.closed_ratio, 0.0);
    assert_ne!(open_state.world_position, closed_state.world_position);
    let open_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        closed_frame, open_frame,
        "opening the door must change the rendered frame"
    );

    // Remote open interpolates closed_ratio across session ticks.
    session
        .execute_action("IDoorClosed", &["door_test"])
        .expect("IDoorClosed");
    session
        .execute_action("RDoorOpen", &["door_test"])
        .expect("RDoorOpen");
    session.tick();
    let world = session.map().expect("world");
    let mid = door_visual_states(&session, world)
        .into_iter()
        .find(|door| door.name == "door_test")
        .expect("door visual state");
    assert_eq!(mid.state, DoorState::Opening);
    assert!((mid.closed_ratio - 0.75).abs() < 1e-5);
    assert!((mid.world_position.unwrap()[0] - 315.0).abs() < 0.5);
    for _ in 0..4 {
        session.tick();
    }
    let world = session.map().expect("world");
    let finished = door_visual_states(&session, world)
        .into_iter()
        .find(|door| door.name == "door_test")
        .expect("door visual state");
    assert_eq!(finished.state, DoorState::Open);
    assert_eq!(finished.closed_ratio, 0.0);

    // Closed doors block player movement; open doors do not.
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player");
        player.position = WorldPosition::new(250, 200, 0);
    }
    session
        .execute_action("IDoorClosed", &["door_test"])
        .expect("close");
    assert!(
        !session.move_player(100, 0),
        "closed door must block movement through its center"
    );
    session
        .execute_action("IDoorOpen", &["door_test"])
        .expect("open");
    assert!(session.move_player(100, 0), "open door must allow movement");
    view.release(&mut renderer);
}

#[test]
fn movecart_changes_rendered_position() {
    let fixture = terrain_fixture();
    fixture.write_text("levels/demo/rtr.dat", "182,282,ewcart\r\ncart1\r\n;\r\n");
    let mut session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let before = cart_visual_states(&session, world);
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].id, 1);
    assert_eq!(before[0].position.expect("position")[..2], [182.0, 282.0]);

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);
    let before_frame = render_scene(&mut renderer, &mut view, &session);

    session
        .execute_action("MoveCart", &["1", "e"])
        .expect("MoveCart");
    let world = session.map().expect("world");
    let after = cart_visual_states(&session, world);
    assert_eq!(after[0].position.expect("position")[..2], [438.0, 282.0]);
    assert_eq!(after[0].last_direction, "e");
    assert_eq!(after[0].move_count, 1);
    let after_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        before_frame, after_frame,
        "MoveCart must change the rendered cart position"
    );

    session
        .execute_action("MoveCart", &["1", "w"])
        .expect("MoveCart w");
    let world = session.map().expect("world");
    let returned = cart_visual_states(&session, world);
    assert_eq!(returned[0].position.expect("position")[..2], [182.0, 282.0]);
    assert_eq!(returned[0].last_direction, "w");
    view.release(&mut renderer);
}

#[test]
fn fixture_without_presentation_state_keeps_legacy_weather_and_placements() {
    let fixture = terrain_fixture();
    let session = session_with_demo(&fixture.root);
    let world = session.map().expect("world");
    let weather = weather_visual_state(&session);
    assert!(!weather.explicit);
    assert!(weather.snow_enabled);
    assert_eq!(weather.snow_count, 110);
    assert!(!weather.rain_enabled);

    let empty_models = BTreeMap::new();
    let mut cart_origins = BTreeMap::new();
    let effective = effective_object_placements(world, &session, &empty_models, &mut cart_origins);
    assert!(!effective.changed);
    assert!(effective.door_markers.is_empty());
    assert!(effective.cart_markers.is_empty());
    assert_eq!(effective.placements, world.objects());
}

#[test]
fn rain_liquid_fire_and_effects_change_scene_frames() {
    let fixture = terrain_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let baseline_session = session_with_demo(&fixture.root);
    let mut view = follow_view(&fixture, &mut renderer, &baseline_session);
    let baseline = render_scene(&mut renderer, &mut view, &baseline_session);

    let mut rain_session = session_with_demo(&fixture.root);
    rain_session
        .execute_action("CueRain", &["2", "5"])
        .expect("CueRain");
    assert!(weather_visual_state(&rain_session).rain_enabled);
    assert!(!rain_streaks(640, 480, 0, 0, 8).is_empty());
    let rain_frame = render_scene(&mut renderer, &mut view, &rain_session);
    assert_ne!(baseline, rain_frame, "rain cue must draw rain");

    let mut liquid_session = session_with_demo(&fixture.root);
    liquid_session
        .execute_action("SetLiquid", &["ALL", "1200", "20", "5"])
        .expect("SetLiquid");
    liquid_session
        .execute_action("SetWaterType", &["2"])
        .expect("SetWaterType");
    let presentation = liquid_session.presentation();
    assert_eq!(presentation.liquids["all"].level, 1200);
    assert_eq!(presentation.water_type, Some(2));

    let mut fire_session = session_with_demo(&fixture.root);
    fire_session
        .execute_action("AddBigFire", &["300", "300"])
        .expect("AddBigFire");
    let presentation = fire_session.presentation();
    assert_eq!(presentation.big_fires.len(), 1);
    assert_eq!(
        (presentation.big_fires[0].x, presentation.big_fires[0].y),
        (300, 300)
    );

    let mut fx_session = session_with_demo(&fixture.root);
    fx_session
        .execute_action("FX_Torch", &["300", "300", "120"])
        .expect("FX_Torch");
    assert!(
        fx_session
            .presentation()
            .effects
            .iter()
            .any(|effect| effect.name == "fx_torch")
    );

    view.release(&mut renderer);
}

#[test]
fn ambient_dove_and_light_radius_state_updates() {
    let fixture = terrain_fixture();

    let mut ambient_session = session_with_demo(&fixture.root);
    ambient_session
        .execute_action("PlaceFrog", &["pP_START"])
        .expect("PlaceFrog");
    ambient_session
        .execute_action("PlaceBFlys", &["300", "300"])
        .expect("PlaceBFlys");
    let records = &ambient_session.presentation().ambient_records;
    assert_eq!(records.len(), 2);
    assert_eq!(
        (records[0].kind.as_str(), records[0].position.as_deref()),
        ("frog", Some("pP_START"))
    );
    assert_eq!(records[1].kind, "blue_fly");
    assert_eq!(records[1].args, vec!["300", "300"]);

    let mut dove_session = session_with_demo(&fixture.root);
    dove_session
        .execute_action("PlaceDove", &["DOVE", "pP_START"])
        .expect("PlaceDove");
    let dove = &dove_session.presentation().doves["dove"];
    assert!(dove.placed);
    assert_eq!(dove.position.as_deref(), Some("pP_START"));

    let mut light_session = session_with_demo(&fixture.root);
    let mut light_renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut light_view = follow_view(&fixture, &mut light_renderer, &light_session);
    let light_baseline = render_scene(&mut light_renderer, &mut light_view, &light_session);

    light_session
        .execute_action("SetInsideLightRadius", &["512", "0"])
        .expect("SetInsideLightRadius");
    let light = &light_session.presentation().light_radii;
    assert_eq!(light.inside_value, Some(512));
    assert_eq!(light.inside_mode, Some(0));
    let inside_frame = render_scene(&mut light_renderer, &mut light_view, &light_session);
    assert_eq!(
        light_baseline, inside_frame,
        "SetInsideLightRadius must not draw an overlay"
    );

    light_session
        .execute_action("SetOutsideLightRadius", &["1024", "0"])
        .expect("SetOutsideLightRadius");
    let light = &light_session.presentation().light_radii;
    assert_eq!(light.outside_value, Some(1024));
    assert_eq!(light.outside_mode, Some(0));
    let outside_frame = render_scene(&mut light_renderer, &mut light_view, &light_session);
    assert_eq!(
        light_baseline, outside_frame,
        "SetOutsideLightRadius must not draw an overlay"
    );

    light_session
        .execute_action("RestoreInsideLightRadius", &["5"])
        .expect("RestoreInsideLightRadius");
    light_session
        .execute_action("RestoreOutsideLightRadius", &["0"])
        .expect("RestoreOutsideLightRadius");
    let light = &light_session.presentation().light_radii;
    assert_eq!(light.inside_value, None);
    assert_eq!(light.outside_value, None);
    assert_eq!(light.inside_restore_count, 1);
    assert_eq!(light.outside_restore_count, 1);
    assert_eq!(light.last_inside_restore_mode, Some(5));
    assert_eq!(light.last_outside_restore_mode, Some(0));
    let restored_frame = render_scene(&mut light_renderer, &mut light_view, &light_session);
    assert_eq!(
        light_baseline, restored_frame,
        "restored light-radius state must leave rendered pixels unchanged"
    );
    light_view.release(&mut light_renderer);
}

#[test]
fn world_presentation_markers_scale_around_projected_anchor() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    session
        .execute_action("AddBigFire", &["300", "300"])
        .expect("AddBigFire");
    let world = session.map().expect("world");
    let camera = follow_camera_for_session(default_camera(world), world, &session);
    let z = world
        .height_at(300, 300)
        .map(|height| height as f32)
        .unwrap_or(0.0);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");

    for (width, height) in [(640u32, 480u32), (1024, 768), (1024, 600)] {
        renderer.resize(width, height).expect("resize renderer");
        renderer.begin_frame().expect("begin frame");
        renderer.clear(Color::BLACK).expect("clear frame");
        draw_world_presentation_markers(
            &mut renderer,
            &session,
            world,
            camera,
            (width, height),
            0,
            &[],
            &[],
        )
        .expect("draw presentation markers");
        let frame = renderer.end_frame().expect("end frame");

        let mut bounds: Option<(u32, u32, u32, u32)> = None;
        for y in 0..frame.height() {
            for x in 0..frame.width() {
                let pixel = frame.pixel(x, y).expect("pixel");
                if pixel[0] <= 8 && pixel[1] <= 8 && pixel[2] <= 8 {
                    continue;
                }
                bounds = Some(match bounds {
                    None => (x, y, x, y),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
                });
            }
        }
        let (x0, y0, x1, y1) = bounds.expect("fire marker pixels");
        let actual = Rect::new(
            x0 as f32,
            y0 as f32,
            (x1 + 1 - x0) as f32,
            (y1 + 1 - y0) as f32,
        );

        // The big-fire flame is a 10x20 canvas rect from the projected anchor:
        // sway -1, width 8 * 1.25, left offset -4 * 1.25, full height 16 * 1.25.
        let anchor = project_world_position(camera, (width, height), [300.0, 300.0, z])
            .expect("project fire anchor");
        let (cx, cy) = output_to_ui_point(anchor[0], anchor[1], width, height);
        let expected = renderer.ui_to_output_rect(Rect::new(cx - 6.0, cy - 20.0, 10.0, 20.0));
        let tolerance = 2.5;
        assert!(
            (actual.x - expected.x).abs() <= tolerance
                && (actual.y - expected.y).abs() <= tolerance
                && (actual.right() - expected.right()).abs() <= tolerance
                && (actual.bottom() - expected.bottom()).abs() <= tolerance,
            "fire marker at {width}x{height}: expected {expected:?}, got {actual:?}"
        );
    }
}

#[test]
fn swapobj_changes_rendered_object_models() {
    let fixture = terrain_fixture();
    fixture.write("levels/demo/crate.ob", CRATE_OB.as_bytes());
    fixture.write("levels/demo/tree.ob", TREE_OB.as_bytes());
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);
    let baseline = render_scene(&mut renderer, &mut view, &session);

    session
        .execute_action("SwapObj", &["crate", "tree"])
        .expect("SwapObj");
    let swapped = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        baseline, swapped,
        "SwapObj must change the rendered object model"
    );

    session
        .execute_action("SwapModel", &["P", "charon"])
        .expect("SwapModel");
    assert_eq!(
        opensoulbringer::app::presentation::effective_character_model_name(
            "P",
            &session.presentation().swaps
        ),
        "charon"
    );
    view.release(&mut renderer);
}
