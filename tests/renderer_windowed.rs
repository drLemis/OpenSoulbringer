//! Ignored windowed-path smoke test.
//!
//! Run manually with:
//! `cargo test --test renderer_windowed -- --ignored --nocapture`

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use opensoulbringer::renderer::{Color, Rect, RenderConfig, WindowedOptions, run_windowed};

#[test]
#[ignore = "opens a real window; run manually with --ignored"]
fn renderer_windowed_smoke_exits_after_requested_frames() {
    let config = RenderConfig::windowed(320, 240);
    let options = WindowedOptions {
        title: "OpenSoulbringer renderer smoke".to_owned(),
        resizable: false,
        max_frames: Some(3),
    };
    let presented = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&presented);
    let result = run_windowed(&config, options, move |renderer, frame| {
        assert_eq!((frame.width, frame.height), (320, 240));
        renderer.clear(Color::rgb(16, 32, 64))?;
        renderer.draw_ui_rect(
            Rect::new(0.0, 0.0, 640.0, 480.0),
            Color::rgba(255, 0, 0, 128),
        )?;
        renderer.draw_ui_rect(Rect::new(160.0, 120.0, 320.0, 240.0), Color::WHITE)?;
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert!(result.is_ok(), "windowed run failed");
    assert_eq!(presented.load(Ordering::SeqCst), 3);
}
