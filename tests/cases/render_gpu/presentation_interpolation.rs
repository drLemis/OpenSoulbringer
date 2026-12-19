use std::collections::BTreeMap;

use crate::common::{Fixture, render_scene, session_with_demo, terrain_fixture};
use opensoulbringer::app::interpolation::{
    CHARACTER_POSITION_SNAP_DISTANCE, PresentationSample, PresentationTimeline,
    capture_presentation_sample, interpolate_sample,
};
use opensoulbringer::app::presentation::{
    PresentationOverrides, effective_object_placements, effective_object_placements_with_overrides,
};
use opensoulbringer::app::terrain::{
    CameraSource, TARGET_SCREEN_RADIUS, TARGET_SCREEN_Y_OFFSET, TerrainView,
    follow_camera_for_session, project_world_position,
    target_character_at_screen_position_with_visuals,
};
use opensoulbringer::app::window::{LmbWorldHover, world_hover_at_cursor_with_visuals};
use opensoulbringer::entity::{CharacterSpawn, DoorComponent, DoorSpawn, DoorState, WorldPosition};
use opensoulbringer::render3d::{
    HudAssets, HudMessageState, HudSidebar, HudSidebarAction, HudState, default_camera, draw_hud,
    load_models,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer, output_to_ui_point};
use opensoulbringer::session::GameSession;
use opensoulbringer::text::{FNT_RECORD_MARKER, FNT_RECORD_TAIL, TextRenderOptions};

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

fn write_models(fixture: &Fixture) {
    fixture.write("levels/demo/crate.ob", CRATE_OB.as_bytes());
    fixture.write("levels/demo/tree.ob", TREE_OB.as_bytes());
}

fn follow_camera(session: &GameSession) -> opensoulbringer::render3d::Camera {
    let world = session.map().expect("world");
    follow_camera_for_session(default_camera(world), world, session)
}

fn capture(session: &GameSession) -> PresentationSample {
    capture_presentation_sample(session, follow_camera(session), CameraSource::Follow)
        .expect("presentation sample")
}

fn render_interpolated(
    renderer: &mut Renderer,
    view: &mut TerrainView,
    session: &GameSession,
    sample: &PresentationSample,
) -> Vec<u8> {
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear frame");
    view.draw_scene_interpolated(renderer, session, None, None, sample)
        .expect("draw interpolated scene");
    let frame = renderer.end_frame().expect("end frame");
    let quantized = opensoulbringer::render3d::quantize_rgb565_buffer(frame.pixels());
    opensoulbringer::renderer::RgbaFrame::new(frame.width(), frame.height(), quantized)
        .expect("quantized frame")
        .pixels()
        .to_vec()
}

#[test]
fn player_move_interpolates_camera_and_alpha_one_matches_exact_current() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let (width, height) = (640u32, 480u32);
    let mut renderer = Renderer::new(&RenderConfig::headless(width, height)).expect("renderer");
    let mut view = TerrainView::prepare_following(
        &mut renderer,
        &fixture.root,
        session.map().expect("world"),
        &session,
    )
    .expect("follow prepare");

    let previous = capture(&session);
    let player_id = previous
        .characters
        .iter()
        .find_map(|(id, character)| character.script_id.eq_ignore_ascii_case("P").then_some(*id))
        .expect("player sample");
    let previous_player = previous.characters[&player_id].position;
    let previous_camera = previous.camera;

    assert!(session.move_player(0, 48));
    session.tick();
    let current = capture(&session);
    let current_player = current.characters[&player_id].position;
    assert_eq!(current_player[1], previous_player[1] + 48.0);

    let start = interpolate_sample(&previous, &current, 0.0);
    let mid = interpolate_sample(&previous, &current, 0.5);
    let end = interpolate_sample(&previous, &current, 1.0);
    assert_eq!(end, current);
    assert_eq!(start.characters[&player_id].position, previous_player);
    assert_eq!(
        mid.characters[&player_id].position[1],
        previous_player[1] + 24.0
    );
    assert!(
        (mid.camera.target[1] - (previous_camera.target[1] + 24.0)).abs() < 1e-4,
        "follow camera target must interpolate at the midpoint"
    );

    // Midpoint projection differs from both endpoints for a fixed world point.
    let fixed = [previous_player[0] + 200.0, previous_player[1], 300.0];
    let before_anchor = project_world_position(previous.camera, (width, height), fixed)
        .expect("previous projection");
    let mid_anchor =
        project_world_position(mid.camera, (width, height), fixed).expect("mid projection");
    let after_anchor =
        project_world_position(current.camera, (width, height), fixed).expect("current projection");
    assert_ne!(before_anchor, after_anchor);
    assert_ne!(mid_anchor, before_anchor);
    assert_ne!(mid_anchor, after_anchor);
    assert!(mid_anchor[1] > before_anchor[1] && mid_anchor[1] < after_anchor[1]);

    let start_frame = render_interpolated(&mut renderer, &mut view, &session, &start);
    let mid_frame = render_interpolated(&mut renderer, &mut view, &session, &mid);
    assert_eq!(view.camera(), mid.camera);
    let current_frame = render_interpolated(&mut renderer, &mut view, &session, &current);
    assert_ne!(mid_frame, start_frame, "midpoint frame must move off start");
    assert_ne!(
        mid_frame, current_frame,
        "midpoint frame must not equal current endpoint"
    );
    view.release(&mut renderer);

    // Alpha=1/current interpolated draw matches the exact draw path bytes.
    let exact_world = session.map().expect("world");
    let mut exact_view =
        TerrainView::prepare_following(&mut renderer, &fixture.root, exact_world, &session)
            .expect("exact follow prepare");
    let exact_frame = render_scene(&mut renderer, &mut exact_view, &session);
    assert!(
        current_frame == exact_frame,
        "alpha=1 interpolated draw must equal the exact current frame"
    );
    exact_view.release(&mut renderer);
}

#[test]
fn door_midpoint_placement_rotation_and_cart_midpoint_change() {
    let door_fixture = terrain_fixture();
    write_models(&door_fixture);
    let mut door_session = session_with_demo(&door_fixture.root);
    let mut spawn = DoorSpawn::new("door_test", "demo");
    spawn.state = DoorState::Closed;
    spawn.speed = 0.25;
    spawn.closed_ratio = Some(1.0);
    spawn.components = vec![DoorComponent {
        object_index: 0,
        closed_position: [300, 120, 200],
        open_position: [360, 120, 200],
        angle_1: 0.0,
        angle_2: 1.0,
    }];
    door_session
        .entities_mut()
        .add_door(spawn)
        .expect("door spawn");
    let models = {
        let world = door_session.map().expect("world");
        load_models(world.level_dir(), world.objects(), &BTreeMap::new()).expect("models")
    };

    let previous = capture(&door_session);
    door_session
        .execute_action("RDoorOpen", &["door_test"])
        .expect("RDoorOpen");
    door_session.tick();
    let current = capture(&door_session);
    let door_id = *current
        .doors
        .iter()
        .find_map(|(id, door)| (door.state == DoorState::Opening).then_some(id))
        .expect("opening door sample");
    let mid = interpolate_sample(&previous, &current, 0.5);
    let ratio_prev = previous.doors[&door_id].closed_ratio;
    let ratio_cur = current.doors[&door_id].closed_ratio;
    let ratio_mid = mid.doors[&door_id].closed_ratio;
    assert!((ratio_prev - 1.0).abs() < 1e-6);
    assert!((ratio_cur - 0.75).abs() < 1e-6);
    assert!((ratio_mid - 0.875).abs() < 1e-6);

    let placement_for = |sample: &PresentationSample| {
        let mut ratios = BTreeMap::new();
        ratios.insert(door_id, sample.doors[&door_id].closed_ratio);
        let overrides = PresentationOverrides {
            door_closed_ratios: Some(&ratios),
            cart_positions: None,
        };
        let world = door_session.map().expect("world");
        let mut cart_origins = BTreeMap::new();
        effective_object_placements_with_overrides(
            world,
            &door_session,
            &models,
            &mut cart_origins,
            Some(&overrides),
        )
        .placements[0]
            .clone()
    };
    let prev_placement = placement_for(&previous);
    let cur_placement = placement_for(&current);
    let mid_placement = placement_for(&mid);
    assert_eq!(prev_placement.x, 300);
    assert_eq!(cur_placement.x, 315);
    assert_eq!(mid_placement.x, 308);
    assert!((prev_placement.rotation - 0.0).abs() < 1e-6);
    assert!((cur_placement.rotation - 0.25).abs() < 1e-6);
    assert!((mid_placement.rotation - 0.125).abs() < 1e-6);

    // Direct open/close jump snaps instead of sliding through a midpoint.
    let mut direct = current.clone();
    direct.tick += 1;
    direct.doors.get_mut(&door_id).expect("door").closed_ratio = 0.0;
    direct.doors.get_mut(&door_id).expect("door").state = DoorState::Open;
    let direct_mid = interpolate_sample(&current, &direct, 0.5);
    assert_eq!(direct_mid.doors[&door_id].closed_ratio, 0.0);

    // Cart movement interpolates its placement midpoint.
    let cart_fixture = terrain_fixture();
    write_models(&cart_fixture);
    cart_fixture.write_text("levels/demo/rtr.dat", "300,400,ewcart\r\ncart1\r\n;\r\n");
    let mut cart_session = session_with_demo(&cart_fixture.root);
    let cart_models = {
        let cart_world = cart_session.map().expect("world");
        load_models(
            cart_world.level_dir(),
            cart_world.objects(),
            &BTreeMap::new(),
        )
        .expect("cart models")
    };
    let mut cart_origins = BTreeMap::new();
    let cart_prev = capture(&cart_session);
    // Seed the persistent origin map before the cart moves.
    {
        let cart_world = cart_session.map().expect("world");
        let _ =
            effective_object_placements(cart_world, &cart_session, &cart_models, &mut cart_origins);
    }
    cart_session
        .execute_action("MoveCart", &["1", "e"])
        .expect("MoveCart");
    cart_session.tick();
    let cart_cur = capture(&cart_session);
    let cart_mid = interpolate_sample(&cart_prev, &cart_cur, 0.5);
    assert_eq!(cart_mid.carts[&1].position, Some([428.0, 400.0]));
    let mut cart_placement_for = |sample: &PresentationSample| {
        let mut positions = BTreeMap::new();
        for (id, cart) in &sample.carts {
            if let Some(position) = cart.position {
                positions.insert(*id, position);
            }
        }
        let overrides = PresentationOverrides {
            door_closed_ratios: None,
            cart_positions: Some(&positions),
        };
        let cart_world = cart_session.map().expect("world");
        let effective = effective_object_placements_with_overrides(
            cart_world,
            &cart_session,
            &cart_models,
            &mut cart_origins,
            Some(&overrides),
        );
        effective.placements[0].clone()
    };
    assert_eq!(cart_placement_for(&cart_prev).x, 300);
    assert_eq!(cart_placement_for(&cart_mid).x, 428);
    assert_eq!(cart_placement_for(&cart_cur).x, 556);
}

#[test]
fn teleport_placec_and_large_character_jump_snap_without_midpoint_ghost() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let mut spawn = CharacterSpawn::new("NPC", "brigand1");
    spawn.position = WorldPosition::new(500, 500, 0);
    spawn.hp = 100;
    spawn.max_hp = 100;
    let npc = session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn npc");
    let previous = capture(&session);

    // Move the NPC a short distance with PlaceC; the discontinuity serial
    // forces a snap even though the delta is below the large-jump threshold.
    {
        let character = session
            .entities_mut()
            .character_mut(npc)
            .expect("npc entity");
        character.position = WorldPosition::new(510, 510, 0);
    }
    session
        .execute_action("PlaceC", &["NPC", "pP_START"])
        .expect("PlaceC");
    session.tick();
    let current = capture(&session);
    assert!(
        current.characters[&npc].discontinuity_serial
            > previous.characters[&npc].discontinuity_serial,
        "PlaceC must advance the character discontinuity serial"
    );
    let mid = interpolate_sample(&previous, &current, 0.5);
    assert_eq!(
        mid.characters[&npc].position, current.characters[&npc].position,
        "PlaceC must snap to the new position"
    );

    // A large raw position jump also snaps.
    let mut large = previous.clone();
    large.tick += 1;
    large.characters.get_mut(&npc).expect("npc").position[0] +=
        CHARACTER_POSITION_SNAP_DISTANCE + 100.0;
    let mid = interpolate_sample(&previous, &large, 0.5);
    assert_eq!(
        mid.characters[&npc].position,
        large.characters[&npc].position
    );
}

#[test]
fn capture_and_timeline_do_not_mutate_session_or_snapshots() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    assert!(session.move_player(0, 48));
    session.tick();
    let before_game = session.game_snapshot();
    let before_persistent = before_game.persistent_snapshot();
    let tick_before = session.tick_count();
    let rng_before = session.rng_state();
    let combat_rng_before = session.combat_rng_state();

    let first = capture(&session);
    let camera = first.camera;
    let mut timeline = PresentationTimeline::new();
    timeline.snap(first.clone());
    timeline.hold_current();
    timeline.set_active_alpha(50, 100);
    let _ = timeline.visual_sample();

    // Simulate a second capture without advancing the session: use the same
    // tick sample copied with a new tick for pure timeline operations.
    let mut second = first.clone();
    second.tick += 1;
    timeline.commit_tick(first, second);
    let _ = timeline.visual_sample();
    let _ = capture_presentation_sample(&session, camera, CameraSource::Follow);

    let after_game = session.game_snapshot();
    let after_persistent = after_game.persistent_snapshot();
    assert_eq!(before_game, after_game);
    assert_eq!(before_persistent, after_persistent);
    assert_eq!(tick_before, session.tick_count());
    assert_eq!(rng_before, session.rng_state());
    assert_eq!(combat_rng_before, session.combat_rng_state());
}

#[test]
fn synthetic_character_snap_threshold_constant_is_in_expected_range() {
    assert!(CHARACTER_POSITION_SNAP_DISTANCE >= 512.0);
    assert!(CHARACTER_POSITION_SNAP_DISTANCE <= 1024.0);
}

#[test]
fn short_named_teleport_advances_serial_and_snaps_player_and_follow_camera() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    assert!(session.move_player(0, 48));
    session.tick();
    let previous = capture(&session);
    let player_id = previous
        .characters
        .iter()
        .find_map(|(id, character)| character.script_id.eq_ignore_ascii_case("P").then_some(*id))
        .expect("player id");
    let previous_y = previous.characters[&player_id].position[1];
    let before_serial = session.character_discontinuity_serial(player_id);
    assert!(
        session
            .place_player_at_named_point("pP_START")
            .expect("named teleport")
    );
    session.tick();
    let current = capture(&session);
    assert!(
        session.character_discontinuity_serial(player_id) > before_serial,
        "short teleport must advance the transient session serial"
    );
    assert!(
        current.characters[&player_id].discontinuity_serial
            > previous.characters[&player_id].discontinuity_serial
    );
    assert!((current.characters[&player_id].position[1] - previous_y).abs() > 1.0);
    assert!((current.characters[&player_id].position[1] - previous_y).abs() < 512.0);
    let mid = interpolate_sample(&previous, &current, 0.5);
    assert_eq!(
        mid.characters[&player_id].position,
        current.characters[&player_id].position
    );
    assert_eq!(mid.camera.target, current.camera.target);
    assert_eq!(mid.camera.eye, current.camera.eye);
}

#[test]
fn cart_boarding_advances_player_discontinuity_serial() {
    let fixture = terrain_fixture();
    fixture.write_text("levels/demo/rtr.dat", "200,282,ewcart\r\ncart1\r\n;\r\n");
    let mut session = session_with_demo(&fixture.root);
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("player")
        .id;
    let before = session.character_discontinuity_serial(player_id);
    let outcome = session.interact_with_cart(1);
    assert!(
        matches!(
            outcome,
            opensoulbringer::session::WorldInteractionOutcome::CartBoarded { id: 1, .. }
        ),
        "unexpected outcome {outcome:?}"
    );
    assert!(session.character_discontinuity_serial(player_id) > before);
}

#[test]
fn read_only_debug_commands_leave_visual_sample_unchanged_but_teleport_changes_it() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let before = capture(&session);
    let snapshot_before = session.game_snapshot();
    for command in ["status", "pos", "help"] {
        let output = session.execute_debug_command(command);
        assert!(!output.lines.is_empty(), "{command} should return output");
    }
    assert_eq!(session.game_snapshot(), snapshot_before);
    assert_eq!(capture(&session), before);

    let position = session
        .debug_teleport_player(1000, 1000, None)
        .expect("debug teleport");
    assert_eq!(position.position.x, 1000);
    assert_eq!(position.position.y, 1000);
    let after = capture(&session);
    assert!(
        after.characters != before.characters,
        "teleport must change the visual sample"
    );
}

#[test]
fn pointer_hit_test_uses_interpolated_character_and_visual_camera() {
    let fixture = terrain_fixture();
    let mut session = session_with_demo(&fixture.root);
    let npc = {
        let mut spawn = CharacterSpawn::new("POINTER_NPC", "brigand1");
        spawn.position = WorldPosition::new(200, 300, 0);
        spawn.hp = 100;
        spawn.max_hp = 100;
        session
            .entities_mut()
            .spawn_character(spawn)
            .expect("spawn npc")
    };
    let previous = capture(&session);
    {
        let character = session
            .entities_mut()
            .character_mut(npc)
            .expect("npc entity");
        character.position = WorldPosition::new(700, 300, 0);
    }
    session.tick();
    let current = capture(&session);
    let mid = interpolate_sample(&previous, &current, 0.5);
    let visual_position = mid.characters[&npc].position;
    let anchor = project_world_position(mid.camera, (640, 480), visual_position)
        .expect("project visual npc");
    let (canvas_x, canvas_y) = output_to_ui_point(anchor[0], anchor[1], 640, 480);
    let pointer = (canvas_x, canvas_y - TARGET_SCREEN_Y_OFFSET);

    let hit = target_character_at_screen_position_with_visuals(
        &session,
        session.map(),
        mid.camera,
        (640, 480),
        pointer,
        TARGET_SCREEN_RADIUS,
        Some(&mid),
    );
    assert_eq!(hit, Some(npc));
    let live_hit = target_character_at_screen_position_with_visuals(
        &session,
        session.map(),
        mid.camera,
        (640, 480),
        pointer,
        TARGET_SCREEN_RADIUS,
        None,
    );
    assert_ne!(
        live_hit,
        Some(npc),
        "live end position must not match midpoint pointer"
    );
    let hover = world_hover_at_cursor_with_visuals(
        &session,
        mid.camera,
        (640, 480),
        pointer,
        TARGET_SCREEN_RADIUS * 4.0,
        Some(&mid),
    );
    assert!(matches!(hover, Some(LmbWorldHover::Character { id, .. }) if id == npc));
}

fn synthetic_hud_fnt() -> Vec<u8> {
    let codes: Vec<u16> = (0x20u16..=0x7E).collect();
    let mut out = Vec::with_capacity(2 + codes.len() * 32);
    out.extend_from_slice(&(codes.len() as u16).to_le_bytes());
    for code in codes {
        let (material, width, height) = if code == 0x20 {
            (0i32, 4i32, 0i32)
        } else {
            (0x4Ei32, 5i32, 8i32)
        };
        out.extend_from_slice(&code.to_le_bytes());
        out.extend_from_slice(&FNT_RECORD_MARKER.to_le_bytes());
        out.extend_from_slice(&material.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(&0i32.to_le_bytes());
        out.extend_from_slice(&0i16.to_le_bytes());
        out.extend_from_slice(&FNT_RECORD_TAIL.to_le_bytes());
    }
    out
}

fn hud_readability_fixture() -> Fixture {
    let fixture = Fixture::new();
    let mut palette = vec![0u8; 768];
    palette[3..6].copy_from_slice(&[63, 63, 63]);
    fixture.write("data/RPG.PAL", &palette);
    let b16 = vec![0xFFu8; 256 * 256 * 2];
    for page in [
        "tpage73.b16",
        "tpage74.b16",
        "tpage75.b16",
        "tpage77.b16",
        "tpage89.b16",
    ] {
        fixture.write(&format!("data/{page}"), &b16);
    }
    for page in ["tpage78.bin", "tpage79.bin", "tpage80.bin", "tpage81.bin"] {
        fixture.write(&format!("data/{page}"), &vec![1u8; 256 * 256]);
    }
    let fnt = synthetic_hud_fnt();
    for font in ["hbut.fnt", "5pxy.fnt", "5pxb.fnt"] {
        fixture.write(&format!("data/{font}"), &fnt);
    }
    fixture
}

fn render_hud_pixels(renderer: &mut Renderer, assets: &HudAssets, state: &HudState) -> Vec<u8> {
    renderer.begin_frame().expect("begin");
    renderer.clear(Color::BLACK).expect("clear");
    draw_hud(renderer, assets, state).expect("draw hud");
    let frame = renderer.end_frame().expect("end");
    frame.pixels().to_vec()
}

#[test]
fn in_world_hud_text_consumes_scale_and_contrast_with_default_exact() {
    let fixture = hud_readability_fixture();
    let mut state = HudState::tiles_only();
    state.messages = vec![HudMessageState::new("Readable HUD message", Some(10))];
    state.statuses = vec!["poisoned".to_owned()];
    state.sidebar = Some(HudSidebar {
        category: "all".to_owned(),
        object: "sword".to_owned(),
        actions: vec![HudSidebarAction {
            slot: Some(0),
            name: "Attack".to_owned(),
            markers: "LMB".to_owned(),
            selected: true,
            enabled: true,
        }],
        combo_buttons: vec![opensoulbringer::render3d::HudComboButton {
            label: "1".to_owned(),
            selected: true,
            active: false,
        }],
    });

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let default_assets = HudAssets::load(&mut renderer, &fixture.root).expect("default HUD assets");
    let default_frame = render_hud_pixels(&mut renderer, &default_assets, &state);
    default_assets.release(&mut renderer);

    let explicit_default =
        HudAssets::load_with_options(&mut renderer, &fixture.root, TextRenderOptions::default())
            .expect("explicit default assets");
    let explicit_default_frame = render_hud_pixels(&mut renderer, &explicit_default, &state);
    assert!(
        default_frame == explicit_default_frame,
        "default HUD options must stay byte-identical"
    );
    explicit_default.release(&mut renderer);

    let scaled = HudAssets::load_with_options(
        &mut renderer,
        &fixture.root,
        TextRenderOptions::new(1.5, false),
    )
    .expect("scaled HUD assets");
    let scaled_frame = render_hud_pixels(&mut renderer, &scaled, &state);
    assert!(
        scaled_frame != default_frame,
        "scaled HUD text must differ from the default frame"
    );
    scaled.release(&mut renderer);

    let contrast = HudAssets::load_with_options(
        &mut renderer,
        &fixture.root,
        TextRenderOptions::new(1.0, true),
    )
    .expect("contrast HUD assets");
    let contrast_frame = render_hud_pixels(&mut renderer, &contrast, &state);
    assert!(
        contrast_frame != default_frame,
        "contrast HUD text outline must differ from the default frame"
    );
    contrast.release(&mut renderer);
}
