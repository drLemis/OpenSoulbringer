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
