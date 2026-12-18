//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use opensoulbringer::audio::*;

#[test]
#[ignore = "requires SOULBRINGER_GAME_DIR pointing at the original game root and ffmpeg"]
fn ffmpeg_discovery_real_intro_video_decodes_through_resolved_program() {
    let Some(root) = std::env::var_os("SOULBRINGER_GAME_DIR").map(PathBuf::from) else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let intro_path = if root.join("data").join("intro.bik").is_file() {
        root.join("data").join("intro.bik")
    } else {
        root.join("intro.bik")
    };
    assert!(
        intro_path.is_file(),
        "intro.bik not found under {}",
        root.display()
    );

    let mut player = CutscenePlayer::open_intro(&intro_path).expect("open intro player");
    let metadata = player.metadata();
    assert_eq!((metadata.width, metadata.height), (320, 240));
    assert_eq!(metadata.frame_count, 2461);

    let events = player.tick(0);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        events[1],
        CutsceneEvent::FramePresented {
            index: 0,
            timestamp_ms: 0
        }
    );
    assert_eq!(
        player.current_frame_rgba().map(<[u8]>::len),
        Some(320 * 240 * 4)
    );
    let events = player.tick(40);
    assert_eq!(
        events,
        vec![CutsceneEvent::FramePresented {
            index: 1,
            timestamp_ms: 40
        }]
    );
    let skipped = player.skip();
    assert!(skipped.contains(&CutsceneEvent::Skipped));
    assert!(player.is_done());
}
