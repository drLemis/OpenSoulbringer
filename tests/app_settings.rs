#[path = "world_common.rs"]
mod common;

use std::fs;
use std::time::Duration;

use common::Fixture;
use opensoulbringer::app::common::{
    AppContext, AudioRuntime, configure_session_audio, cursor_to_canvas, frame_limit_interval,
    language_selector, present_options_from_display,
};
use opensoulbringer::app::input::MouseSettings;
use opensoulbringer::app::window_state::{
    MonitorRect, WindowPlacement, load_window_placement, save_window_placement, sidecar_allowed,
    validate_window_placement, window_state_path,
};
use opensoulbringer::audio::{AudioVolumes, BackendEvent};
use opensoulbringer::config::{CliOverrides, LanguageSetting};
use opensoulbringer::renderer::{BackendPreference, OutputMode, PresentOptions};

fn fixture() -> Fixture {
    Fixture::new()
}

fn resolve_ctx(fixture: &Fixture, config_name: &str) -> AppContext {
    AppContext::from_cli(CliOverrides {
        config: Some(fixture.path(config_name)),
        data_root: Some(fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve app context")
}

fn assert_close(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() < 1e-6,
        "{label}: expected {expected}, got {actual}"
    );
}

#[test]
fn resolved_settings_map_to_app_present_audio_and_frame_pacing() {
    let fixture = fixture();
    fixture.write_text(
        "config.toml",
        r#"schema_version = 1

[render]
backend = "vulkan"
output = "windowed"
width = 640
height = 480

[display]
mode = "borderless"
width = 1280
height = 720
keep_aspect = true
integer_scale = true
sharp_bilinear = true
vsync = false
frame_limit = 45
window_persist = true

[audio]
master = 0.5
music = 0.25
sfx = 0.8
voice = 0.6
mute_on_focus_loss = true
"#,
    );
    let ctx = resolve_ctx(&fixture, "config.toml");
    let effective = &ctx.resolved.effective;

    // Renderer/display basics.
    let render = ctx.resolved.to_render_config().expect("render config");
    assert_eq!(render.backend, BackendPreference::Vulkan);
    assert_eq!(render.output, OutputMode::Windowed);
    assert_eq!((render.width, render.height), (640, 480));
    assert_eq!(
        (effective.display.width, effective.display.height),
        (1280, 720)
    );
    assert_eq!(
        effective.display.mode,
        opensoulbringer::config::DisplayMode::Borderless
    );
    assert!(!effective.display.vsync);
    assert_eq!(effective.display.frame_limit, 45);

    // Present-pass options map from `[display]` and default off.
    let present = present_options_from_display(&effective.display);
    assert_eq!(
        present,
        PresentOptions {
            keep_aspect: true,
            integer_scale: true,
            sharp_bilinear: true,
        }
    );
    assert!(PresentOptions::default().is_default());

    // Default display section maps to no present-pass changes.
    let defaults = opensoulbringer::config::DisplaySection::default();
    assert!(present_options_from_display(&defaults).is_default());

    // Frame limit and VSync mapping.
    assert_eq!(frame_limit_interval(0), None);
    assert_eq!(
        frame_limit_interval(45),
        Some(Duration::from_nanos(1_000_000_000 / 45))
    );
    assert_eq!(
        frame_limit_interval(60),
        Some(Duration::from_nanos(16_666_666))
    );
    assert!(frame_limit_interval(60).unwrap() < Duration::from_millis(17));

    // Audio volumes map to the runtime engine and Null backend.
    let audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, 7);
    let volumes = audio.engine.volumes();
    assert_close(volumes.master, 0.5, "master");
    assert_close(volumes.music, 0.25, "music");
    assert_close(volumes.sfx, 0.8, "sfx");
    assert_close(volumes.voice, 0.6, "voice");
    assert_eq!(audio.base_volumes(), volumes);
    assert!(!audio.is_focus_muted());

    // The windowed loop also configures the session-owned audio engine.
    let mut session = ctx.create_session(7).expect("session for audio config");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    let session_volumes = session.audio_snapshot().volumes;
    assert_close(session_volumes.master, 0.5, "session master");
    assert_close(session_volumes.music, 0.25, "session music");
    assert_close(session_volumes.sfx, 0.8, "session sfx");
    assert_close(session_volumes.voice, 0.6, "session voice");
}

#[test]
fn language_setting_selects_session_and_voice_language_without_writing_lang_dat() {
    let fixture = fixture();
    fixture.write_text("data/lang.dat", "french f\r\n");
    fixture.write_text(
        "config_french.toml",
        r#"schema_version = 1

[language]
current = "french"
"#,
    );
    let ctx = resolve_ctx(&fixture, "config_french.toml");
    assert_eq!(
        language_selector(&ctx.data_dir, LanguageSetting::French),
        Some(("french".to_owned(), "f".to_owned()))
    );
    assert_eq!(
        language_selector(&ctx.data_dir, LanguageSetting::Auto),
        Some(("french".to_owned(), "f".to_owned()))
    );
    assert_eq!(
        language_selector(&ctx.data_dir, LanguageSetting::Spanish),
        Some(("spanish".to_owned(), "s".to_owned()))
    );

    let session = ctx.create_session(1).expect("session with french language");
    assert_eq!(session.dialogue().language(), "french");
    let audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, 1);
    assert_eq!(
        audio.engine.config().voice_language.as_deref(),
        Some("french")
    );

    // Auto follows lang.dat without rewriting it.
    fixture.write_text(
        "config_auto.toml",
        "schema_version = 1\n\n[language]\ncurrent = \"auto\"\n",
    );
    let auto_ctx = resolve_ctx(&fixture, "config_auto.toml");
    let auto_session = auto_ctx.create_session(1).expect("session auto language");
    assert_eq!(auto_session.dialogue().language(), "french");
    assert_eq!(
        std::fs::read_to_string(fixture.path("data/lang.dat")).expect("read lang.dat"),
        "french f\r\n"
    );
}

#[test]
fn configured_save_dir_override_is_honored_by_app_slot_paths() {
    let fixture = fixture();
    let save_dir = fixture.path("alt-saves");
    let escaped = save_dir.to_string_lossy().replace('\\', "\\\\");
    fixture.write_text(
        "config_save.toml",
        &format!(
            "schema_version = 1\n\n[save]\ndir = \"{escaped}\"\natomic = true\nbackups = true\n"
        ),
    );
    let ctx = resolve_ctx(&fixture, "config_save.toml");
    assert_eq!(ctx.save_dir_override(), Some(save_dir.as_path()));
    let paths = ctx.slot_paths(3);
    assert!(
        paths.slot_dir.starts_with(&save_dir),
        "slot dir {} should be under {}",
        paths.slot_dir.display(),
        save_dir.display()
    );
}

#[test]
fn audio_focus_loss_mutes_master_and_restores_configured_volume() {
    let fixture = fixture();
    fixture.write_text(
        "config.toml",
        r#"schema_version = 1

[audio]
master = 0.5
music = 0.75
sfx = 1.0
voice = 0.75
mute_on_focus_loss = true
"#,
    );
    let ctx = resolve_ctx(&fixture, "config.toml");
    let mut audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, 3);
    let baseline_events = audio.engine.backend().null_events().len();

    audio.set_window_focus(false);
    assert!(audio.is_focus_muted());
    assert_close(audio.engine.volumes().master, 0.0, "muted master");
    assert_close(audio.engine.volumes().music, 0.75, "music unchanged");
    let events = audio.engine.backend().null_events();
    assert_eq!(events.len(), baseline_events + 1);
    assert_eq!(
        events.last(),
        Some(&BackendEvent::VolumesSet(AudioVolumes {
            master: 0.0,
            music: 0.75,
            sfx: 1.0,
            voice: 0.75,
        }))
    );

    // Repeated focus loss does not emit duplicate volume events.
    audio.set_window_focus(false);
    assert_eq!(
        audio.engine.backend().null_events().len(),
        baseline_events + 1
    );

    audio.set_window_focus(true);
    assert!(!audio.is_focus_muted());
    assert_close(audio.engine.volumes().master, 0.5, "restored master");
    let events = audio.engine.backend().null_events();
    assert_eq!(events.len(), baseline_events + 2);
    assert_eq!(
        events.last(),
        Some(&BackendEvent::VolumesSet(AudioVolumes {
            master: 0.5,
            music: 0.75,
            sfx: 1.0,
            voice: 0.75,
        }))
    );
    // Backend records events only; it never opens an audio device.
    assert!(audio.engine.events().iter().any(|event| matches!(
        &event.kind,
        opensoulbringer::audio::AudioEventKind::VolumesChanged(volumes) if volumes.master == 0.0
    )));
}

#[test]
fn audio_focus_loss_is_noop_by_default() {
    let fixture = fixture();
    fixture.write_text(
        "config.toml",
        r#"schema_version = 1

[audio]
master = 0.5
mute_on_focus_loss = false
"#,
    );
    let ctx = resolve_ctx(&fixture, "config.toml");
    let mut audio = AudioRuntime::new(&ctx.game_root, &ctx.resolved, 3);
    let baseline_events = audio.engine.backend().null_events().len();
    audio.set_window_focus(false);
    assert!(!audio.is_focus_muted());
    assert_close(audio.engine.volumes().master, 0.5, "master unchanged");
    assert_eq!(audio.engine.backend().null_events().len(), baseline_events);
}

#[test]
fn cursor_mapping_tracks_present_letterbox_and_integer_scale() {
    // Default stretch: full surface maps linearly to the 640x480 canvas.
    let default = cursor_to_canvas(
        (640.0, 360.0),
        (640, 480),
        (1280, 720),
        PresentOptions::default(),
    );
    assert!((default.0 - 320.0).abs() < 1e-3);
    assert!((default.1 - 240.0).abs() < 1e-3);

    // 4:3 present into 1280x720: content is x=160..1120, y=0..720.
    let aspect = PresentOptions {
        keep_aspect: true,
        ..PresentOptions::default()
    };
    let top_left = cursor_to_canvas((160.0, 0.0), (640, 480), (1280, 720), aspect);
    assert!(top_left.0.abs() < 1e-3 && top_left.1.abs() < 1e-3);
    let center = cursor_to_canvas((640.0, 360.0), (640, 480), (1280, 720), aspect);
    assert!((center.0 - 320.0).abs() < 1e-3);
    assert!((center.1 - 240.0).abs() < 1e-3);
    let bar = cursor_to_canvas((0.0, 360.0), (640, 480), (1280, 720), aspect);
    assert!(bar.0.abs() < 1e-3);
    assert!((bar.1 - 240.0).abs() < 1e-3);

    // Integer scale into 1280x720: content is x=320..960, y=120..600.
    let integer = PresentOptions {
        integer_scale: true,
        ..PresentOptions::default()
    };
    let top_left = cursor_to_canvas((320.0, 120.0), (640, 480), (1280, 720), integer);
    assert!(top_left.0.abs() < 1e-3 && top_left.1.abs() < 1e-3);
    let bottom_right = cursor_to_canvas((960.0, 600.0), (640, 480), (1280, 720), integer);
    assert!((bottom_right.0 - 640.0).abs() < 1e-3);
    assert!((bottom_right.1 - 480.0).abs() < 1e-3);
}

#[test]
fn resolved_qol_mouse_options_map_to_inverted_rmb_camera_math() {
    let fixture = fixture();
    fixture.write_text(
        "config_mouse.toml",
        r#"schema_version = 1

[qol]
mouse_sensitivity = 2.5
invert_x = true
invert_y = false
"#,
    );
    let ctx = resolve_ctx(&fixture, "config_mouse.toml");
    let settings = MouseSettings::from_qol(&ctx.resolved.effective.qol);
    assert_eq!(settings.sensitivity, 2.5);
    assert!(settings.invert_x);
    assert!(!settings.invert_y);
    assert_eq!(settings.apply_delta((8.0, -4.0)), (-20.0, -10.0));

    let both = MouseSettings {
        invert_x: true,
        invert_y: true,
        ..MouseSettings::default()
    };
    assert_eq!(both.apply_delta((8.0, -4.0)), (-8.0, 4.0));
}

#[test]
fn window_state_sidecar_is_beside_config_and_refuses_game_root_writes() {
    let fixture = fixture();
    let config_in_root = fixture.path("config.toml");
    let sidecar = window_state_path(&config_in_root);
    assert_eq!(sidecar, fixture.path("config.toml.window.json"));
    assert!(!sidecar_allowed(&config_in_root, &fixture.root));

    let external_config = fixture.root.with_extension("external-config.toml");
    let external_sidecar = window_state_path(&external_config);
    assert!(
        external_sidecar
            .file_name()
            .unwrap()
            .to_string_lossy()
            .ends_with("external-config.toml.window.json")
    );
    assert!(sidecar_allowed(&external_config, &fixture.root));
}

#[test]
fn window_placement_validation_clamps_offscreen_restores_and_rejects_stale_or_corrupt() {
    let monitors = [
        MonitorRect::new(0, 0, 1920, 1080),
        MonitorRect::new(1920, 0, 2560, 1440),
    ];

    // A valid second-monitor placement is preserved exactly.
    let saved = WindowPlacement {
        x: 2000,
        y: 100,
        width: 1280,
        height: 720,
    };
    assert_eq!(validate_window_placement(saved, &monitors), Some(saved));

    // Partially offscreen window with enough visible pixels is clamped inside.
    let partial = WindowPlacement {
        x: -50,
        y: -40,
        width: 640,
        height: 480,
    };
    assert_eq!(
        validate_window_placement(partial, &monitors),
        Some(WindowPlacement {
            x: 0,
            y: 0,
            width: 640,
            height: 480,
        })
    );

    // Oversized window is clamped to the chosen monitor.
    let oversized = WindowPlacement {
        x: 0,
        y: 0,
        width: 3000,
        height: 2000,
    };
    assert_eq!(
        validate_window_placement(oversized, &monitors),
        Some(WindowPlacement {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        })
    );

    // Stale position from a disconnected monitor is rejected.
    let stale = WindowPlacement {
        x: 6000,
        y: 4000,
        width: 640,
        height: 480,
    };
    assert_eq!(validate_window_placement(stale, &monitors), None);

    // Barely-visible sliver is rejected.
    let sliver = WindowPlacement {
        x: -620,
        y: 100,
        width: 640,
        height: 480,
    };
    assert_eq!(validate_window_placement(sliver, &monitors), None);

    // Invalid dimensions are rejected.
    assert_eq!(
        validate_window_placement(
            WindowPlacement {
                x: 0,
                y: 0,
                width: 0,
                height: 480,
            },
            &monitors
        ),
        None
    );

    // Sidecar load/save roundtrip and corrupt-file fallback.
    let base = std::env::temp_dir().join(format!(
        "opensoulbringer_window_state_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).expect("create temp dir");
    let path = base.join("config.toml.window.json");
    save_window_placement(&path, saved).expect("save placement");
    assert!(path.is_file());
    assert_eq!(load_window_placement(&path, &monitors), Some(saved));
    fs::write(&path, b"not json").expect("corrupt sidecar");
    assert_eq!(load_window_placement(&path, &monitors), None);
    let _ = fs::remove_dir_all(&base);
}
