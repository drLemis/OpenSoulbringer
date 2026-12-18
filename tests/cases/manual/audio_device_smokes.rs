//! Manual real-device/window smokes. Run with:
//!   cargo test --test manual -- --ignored --nocapture

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::audio::*;

fn put_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"fmt ");
    put_u32(&mut body, 16);
    put_u16(&mut body, 1);
    put_u16(&mut body, channels);
    put_u32(&mut body, sample_rate);
    put_u32(&mut body, sample_rate * u32::from(channels) * 2);
    put_u16(&mut body, channels * 2);
    put_u16(&mut body, 16);
    let mut data = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        data.extend_from_slice(&sample.to_le_bytes());
    }
    body.extend_from_slice(b"data");
    put_u32(&mut body, data.len() as u32);
    body.extend_from_slice(&data);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    put_u32(&mut out, (4 + body.len()) as u32);
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opensoulbringer-manual-{tag}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
#[test]
#[ignore = "opens a real waveOut device; run manually only"]
fn audio_winmm_real_device_manual_smoke() {
    let dir = TempDir::new("winmm-smoke");
    fs::create_dir_all(dir.path().join("data/wavs")).expect("dirs");
    // 100 ms 220 Hz tone at low amplitude.
    let samples: Vec<i16> = (0..2_205)
        .map(|index| {
            let phase = index as f32 * 220.0 * 2.0 * std::f32::consts::PI / 22_050.0;
            (phase.sin() * 1_500.0) as i16
        })
        .collect();
    fs::write(
        dir.path().join("data/wavs/smoke.wav"),
        build_wav(22_050, 1, &samples),
    )
    .expect("write smoke wav");

    let config = AudioEngineConfig {
        volumes: AudioVolumes {
            master: 0.5,
            sfx: 0.5,
            ..AudioVolumes::default()
        },
        ..AudioEngineConfig::default()
    };
    let mut engine = match AudioEngine::with_real_backend(config) {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("skipped: real winmm device unavailable: {error}");
            return;
        }
    };
    engine.set_assets(AudioAssets::new(dir.path()));
    assert!(engine.backend().is_device_open());
    assert_eq!(
        engine.play_sfx("smoke.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Started { slot: 0 }
    );
    std::thread::sleep(std::time::Duration::from_millis(150));
    let written = engine.backend().buffers_written();
    assert!(written > 0, "winmm device thread did not queue any buffers");
    engine.backend_mut().set_paused(true);
    engine.backend_mut().set_paused(false);
    engine.stop_sfx("smoke.wav");
    engine.backend_mut().reset();
    drop(engine);
    eprintln!("winmm smoke completed; buffers queued: {written}");
}

#[test]
#[ignore = "manual real-device and real-data cutscene audio check"]
fn audio_cutscene_intro_real_device_manual_check() {
    let root = match std::env::var_os("SOULBRINGER_GAME_DIR") {
        Some(value) if !value.is_empty() => std::path::PathBuf::from(value),
        _ => {
            eprintln!("skipped: set SOULBRINGER_GAME_DIR to the original game root");
            return;
        }
    };
    let intro_path = AudioAssets::new(&root)
        .intro_bik_path()
        .expect("find intro.bik under SOULBRINGER_GAME_DIR");
    let mut engine = match AudioEngine::with_real_backend(AudioEngineConfig::default()) {
        Ok(engine) => engine,
        Err(error) => {
            eprintln!("skipped: real winmm device unavailable: {error}");
            return;
        }
    };
    engine
        .open_cutscene(&intro_path)
        .expect("open intro with real cutscene audio");
    assert!(engine.cutscene_audio_active());
    engine.advance(0);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let buffers = engine.backend().buffers_written();
    let position = engine.backend().cutscene_audio_position_ms();
    assert!(buffers > 0, "winmm device did not consume buffers");
    assert!(
        position.is_some_and(|ms| ms > 0),
        "cutscene audio position did not advance: {position:?}"
    );
    engine.skip_cutscene();
    assert!(!engine.cutscene_audio_active());
    assert!(!engine.backend().cutscene_audio_active());
    eprintln!(
        "real-device cutscene audio smoke: buffers_queued={buffers} position_ms={position:?}"
    );
}
