use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::common::Fixture;
use opensoulbringer::app::common::{
    AppContext, AudioBackendSelection, AudioRuntime, CutsceneTick, IntroDecision, IntroSkipReason,
    configure_session_audio, decide_intro, fit_frame_rect, resolve_intro_path,
    select_audio_backend,
};
use opensoulbringer::audio::{
    AudioEngine, AudioVolumes, BackendEvent, FfmpegVideoSource, FlagsFile, NullSoundBackend,
    SfxPlayOptions, VoiceStopReason,
};
use opensoulbringer::config::CliOverrides;
use opensoulbringer::data::DataResult;
use opensoulbringer::data::bink::{BinkAudioTrack, BinkMetadata, VideoFrame, VideoSource};
use opensoulbringer::dialogue::{TextDictionary, split_subtitle_parts};
use opensoulbringer::renderer::Rect;

fn resolve_ctx(fixture: &Fixture) -> AppContext {
    fixture.write_text("config.toml", "schema_version = 1\n");
    AppContext::from_cli(CliOverrides {
        config: Some(fixture.path("config.toml")),
        data_root: Some(fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve app context")
}

fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"fmt ");
    body.extend_from_slice(&16u32.to_le_bytes());
    body.extend_from_slice(&1u16.to_le_bytes());
    body.extend_from_slice(&channels.to_le_bytes());
    body.extend_from_slice(&sample_rate.to_le_bytes());
    body.extend_from_slice(&(sample_rate * u32::from(channels) * 2).to_le_bytes());
    body.extend_from_slice(&(channels * 2).to_le_bytes());
    body.extend_from_slice(&16u16.to_le_bytes());
    let mut data = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    body.extend_from_slice(b"data");
    body.extend_from_slice(&(data.len() as u32).to_le_bytes());
    body.extend_from_slice(&data);

    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + body.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

fn synthetic_metadata(width: u32, height: u32, frame_count: u32) -> BinkMetadata {
    let duration_millis = ((u128::from(frame_count) * 1000 + 12) / 25) as u64;
    BinkMetadata {
        revision: b'h',
        stored_file_size: 0,
        file_size: 0,
        frame_count,
        frame_count_repeat: frame_count,
        largest_frame_size: 0,
        width,
        height,
        fps_num: 25,
        fps_den: 1,
        video_flags: 0,
        revision_k_field: None,
        audio_tracks: vec![BinkAudioTrack {
            max_decoded_size: 4096,
            sample_rate: 44_100,
            flags: 0xe000,
            track_id: 0,
        }],
        index_offset: 0,
        index_entry_count: frame_count + 1,
        first_frame_offset: 0,
        keyframe_count: 1,
        duration_millis,
    }
}

fn synthetic_timestamp(metadata: &BinkMetadata, index: u32) -> u64 {
    let numerator =
        u128::from(index) * 1000 * u128::from(metadata.fps_den) + u128::from(metadata.fps_num) / 2;
    (numerator / u128::from(metadata.fps_num)) as u64
}

struct StubSource {
    metadata: BinkMetadata,
    next: usize,
}

impl StubSource {
    fn new(metadata: BinkMetadata) -> Self {
        Self { metadata, next: 0 }
    }
}

impl VideoSource for StubSource {
    fn metadata(&self) -> &BinkMetadata {
        &self.metadata
    }

    fn next_frame(&mut self) -> DataResult<Option<VideoFrame>> {
        if self.next >= self.metadata.frame_count as usize {
            return Ok(None);
        }
        let index = self.next as u32;
        let bytes = (self.metadata.width as usize) * (self.metadata.height as usize) * 4;
        let mut rgba8 = vec![(index as u8).wrapping_mul(37); bytes];
        for (i, byte) in rgba8.iter_mut().enumerate() {
            *byte = byte.wrapping_add(i as u8);
        }
        self.next += 1;
        Ok(Some(VideoFrame {
            index,
            timestamp_ms: synthetic_timestamp(&self.metadata, index),
            rgba8,
        }))
    }

    fn seek(&mut self, frame_index: u32) -> DataResult<()> {
        self.next = frame_index as usize;
        Ok(())
    }
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn synthetic_bink_bytes() -> Vec<u8> {
    let frame_count = 3u32;
    let width = 4u32;
    let height = 4u32;
    let frame_size = 16usize;
    let audio_tracks = 1usize;
    let index_offset = 44 + 12 * audio_tracks;
    let index_entries = (frame_count as usize + 1) * 4;
    let data_start = index_offset + index_entries;
    let file_size = data_start + frame_count as usize * frame_size;
    let mut bytes = vec![0u8; file_size];

    bytes[0..4].copy_from_slice(b"BIKh");
    put_u32(&mut bytes, 4, (file_size - 8) as u32);
    put_u32(&mut bytes, 8, frame_count);
    put_u32(&mut bytes, 12, frame_size as u32);
    put_u32(&mut bytes, 16, frame_count);
    put_u32(&mut bytes, 20, width);
    put_u32(&mut bytes, 24, height);
    put_u32(&mut bytes, 28, 25);
    put_u32(&mut bytes, 32, 1);
    put_u32(&mut bytes, 36, 0);
    put_u32(&mut bytes, 40, audio_tracks as u32);

    let mut cursor = 44;
    put_u32(&mut bytes, cursor, 4096);
    cursor += 4;
    bytes[cursor..cursor + 2].copy_from_slice(&44_100u16.to_le_bytes());
    bytes[cursor + 2..cursor + 4].copy_from_slice(&0xe000u16.to_le_bytes());
    cursor += 4;
    put_u32(&mut bytes, cursor, 0);
    cursor += 4;
    assert_eq!(cursor, index_offset);

    for index in 0..frame_count as usize {
        let offset = data_start + index * frame_size;
        let raw = offset as u32 | u32::from(index == 0);
        put_u32(&mut bytes, cursor, raw);
        cursor += 4;
    }
    put_u32(&mut bytes, cursor, file_size as u32);
    cursor += 4;
    assert_eq!(cursor, data_start);
    bytes
}

#[test]
fn audio_backend_selection_follows_flags_and_env() {
    let disabled = FlagsFile::parse_str("SFX=0\nMUSIC=0\n");
    let sfx_only = FlagsFile::parse_str("SFX=1\nMUSIC=0\n");
    let music_only = FlagsFile::parse_str("SFX=0\nMUSIC=1\n");

    assert_eq!(
        select_audio_backend(&disabled, None),
        AudioBackendSelection::Null
    );
    assert_eq!(
        select_audio_backend(&sfx_only, None),
        AudioBackendSelection::RealOrNull
    );
    assert_eq!(
        select_audio_backend(&music_only, None),
        AudioBackendSelection::RealOrNull
    );

    // Null opt-outs never open a device, even when flags enable audio.
    for value in ["null", "OFF", "none", "disabled", "0", " null "] {
        assert_eq!(
            select_audio_backend(&sfx_only, Some(value)),
            AudioBackendSelection::Null,
            "value {value:?}"
        );
    }
    // Explicit real values request the device even when flags are off.
    for value in ["real", "WINMM", "on", "1"] {
        assert_eq!(
            select_audio_backend(&disabled, Some(value)),
            AudioBackendSelection::RealOrNull,
            "value {value:?}"
        );
    }
    assert_eq!(
        select_audio_backend(&disabled, Some("auto")),
        AudioBackendSelection::Null
    );
}

#[test]
fn audio_runtime_null_selection_never_opens_device_and_applies_volumes() {
    let fixture = Fixture::new();
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\nFRONTEND=1\n");
    fixture.write_text(
        "config.toml",
        r#"schema_version = 1

[audio]
master = 0.5
music = 0.25
sfx = 0.8
voice = 0.6
mute_on_focus_loss = true
"#,
    );
    let ctx = AppContext::from_cli(CliOverrides {
        config: Some(fixture.path("config.toml")),
        data_root: Some(fixture.root.clone()),
        ..CliOverrides::default()
    })
    .expect("resolve context");

    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 7, Some("null"));
    assert_eq!(audio.backend_selection(), AudioBackendSelection::Null);
    assert!(!audio.is_real_backend());
    assert!(audio.flags().sfx_enabled());
    assert!(audio.flags().music_enabled());
    assert!(audio.flags().frontend_enabled());
    let diagnostic = audio.backend_diagnostic().expect("null diagnostic");
    assert!(
        diagnostic.contains("OPENSOULBRINGER_AUDIO=null"),
        "diagnostic: {diagnostic}"
    );
    let volumes = audio.engine.volumes();
    assert!((volumes.master - 0.5).abs() < 1e-6);
    assert!((volumes.music - 0.25).abs() < 1e-6);
    assert!((volumes.sfx - 0.8).abs() < 1e-6);
    assert!((volumes.voice - 0.6).abs() < 1e-6);
    assert_eq!(audio.base_volumes(), volumes);

    // Configured volumes reached the recording fallback backend.
    let events = audio.engine.backend().null_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::VolumesSet(seeded)
            if (seeded.master - 0.5).abs() < 1e-6
                && (seeded.music - 0.25).abs() < 1e-6
                && (seeded.sfx - 0.8).abs() < 1e-6
                && (seeded.voice - 0.6).abs() < 1e-6
    )));

    // Focus mute is mirrored to the runtime volumes and pause is null-safe.
    audio.set_window_focus(false);
    assert!(audio.is_focus_muted());
    assert!(audio.engine.volumes().master.abs() < 1e-6);
    audio.set_window_focus(true);
    assert!(!audio.is_focus_muted());
    assert!((audio.engine.volumes().master - 0.5).abs() < 1e-6);
    audio.shutdown();
    audio.shutdown();

    // Flags-off runtime is Null without any environment override.
    let off_fixture = Fixture::new();
    let off_ctx = resolve_ctx(&off_fixture);
    let off = AudioRuntime::new_with_env(&off_ctx.game_root, &off_ctx.resolved, 1, None);
    assert_eq!(off.backend_selection(), AudioBackendSelection::Null);
    assert!(!off.is_real_backend());
    assert!(
        off.backend_diagnostic()
            .expect("flags-off diagnostic")
            .contains("flags.dat")
    );
    assert!(
        off.engine
            .backend()
            .null_events()
            .iter()
            .any(|event| matches!(event, BackendEvent::VolumesSet(AudioVolumes { .. })))
    );
}

#[test]
fn audio_runtime_forwards_session_sfx_music_and_voice_to_backend() {
    let fixture = Fixture::new();
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\n");
    fixture.write_text("data/lang.dat", "english e\n");
    let wav = build_wav(1_000, 1, &vec![0i16; 1_000]);
    fixture.write("data/wavs/boom.wav", &wav);
    fixture.write("data/wavs/attach.wav", &wav);
    fixture.write("data/wavs/music/theme.wav", &wav);
    fixture.write("data/wavs/music/theme2.wav", &wav);
    fixture.write("data/wavs/vo/english/as0001a.wav", &wav);
    let ctx = resolve_ctx(&fixture);

    let mut session = ctx.create_session(3).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    // Compile-time check: session-owned audio remains the deterministic Null engine.
    let _: &AudioEngine<NullSoundBackend> = session.audio();

    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 3, Some("null"));
    audio.sync_session_events(&session);

    assert!(
        session
            .audio_mut()
            .play_sfx("boom.wav", SfxPlayOptions::listener().with_percent(80))
            .slot()
            .is_some()
    );
    let _ = session.audio_mut().play_music_with_loop("theme.wav", true);
    let _ = session.audio_mut().say("as0001", Some(500));
    session.tick();
    audio.sync_session_events(&session);

    let snapshot = audio.engine.snapshot();
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "boom.wav")
    );
    assert_eq!(
        snapshot.music.as_ref().map(|music| music.name.as_str()),
        Some("theme.wav")
    );
    assert!(snapshot.music.as_ref().is_some_and(|music| music.looped));
    assert_eq!(
        snapshot.voice.as_ref().map(|voice| voice.line_id.as_str()),
        Some("as0001")
    );

    let events = audio.engine.backend().null_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::SfxStart(request) if request.name == "boom.wav" && request.percent == 80
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::MusicStart(request) if request.name == "theme.wav" && request.looped
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStart(request) if request.line_id == "as0001" && request.part == 'a'
    )));

    // Re-syncing without new session events must not replay the same starts.
    let starts_before = events
        .iter()
        .filter(|event| matches!(event, BackendEvent::SfxStart(_)))
        .count();
    audio.sync_session_events(&session);
    let starts_after = audio
        .engine
        .backend()
        .null_events()
        .iter()
        .filter(|event| matches!(event, BackendEvent::SfxStart(_)))
        .count();
    assert_eq!(starts_before, starts_after);

    session.audio_mut().stop_sfx("boom.wav");
    session.audio_mut().stop_music();
    session.audio_mut().stop_voice(VoiceStopReason::StopCommand);
    session.tick();
    audio.sync_session_events(&session);

    let snapshot = audio.engine.snapshot();
    assert!(snapshot.sfx_slots.is_empty());
    assert!(snapshot.music.is_none());
    assert!(snapshot.voice.is_none());
    let events = audio.engine.backend().null_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::SfxStop { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::MusicStop { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::VoiceStop { .. }))
    );

    // Attached entries, SamplesOff, NextAreaSFXRandom, and volume changes are
    // mirrored into the runtime engine and backend.
    session.audio_mut().attach_sfx(
        "attach.wav",
        opensoulbringer::audio::SfxTarget::Area("fire".to_owned()),
        50,
        true,
    );
    session.audio_mut().activate_area("fire");
    session.audio_mut().set_samples_off(true);
    session.audio_mut().arm_next_area_sfx_random();
    session.audio_mut().set_volumes(AudioVolumes {
        master: 0.5,
        music: 0.25,
        sfx: 0.75,
        voice: 0.6,
    });
    session.tick();
    audio.sync_session_events(&session);
    let snapshot = audio.engine.snapshot();
    assert!(
        snapshot
            .attached
            .iter()
            .any(|entry| entry.name == "attach.wav")
    );
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "attach.wav")
    );
    assert!(snapshot.samples_off);
    assert!(snapshot.next_area_sfx_random);
    assert!((snapshot.volumes.master - 0.5).abs() < 1.0e-6);
    let events = audio.engine.backend().null_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::VolumesSet(volumes) if (volumes.master - 0.5).abs() < 1.0e-6
    )));

    // Music queue fade and completion events synchronize the runtime track.
    session.audio_mut().play_looped_music("theme.wav");
    session.tick();
    audio.sync_session_events(&session);
    session.audio_mut().play_looped_music("theme2.wav");
    session.tick();
    audio.sync_session_events(&session);
    let music = audio.engine.snapshot().music.expect("fading runtime music");
    assert!(music.fading_out);
    assert_eq!(
        music.pending.as_ref().map(|pending| pending.name.as_str()),
        Some("theme2.wav")
    );
    for _ in 0..6 {
        audio.advance_tick(&mut session);
        session.tick();
        audio.sync_session_events(&session);
    }
    let music = audio
        .engine
        .snapshot()
        .music
        .expect("transitioned runtime music");
    assert_eq!(music.name, "theme2.wav");
    assert!(music.looped);
    let events = audio.engine.backend().null_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::MusicFade { .. }))
    );

    // Dialogue skip stops the forwarded voice line immediately.
    session
        .dialogue_mut()
        .say("as0001", None)
        .expect("start dialogue");
    audio.advance_tick(&mut session);
    session.tick();
    audio.sync_session_events(&session);
    assert_eq!(
        audio
            .engine
            .snapshot()
            .voice
            .as_ref()
            .map(|voice| voice.line_id.as_str()),
        Some("as0001")
    );
    assert!(session.skip_speech());
    session.tick();
    audio.sync_session_events(&session);
    assert!(audio.engine.snapshot().voice.is_none());
    let events = audio.engine.backend().null_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStop {
            reason: VoiceStopReason::StopCommand,
            ..
        }
    )));
    audio.shutdown();
}

#[test]
fn intro_decision_covers_frontend_skip_and_missing_assets() {
    let fixture = Fixture::new();
    let frontend = FlagsFile::parse_str("FRONTEND=1\nSFX=1\n");
    let disabled = FlagsFile::parse_str("FRONTEND=0\nSFX=1\n");

    assert_eq!(resolve_intro_path(&fixture.root), None);
    assert_eq!(
        decide_intro(&frontend, false, false, false, None),
        IntroDecision::Skip(IntroSkipReason::MissingAsset)
    );
    fixture.write("data/intro.bik", b"placeholder intro bytes");
    let intro_path = resolve_intro_path(&fixture.root).expect("intro path resolves");
    assert!(intro_path.ends_with("intro.bik"));
    assert_eq!(
        decide_intro(&frontend, false, false, false, Some(intro_path.clone())),
        IntroDecision::Play(intro_path.clone())
    );
    assert_eq!(
        decide_intro(&frontend, false, false, false, Some(intro_path.clone())),
        IntroDecision::Play(intro_path.clone())
    );
    assert_eq!(
        decide_intro(&disabled, false, false, false, Some(intro_path.clone())),
        IntroDecision::Skip(IntroSkipReason::FrontendDisabled)
    );
    assert_eq!(
        decide_intro(&frontend, false, true, false, Some(intro_path.clone())),
        IntroDecision::Skip(IntroSkipReason::CliSkip)
    );
    assert_eq!(
        decide_intro(&frontend, true, false, false, Some(intro_path.clone())),
        IntroDecision::Skip(IntroSkipReason::AlreadyPlayed)
    );
    assert_eq!(
        decide_intro(&frontend, false, false, true, Some(intro_path.clone())),
        IntroDecision::Skip(IntroSkipReason::HeadlessMode)
    );
    // Headless takes precedence even when FRONTEND is off.
    assert_eq!(
        decide_intro(&disabled, false, false, true, None),
        IntroDecision::Skip(IntroSkipReason::HeadlessMode)
    );
    assert_eq!(IntroSkipReason::CliSkip.as_str(), "cli_skip");
}

#[test]
fn intro_frame_fit_helper_centers_and_preserves_aspect() {
    let full = fit_frame_rect(320, 240, 640.0, 480.0);
    assert_eq!(full, Rect::new(0.0, 0.0, 640.0, 480.0));
    let letterbox = fit_frame_rect(320, 180, 640.0, 480.0);
    assert_eq!(letterbox, Rect::new(0.0, 60.0, 640.0, 360.0));
    let pillarbox = fit_frame_rect(180, 240, 640.0, 480.0);
    assert_eq!(pillarbox, Rect::new(140.0, 0.0, 360.0, 480.0));
    let tiny = fit_frame_rect(160, 120, 640.0, 480.0);
    assert_eq!(tiny, Rect::new(0.0, 0.0, 640.0, 480.0));
    let empty = fit_frame_rect(0, 240, 640.0, 480.0);
    assert_eq!(empty, Rect::new(0.0, 0.0, 0.0, 0.0));
}

#[test]
fn cutscene_advance_timing_skip_and_decode_error_fallback() {
    let fixture = Fixture::new();
    let ctx = resolve_ctx(&fixture);
    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 1, Some("null"));

    audio.start_cutscene_source(StubSource::new(synthetic_metadata(4, 4, 3)));
    let tick = audio.advance_cutscene(0);
    assert_eq!(
        tick,
        CutsceneTick {
            started: true,
            frame_presented: Some(0),
            skipped: false,
            finished: false,
            end_reason: None,
            error: None,
        }
    );
    let (width, height, rgba) = audio.cutscene_frame_rgba().expect("frame 0");
    assert_eq!((width, height), (4, 4));
    assert_eq!(rgba.len(), 64);

    let tick = audio.advance_cutscene(40);
    assert_eq!(tick.frame_presented, Some(1));
    assert!(!tick.finished);
    let tick = audio.advance_cutscene(40);
    assert_eq!(tick.frame_presented, Some(2));
    assert!(!tick.finished);
    let tick = audio.advance_cutscene(40);
    assert!(tick.finished);
    assert_eq!(
        tick.end_reason,
        Some(opensoulbringer::audio::CutsceneEndReason::Eof)
    );
    assert!(audio.cutscene_frame_rgba().is_none());

    // Any-input skip clears the frame and stops later ticks.
    audio.start_cutscene_source(StubSource::new(synthetic_metadata(4, 4, 3)));
    let _ = audio.advance_cutscene(0);
    assert!(audio.cutscene_frame_rgba().is_some());
    let events = audio.skip_cutscene();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, opensoulbringer::audio::CutsceneEvent::Skipped))
    );
    assert!(events.iter().any(|event| matches!(
        event,
        opensoulbringer::audio::CutsceneEvent::Finished {
            reason: opensoulbringer::audio::CutsceneEndReason::Skipped
        }
    )));
    assert!(audio.cutscene_frame_rgba().is_none());
    let tick = audio.advance_cutscene(100);
    assert!(tick.finished);
    assert!(tick.skipped);
    audio.clear_cutscene();
    assert!(audio.cutscene_frame_rgba().is_none());

    // Missing FFmpeg on a valid Bink file reports a decode error instead of panicking.
    let bink_path = fixture.path("data/synthetic.bik");
    fixture.write("data/synthetic.bik", &synthetic_bink_bytes());
    let source = FfmpegVideoSource::open_with_program(
        &bink_path,
        "opensoulbringer-no-such-ffmpeg-executable",
    )
    .expect("metadata opens without spawning ffmpeg");
    audio.engine.start_cutscene(Box::new(source));
    let tick = audio.advance_cutscene(0);
    assert!(tick.finished);
    assert_eq!(
        tick.end_reason,
        Some(opensoulbringer::audio::CutsceneEndReason::Error)
    );
    let message = tick.error.expect("decode error");
    assert!(
        message.contains("failed to start ffmpeg video decoder"),
        "message: {message}"
    );
    audio.clear_cutscene();

    // Invalid intro data fails at open with a clear error and leaves no cutscene.
    fixture.write("data/intro.bik", b"not a Bink 1 file");
    let intro = fixture.path("data/intro.bik");
    let error = audio.start_intro(&intro).expect_err("invalid intro");
    assert!(error.contains("not a Bink 1 file"), "error: {error}");
    assert!(audio.engine.cutscene().is_none());
    audio.shutdown();
}

#[test]
fn headless_play_ignores_flags_and_real_audio_env() {
    let fixture = Fixture::new();
    fixture.write_text("config.toml", "schema_version = 1\n");
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\nFRONTEND=1\n");
    fixture.write("data/intro.bik", b"not a bink file");
    let save_root: PathBuf = fixture.path("save_out");
    let output = Command::new(env!("CARGO_BIN_EXE_opensoulbringer"))
        .env_remove("SOULBRINGER_GAME_DIR")
        .env_remove("OPENSOULBRINGER_CONFIG")
        .env("OPENSOULBRINGER_AUDIO", "real")
        .arg("play")
        .arg("--config")
        .arg(fixture.path("config.toml"))
        .arg("--data-root")
        .arg(&fixture.root)
        .arg("--headless")
        .arg("--map")
        .arg("demo")
        .arg("--seed")
        .arg("1")
        .arg("--auto-quit-after-ticks")
        .arg("2")
        .arg("--save-dir")
        .arg(&save_root)
        .output()
        .expect("run headless play");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "headless failed: {stderr}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("map=demo"), "stdout: {stdout}");
    assert!(stdout.contains("ticks=2"), "stdout: {stdout}");
    assert!(
        !stderr.contains("audio device unavailable"),
        "headless must not open a real audio device: {stderr}"
    );
    assert!(
        !stderr.contains("intro cutscene"),
        "headless must skip the intro: {stderr}"
    );
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let path = save_root.join("save").join("save-1").join(file);
        assert!(path.is_file(), "missing {}", path.display());
    }
    // Cleanup to keep the fixture directory tidy on failure.
    let _ = fs::remove_dir_all(&save_root);
}

fn synthetic_long_line_parts() -> (String, Vec<String>) {
    let first = format!("{}.", "A".repeat(99));
    let second = format!("{}.", "B".repeat(119));
    let third = format!("{}.", "C".repeat(119));
    let full = format!("{first}{second}{third}");
    assert_eq!(
        split_subtitle_parts(&full),
        vec![first.clone(), second.clone(), third.clone()]
    );
    (full, vec![first, second, third])
}

fn run_app_tick(audio: &mut AudioRuntime, session: &mut opensoulbringer::session::GameSession) {
    audio.advance_tick(session);
    session.tick();
    audio.sync_session_events(session);
}

fn long_voice_fixture(durations: &[(char, u64)]) -> (Fixture, AppContext) {
    let fixture = Fixture::new();
    fixture.write_text("data/flags.dat", "SFX=1\nMUSIC=1\n");
    fixture.write_text("data/lang.dat", "english e\n");
    for (part, duration_ms) in durations {
        let wav = build_wav(1_000, 1, &vec![0i16; *duration_ms as usize]);
        fixture.write(&format!("data/wavs/vo/english/ah004b{part}.wav"), &wav);
    }
    let ctx = resolve_ctx(&fixture);
    (fixture, ctx)
}

#[test]
fn audio_runtime_plays_all_split_voice_parts_synced_to_subtitle_chunks() {
    let (full, parts) = synthetic_long_line_parts();
    let (_fixture, ctx) = long_voice_fixture(&[('a', 350), ('b', 650), ('c', 120)]);
    let mut session = ctx.create_session(5).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    session
        .dialogue_mut()
        .set_dictionary(TextDictionary::from_entries([("ah004b", full.as_str())]));
    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 5, Some("null"));

    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start long line");
    let view = session.dialogue_view();
    let line = view.current_line.expect("line");
    assert_eq!(line.part_count, 3);
    assert_eq!(line.part_text, parts[0]);

    let mut shown_parts = Vec::new();
    let mut active_parts = Vec::new();
    let mut ticks = 0;
    while session.dialogue().is_speaking() && ticks < 40 {
        run_app_tick(&mut audio, &mut session);
        ticks += 1;
        let view = session.dialogue_view();
        if let Some(line) = view.current_line.as_ref()
            && shown_parts.last() != Some(&line.part_text)
        {
            shown_parts.push(line.part_text.clone());
        }
        active_parts.push(
            audio
                .engine
                .snapshot()
                .voice
                .as_ref()
                .map(|voice| (voice.part, voice.duration_ms)),
        );
    }
    assert!(!session.dialogue().is_speaking(), "line should finish");
    assert_eq!(ticks, 13);
    assert_eq!(shown_parts, parts);
    assert!(active_parts.contains(&Some(('a', 350))));
    assert!(active_parts.contains(&Some(('b', 650))));
    assert!(active_parts.contains(&Some(('c', 120))));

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
            ('a', 350, "ah004ba.wav".to_owned()),
            ('b', 650, "ah004bb.wav".to_owned()),
            ('c', 120, "ah004bc.wav".to_owned()),
        ]
    );
    assert!(audio.engine.snapshot().voice.is_none());
    assert!(session.audio().snapshot().voice.is_none());
    audio.shutdown();
}

#[test]
fn audio_runtime_skip_stops_current_part_and_never_starts_later_parts() {
    let (full, _parts) = synthetic_long_line_parts();
    let (_fixture, ctx) = long_voice_fixture(&[('a', 350), ('b', 650), ('c', 120)]);
    let mut session = ctx.create_session(6).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    session
        .dialogue_mut()
        .set_dictionary(TextDictionary::from_entries([("ah004b", full.as_str())]));
    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 6, Some("null"));
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start long line");

    let mut skipped = false;
    for _ in 0..20 {
        run_app_tick(&mut audio, &mut session);
        if audio
            .engine
            .snapshot()
            .voice
            .as_ref()
            .is_some_and(|voice| voice.part == 'b')
        {
            assert!(session.skip_speech());
            let event_index = audio.engine.backend().null_events().len();
            run_app_tick(&mut audio, &mut session);
            assert!(audio.engine.snapshot().voice.is_none());
            assert!(
                audio.engine.backend().null_events()[event_index..]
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

    for _ in 0..10 {
        run_app_tick(&mut audio, &mut session);
        assert!(audio.engine.snapshot().voice.is_none());
        assert!(!session.dialogue().is_speaking());
    }
    let starts_after_skip: Vec<char> = audio
        .engine
        .backend()
        .null_events()
        .iter()
        .filter_map(|event| match event {
            BackendEvent::VoiceStart(request) => Some(request.part),
            _ => None,
        })
        .collect();
    assert_eq!(starts_after_skip, vec!['a', 'b']);
    assert!(session.audio().snapshot().voice.is_none());
    audio.shutdown();
}

#[test]
fn audio_runtime_missing_middle_voice_part_still_plays_later_parts() {
    let (full, parts) = synthetic_long_line_parts();
    let (_fixture, ctx) = long_voice_fixture(&[('a', 350), ('c', 120)]);
    let mut session = ctx.create_session(7).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    session
        .dialogue_mut()
        .set_dictionary(TextDictionary::from_entries([("ah004b", full.as_str())]));
    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 7, Some("null"));
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start long line");

    let mut shown_parts = Vec::new();
    let mut ticks = 0;
    while session.dialogue().is_speaking() && ticks < 150 {
        run_app_tick(&mut audio, &mut session);
        ticks += 1;
        if let Some(line) = session.dialogue_view().current_line.as_ref()
            && shown_parts.last() != Some(&line.part_text)
        {
            shown_parts.push(line.part_text.clone());
        }
    }
    assert!(!session.dialogue().is_speaking(), "line should finish");
    assert_eq!(shown_parts, parts);
    let starts: Vec<(char, u64)> = audio
        .engine
        .backend()
        .null_events()
        .iter()
        .filter_map(|event| match event {
            BackendEvent::VoiceStart(request) => Some((request.part, request.duration_ms)),
            _ => None,
        })
        .collect();
    assert_eq!(starts, vec![('a', 350), ('c', 120)]);
    assert!(session.audio_events().iter().any(|event| matches!(
        &event.kind,
        opensoulbringer::audio::AudioEventKind::VoiceStarted {
            line_id,
            part: 'b',
            has_audio: false,
            ..
        } if line_id == "ah004b"
    )));
    audio.shutdown();
}

#[test]
fn audio_runtime_skip_cutscene_stops_dialogue_voice_immediately() {
    let (_fixture, ctx) = long_voice_fixture(&[('a', 350)]);
    let mut session = ctx.create_session(8).expect("session");
    configure_session_audio(&mut session, &ctx.resolved, &ctx.data_dir);
    session
        .dialogue_mut()
        .set_dictionary(TextDictionary::from_entries([("ah004b", "Short line.")]));
    let mut audio = AudioRuntime::new_with_env(&ctx.game_root, &ctx.resolved, 8, Some("null"));
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start line");
    run_app_tick(&mut audio, &mut session);
    assert_eq!(
        audio
            .engine
            .snapshot()
            .voice
            .as_ref()
            .map(|voice| voice.part),
        Some('a')
    );
    session.dialogue_mut().set_widescreen(true);
    assert!(session.skip_cutscene());
    let event_index = audio.engine.backend().null_events().len();
    run_app_tick(&mut audio, &mut session);
    assert!(audio.engine.snapshot().voice.is_none());
    assert!(session.audio().snapshot().voice.is_none());
    assert!(!session.dialogue().is_speaking());
    assert!(
        audio.engine.backend().null_events()[event_index..]
            .iter()
            .any(|event| matches!(
                event,
                BackendEvent::VoiceStop {
                    reason: VoiceStopReason::StopCommand,
                    ..
                }
            ))
    );
    audio.shutdown();
}
