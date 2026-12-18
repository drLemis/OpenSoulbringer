//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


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
use opensoulbringer::renderer::Rect;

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
