use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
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

fn constant_clip(value: i16, frames: usize) -> Arc<PcmClip> {
    Arc::new(PcmClip::from_output_samples(vec![
        value;
        frames * OUTPUT_CHANNELS
    ]))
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
            "opensoulbringer-audio-backend-{tag}-{}-{nanos}",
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

fn mix_frames(mixer: &mut Mixer, frames: usize) -> Vec<i16> {
    let mut out = vec![0i16; frames * OUTPUT_CHANNELS];
    let written = mixer.mix_into(&mut out);
    assert_eq!(written, frames);
    out
}

#[test]
fn audio_pcm_clip_resamples_mono_wav_to_stereo_output_format() {
    let wav_bytes = build_wav(16_000, 1, &[0, 100, 200, 300]);
    let wav = WavFile::parse(&wav_bytes).expect("wav parse");
    let clip = PcmClip::from_wav(&wav);
    assert_eq!(OUTPUT_SAMPLE_RATE, 32_000);
    assert_eq!(OUTPUT_CHANNELS, 2);
    assert_eq!(clip.frames(), 8);
    assert_eq!(clip.len(), 16);
    assert_eq!(clip.frame(0), Some((0, 0)));
    assert_eq!(clip.frame(1), Some((50, 50)));
    assert_eq!(clip.frame(7), Some((300, 300)));
    assert!(clip.duration_ms() <= 1);
    assert!(PcmClip::empty().is_empty());
    assert_eq!(PcmClip::empty().frames(), 0);
}

#[test]
fn audio_mixer_mixes_sfx_music_voice_loops_fades_and_counters() {
    let mut mixer = Mixer::new();
    let tone = constant_clip(8_000, 8);
    assert!(mixer.start_sfx(5, tone.clone(), false, 1.0));
    assert!(mixer.start_sfx(6, tone.clone(), true, 0.5));
    assert!(mixer.start_music(tone.clone(), true, 1.0));
    assert!(mixer.start_voice(tone, 1.0));
    assert_eq!(
        mixer.active_counts(),
        MixerCounts {
            sfx: 2,
            music: 1,
            voice: 1
        }
    );

    let out = mix_frames(&mut mixer, 12);
    assert_eq!(out.len(), 24);
    assert!(out.iter().any(|&sample| sample != 0));
    assert!(!mixer.sfx_active(5), "one-shot slot finishes");
    assert!(mixer.sfx_active(6), "looping slot stays active");
    assert!(mixer.music_active(), "looping music stays active");
    assert!(!mixer.voice_active(), "voice is one-shot");

    // Stop, fade, and reset.
    mixer.fade_sfx(6, 1);
    let _ = mix_frames(&mut mixer, 64);
    assert!(!mixer.sfx_active(6), "fade-out frees slot");
    mixer.stop_sfx(6);
    mixer.fade_music(1.0, 0.0, 1);
    let _ = mix_frames(&mut mixer, 64);
    assert!(!mixer.music_active());
    mixer.stop_music();
    mixer.reset();
    assert_eq!(mixer.active_counts(), MixerCounts::default());
}

#[test]
fn audio_mixer_gain_buses_mute_pause_and_soft_clip() {
    let mut mixer = Mixer::new();
    let tone = constant_clip(10_000, 32);
    mixer.start_sfx(0, tone.clone(), true, 0.5);
    mixer.start_music(tone.clone(), true, 0.5);
    mixer.start_voice(tone.clone(), 0.5);
    mixer.set_volumes(AudioVolumes {
        master: 1.0,
        music: 0.2,
        sfx: 0.4,
        voice: 0.6,
    });
    let out = mix_frames(&mut mixer, 2);
    let expected: f32 = 10_000.0 * 0.5 * (0.2 + 0.4 + 0.6);
    assert!((out[0] as f32 - expected).abs() <= 2.0);

    mixer.set_volumes(AudioVolumes {
        master: 0.0,
        ..AudioVolumes::default()
    });
    let muted = mix_frames(&mut mixer, 4);
    assert!(muted.iter().all(|&sample| sample == 0));
    assert!(mixer.sfx_active(0));

    mixer.set_volumes(AudioVolumes::default());
    mixer.set_paused(true);
    assert!(mixer.is_paused());
    assert!(mix_frames(&mut mixer, 4).iter().all(|&sample| sample == 0));
    mixer.set_paused(false);

    // Summed loud voices stay within i16 bounds and are soft-clipped.
    let mut loud = Mixer::new();
    for slot in 0..8 {
        loud.start_sfx(slot, constant_clip(28_000, 4), false, 1.0);
    }
    let clipped = mix_frames(&mut loud, 2);
    assert!(clipped.iter().all(|&sample| sample > 28_000));
    assert!(clipped.iter().all(|&sample| sample >= -32768));
    assert_eq!(soft_clip_sample(0.5), 0.5);
    assert_eq!(soft_clip_sample(5.0), 1.0);
    assert_eq!(soft_clip_sample(-5.0), -1.0);
}

#[test]
fn audio_selected_backend_falls_back_to_null_and_forwards_lifecycle() {
    let error = AudioError::new("winmm: waveOutOpen failed (simulated no device)");
    let backend = SelectedSoundBackend::from_backend_result(Err(error));
    assert!(!backend.is_real());
    assert_eq!(
        backend.fallback_error().map(|error| error.message.as_str()),
        Some("winmm: waveOutOpen failed (simulated no device)")
    );
    assert!(backend.null_backend().is_some());
    assert!(backend.null_events().is_empty());

    let mut engine = AudioEngine::with_backend(AudioEngineConfig::default(), backend);
    assert!(!engine.backend().is_real());
    engine.set_sfx_duration("shot.wav", 100);
    assert_eq!(
        engine.play_sfx("shot.wav", SfxPlayOptions::listener().with_percent(50)),
        SfxStartOutcome::Started { slot: 0 }
    );
    engine.fade_sfx("shot.wav");
    engine.stop_sfx("shot.wav");
    engine.set_music_duration("theme.wav", 400);
    assert_eq!(engine.play_music("theme.wav"), ActionOutcome::Done);
    engine.set_music_duration("theme2.wav", 400);
    assert_eq!(engine.play_looped_music("theme2.wav"), ActionOutcome::Done);
    engine.advance(600);
    assert_eq!(
        engine
            .snapshot()
            .music
            .as_ref()
            .map(|music| music.name.as_str()),
        Some("theme2.wav")
    );
    engine.say("as0001", Some(50));
    engine.stop_voice(VoiceStopReason::StopCommand);
    engine.set_volumes(AudioVolumes {
        master: 0.5,
        music: 0.5,
        sfx: 0.5,
        voice: 0.5,
    });
    engine.backend_mut().reset();

    let events = engine.backend().null_events();
    assert!(events.iter().any(|event| matches!(
        event,
        BackendEvent::SfxStart(request) if request.name == "shot.wav" && request.slot == 0
    )));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::SfxFade { slot: 0, .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::SfxStop { slot: 0, .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::MusicStart(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::MusicFade { .. }))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::VoiceStart(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, BackendEvent::VolumesSet(_)))
    );

    let explicit = SelectedSoundBackend::fallback(AudioError::new("test fallback"));
    assert!(!explicit.is_real());
    assert_eq!(
        explicit.fallback_error().map(|e| e.message.as_str()),
        Some("test fallback")
    );
}

#[test]
fn audio_engine_default_backend_remains_null_without_device() {
    let mut engine = AudioEngine::new(AudioEngineConfig::default());
    engine.set_sfx_duration("tone.wav", 50);
    engine.play_sfx("tone.wav", SfxPlayOptions::listener());
    assert!(matches!(
        engine.backend().events().first(),
        Some(BackendEvent::SfxStart(_))
    ));
    assert!(engine.backend().events().len() == 1);
    engine.advance(50);
    assert!(!engine.is_sfx_playing("tone.wav"));
}

#[test]
fn audio_selected_backend_uses_asset_resolver_for_sfx_without_device() {
    let dir = TempDir::new("assets");
    fs::create_dir_all(dir.path().join("data/wavs")).expect("dirs");
    fs::write(
        dir.path().join("data/wavs/tone.wav"),
        build_wav(22_050, 1, &vec![1_000i16; 2_205]),
    )
    .expect("write wav");
    let backend = SelectedSoundBackend::fallback(AudioError::new("simulated"));
    let mut engine = AudioEngine::with_backend(AudioEngineConfig::default(), backend);
    engine.set_assets(AudioAssets::new(dir.path()));
    assert_eq!(
        engine.play_sfx("tone.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Started { slot: 0 }
    );
    let start = engine
        .backend()
        .null_events()
        .iter()
        .find_map(|event| match event {
            BackendEvent::SfxStart(request) => Some(request.clone()),
            _ => None,
        })
        .expect("sfx start forwarded to fallback backend");
    assert_eq!(start.name, "tone.wav");
    assert!(engine.snapshot().sfx_slots[0].duration_ms.is_some());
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
