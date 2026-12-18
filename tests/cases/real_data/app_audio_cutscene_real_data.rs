//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.

use crate::common::Fixture;
use opensoulbringer::app::common::{
    AppContext, AudioBackendSelection, AudioRuntime, CutsceneTick, IntroDecision, IntroSkipReason,
    configure_session_audio, decide_intro, fit_frame_rect, resolve_intro_path,
    select_audio_backend,
};
use opensoulbringer::audio::{
    AudioAssets, AudioEngine, AudioVolumes, BackendEvent, FfmpegVideoSource, FlagsFile,
    NullSoundBackend, SfxPlayOptions, VoiceStopReason, read_wav_header,
};
use opensoulbringer::config::CliOverrides;
use opensoulbringer::data::DataResult;
use opensoulbringer::data::bink::{BinkAudioTrack, BinkMetadata, VideoFrame, VideoSource};
use opensoulbringer::dialogue::split_subtitle_parts;
use opensoulbringer::renderer::Rect;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[test]
#[ignore = "requires SOULBRINGER_GAME_DIR pointing at the original game root"]
fn intro_decision_and_metadata_with_real_data() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let flags_path = root.join("flags.dat");
    let flags_path = if flags_path.is_file() {
        flags_path
    } else {
        root.join("data").join("flags.dat")
    };
    let flags = opensoulbringer::audio::load_flags(&flags_path).expect("read flags.dat");
    assert!(flags.frontend_enabled(), "original flags.dat FRONTEND=1");
    let intro_path = resolve_intro_path(&root).expect("intro.bik exists");
    let decision = decide_intro(&flags, false, false, false, Some(intro_path.clone()));
    assert_eq!(decision, IntroDecision::Play(intro_path.clone()));
    assert_eq!(
        decide_intro(&flags, false, true, false, Some(intro_path.clone())),
        IntroDecision::Skip(IntroSkipReason::CliSkip)
    );
    let player = opensoulbringer::audio::CutscenePlayer::open_intro(&intro_path)
        .expect("open intro metadata");
    let metadata = player.metadata();
    assert_eq!(metadata.width, 320);
    assert_eq!(metadata.height, 240);
    assert_eq!(metadata.frame_count, 2461);
    assert_eq!(
        fit_frame_rect(metadata.width, metadata.height, 640.0, 480.0),
        Rect::new(0.0, 0.0, 640.0, 480.0)
    );
}

#[test]
#[ignore = "requires SOULBRINGER_GAME_DIR pointing at the original game root"]
fn app_audio_runtime_real_long_line_plays_all_voice_parts_and_skip_stops_audio() {
    let root = std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .expect("set SOULBRINGER_GAME_DIR to the original game root");
    let config_path = std::env::temp_dir().join(format!(
        "opensoulbringer_p883_voice_config_{}.toml",
        std::process::id()
    ));
    fs::write(&config_path, "schema_version = 1\n").expect("write temp config");
    let ctx = AppContext::from_cli(CliOverrides {
        config: Some(config_path.clone()),
        data_root: Some(root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve app context");
    let _ = fs::remove_file(&config_path);

    let mut session = ctx.create_session(0).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    let full = session
        .dialogue()
        .dictionary()
        .lookup("ah004b")
        .expect("ah004b text")
        .to_owned();
    let chunks = split_subtitle_parts(&full);
    assert_eq!(chunks.len(), 3);

    let assets = AudioAssets::new(&ctx.game_root);
    let expected_durations: Vec<u64> = ['a', 'b', 'c']
        .into_iter()
        .map(|part| {
            let path = assets
                .resolve_voice_file("english", "ah004b", part)
                .unwrap_or_else(|| panic!("resolve ah004b{part}.wav"));
            read_wav_header(&path)
                .expect("read voice header")
                .duration_ms
        })
        .collect();
    assert!(expected_durations.iter().all(|duration| *duration > 0));

    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 0, Some("null"));
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start ah004b");
    let mut shown = Vec::new();
    let mut ticks = 0u64;
    while session.dialogue().is_speaking() && ticks < 400 {
        audio.advance_tick(&mut session);
        session.tick();
        audio.sync_session_events(&session);
        ticks += 1;
        if let Some(line) = session.dialogue_view().current_line.as_ref()
            && shown.last() != Some(&line.part_text)
        {
            shown.push(line.part_text.clone());
        }
    }
    assert!(!session.dialogue().is_speaking(), "ah004b should finish");
    assert_eq!(shown, chunks);
    let expected_ticks: u64 = expected_durations
        .iter()
        .map(|duration| duration.div_ceil(100).max(1))
        .sum();
    assert_eq!(ticks, expected_ticks);
    assert_eq!(
        session
            .dialogue()
            .history()
            .last()
            .map(|entry| entry.text.as_str()),
        Some(full.as_str())
    );

    let starts: Vec<(char, u64, String)> = audio
        .engine
        .backend()
        .null_events()
        .iter()
        .filter_map(|event| match event {
            BackendEvent::VoiceStart(request) => {
                Some((request.part, request.duration_ms, request.file_name.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        starts,
        vec![
            ('a', expected_durations[0], "ah004ba.wav".to_owned()),
            ('b', expected_durations[1], "ah004bb.wav".to_owned()),
            ('c', expected_durations[2], "ah004bc.wav".to_owned()),
        ]
    );
    assert!(audio.engine.snapshot().voice.is_none());

    // Skip during part b: stop immediately and never start part c.
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("restart ah004b");
    let mut skipped = false;
    for _ in 0..120 {
        audio.advance_tick(&mut session);
        session.tick();
        audio.sync_session_events(&session);
        if audio
            .engine
            .snapshot()
            .voice
            .as_ref()
            .is_some_and(|voice| voice.part == 'b')
        {
            assert!(session.skip_speech());
            let event_count_before_skip = audio.engine.backend().null_events().len();
            audio.advance_tick(&mut session);
            session.tick();
            audio.sync_session_events(&session);
            assert!(audio.engine.snapshot().voice.is_none());
            assert!(
                audio.engine.backend().null_events()[event_count_before_skip..]
                    .iter()
                    .any(|event| matches!(
                        event,
                        BackendEvent::VoiceStop {
                            reason: VoiceStopReason::StopCommand,
                            ..
                        }
                    ))
            );
            skipped = true;
            break;
        }
    }
    assert!(skipped, "expected to reach part b before skipping");
    for _ in 0..5 {
        audio.advance_tick(&mut session);
        session.tick();
        audio.sync_session_events(&session);
        assert!(audio.engine.snapshot().voice.is_none());
        assert!(!session.dialogue().is_speaking());
    }
    let after_events = audio.engine.backend().null_events();
    let parts: Vec<char> = after_events
        .iter()
        .filter_map(|event| match event {
            BackendEvent::VoiceStart(request) => Some(request.part),
            _ => None,
        })
        .collect();
    assert_eq!(parts, vec!['a', 'b', 'c', 'a', 'b']);
    audio.shutdown();
}
