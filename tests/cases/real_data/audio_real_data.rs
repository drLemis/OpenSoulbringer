use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use opensoulbringer::audio::*;
use opensoulbringer::data::bink::BinkAudioCodec;
use opensoulbringer::data::bink::read_metadata;

fn game_root() -> Option<PathBuf> {
    match std::env::var("SOULBRINGER_GAME_DIR") {
        Ok(value) if !value.trim().is_empty() => Some(PathBuf::from(value)),
        _ => {
            eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
            None
        }
    }
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn audio_real_flags_and_sound_tables_match_research_counts() {
    let Some(root) = game_root() else {
        return;
    };
    let assets = AudioAssets::new(&root);

    let flags_bytes = fs::read(root.join("flags.dat")).expect("read flags.dat");
    let flags = FlagsFile::parse(&flags_bytes).expect("parse flags.dat");
    assert!(flags.sfx_enabled());
    assert!(flags.music_enabled());
    assert!(flags.frontend_enabled());
    assert!(flags.audio_initialized());
    assert!(flags.voice_enabled());
    assert_eq!(flags.get("SFX"), Some("1"));
    assert_eq!(flags.get("MUSIC"), Some("1"));
    assert_eq!(flags.get("FRONTEND"), Some("1"));
    assert_eq!(flags.get("BPP"), Some("8"));
    assert_eq!(flags.get("TOMS_IN_CONTROLL"), Some("64"));
    assert_eq!(flags.get("AI_ON"), Some("1"));
    assert_eq!(
        flags.to_text(),
        String::from_utf8(flags_bytes).expect("flags text")
    );

    let wavs = WavTable::parse(&fs::read(root.join("data/wavs.dat")).expect("read wavs.dat"))
        .expect("parse wavs.dat");
    assert_eq!(wavs.len(), 783);
    assert_eq!(wavs.entries()[0].row, 0);
    assert_eq!(wavs.entries()[0].index, Some(0));
    assert_eq!(wavs.entries()[0].id, "WAV_DOORLOCKED");
    assert_eq!(wavs.entries()[0].wav_file.as_deref(), Some("IG_220.wav"));
    assert_eq!(wavs.entries()[0].volume, 1.0);
    assert_eq!(wavs.entries()[0].second, 0);
    assert_eq!(wavs.entries()[782].index, Some(782));
    assert_eq!(wavs.entries()[782].id, "WAV_STONED");
    assert_eq!(
        wavs.entries()
            .iter()
            .filter(|entry| entry.is_silent())
            .count(),
        281
    );
    assert_eq!(
        wavs.lookup_id("wav_fireballstart")
            .and_then(|entry| entry.wav_file.as_deref()),
        Some("OA_15.wav")
    );
    assert_eq!(
        wavs.lookup_id("WAV_PLAYEROUCH")
            .and_then(|entry| entry.wav_file.as_deref()),
        Some("CHA_1.wav")
    );
    assert_eq!(
        wavs.lookup_file("ig_220.wav")
            .map(|entry| entry.id.as_str()),
        Some("WAV_DOORLOCKED")
    );
    assert_eq!(wavs.entries()[2].id, "WAV_TELEPORTEFFECT");
    assert_eq!(wavs.entries()[2].wav_file.as_deref(), Some("ig_106.wav"));
    assert_eq!(wavs.entries()[718].id, "WAV_FX_BombExplodes");
    assert_eq!(wavs.entries()[718].wav_file.as_deref(), Some("m-f-ex1.wav"));
    assert_eq!(wavs.entries()[718].second, 1000);
    assert_eq!(wavs.entries()[766].id, "WAV_SCAREE");
    assert_eq!(wavs.entries()[766].wav_file.as_deref(), Some("scaree.wav"));

    let missing_wavs = wavs
        .missing_files_in_dir(&root.join("data/wavs"))
        .expect("missing wavs");
    assert_eq!(missing_wavs.len(), 3);
    let missing_files: BTreeSet<String> = missing_wavs
        .iter()
        .map(|entry| entry.wav_file.clone().expect("file").to_ascii_lowercase())
        .collect();
    let expected_missing: BTreeSet<String> = KNOWN_MISSING_WAV_FILES
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    assert_eq!(missing_files, expected_missing);
    let missing_rows: Vec<usize> = missing_wavs.iter().map(|entry| entry.row).collect();
    assert_eq!(missing_rows, vec![2, 718, 766]);

    let wsfx = WsfxTable::parse(&fs::read(root.join("data/wsfx.dat")).expect("read wsfx.dat"))
        .expect("parse wsfx.dat");
    assert_eq!(wsfx.declared_count(), 378);
    assert_eq!(wsfx.len(), 378);
    assert_eq!(
        wsfx.mode_counts(),
        WsfxModeCounts {
            emitter: 111,
            random: 237,
            ambient: 30,
        }
    );
    let first = &wsfx.records()[0];
    assert_eq!(first.wav, "evilbell.wav");
    assert_eq!(first.area, "bell");
    assert_eq!(first.level, "hadesrim");
    assert_eq!(first.freq, 10);
    assert_eq!(first.mode, WsfxMode::Random);
    assert_eq!(first.volume, 90);

    let ash_fire = wsfx.lookup("ASH", "fire");
    assert!(ash_fire.iter().any(|record| record.wav == "ig_253.wav"
        && record.mode == WsfxMode::Emitter
        && record.volume == 50));
    assert!(
        wsfx.lookup_by_level("eriv")
            .iter()
            .any(|record| record.wav == "ig_2.wav" && record.area == "river1")
    );
    assert!(!wsfx.lookup_by_area("water").is_empty());
    assert!(!wsfx.lookup_by_wav("evilbell.wav").is_empty());
    let missing_wsfx = wsfx
        .missing_files_in_dir(&root.join("data/wavs"))
        .expect("missing wsfx");
    assert!(missing_wsfx.is_empty());

    let report = assets.missing_report(&wavs, &wsfx).expect("missing report");
    assert_eq!(report.wav_rows.len(), 3);
    assert!(report.wsfx_records.is_empty());
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn audio_real_voice_language_music_and_wav_headers() {
    let Some(root) = game_root() else {
        return;
    };
    let assets = AudioAssets::new(&root);
    let selector = assets.load_language().expect("load lang.dat");
    assert_eq!(selector.language, "english");
    assert_eq!(selector.prefix, "e");
    assert!(assets.voice_dir("english").is_dir());
    assert!(assets.resolve_voice_dir("english").is_some());

    let voice_path = assets
        .resolve_voice_file("english", "as0001", 'a')
        .expect("resolve as0001a.wav");
    assert!(
        voice_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("as0001a.wav"))
    );
    let voice_header = read_wav_header(&voice_path).expect("probe voice wav");
    assert_eq!(voice_header.format_tag, 1);
    assert_eq!(voice_header.channels, 1);
    assert_eq!(voice_header.sample_rate, 22_050);
    assert_eq!(voice_header.bits_per_sample, 16);
    assert!(voice_header.frames > 0);
    assert!(voice_header.duration_ms > 0);
    let voice_wav = read_wav(&voice_path).expect("read voice wav");
    assert_eq!(voice_wav.frames, voice_header.frames);
    assert_eq!(voice_wav.samples.len(), voice_wav.frames);
    assert!(
        assets
            .resolve_voice_file("english", "ah0001", 'a')
            .is_some()
    );
    assert!(
        assets
            .resolve_voice_file("english", "zz9999", 'a')
            .is_none()
    );

    for name in [
        "IG_220.wav",
        "hex-stone-activation.wav",
        "ig_77.wav",
        "ig_253.wav",
        "Kraken.wav",
        "village.wav",
        "IG_175.WAV",
        "vampires1.wav",
    ] {
        assert!(
            assets.resolve_sfx_file(name).is_some(),
            "expected script SFX {name} to resolve"
        );
    }
    let sfx_path = assets
        .resolve_sfx_file("IG_220.wav")
        .expect("resolve IG_220.wav");
    let sfx_header = read_wav_header(&sfx_path).expect("probe SFX wav");
    assert_eq!(sfx_header.format_tag, 1);
    assert!((1..=2).contains(&sfx_header.channels));
    assert!(sfx_header.sample_rate > 0);
    assert_eq!(sfx_header.bits_per_sample, 16);
    assert!(sfx_header.frames > 0);
    assert!(sfx_header.duration_ms > 0);
    let sfx_wav = read_wav(&sfx_path).expect("read SFX wav");
    assert_eq!(sfx_wav.frames, sfx_header.frames);
    assert_eq!(sfx_wav.duration_ms, sfx_header.duration_ms);
    assert!(!sfx_wav.raw_samples().is_empty());

    for name in ["rpg15.wav", "rpg23.wav", "music03.wav", "Rpg18.wav"] {
        assert!(
            assets.resolve_music_file(name).is_some(),
            "expected music {name} to resolve"
        );
    }
    for name in KNOWN_MISSING_MUSIC_FILES {
        assert!(
            assets.resolve_music_file(name).is_none(),
            "expected missing music {name} to stay absent"
        );
    }
    let music_path = assets
        .resolve_music_file("rpg15.wav")
        .expect("resolve rpg15.wav");
    let music_header = read_wav_header(&music_path).expect("probe music wav");
    assert_eq!(music_header.format_tag, 1);
    assert_eq!(music_header.channels, 2);
    assert_eq!(music_header.sample_rate, 22_050);
    assert_eq!(music_header.bits_per_sample, 16);
    assert!(music_header.frames > 0);
    assert!(music_header.duration_ms > 10_000);
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn audio_real_intro_bik_metadata_and_cutscene_timing() {
    let Some(root) = game_root() else {
        return;
    };
    let assets = AudioAssets::new(&root);
    let flags = FlagsFile::parse(&fs::read(root.join("flags.dat")).expect("read flags.dat"))
        .expect("parse flags.dat");
    let intro_path = assets.intro_bik_path().expect("find intro.bik");
    assert!(
        intro_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("intro.bik"))
    );

    let metadata = read_metadata(&intro_path).expect("read intro.bik metadata");
    assert_eq!(metadata.revision, b'h');
    assert_eq!(metadata.file_size, 23_774_996);
    assert_eq!(metadata.frame_count, 2461);
    assert_eq!(metadata.width, 320);
    assert_eq!(metadata.height, 240);
    assert_eq!((metadata.fps_num, metadata.fps_den), (25, 1));
    assert_eq!(metadata.duration_millis, 98_440);
    assert_eq!(metadata.video_flags, 0);
    assert_eq!(metadata.audio_tracks.len(), 1);
    let track = &metadata.audio_tracks[0];
    assert_eq!(track.sample_rate, 44_100);
    assert_eq!(track.flags, 0xe000);
    assert_eq!(track.track_id, 0);
    assert_eq!(track.max_decoded_size, 138_240);
    assert!(track.is_stereo());
    assert_eq!(track.channels(), 2);
    assert!(track.prefer_16_bit());
    assert_eq!(track.codec(), BinkAudioCodec::Rdft);
    assert_eq!(track.codec_name(), "binkaudio_rdft");
    assert_eq!(metadata.keyframe_count, 1);
    assert_eq!(metadata.index_entry_count, 2462);
    assert_eq!(metadata.first_frame_offset, 9904);

    let player = CutscenePlayer::open_intro(&intro_path).expect("open intro metadata");
    let snapshot = player.snapshot();
    assert_eq!(snapshot.frame_count, 2461);
    assert_eq!((snapshot.width, snapshot.height), (320, 240));
    assert_eq!((snapshot.fps_num, snapshot.fps_den), (25, 1));
    assert_eq!(snapshot.duration_ms, 98_440);
    assert_eq!(snapshot.audio_track_count, 1);
    assert_eq!(snapshot.audio_sample_rate, Some(44_100));
    assert_eq!(snapshot.audio_channels, Some(2));
    assert!(!snapshot.started);
    assert!(!snapshot.done);
    assert!((player.frame_duration_ms() - 40.0).abs() < 1.0e-9);
    assert_eq!(player.timestamp_ms(0), 0);
    assert_eq!(player.timestamp_ms(1), 40);
    assert_eq!(player.timestamp_ms(2460), 98_400);
    assert_eq!(player.timestamp_ms(2461), 98_440);

    let from_root = CutscenePlayer::open_intro_from_root(&root).expect("open intro from root");
    assert_eq!(from_root.metadata().frame_count, 2461);

    assert!(should_play_intro(&flags, false));
    assert!(!should_play_intro(&flags, true));
    let disabled = FlagsFile::parse_str("FRONTEND=0\n");
    assert!(!should_play_intro(&disabled, false));
}

fn save_rgba_png(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create PNG capture directory");
    }
    let file = fs::File::create(path).expect("create PNG file");
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().expect("write PNG header");
    writer.write_image_data(rgba).expect("write PNG pixels");
}

fn verify_rgba_png(path: &std::path::Path, width: u32, height: u32, expected: &[u8]) {
    let bytes = fs::read(path).expect("read PNG");
    assert_eq!(
        &bytes[..8],
        &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A],
        "PNG signature"
    );
    let decoder = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(path).expect("open PNG"),
    ));
    let mut reader = decoder.read_info().expect("PNG header");
    let mut decoded = vec![0u8; reader.output_buffer_size().expect("PNG output size")];
    let info = reader.next_frame(&mut decoded).expect("decode PNG");
    assert_eq!((info.width, info.height), (width, height));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(&decoded[..info.buffer_size()], expected);
}

fn assert_frame_varied(rgba: &[u8], width: usize, height: usize, label: &str) {
    assert_eq!(rgba.len(), width * height * 4, "{label}: RGBA byte count");
    let mut colors = BTreeSet::new();
    let mut non_black = 0usize;
    let mut opaque = 0usize;
    for pixel in rgba.as_chunks::<4>().0 {
        colors.insert((pixel[0], pixel[1], pixel[2]));
        if pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0 {
            non_black += 1;
        }
        if pixel[3] == 255 {
            opaque += 1;
        }
    }
    assert!(
        colors.len() > 64,
        "{label}: expected varied colors, got {}",
        colors.len()
    );
    assert!(
        non_black > (width * height) / 10,
        "{label}: expected non-empty image, got {non_black} non-black pixels"
    );
    assert_eq!(
        opaque,
        width * height,
        "{label}: expected opaque RGBA output"
    );
}

#[test]
#[ignore = "requires original game data and ffmpeg; set SOULBRINGER_GAME_DIR to run"]
fn audio_real_intro_bik_ffmpeg_decodes_frames_png_and_audio() {
    let Some(root) = game_root() else {
        return;
    };
    let assets = AudioAssets::new(&root);
    let intro_path = assets.intro_bik_path().expect("find intro.bik");
    let metadata = read_metadata(&intro_path).expect("read intro.bik metadata");
    assert_eq!((metadata.width, metadata.height), (320, 240));
    assert_eq!(metadata.frame_count, 2461);

    // Sequential presentation through CutscenePlayer: frame 0, frame 1, skip.
    let mut player = CutscenePlayer::open_intro(&intro_path).expect("open intro player");
    let events = player.tick(0);
    assert!(matches!(events[0], CutsceneEvent::Started { .. }));
    assert_eq!(
        events[1],
        CutsceneEvent::FramePresented {
            index: 0,
            timestamp_ms: 0
        }
    );
    let frame0 = player.current_frame_rgba().expect("frame 0 RGBA").to_vec();
    assert_frame_varied(&frame0, 320, 240, "frame 0");
    assert_eq!(
        player.current_frame_rgba_indexed().map(|(index, _)| index),
        Some(0)
    );
    let captures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("captures/audio");
    let png0 = captures.join("intro_frame_0000.png");
    save_rgba_png(&png0, 320, 240, &frame0);
    verify_rgba_png(&png0, 320, 240, &frame0);

    let events = player.tick(40);
    assert_eq!(
        events,
        vec![CutsceneEvent::FramePresented {
            index: 1,
            timestamp_ms: 40
        }]
    );
    let frame1 = player.current_frame_rgba().expect("frame 1 RGBA").to_vec();
    assert_frame_varied(&frame1, 320, 240, "frame 1");
    assert_ne!(frame0, frame1, "frame 1 must differ from frame 0");
    let skipped = player.skip();
    assert!(skipped.contains(&CutsceneEvent::Skipped));
    assert!(player.is_done());
    assert!(player.current_frame_rgba().is_none());
    drop(player);

    // Later frame by seek/skip on a fresh FFmpeg pipe.
    let mut source = FfmpegVideoSource::open(&intro_path).expect("open FFmpeg video source");
    assert_eq!(source.frame_count(), 2461);
    let frame600 = source.frame_at(600).expect("decode frame 600");
    assert_eq!(frame600.index, 600);
    assert_eq!(frame600.timestamp_ms, 24_000);
    assert_frame_varied(&frame600.rgba8, 320, 240, "frame 600");
    let diff_count = frame600
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(frame0.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        diff_count > 1000,
        "frame 600 should differ from frame 0, differing pixels: {diff_count}"
    );
    let png600 = captures.join("intro_frame_0600.png");
    save_rgba_png(&png600, 320, 240, &frame600.rgba8);
    verify_rgba_png(&png600, 320, 240, &frame600.rgba8);

    let frame601 = source
        .next_frame()
        .expect("decode frame 601 after seek")
        .expect("frame 601 present");
    assert_eq!(frame601.index, 601);
    assert_eq!(frame601.timestamp_ms, 24_040);
    assert_frame_varied(&frame601.rgba8, 320, 240, "frame 601");
    drop(source);

    // Cutscene audio track decodes as 44.1 kHz stereo PCM16.
    let mut audio = FfmpegAudioSource::open(&intro_path).expect("open FFmpeg audio source");
    assert_eq!(audio.sample_rate(), 44_100);
    assert_eq!(audio.channels(), 2);
    let first_chunk = audio.read_samples(4410).expect("decode first audio chunk");
    assert_eq!(first_chunk.len(), 4410 * 2);
    assert!(
        first_chunk.iter().any(|&sample| sample.abs() > 200),
        "audio should not be silent"
    );
    let mut total_frames = first_chunk.len() / 2;
    loop {
        let chunk = audio.read_samples(8192).expect("decode audio chunk");
        if chunk.is_empty() {
            break;
        }
        assert_eq!(chunk.len() % 2, 0);
        total_frames += chunk.len() / 2;
    }
    // 98.44 s at 44.1 kHz = 4,341,204 frames.
    assert!(
        (4_300_000..=4_400_000).contains(&total_frames),
        "unexpected decoded audio frame count {total_frames}"
    );

    // Null-backend engine lifecycle matches the real intro timeline without
    // opening a device or spawning an audio decoder.
    let mut engine = AudioEngine::new(AudioEngineConfig::default());
    engine
        .open_cutscene(&intro_path)
        .expect("open intro via engine");
    assert!(engine.cutscene_audio_active());
    engine.advance(0);
    engine.skip_cutscene();
    assert!(!engine.cutscene_audio_active());
    let events = engine.backend().events();
    assert!(matches!(
        events.first(),
        Some(BackendEvent::CutsceneAudioStart(request))
            if request.sample_rate == 44_100 && request.channels == 2
    ));
    assert!(matches!(
        events.last(),
        Some(BackendEvent::CutsceneAudioStop {
            reason: CutsceneAudioStopReason::Skipped
        })
    ));

    eprintln!(
        "saved {} and {}; decoded intro audio frames: {total_frames}",
        png0.display(),
        png600.display()
    );
}
