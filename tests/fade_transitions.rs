//! Phase 8 P8.2.2 fade overlay, scene transitions, and UI toggle tests.

#[path = "world_common.rs"]
mod common;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use common::Fixture;
use opensoulbringer::app::common::{
    hud_view_from_session, hud_visible_from_session, render_session_frame, teleport_name_labels,
};
use opensoulbringer::app::replay_input::{ReplayEvent, ReplayScript};
use opensoulbringer::app::terrain::hud_state_from_session;
use opensoulbringer::renderer::{RenderConfig, Renderer, RgbaFrame};
use opensoulbringer::session::{
    GameSession, PendingWaitSnapshot, SessionConfig, TRANSITION_FADE_TICKS,
};

fn session_for(fixture: &Fixture, map: &str) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(1)).expect("session");
    session.load_map(map).expect("load map");
    session
}

fn render_frame(renderer: &mut Renderer, session: &GameSession) -> RgbaFrame {
    render_session_frame(renderer, session, None, None, None, None, false).expect("render frame")
}

fn mean_luminance(frame: &RgbaFrame) -> f64 {
    let pixels = frame.pixels();
    let mut sum = 0u64;
    for pixel in pixels.chunks_exact(4) {
        sum += u64::from(pixel[0]) + u64::from(pixel[1]) + u64::from(pixel[2]);
    }
    let count = (pixels.len() / 4).max(1) as f64;
    sum as f64 / (count * 3.0)
}

#[test]
fn fade_command_changes_pixels_over_duration_and_reaches_opacity() {
    let fixture = Fixture::new();
    let mut session = session_for(&fixture, "demo");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");

    let baseline = render_frame(&mut renderer, &session);
    let baseline_lum = mean_luminance(&baseline);
    assert!(baseline_lum > 5.0, "baseline world frame should be visible");

    session
        .execute_action("Fade", &["100", "4"])
        .expect("Fade 100 4");
    assert!(session.presentation().fade.active);
    assert_eq!(session.presentation().fade.level, 0);

    let start = render_frame(&mut renderer, &session);
    assert_eq!(start.pixels(), baseline.pixels());

    session.tick();
    assert_eq!(session.presentation().fade.level, 25);
    let quarter = render_frame(&mut renderer, &session);
    let quarter_lum = mean_luminance(&quarter);
    assert!(
        quarter_lum < baseline_lum,
        "fade should darken the frame: {quarter_lum} vs {baseline_lum}"
    );

    session.tick();
    assert_eq!(session.presentation().fade.level, 50);
    let half = render_frame(&mut renderer, &session);
    let half_lum = mean_luminance(&half);
    assert!(half_lum < quarter_lum, "fade should continue darkening");

    session.tick();
    session.tick();
    assert_eq!(session.presentation().fade.level, 100);
    assert!(!session.presentation().fade.active);
    let opaque = render_frame(&mut renderer, &session);
    assert!(
        opaque
            .pixels()
            .chunks_exact(4)
            .all(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "level 100 fade must cover the frame with opaque black"
    );

    // PalFade uses the same overlay state and reaches its target opacity.
    session
        .execute_action("Fade", &["0", "0"])
        .expect("clear fade");
    assert_eq!(session.presentation().fade.level, 0);
    session
        .execute_action("PalFade", &["BLACK"])
        .expect("PalFade BLACK");
    assert_eq!(session.presentation().fade.target, 100);
    session.tick();
    assert_eq!(session.presentation().fade.level, 100);
    let pal_black = render_frame(&mut renderer, &session);
    assert!(
        pal_black
            .pixels()
            .chunks_exact(4)
            .all(|pixel| pixel[0] == 0 && pixel[1] == 0 && pixel[2] == 0),
        "PalFade BLACK must render an opaque black frame"
    );
    session
        .execute_action("PalFade", &["RPG"])
        .expect("PalFade RPG");
    session.tick();
    assert_eq!(session.presentation().fade.level, 0);
    let restored = render_frame(&mut renderer, &session);
    assert!(mean_luminance(&restored) > 5.0);
}

#[test]
fn map_travel_and_teleports_restart_fade_and_uufade_waits_for_completion() {
    let fixture = Fixture::new();
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(1)).expect("session");
    session.load_map("thard").expect("load thard");
    assert_eq!(session.presentation().fade.level, 0);
    assert!(!session.presentation().fade.active);

    let outcome = session
        .travel_to_map("demo", Some("DM_start"))
        .expect("travel to demo");
    assert_eq!(outcome.to_map, "demo");
    let fade = &session.presentation().fade;
    assert!(fade.active, "map travel should start a transition fade");
    assert_eq!(fade.level, 100);
    assert_eq!(fade.target, 0);
    assert_eq!(fade.duration_ticks, TRANSITION_FADE_TICKS);

    session.execute_action("UUFade", &[]).expect("UUFade");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(PendingWaitSnapshot::Fade)
    );
    for tick in 1..TRANSITION_FADE_TICKS {
        session.tick();
        assert!(
            session.presentation().fade.active,
            "fade should still be active after tick {tick}"
        );
        assert_eq!(
            session.game_snapshot().scripts.pending_wait,
            Some(PendingWaitSnapshot::Fade)
        );
    }
    session.tick();
    assert_eq!(session.presentation().fade.level, 0);
    assert!(!session.presentation().fade.active);
    assert_eq!(session.game_snapshot().scripts.pending_wait, None);

    // Same-map teleport links also restart the transition fade.
    fixture.write_text(
        "levels/demo/tele.dat",
        "300,400,1.25,256,256\r\nDM_hut_out\r\nm_DM_start\r\n",
    );
    let mut session = session_for(&fixture, "demo");
    assert_eq!(session.presentation().fade.level, 0);
    session
        .trigger_named_teleport("P", "DM_hut_out", "m_DM_start", None)
        .expect("same-map teleport");
    let fade = &session.presentation().fade;
    assert!(fade.active);
    assert_eq!(fade.level, 100);
    assert_eq!(fade.target, 0);

    // A script fade that already reached opaque black stays black across map
    // travel until the script fades out.
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(1)).expect("session");
    session.load_map("thard").expect("load thard");
    session
        .execute_action("Fade", &["100", "0"])
        .expect("Fade 100 0");
    session
        .travel_to_map("demo", Some("DM_start"))
        .expect("travel to demo");
    let fade = &session.presentation().fade;
    assert_eq!(fade.level, 100);
    assert_eq!(fade.target, 100);
    assert!(!fade.active);
}

#[test]
fn ui_toggles_present_mouse_photo_sword_and_teleport_names() {
    let fixture = Fixture::new();
    let mut session = session_for(&fixture, "demo");
    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("renderer");
    let cursor = Some([10.0, 20.0]);

    let default_state = hud_state_from_session(&session, cursor);
    assert_eq!(default_state.cursor, cursor);
    assert!(default_state.weapon_sword);
    assert!(hud_visible_from_session(&session));

    session.execute_action("HideMouse", &[]).expect("HideMouse");
    assert_eq!(hud_state_from_session(&session, cursor).cursor, None);
    session.execute_action("ShowMouse", &[]).expect("ShowMouse");
    assert_eq!(hud_state_from_session(&session, cursor).cursor, cursor);

    session.execute_action("PhotoOn", &[]).expect("PhotoOn");
    assert!(!hud_visible_from_session(&session));
    session.execute_action("PhotoOff", &[]).expect("PhotoOff");
    assert!(hud_visible_from_session(&session));

    // Widescreen cutscene state hides HUD and cursor and restores them when
    // the cutscene clears the flag.
    session
        .execute_action("Widescreen", &["TRUE"])
        .expect("Widescreen TRUE");
    assert!(!hud_visible_from_session(&session));
    assert_eq!(hud_state_from_session(&session, cursor).cursor, None);
    session
        .execute_action("Widescreen", &["FALSE"])
        .expect("Widescreen FALSE");
    assert!(hud_visible_from_session(&session));
    assert_eq!(hud_state_from_session(&session, cursor).cursor, cursor);

    // Active dialogue speech hides HUD/cursor and restores them after speech.
    session
        .dialogue_mut()
        .quick_say("as0001", None)
        .expect("quick say");
    assert!(!hud_visible_from_session(&session));
    assert_eq!(hud_state_from_session(&session, cursor).cursor, None);
    session.skip_speech();
    assert!(hud_visible_from_session(&session));

    // Active choice menu hides HUD/cursor and restores them afterwards.
    session.dialogue_mut().register_profile(
        opensoulbringer::dialogue::Profile::new("NPC", "np", None::<String>, Some("Npc")),
    );
    session
        .dialogue_mut()
        .add_choice(0, "as0001")
        .expect("add choice");
    assert_eq!(
        session
            .dialogue_mut()
            .get_choice("NPC", None)
            .expect("get choice"),
        opensoulbringer::dialogue::CommandOutcome::WaitChoice
    );
    assert!(session.dialogue().menu_active());
    assert!(!hud_visible_from_session(&session));
    assert_eq!(hud_state_from_session(&session, cursor).cursor, None);
    session.choose_row(0).expect("choose row");
    assert!(!session.dialogue().menu_active());
    assert!(hud_visible_from_session(&session));
    assert_eq!(hud_state_from_session(&session, cursor).cursor, cursor);

    session
        .execute_action("UndrawSword", &[])
        .expect("UndrawSword");
    assert!(!hud_state_from_session(&session, cursor).weapon_sword);
    session.execute_action("DrawSword", &[]).expect("DrawSword");
    assert!(hud_state_from_session(&session, cursor).weapon_sword);
    session
        .execute_action("UndrawSwordRemember", &[])
        .expect("UndrawSwordRemember");
    assert!(!hud_state_from_session(&session, cursor).weapon_sword);
    assert_eq!(session.presentation().sword.remembered, Some(true));
    session
        .execute_action("DrawSwordRemember", &[])
        .expect("DrawSwordRemember");
    assert!(hud_state_from_session(&session, cursor).weapon_sword);
    assert_eq!(session.presentation().sword.remembered, Some(false));

    assert_eq!(
        teleport_name_labels(&session),
        vec!["DM_hut_out".to_owned()]
    );
    let baseline = render_frame(&mut renderer, &session);
    session
        .execute_action("ShowTeleportNames", &[])
        .expect("ShowTeleportNames");
    let with_names = render_frame(&mut renderer, &session);
    assert_ne!(
        with_names.pixels(),
        baseline.pixels(),
        "ShowTeleportNames should change the rendered frame"
    );
    session
        .execute_action("HideTeleportNames", &[])
        .expect("HideTeleportNames");
    let hidden = render_frame(&mut renderer, &session);
    assert_eq!(hidden.pixels(), baseline.pixels());

    // Script HUD messages feed the text HUD view and expire on session ticks.
    session
        .execute_action("Message", &["Hello", "2"])
        .expect("Message");
    assert_eq!(
        hud_view_from_session(&session).message.as_deref(),
        Some("Hello")
    );
    for _ in 0..20 {
        session.tick();
    }
    assert_eq!(hud_view_from_session(&session).message, None);
}

fn write_input(fixture: &Fixture, name: &str, text: &str) -> std::path::PathBuf {
    let path = fixture.path(name);
    fs::write(&path, text).expect("write input");
    path
}

fn run_replay(fixture: &Fixture, extra: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"));
    command
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env_remove("OPENSOULBRINGER_ENGINE")
        .arg("replay")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("1");
    for arg in extra {
        command.arg(arg);
    }
    command.output().expect("run replay")
}

#[test]
fn replay_fade_command_is_deterministic_and_default_frames_stay_unchanged() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    let input = write_input(&fixture, "fade.txt", "tick 0 fade 100 4\n");
    let empty = write_input(&fixture, "empty.txt", "# no events\n");

    let control_dir = fixture.path("control");
    let fade_a_dir = fixture.path("fade_a");
    let fade_b_dir = fixture.path("fade_b");
    for (dir, input_path) in [
        (&control_dir, &empty),
        (&fade_a_dir, &input),
        (&fade_b_dir, &input),
    ] {
        let output = run_replay(
            &fixture,
            &[
                "--ticks",
                "4",
                "--checkpoint-ticks",
                "0,4",
                "--frames-dir",
                dir.to_str().unwrap(),
                "--inputs",
                input_path.to_str().unwrap(),
            ],
        );
        assert!(
            output.status.success(),
            "replay failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    let control_frame0 = fs::read(control_dir.join("frame_0.png")).expect("control frame 0");
    let fade_frame0 = fs::read(fade_a_dir.join("frame_0.png")).expect("fade frame 0");
    assert_eq!(
        fade_frame0, control_frame0,
        "transparent start frame must stay byte-identical"
    );
    let fade_frame4_a = fs::read(fade_a_dir.join("frame_4.png")).expect("fade frame 4 a");
    let fade_frame4_b = fs::read(fade_b_dir.join("frame_4.png")).expect("fade frame 4 b");
    assert_eq!(
        fade_frame4_a, fade_frame4_b,
        "fade replay must be deterministic"
    );
    assert_ne!(
        fade_frame4_a,
        fs::read(control_dir.join("frame_4.png")).expect("control frame 4"),
        "reaching level 100 must change the rendered frame"
    );
    let png = |path: &Path| fs::read(path).expect("png");
    assert_eq!(
        &png(&fade_a_dir.join("frame_4.png"))[..8],
        b"\x89PNG\r\n\x1a\n"
    );
}

#[test]
fn replay_input_parses_fade_commands_and_rejects_bad_values() {
    let script = ReplayScript::parse("tick 0 fade 100 4\ntick 1 palfade black\ntick 2 fade 0\n")
        .expect("parse fade commands");
    assert_eq!(
        script.by_tick[&0][0].event,
        ReplayEvent::Fade {
            target: 100,
            duration_ticks: 4
        }
    );
    assert_eq!(
        script.by_tick[&1][0].event,
        ReplayEvent::PalFade("black".to_owned())
    );
    assert_eq!(
        script.by_tick[&2][0].event,
        ReplayEvent::Fade {
            target: 0,
            duration_ticks: 1
        }
    );
    assert!(ReplayScript::parse("tick 0 fade nope 4\n").is_err());
    assert!(ReplayScript::parse("tick 0 fade 100 -1\n").is_err());
    assert!(ReplayScript::parse("tick 0 palfade purple\n").is_err());
}
