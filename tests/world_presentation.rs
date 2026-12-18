#[path = "world_common.rs"]
mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::Fixture;
use opensoulbringer::app::presentation::{
    cart_visual_states, door_visual_states, draw_world_presentation_markers,
    effective_object_placements, rain_streaks, snow_options_for_session, weather_visual_state,
};
use opensoulbringer::app::terrain::{
    CameraPreference, TerrainView, follow_camera_for_session, project_world_position,
};
use opensoulbringer::entity::{DoorComponent, DoorSpawn, DoorState, WorldPosition};
use opensoulbringer::render3d::{default_camera, quantize_rgb565_buffer};
use opensoulbringer::renderer::{
    Color, Rect, RenderConfig, Renderer, RgbaFrame, output_to_ui_point,
};
use opensoulbringer::session::{GameSession, SessionConfig};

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

fn write_synthetic_terrain_assets(fixture: &Fixture) {
    let mut palette = vec![0u8; 768];
    palette[3..6].copy_from_slice(&[63, 0, 0]);
    palette[6..9].copy_from_slice(&[0, 0, 63]);
    fixture.write("data/RPG.PAL", &palette);
    fixture.write("data/tpage0.bin", &vec![1u8; 65_536]);
    fixture.write("data/tpage1.bin", &vec![2u8; 65_536]);
    // The demo map's shape-7 special cell references `.spg[1]` (tpage 5).
    fixture.write("data/tpage5.bin", &vec![2u8; 65_536]);
}

fn terrain_fixture() -> Fixture {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    write_synthetic_terrain_assets(&fixture);
    fixture
}

fn session_with_demo(root: &Path) -> GameSession {
    let mut session = GameSession::new(SessionConfig::new(root)).expect("session");
    session.load_map("demo").expect("load demo map");
    session
}

fn render_scene(renderer: &mut Renderer, view: &mut TerrainView, session: &GameSession) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    view.draw_scene(renderer, session, None)
        .expect("draw scene");
    let frame = renderer.end_frame().expect("end frame");
    let quantized = quantize_rgb565_buffer(frame.pixels());
    RgbaFrame::new(frame.width(), frame.height(), quantized)
        .expect("quantized frame")
        .pixels()
        .to_vec()
}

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

fn follow_view(fixture: &Fixture, renderer: &mut Renderer, session: &GameSession) -> TerrainView {
    let world = session.map().expect("world");
    TerrainView::prepare_following(renderer, &fixture.root, world, session)
        .expect("prepare follow view")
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
    let on_frame = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(on_frame, off_frame, "CueSnow on must restore visible snow");
    assert_eq!(
        on_frame,
        render_scene(&mut renderer, &mut view, &session),
        "snow rendering must be deterministic"
    );
    view.release(&mut renderer);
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
        closed_position: [300, 200, 120],
        open_position: [360, 200, 120],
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
fn opening_existing_fixture_door_changes_frame() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let mut view = follow_view(&fixture, &mut renderer, &session);
    let baseline = render_scene(&mut renderer, &mut view, &session);

    session
        .execute_action("IDoorOpen", &["d1"])
        .expect("IDoorOpen d1");
    let opened = render_scene(&mut renderer, &mut view, &session);
    assert_ne!(
        baseline, opened,
        "opening an existing fixture door must change the frame"
    );

    session
        .execute_action("IDoorClosed", &["d1"])
        .expect("IDoorClosed d1");
    let closed = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        baseline, closed,
        "closing the fixture door restores the base frame"
    );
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
    let returned_frame = render_scene(&mut renderer, &mut view, &session);
    assert_eq!(
        before_frame, returned_frame,
        "moving the cart back restores its rendered position"
    );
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
    assert_eq!(
        rain_frame,
        render_scene(&mut renderer, &mut view, &rain_session),
        "rain rendering must be deterministic"
    );

    let mut liquid_session = session_with_demo(&fixture.root);
    liquid_session
        .execute_action("SetLiquid", &["ALL", "1200", "20", "5"])
        .expect("SetLiquid");
    liquid_session
        .execute_action("SetWaterType", &["2"])
        .expect("SetWaterType");
    let liquid_frame = render_scene(&mut renderer, &mut view, &liquid_session);
    let liquid_changed: Vec<(usize, usize)> = baseline
        .chunks_exact(4)
        .zip(liquid_frame.chunks_exact(4))
        .enumerate()
        .filter_map(|(index, (before, after))| {
            (before != after).then_some((index % 640, index / 640))
        })
        .collect();
    assert!(
        !liquid_changed.is_empty(),
        "liquid state must draw world-space water geometry"
    );
    assert!(
        liquid_changed.iter().any(|&(_, y)| y < 480 - 40),
        "liquid water must render in the world region, not only a bottom band"
    );

    let mut fire_session = session_with_demo(&fixture.root);
    fire_session
        .execute_action("AddBigFire", &["300", "300"])
        .expect("AddBigFire");
    let fire_frame = render_scene(&mut renderer, &mut view, &fire_session);
    assert_ne!(baseline, fire_frame, "big fire must draw a flame marker");

    let mut fx_session = session_with_demo(&fixture.root);
    fx_session
        .execute_action("FX_Torch", &["300", "300", "120"])
        .expect("FX_Torch");
    let fx_frame = render_scene(&mut renderer, &mut view, &fx_session);
    assert_ne!(baseline, fx_frame, "FX record must draw a marker");

    view.release(&mut renderer);
}

#[test]
fn ambient_dove_and_light_radius_state_change_scene_frames() {
    let fixture = terrain_fixture();
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let baseline_session = session_with_demo(&fixture.root);
    let mut view = follow_view(&fixture, &mut renderer, &baseline_session);
    let baseline = render_scene(&mut renderer, &mut view, &baseline_session);

    let mut ambient_session = session_with_demo(&fixture.root);
    ambient_session
        .execute_action("PlaceFrog", &["pP_START"])
        .expect("PlaceFrog");
    ambient_session
        .execute_action("PlaceBFlys", &["300", "300"])
        .expect("PlaceBFlys");
    let ambient_frame = render_scene(&mut renderer, &mut view, &ambient_session);
    assert_ne!(baseline, ambient_frame, "ambient props must draw markers");

    let mut dove_session = session_with_demo(&fixture.root);
    dove_session
        .execute_action("PlaceDove", &["DOVE", "pP_START"])
        .expect("PlaceDove");
    let dove_frame = render_scene(&mut renderer, &mut view, &dove_session);
    assert_ne!(baseline, dove_frame, "placed dove must draw a marker");

    let mut light_session = session_with_demo(&fixture.root);
    light_session
        .execute_action("SetInsideLightRadius", &["512", "0"])
        .expect("SetInsideLightRadius");
    let light_frame = render_scene(&mut renderer, &mut view, &light_session);
    assert_ne!(baseline, light_frame, "light radius must draw a marker");

    view.release(&mut renderer);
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
