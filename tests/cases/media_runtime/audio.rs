use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use opensoulbringer::audio::*;

fn assert_close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() < 1.0e-4,
        "{what}: expected {expected}, got {actual}"
    );
}

fn put_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn build_wav_chunks(
    sample_rate: u32,
    channels: u16,
    samples: &[i16],
    extra_chunks: &[(&[u8; 4], Vec<u8>)],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"fmt ");
    put_u32(&mut body, 16);
    put_u16(&mut body, 1);
    put_u16(&mut body, channels);
    put_u32(&mut body, sample_rate);
    put_u32(&mut body, sample_rate * u32::from(channels) * 2);
    put_u16(&mut body, channels * 2);
    put_u16(&mut body, 16);

    for (id, data) in extra_chunks {
        body.extend_from_slice(*id);
        put_u32(&mut body, data.len() as u32);
        body.extend_from_slice(data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }

    let mut data_bytes = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        data_bytes.extend_from_slice(&sample.to_le_bytes());
    }
    body.extend_from_slice(b"data");
    put_u32(&mut body, data_bytes.len() as u32);
    body.extend_from_slice(&data_bytes);

    let mut out = Vec::with_capacity(12 + body.len());
    out.extend_from_slice(b"RIFF");
    put_u32(&mut out, (4 + body.len()) as u32);
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&body);
    out
}

fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
    build_wav_chunks(sample_rate, channels, samples, &[])
}

fn build_custom_wav(
    format_tag: u16,
    channels: u16,
    sample_rate: u32,
    byte_rate: u32,
    block_align: u16,
    bits: u16,
    data: &[u8],
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(b"fmt ");
    put_u32(&mut body, 16);
    put_u16(&mut body, format_tag);
    put_u16(&mut body, channels);
    put_u32(&mut body, sample_rate);
    put_u32(&mut body, byte_rate);
    put_u16(&mut body, block_align);
    put_u16(&mut body, bits);
    body.extend_from_slice(b"data");
    put_u32(&mut body, data.len() as u32);
    body.extend_from_slice(data);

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
            "opensoulbringer-audio-{tag}-{}-{nanos}",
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

fn test_engine() -> AudioEngine {
    AudioEngine::new(AudioEngineConfig::default())
}

// --- flags.dat -------------------------------------------------------------

#[test]
fn audio_flags_parser_preserves_unknown_lines_and_round_trips() {
    let text = "\u{feff}TOMS_LOCK=0\r\nFRONTEND=1\r\n// comment\r\nSFX=1\nMUSIC=0\r\nUNKNOWN=abc\r\nNO_EQUALS\r\n\x1a";
    let flags = FlagsFile::parse(text.as_bytes()).expect("valid flags");
    assert_eq!(flags.sfx, 1);
    assert_eq!(flags.music, 0);
    assert_eq!(flags.frontend, 1);
    assert!(flags.sfx_enabled());
    assert!(!flags.music_enabled());
    assert!(flags.frontend_enabled());
    assert!(flags.audio_initialized());
    assert!(flags.voice_enabled());
    assert_eq!(flags.get("UNKNOWN"), Some("abc"));
    assert_eq!(flags.get("unknown"), Some("abc"));
    assert_eq!(flags.get("TOMS_LOCK"), Some("0"));
    assert_eq!(flags.get_i32("sfx"), Some(1));
    assert_eq!(flags.get("NO_EQUALS"), None);
    assert_eq!(flags.to_text(), text);

    // Changing nothing must reproduce the exact source bytes, including BOM,
    // CRLF/LF mix, comments, unknown keys, and the trailing control byte.
    let bytes = text.as_bytes();
    let reparsed = FlagsFile::parse(&flags.to_text().into_bytes()).expect("reparse");
    assert_eq!(reparsed.to_text().into_bytes(), bytes);
}

#[test]
fn audio_flags_parser_defaults_missing_and_malformed_audio_gates_to_zero() {
    let flags = FlagsFile::parse(b"FULL=1\nsfx=bad\n").expect("flags parse");
    assert_eq!(flags.sfx, 0);
    assert_eq!(flags.music, 0);
    assert_eq!(flags.frontend, 0);
    assert!(!flags.audio_initialized());
    assert!(!flags.voice_enabled());
    assert_eq!(flags.get("FULL"), Some("1"));

    let flags = FlagsFile::parse_str("music=1\nSFX=0\n");
    assert!(!flags.sfx_enabled());
    assert!(flags.music_enabled());
    assert!(flags.audio_initialized());
    assert!(!should_play_intro(&flags, false));

    let frontend = FlagsFile::parse_str("FRONTEND=1\n");
    assert!(should_play_intro(&frontend, false));
    assert!(!should_play_intro(&frontend, true));
    let no_frontend = FlagsFile::parse_str("FRONTEND=0\n");
    assert!(!should_play_intro(&no_frontend, false));

    let err = FlagsFile::parse(&[0xFF, 0xFE, 0x00]).expect_err("invalid utf8");
    assert!(err.message.contains("not valid UTF-8"));

    let dir = TempDir::new("flags");
    let path = dir.path().join("flags.dat");
    fs::write(&path, b"SFX=1\nMUSIC=1\nFRONTEND=1\n").expect("write flags");
    let loaded = load_flags(&path).expect("load flags");
    assert!(loaded.sfx_enabled() && loaded.music_enabled() && loaded.frontend_enabled());
    let missing_err = load_flags(&dir.path().join("missing.dat")).expect_err("missing flags");
    assert!(missing_err.message.contains("read failed"));
}

// --- wavs.dat --------------------------------------------------------------

#[test]
fn audio_wavs_dat_parses_rows_comments_and_case_insensitive_lookups() {
    let text = concat!(
        "\u{feff}0WAV_DOORLOCKED\tIG_220.wav\t1\t0\t// comment\r\n",
        "1WAV_FIREBALLEXPLOAD none 1 0 //\n",
        "2WAV_TEST OA_15.wav 0.5 700\n",
        "3UI_DROP dptow.wav 0.8 0 extra ignored\n",
        "4WAV_DUP IG_220.wav 0.25 50\n",
        "\n",
    );
    let table = WavTable::parse(text.as_bytes()).expect("wavs table");
    assert_eq!(table.len(), 5);
    assert_eq!(table.entries()[0].row, 0);
    assert_eq!(table.entries()[0].index, Some(0));
    assert_eq!(table.entries()[0].id, "WAV_DOORLOCKED");
    assert_eq!(table.entries()[0].wav_file.as_deref(), Some("IG_220.wav"));
    assert_eq!(table.entries()[0].volume, 1.0);
    assert_eq!(table.entries()[0].second, 0);
    assert!(table.entries()[1].is_silent());
    assert_eq!(table.entries()[3].id, "UI_DROP");
    assert_eq!(table.entries()[2].line, 3);

    let by_id = table
        .lookup_id("wav_doorlocked")
        .expect("case-insensitive id");
    assert_eq!(by_id.row, 0);
    assert!(table.lookup_id("missing").is_none());
    let by_file = table.lookup_file("ig_220.wav").expect("file lookup");
    assert_eq!(by_file.id, "WAV_DOORLOCKED");
    assert_eq!(table.entries_for_file("IG_220.WAV").len(), 2);
    assert_eq!(table.volume_for_file("oa_15.wav"), Some(0.5));
    assert_eq!(table.volume_for_file("missing.wav"), None);
    assert!(table.lookup_file("none").is_none());
}

#[test]
fn audio_wavs_dat_rejects_malformed_rows_with_line_numbers() {
    let cases: [(&str, &str); 6] = [
        ("0WAV_A a.wav 1\n", "line 1"),
        ("0WAV_A a.wav notnum 0\n", "invalid volume"),
        ("0WAV_A a.wav -1 0\n", "non-negative"),
        ("0WAV_A a.wav NaN 0\n", "finite non-negative"),
        ("0WAV_A a.wav 1 nope\n", "invalid second"),
        ("12345 a.wav 1 0\n", "missing symbolic sound ID"),
    ];
    for (text, expected) in cases {
        let err = WavTable::parse_str(text).expect_err("malformed wavs row");
        assert!(
            err.message.contains(expected),
            "error '{}' should contain '{}'",
            err.message,
            expected
        );
    }
    let err = WavTable::parse(&[0xFF, 0x00]).expect_err("invalid utf8");
    assert!(err.message.contains("not valid UTF-8"));
}

#[test]
fn audio_wavs_dat_missing_files_are_tracked_case_insensitively() {
    let dir = TempDir::new("wavs-missing");
    fs::write(dir.path().join("ig_220.wav"), b"x").expect("write");
    fs::write(dir.path().join("OA_15.WAV"), b"x").expect("write");
    let table = WavTable::parse_str(
        "0WAV_A IG_220.wav 1 0\n1WAV_B OA_15.wav 1 0\n2WAV_C none 1 0\n3WAV_D gone.wav 1 0\n",
    )
    .expect("table");
    let missing = table.missing_files_in_dir(dir.path()).expect("missing");
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].id, "WAV_D");
    assert_eq!(missing[0].wav_file.as_deref(), Some("gone.wav"));
}

// --- wsfx.dat --------------------------------------------------------------

#[test]
fn audio_wsfx_dat_parses_modes_and_lookups() {
    let text = concat!(
        "\u{feff}// header count\r\n",
        "3\r\n",
        "evilbell.wav bell hadesrim 10 1 90\r\n",
        "ig_190.wav tower blood 10 2 100\r\n",
        "ig_2.wav water emoors 10 0 30\r\n",
    );
    let table = WsfxTable::parse(text.as_bytes()).expect("wsfx table");
    assert_eq!(table.declared_count(), 3);
    assert_eq!(table.len(), 3);
    assert_eq!(table.records()[0].wav, "evilbell.wav");
    assert_eq!(table.records()[0].area, "bell");
    assert_eq!(table.records()[0].level, "hadesrim");
    assert_eq!(table.records()[0].freq, 10);
    assert_eq!(table.records()[0].mode, WsfxMode::Random);
    assert_eq!(table.records()[0].volume, 90);
    assert_close(table.records()[0].volume_scale(), 0.9, "volume scale");
    assert_eq!(table.records()[1].mode, WsfxMode::Ambient);
    assert_eq!(table.records()[2].mode, WsfxMode::Emitter);

    let counts = table.mode_counts();
    assert_eq!(counts.emitter, 1);
    assert_eq!(counts.random, 1);
    assert_eq!(counts.ambient, 1);

    assert_eq!(table.lookup_by_level("HADESRIM").len(), 1);
    assert_eq!(table.lookup_by_area("water").len(), 1);
    assert_eq!(table.lookup("blood", "TOWER").len(), 1);
    assert_eq!(table.lookup("blood", "tower")[0].wav, "ig_190.wav");
    assert_eq!(table.lookup_by_wav("IG_2.WAV").len(), 1);
    assert!(table.lookup("eriv", "fire").is_empty());
    assert_eq!(WsfxMode::from_code(0), Some(WsfxMode::Emitter));
    assert_eq!(WsfxMode::from_code(3), None);
    assert_eq!(WsfxMode::Ambient.code(), 2);
    assert_eq!(WsfxMode::Random.name(), "random");
}

#[test]
fn audio_wsfx_dat_rejects_malformed_input() {
    let cases: [(&str, &str); 10] = [
        ("", "empty"),
        ("x\n", "invalid header count"),
        ("2\na.wav b c 10 0 50\n", "does not match"),
        (
            "1\na.wav b c 10 0 50\nb.wav d e 10 1 60\n",
            "does not match",
        ),
        ("1\na.wav b c 10 0\n", "expected 6 fields"),
        ("1\na.wav b c 10 0 50 extra\n", "expected 6 fields"),
        ("1\na.wav b c -1 0 50\n", "freq -1"),
        ("1\na.wav b c 10 7 50\n", "invalid mode 7"),
        ("1\na.wav b c 10 0 101\n", "outside 0..=100"),
        ("1\na.wav b c ten 0 50\n", "invalid freq"),
    ];
    for (text, expected) in cases {
        let err = WsfxTable::parse_str(text).expect_err("malformed wsfx");
        assert!(
            err.message.contains(expected),
            "error '{}' should contain '{}'",
            err.message,
            expected
        );
    }
}

// --- WAV parsing -----------------------------------------------------------

#[test]
fn audio_wav_parser_reads_mono_stereo_and_multiple_rates() {
    let mono_samples: Vec<i16> = (0..2205).map(|i| (i % 1000) as i16 - 500).collect();
    let mono_bytes = build_wav(22050, 1, &mono_samples);
    let mono = WavFile::parse(&mono_bytes).expect("parse mono");
    assert_eq!(mono.format_tag, 1);
    assert_eq!(mono.channels, 1);
    assert_eq!(mono.sample_rate, 22_050);
    assert_eq!(mono.bits_per_sample, 16);
    assert_eq!(mono.block_align, 2);
    assert_eq!(mono.frames, 2205);
    assert_eq!(mono.duration_ms, 100);
    assert_eq!(mono.raw_samples(), mono_samples.as_slice());
    assert_eq!(mono.sample(0, 0), Some(mono_samples[0]));
    assert_eq!(mono.sample(2205, 0), None);
    assert_eq!(mono.data_size, 4410);

    let stereo_samples: Vec<i16> = (0..8820).map(|i| (i % 300) as i16 - 150).collect();
    let stereo_bytes = build_wav(44_100, 2, &stereo_samples);
    let stereo = WavFile::parse(&stereo_bytes).expect("parse stereo");
    assert_eq!(stereo.channels, 2);
    assert_eq!(stereo.sample_rate, 44_100);
    assert_eq!(stereo.frames, 4410);
    assert_eq!(stereo.duration_ms, 100);
    assert_eq!(stereo.sample(1, 0), Some(stereo_samples[2]));
    assert_eq!(stereo.sample(1, 1), Some(stereo_samples[3]));
    assert_eq!(stereo.sample(0, 2), None);

    let rate32k = build_wav(32_000, 1, &vec![0i16; 1600]);
    let parsed = WavFile::parse(&rate32k).expect("parse 32000");
    assert_eq!(parsed.sample_rate, 32_000);
    assert_eq!(parsed.frames, 1600);
    assert_eq!(parsed.duration_ms, 50);

    let header = parse_wav_header(&stereo_bytes).expect("header");
    assert_eq!(header.frames, 4410);
    assert_eq!(header.duration_ms, 100);
    assert_eq!(header.data_offset, (stereo.data_offset) as u64);
    assert_eq!(mono.header().sample_rate, 22_050);
}

#[test]
fn audio_wav_parser_skips_unknown_chunks_and_pads_odd_chunks() {
    let samples = vec![1i16, -1, 2, -2];
    let bytes = build_wav_chunks(
        22_050,
        1,
        &samples,
        &[(b"LIST", vec![b'a', b'b', b'c']), (b"JUNK", vec![0u8; 4])],
    );
    let wav = WavFile::parse(&bytes).expect("parse with extra chunks");
    assert_eq!(wav.samples, samples);
    assert_eq!(wav.frames, 4);
    assert_eq!(wav.duration_ms, 0);
    let header = parse_wav_header(&bytes).expect("header with extra chunks");
    assert_eq!(header.frames, 4);
    assert!(header.data_offset > 44);
}

#[test]
fn audio_wav_parser_and_header_probe_work_on_files() {
    let dir = TempDir::new("wav");
    let path = dir.path().join("tone.wav");
    let samples: Vec<i16> = (0..4410).map(|i| (i as i16) % 1000).collect();
    fs::write(&path, build_wav(44_100, 1, &samples)).expect("write wav");
    let wav = read_wav(&path).expect("read wav");
    assert_eq!(wav.frames, 4410);
    assert_eq!(wav.duration_ms, 100);
    let header = read_wav_header(&path).expect("probe wav");
    assert_eq!(header.frames, 4410);
    assert_eq!(header.duration_ms, 100);
    assert_eq!(header.channels, 1);
    assert_eq!(header.sample_rate, 44_100);

    let missing = read_wav_header(&dir.path().join("missing.wav")).expect_err("missing");
    assert!(missing.message.contains("open failed"));
    assert!(missing.path.is_some());
}

#[test]
fn audio_wav_parser_rejects_malformed_headers_and_data() {
    assert!(
        WavFile::parse(&[])
            .expect_err("empty")
            .message
            .contains("truncated WAV")
    );
    assert!(
        WavFile::parse(b"RIFX1234WAVE")
            .expect_err("magic")
            .message
            .contains("invalid RIFF signature")
    );
    let mut wrong_wave = build_wav(22_050, 1, &[0i16; 4]);
    wrong_wave[8..12].copy_from_slice(b"FORM");
    assert!(
        WavFile::parse(&wrong_wave)
            .expect_err("wave")
            .message
            .contains("invalid WAVE form type")
    );

    let mut truncated = build_wav(22_050, 1, &[0i16; 4]);
    truncated.truncate(truncated.len() - 3);
    assert!(
        WavFile::parse(&truncated)
            .expect_err("truncated")
            .message
            .contains("truncated WAV file")
    );
    assert!(
        parse_wav_header(&truncated)
            .expect_err("truncated probe")
            .message
            .contains("truncated WAV file")
    );

    let mut missing_fmt = Vec::new();
    missing_fmt.extend_from_slice(b"RIFF");
    put_u32(&mut missing_fmt, 4 + 8);
    missing_fmt.extend_from_slice(b"WAVE");
    missing_fmt.extend_from_slice(b"data");
    put_u32(&mut missing_fmt, 0);
    assert!(
        WavFile::parse(&missing_fmt)
            .expect_err("missing fmt")
            .message
            .contains("missing fmt chunk")
    );

    let mut missing_data = Vec::new();
    missing_data.extend_from_slice(b"RIFF");
    put_u32(&mut missing_data, 4 + 24);
    missing_data.extend_from_slice(b"WAVE");
    missing_data.extend_from_slice(b"fmt ");
    put_u32(&mut missing_data, 16);
    put_u16(&mut missing_data, 1);
    put_u16(&mut missing_data, 1);
    put_u32(&mut missing_data, 22_050);
    put_u32(&mut missing_data, 44_100);
    put_u16(&mut missing_data, 2);
    put_u16(&mut missing_data, 16);
    assert!(
        WavFile::parse(&missing_data)
            .expect_err("missing data")
            .message
            .contains("missing data chunk")
    );

    let cases: [(Vec<u8>, &str); 8] = [
        (
            build_custom_wav(3, 1, 22_050, 44_100, 2, 16, &[0; 4]),
            "format tag 3",
        ),
        (
            build_custom_wav(1, 1, 22_050, 44_100, 2, 8, &[0; 4]),
            "bits per sample 8",
        ),
        (
            build_custom_wav(1, 0, 22_050, 44_100, 2, 16, &[0; 4]),
            "channel count is zero",
        ),
        (
            build_custom_wav(1, 3, 22_050, 66_150, 6, 16, &[0; 6]),
            "channel count 3",
        ),
        (
            build_custom_wav(1, 1, 0, 0, 2, 16, &[0; 4]),
            "sample rate is zero",
        ),
        (
            build_custom_wav(1, 2, 22_050, 44_100, 4, 16, &[0; 4]),
            "block align 4",
        ),
        (
            build_custom_wav(1, 1, 22_050, 44_100, 2, 16, &[0; 3]),
            "not a multiple of block align",
        ),
        (
            build_custom_wav(1, 1, 22_050, 40_000, 2, 16, &[0; 4]),
            "byte rate 40000",
        ),
    ];
    for (bytes, expected) in cases {
        let err = WavFile::parse(&bytes).expect_err("malformed wav");
        assert!(
            err.message.contains(expected),
            "error '{}' should contain '{}'",
            err.message,
            expected
        );
    }

    // Chunk size that extends past RIFF end.
    let mut chunk_overflow = build_wav(22_050, 1, &[0i16; 4]);
    let data_tag_offset = chunk_overflow
        .windows(4)
        .rposition(|window| window == b"data")
        .expect("data tag");
    chunk_overflow[data_tag_offset + 4..data_tag_offset + 8].copy_from_slice(&100u32.to_le_bytes());
    assert!(
        WavFile::parse(&chunk_overflow)
            .expect_err("chunk overflow")
            .message
            .contains("extends past RIFF end")
    );

    // fmt chunk declared shorter than 16 bytes.
    let mut short_fmt = build_wav(22_050, 1, &[0i16; 4]);
    short_fmt[16..20].copy_from_slice(&8u32.to_le_bytes());
    assert!(
        WavFile::parse(&short_fmt)
            .expect_err("short fmt")
            .message
            .contains("fmt chunk is too short")
    );
}

// --- assets and voice paths ------------------------------------------------

#[test]
fn audio_voice_naming_and_paths_follow_line_id_part_letter() {
    assert_eq!(voice_part_letter(0), Some('a'));
    assert_eq!(voice_part_letter(1), Some('b'));
    assert_eq!(voice_part_letter(25), Some('z'));
    assert_eq!(voice_part_letter(26), None);
    assert_eq!(voice_file_name("as0001", 'a'), "as0001a.wav");
    assert_eq!(voice_file_name("as0006", 'c'), "as0006c.wav");
    assert_eq!(
        voice_relative_path("english", "as0001", 'a'),
        PathBuf::from("data/wavs/vo/english/as0001a.wav")
    );
    assert_eq!(
        voice_file_path(Path::new("GAME"), "english", "as0001", 'b'),
        PathBuf::from("GAME/data/wavs/vo/english/as0001b.wav")
    );
    assert_eq!(
        music_relative_path("rpg15.wav"),
        PathBuf::from("data/wavs/music/rpg15.wav")
    );
    assert_eq!(
        sfx_relative_path("IG_220.wav"),
        PathBuf::from("data/wavs/IG_220.wav")
    );
}

#[test]
fn audio_assets_resolve_case_insensitively_and_load_lang_dat() {
    let dir = TempDir::new("assets");
    let root = dir.path();
    fs::create_dir_all(root.join("data/wavs/vo/english")).expect("dirs");
    fs::create_dir_all(root.join("data/wavs/music")).expect("dirs");
    fs::write(root.join("data/lang.dat"), b"english e\r\n").expect("lang");
    fs::write(root.join("data/wavs/vo/english/as0001a.wav"), b"x").expect("voice");
    fs::write(root.join("data/wavs/IG_220.WAV"), b"x").expect("sfx");
    fs::write(root.join("data/wavs/music/Rpg15.WAV"), b"x").expect("music");
    fs::write(root.join("data/intro.bik"), b"x").expect("intro");

    let assets = AudioAssets::new(root);
    let selector = assets.load_language().expect("selector");
    assert_eq!(selector.language, "english");
    assert_eq!(selector.prefix, "e");
    assert_eq!(
        assets.resolve_voice_dir("english"),
        Some(root.join("data/wavs/vo/english"))
    );
    assert_eq!(
        assets.resolve_voice_dir("ENGLISH"),
        Some(root.join("data/wavs/vo/english"))
    );
    assert!(
        assets
            .resolve_voice_file("english", "as0001", 'a')
            .is_some()
    );
    assert!(
        assets
            .resolve_voice_file("english", "AS0001", 'A')
            .is_some()
    );
    assert!(
        assets
            .resolve_voice_file("english", "as0001", 'b')
            .is_none()
    );
    assert!(
        assets
            .resolve_voice_file("english", "../english", 'a')
            .is_none()
    );
    assert!(assets.resolve_sfx_file("ig_220.wav").is_some());
    assert!(assets.resolve_sfx_file("none").is_none());
    assert!(assets.resolve_sfx_file("../outside.wav").is_none());
    assert!(assets.resolve_music_file("rpg15.wav").is_some());
    assert!(assets.resolve_music_file("RPG15.WAV").is_some());
    assert!(assets.resolve_music_file("missing.wav").is_none());
    assert!(assets.intro_bik_path().is_some());
    assert!(is_safe_asset_name("foo bar #1.wav"));
    assert!(!is_safe_asset_name("../x.wav"));
    assert!(!is_safe_asset_name(""));

    // MUSIC fallback directory on a case-sensitive filesystem.
    let fallback_dir = TempDir::new("assets-music-fallback");
    let fallback_root = fallback_dir.path();
    fs::create_dir_all(fallback_root.join("data/wavs/MUSIC")).expect("dirs");
    fs::write(fallback_root.join("data/wavs/MUSIC/UpperOnly.wav"), b"x").expect("music");
    let fallback_assets = AudioAssets::new(fallback_root);
    assert!(
        fallback_assets
            .resolve_music_file("upperonly.wav")
            .is_some()
    );
    assert!(
        fallback_assets
            .resolve_music_file("UPPERONLY.WAV")
            .is_some()
    );
}

#[test]
fn audio_missing_report_lists_wav_and_wsfx_assets() {
    let dir = TempDir::new("report");
    fs::create_dir_all(dir.path().join("data/wavs")).expect("dirs");
    fs::write(dir.path().join("data/wavs/present.wav"), b"x").expect("write");
    let wavs =
        WavTable::parse_str("0WAV_A present.wav 1 0\n1WAV_B gone.wav 1 0\n2WAV_C none 1 0\n")
            .expect("wavs");
    let wsfx =
        WsfxTable::parse_str("2\npresent.wav a level 10 0 50\nalso_gone.wav a level 10 1 50\n")
            .expect("wsfx");
    let assets = AudioAssets::new(dir.path());
    let report = assets.missing_report(&wavs, &wsfx).expect("report");
    assert!(!report.is_empty());
    assert_eq!(report.wav_rows.len(), 1);
    assert_eq!(report.wav_rows[0].id, "WAV_B");
    assert_eq!(report.wav_rows[0].file, "gone.wav");
    assert_eq!(report.wsfx_records.len(), 1);
    assert_eq!(report.wsfx_records[0].wav, "also_gone.wav");
    assert!(
        wsfx.missing_files_in_dir(&dir.path().join("data/wavs"))
            .expect("missing")
            .len()
            == 1
    );
}

// --- SFX slots -------------------------------------------------------------

#[test]
fn audio_sfx_cache_reuses_active_name_and_caps_at_64_slots() {
    let mut engine = test_engine();
    assert_eq!(
        engine.play_sfx("Alpha.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Started { slot: 0 }
    );
    assert_eq!(
        engine.play_sfx("alpha.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Reused { slot: 0 }
    );
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.sfx_slots.len(), 1);
    assert_eq!(snapshot.sfx_slots[0].slot, 0);

    let started = engine
        .events()
        .iter()
        .filter(|event| {
            matches!(
                &event.kind,
                AudioEventKind::SfxStarted { reused: false, .. }
            )
        })
        .count();
    assert_eq!(started, 1);
    let reused = engine
        .events()
        .iter()
        .filter(|event| matches!(&event.kind, AudioEventKind::SfxStarted { reused: true, .. }))
        .count();
    assert_eq!(reused, 1);
    let backend_starts = engine
        .backend()
        .events()
        .iter()
        .filter(|event| matches!(event, BackendEvent::SfxStart(_)))
        .count();
    assert_eq!(backend_starts, 2);

    let mut engine = test_engine();
    for index in 0..SFX_SLOT_COUNT {
        let name = format!("s{index}.wav");
        assert_eq!(
            engine.play_sfx(&name, SfxPlayOptions::listener()),
            SfxStartOutcome::Started { slot: index }
        );
    }
    assert_eq!(engine.snapshot().sfx_slots.len(), SFX_SLOT_COUNT);
    let overflow = engine.play_sfx("overflow.wav", SfxPlayOptions::listener());
    let slot = overflow.slot().expect("started in replaced slot");
    assert!(slot < SFX_SLOT_COUNT);
    assert!(matches!(overflow, SfxStartOutcome::Started { .. }));
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.sfx_slots.len(), SFX_SLOT_COUNT);
    assert!(
        snapshot
            .sfx_slots
            .iter()
            .any(|slot| slot.name == "overflow.wav")
    );
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::SfxStopped {
            reason: SfxStopReason::SlotReplaced,
            ..
        }
    )));
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::SfxStop {
            reason: SfxStopReason::SlotReplaced,
            ..
        }
    )));
    assert!(!engine.is_sfx_playing("s0.wav") || engine.is_sfx_playing("overflow.wav"));
}

#[test]
fn audio_sfx_one_shot_expires_and_looping_sfx_persists() {
    let mut engine = test_engine();
    engine.set_sfx_duration("shot.wav", 100);
    assert_eq!(
        engine.play_sfx("shot.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Started { slot: 0 }
    );
    engine.advance(99);
    assert!(engine.is_sfx_playing("shot.wav"));
    engine.advance(1);
    assert!(!engine.is_sfx_playing("shot.wav"));
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::SfxStopped {
            reason: SfxStopReason::Finished,
            ..
        }
    )));
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::SfxStop {
            reason: SfxStopReason::Finished,
            ..
        }
    )));

    engine.set_sfx_duration("loop.wav", 100);
    let options = SfxPlayOptions::listener().with_looped(true);
    engine.play_sfx("loop.wav", options);
    engine.advance(1_000);
    assert!(engine.is_sfx_playing("loop.wav"));
    let start = engine
        .backend()
        .events()
        .iter()
        .rev()
        .find_map(|event| match event {
            BackendEvent::SfxStart(request) if request.name == "loop.wav" => Some(request.clone()),
            _ => None,
        })
        .expect("loop start");
    assert!(start.looped);
    assert_eq!(start.duration_ms, Some(100));
}

#[test]
fn audio_stop_and_fade_sfx_update_slots_attached_and_backend() {
    let mut config = AudioEngineConfig::default();
    config.sfx_fade_ms = 100;
    let mut engine = AudioEngine::new(config);
    engine.set_asset_volume("fade.wav", 0.8);
    engine.play_sfx("fade.wav", SfxPlayOptions::listener().with_percent(50));
    engine.attach_sfx("fade.wav", SfxTarget::Area("fire1".to_owned()), 100, false);
    assert_close(engine.snapshot().sfx_slots[0].volume, 0.4, "initial volume");

    engine.advance(10);
    assert_eq!(engine.fade_sfx("FADE.WAV"), 1);
    assert!(engine.snapshot().sfx_slots[0].fading);
    assert!(engine.snapshot().attached.is_empty());
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::AttachedRemoved { .. }))
    );
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::SfxFade {
            duration_ms: 100,
            ..
        }
    )));
    engine.advance(50);
    assert_close(engine.snapshot().sfx_slots[0].volume, 0.2, "half fade");
    assert_close(
        engine.snapshot().sfx_slots[0].fade_factor,
        0.5,
        "fade factor",
    );
    engine.advance(50);
    assert!(engine.snapshot().sfx_slots.is_empty());
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::SfxStopped {
            reason: SfxStopReason::FadeComplete,
            ..
        }
    )));

    engine.play_sfx("stop.wav", SfxPlayOptions::listener());
    engine.attach_sfx("stop.wav", SfxTarget::Person("Bane".to_owned()), 100, true);
    assert_eq!(engine.stop_sfx("STOP.WAV"), 1);
    assert!(!engine.is_sfx_playing("stop.wav"));
    assert!(engine.snapshot().attached.is_empty());

    // Zero-length fade completes immediately.
    let mut immediate = AudioEngine::new(AudioEngineConfig {
        sfx_fade_ms: 0,
        ..AudioEngineConfig::default()
    });
    immediate.play_sfx("quick.wav", SfxPlayOptions::listener());
    assert_eq!(immediate.fade_sfx("quick.wav"), 1);
    assert!(immediate.snapshot().sfx_slots.is_empty());
}

#[test]
fn audio_samples_off_blocks_new_game_sfx_but_not_music_or_voice() {
    let mut engine = test_engine();
    engine.play_sfx("already.wav", SfxPlayOptions::listener());
    assert_eq!(engine.set_samples_off(true), ActionOutcome::Done);
    assert!(engine.snapshot().samples_off);
    assert_eq!(
        engine.play_sfx("blocked.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Rejected(NoOpReason::SamplesOff)
    );
    assert!(!engine.is_sfx_playing("blocked.wav"));
    assert!(engine.is_sfx_playing("already.wav"));
    assert_eq!(engine.play_music("theme.wav"), ActionOutcome::Done);
    assert!(engine.snapshot().music.is_some());
    assert_eq!(
        engine.say("as0001", Some(100)),
        VoiceCommandOutcome::WaitForVoice
    );
    assert!(engine.is_speaking());
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::SamplesChanged { off: true }))
    );

    assert_eq!(engine.set_samples_off(false), ActionOutcome::Done);
    assert!(
        engine
            .play_sfx("allowed.wav", SfxPlayOptions::listener())
            .slot()
            .is_some()
    );
}

#[test]
fn audio_gates_disable_subsystems_as_in_flags_dat() {
    let mut sfx_only = AudioEngine::new(AudioEngineConfig {
        sfx_enabled: true,
        music_enabled: false,
        ..AudioEngineConfig::default()
    });
    assert!(sfx_only.audio_initialized());
    assert_eq!(
        sfx_only.play_music("theme.wav"),
        ActionOutcome::NoOp(NoOpReason::MusicDisabled)
    );
    assert!(
        sfx_only
            .play_sfx("hit.wav", SfxPlayOptions::listener())
            .slot()
            .is_some()
    );
    assert_eq!(
        sfx_only.say("as0001", Some(10)),
        VoiceCommandOutcome::WaitForVoice
    );

    let mut music_only = AudioEngine::new(AudioEngineConfig {
        sfx_enabled: false,
        music_enabled: true,
        ..AudioEngineConfig::default()
    });
    assert!(music_only.audio_initialized());
    assert_eq!(
        music_only.play_sfx("hit.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Rejected(NoOpReason::SfxDisabled)
    );
    assert_eq!(
        music_only.attach_sfx("hit.wav", SfxTarget::Listener, 100, false),
        AttachOutcome::Rejected(NoOpReason::SfxDisabled)
    );
    assert_eq!(music_only.play_music("theme.wav"), ActionOutcome::Done);
    assert_eq!(
        music_only.say("as0001", Some(10)),
        VoiceCommandOutcome::WaitForVoice
    );

    let mut off = AudioEngine::new(AudioEngineConfig {
        sfx_enabled: false,
        music_enabled: false,
        ..AudioEngineConfig::default()
    });
    assert!(!off.audio_initialized());
    assert!(!off.snapshot().audio_initialized);
    assert_eq!(
        off.play_sfx("hit.wav", SfxPlayOptions::listener()),
        SfxStartOutcome::Rejected(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.play_music("theme.wav"),
        ActionOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.play_looped_music("theme.wav"),
        ActionOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.say("as0001", None),
        VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.quick_say("as0001", None),
        VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.uu_say(),
        VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.unimportant_say("as0001", None),
        VoiceCommandOutcome::NoOp(NoOpReason::AudioDisabled)
    );
    assert_eq!(
        off.attach_sfx("hit.wav", SfxTarget::Listener, 100, false),
        AttachOutcome::Rejected(NoOpReason::AudioDisabled)
    );
    assert!(!off.is_speaking());
    assert_eq!(off.set_samples_off(true), ActionOutcome::Done);
    assert_eq!(off.arm_next_area_sfx_random(), ActionOutcome::Done);
}

#[test]
fn audio_missing_assets_are_silent_no_ops_and_tracked() {
    let mut engine = test_engine();
    engine.add_missing_sfx("gone.wav");
    assert_eq!(
        engine.play_sfx("GONE.WAV", SfxPlayOptions::listener()),
        SfxStartOutcome::Rejected(NoOpReason::MissingAsset)
    );
    assert_eq!(engine.missing_tracker().missing_sfx().len(), 1);
    assert!(engine.missing_tracker().missing_sfx()[0].eq_ignore_ascii_case("gone.wav"));
    assert_eq!(
        engine.attach_sfx("gone.wav", SfxTarget::Listener, 100, false),
        AttachOutcome::Rejected(NoOpReason::MissingAsset)
    );
    assert_eq!(
        engine.play_sfx("none", SfxPlayOptions::listener()),
        SfxStartOutcome::Rejected(NoOpReason::SilentName)
    );

    engine.add_missing_music("rpg13.wav");
    assert_eq!(engine.play_music("theme.wav"), ActionOutcome::Done);
    assert_eq!(
        engine.play_music("RPG13.WAV"),
        ActionOutcome::NoOp(NoOpReason::MissingAsset)
    );
    assert!(engine.snapshot().music.is_none());
    assert_eq!(engine.missing_tracker().missing_music().len(), 1);
    assert!(engine.missing_tracker().missing_music()[0].eq_ignore_ascii_case("rpg13.wav"));
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStopped {
            reason: MusicStopReason::MissingAsset,
            ..
        }
    )));
}

#[test]
fn audio_strict_targets_reject_unknown_named_targets() {
    let mut config = AudioEngineConfig::default();
    config.strict_targets = true;
    let mut engine = AudioEngine::new(config);
    let options = SfxPlayOptions::listener().with_target(SfxTarget::Person("Bane".to_owned()));
    assert_eq!(
        engine.play_sfx("a.wav", options.clone()),
        SfxStartOutcome::Rejected(NoOpReason::UnknownTarget)
    );
    engine.mark_target_known(&SfxTarget::Person("bane".to_owned()));
    assert!(engine.play_sfx("a.wav", options).slot().is_some());
    assert_eq!(
        engine.attach_sfx("a.wav", SfxTarget::Area("missing".to_owned()), 100, false),
        AttachOutcome::Rejected(NoOpReason::UnknownTarget)
    );
    assert!(!engine.is_sfx_playing("b.wav"));
}

#[test]
fn audio_volume_controls_scale_sfx_music_and_voice() {
    let mut engine = test_engine();
    engine.set_asset_volume("loud.wav", 0.8);
    engine.play_sfx("loud.wav", SfxPlayOptions::listener().with_percent(50));
    assert_close(
        engine.snapshot().sfx_slots[0].volume,
        0.4,
        "percent * asset volume",
    );
    let start_volume = match &engine.backend().events()[0] {
        BackendEvent::SfxStart(request) => request.volume,
        other => panic!("expected sfx start, got {other:?}"),
    };
    assert_close(start_volume, 0.4, "backend start volume");

    assert_close(engine.set_sfx_volume(0.5), 0.5, "set sfx volume");
    assert_close(
        engine.snapshot().sfx_slots[0].volume,
        0.2,
        "sfx global volume",
    );
    assert_close(engine.set_master_volume(0.5), 0.5, "set master volume");
    assert_close(engine.snapshot().sfx_slots[0].volume, 0.1, "master volume");

    assert_close(engine.set_music_volume(0.5), 0.5, "set music volume");
    engine.play_music("theme.wav");
    assert_close(
        engine.snapshot().music.as_ref().expect("music").volume,
        0.25,
        "music volume",
    );
    assert_close(engine.set_voice_volume(0.5), 0.5, "set voice volume");
    engine.say("as0001", Some(10));
    assert_close(
        engine.snapshot().voice.as_ref().expect("voice").volume,
        0.25,
        "voice volume",
    );

    assert_close(engine.set_master_volume(2.0), 1.0, "clamp high");
    assert_close(engine.set_master_volume(-1.0), 0.0, "clamp low");
    assert_close(engine.set_sfx_volume(f32::NAN), 0.0, "clamp nan");
    assert!(
        engine
            .backend()
            .events()
            .iter()
            .any(|event| matches!(event, BackendEvent::VolumesSet(_)))
    );
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::VolumesChanged(_)))
    );

    engine.set_volumes(AudioVolumes {
        master: 0.5,
        music: 0.5,
        sfx: 0.5,
        voice: 0.5,
    });
    assert_close(engine.snapshot().volumes.master, 0.5, "set_volumes master");
}

#[test]
fn audio_attach_entries_trigger_by_target_and_respect_capacity() {
    let mut engine = test_engine();
    assert_eq!(
        engine.attach_sfx("a.wav", SfxTarget::Person("Bane".to_owned()), 50, true),
        AttachOutcome::Added { index: 0 }
    );
    assert_eq!(
        engine.attach_sfx("b.wav", SfxTarget::Area("fire1".to_owned()), 25, false),
        AttachOutcome::Added { index: 1 }
    );
    assert_eq!(
        engine.attach_sfx("c.wav", SfxTarget::CurrentCell, 100, false),
        AttachOutcome::Added { index: 2 }
    );
    assert_eq!(engine.attached_len(), 3);
    let snapshot = engine.snapshot();
    assert!(snapshot.attached[0].looped);
    assert_eq!(snapshot.attached[1].percent, 25);
    assert_eq!(snapshot.attached[2].target, SfxTarget::CurrentCell);

    let person_outcomes = engine.trigger_attached(&SfxTarget::Person("bane".to_owned()));
    assert_eq!(person_outcomes.len(), 1);
    let a = engine
        .snapshot()
        .sfx_slots
        .iter()
        .find(|slot| slot.name == "a.wav")
        .cloned()
        .expect("a triggered");
    assert!(a.looped);
    assert_eq!(a.percent, 50);
    assert_close(a.volume, 0.5, "a volume");

    let area_outcomes = engine.activate_area("FIRE1");
    assert_eq!(area_outcomes.len(), 1);
    assert!(engine.is_sfx_playing("b.wav"));
    assert!(!engine.is_sfx_playing("c.wav"));
    let cell_outcomes = engine.activate_current_cell();
    assert_eq!(cell_outcomes.len(), 1);
    assert!(engine.is_sfx_playing("c.wav"));
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::AttachedTriggered { .. }))
    );
    assert_eq!(engine.attached_len(), 3);

    let mut full = test_engine();
    for index in 0..ATTACHED_SFX_CAPACITY {
        assert_eq!(
            full.attach_sfx(&format!("s{index}.wav"), SfxTarget::CurrentCell, 100, false),
            AttachOutcome::Added { index }
        );
    }
    assert_eq!(
        full.attach_sfx("overflow.wav", SfxTarget::CurrentCell, 100, false),
        AttachOutcome::Rejected(NoOpReason::AttachTableFull)
    );
}

#[test]
fn audio_next_area_sfx_random_is_consumed_by_area_sfx_only() {
    let mut engine = test_engine();
    assert_eq!(engine.arm_next_area_sfx_random(), ActionOutcome::Done);
    assert!(engine.snapshot().next_area_sfx_random);
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::NextAreaSfxRandomSet))
    );

    engine.play_sfx("listener.wav", SfxPlayOptions::listener());
    assert!(engine.snapshot().next_area_sfx_random);

    engine.play_sfx(
        "area.wav",
        SfxPlayOptions::listener().with_target(SfxTarget::Area("fire".to_owned())),
    );
    assert!(!engine.snapshot().next_area_sfx_random);
    let area_slot = engine
        .snapshot()
        .sfx_slots
        .into_iter()
        .find(|slot| slot.name == "area.wav")
        .expect("area slot");
    assert!(area_slot.random_position);

    engine.play_sfx(
        "area2.wav",
        SfxPlayOptions::listener().with_target(SfxTarget::Area("fire".to_owned())),
    );
    let area2 = engine
        .snapshot()
        .sfx_slots
        .into_iter()
        .find(|slot| slot.name == "area2.wav")
        .expect("area2 slot");
    assert!(!area2.random_position);
}

// --- music -----------------------------------------------------------------

#[test]
fn audio_music_play_loop_finish_and_backend_events() {
    let mut engine = test_engine();
    engine.set_music_duration("a.wav", 200);
    assert_eq!(engine.play_music("a.wav"), ActionOutcome::Done);
    let snapshot = engine.snapshot();
    let music = snapshot.music.as_ref().expect("music");
    assert_eq!(music.name, "a.wav");
    assert!(!music.looped);
    assert_eq!(music.duration_ms, Some(200));
    assert_close(music.volume, 1.0, "music volume");
    assert!(!engine.snapshot().speaking);

    let kinds = engine
        .events()
        .iter()
        .map(|event| event.kind.clone())
        .collect::<Vec<_>>();
    assert!(matches!(kinds[0], AudioEventKind::MusicQueued { .. }));
    assert!(matches!(kinds[1], AudioEventKind::MusicStarted { .. }));
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::MusicStart(request) if request.name == "a.wav" && !request.looped
    )));

    engine.advance(50);
    assert_eq!(
        engine.snapshot().music.as_ref().expect("music").elapsed_ms,
        50
    );
    engine.advance(149);
    assert!(engine.snapshot().music.is_some());
    engine.advance(1);
    assert!(engine.snapshot().music.is_none());
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStopped {
            reason: MusicStopReason::Finished,
            ..
        }
    )));
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::MusicStop {
            reason: MusicStopReason::Finished,
            ..
        }
    )));

    assert_eq!(engine.play_looped_music("a.wav"), ActionOutcome::Done);
    let music = engine.snapshot().music.expect("looped music");
    assert!(music.looped);
    engine.advance(1_000);
    let music = engine.snapshot().music.expect("still looping");
    assert_eq!(music.elapsed_ms, 0);
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::MusicStart(request) if request.name == "a.wav" && request.looped
    )));
}

#[test]
fn audio_music_switch_fades_out_old_track_then_starts_pending_track() {
    let mut config = AudioEngineConfig::default();
    config.music_fade_ms = 100;
    let mut engine = AudioEngine::new(config);
    engine.play_music("a.wav");
    assert_eq!(engine.play_looped_music("b.wav"), ActionOutcome::Done);
    let snapshot = engine.snapshot();
    let music = snapshot.music.as_ref().expect("old track");
    assert_eq!(music.name, "a.wav");
    assert!(music.fading_out);
    assert_eq!(
        music.pending,
        Some(PendingMusicSnapshot {
            name: "b.wav".to_owned(),
            looped: true,
        })
    );
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::MusicFade {
            duration_ms: 100,
            ..
        }
    )));
    assert!(
        engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::MusicFadeStarted { .. }))
    );

    engine.advance(50);
    let music = engine.snapshot().music.expect("fading");
    assert_eq!(music.name, "a.wav");
    assert_close(music.fade, 0.5, "half fade");
    assert_close(music.volume, 0.5, "faded volume");

    engine.advance(50);
    let music = engine.snapshot().music.expect("new track");
    assert_eq!(music.name, "b.wav");
    assert!(music.looped);
    assert!(!music.fading_out);
    assert!(music.pending.is_none());
    assert_close(music.fade, 1.0, "new track fade");
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStopped {
            name,
            reason: MusicStopReason::Transition,
        } if name == "a.wav"
    )));
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::MusicStarted { name, looped: true, .. } if name == "b.wav"
    )));

    // Zero fade switches immediately.
    let mut immediate = AudioEngine::new(AudioEngineConfig {
        music_fade_ms: 0,
        ..AudioEngineConfig::default()
    });
    immediate.play_music("a.wav");
    immediate.play_music("b.wav");
    assert_eq!(immediate.snapshot().music.expect("b").name, "b.wav");
    assert!(immediate.snapshot().music.expect("b").pending.is_none());
}

#[test]
fn audio_music_stop_sentinels_stop_current_track_and_clear_pending() {
    for sentinel in ["STOP!", "0", "None", "stop!", "none"] {
        let mut engine = test_engine();
        engine.play_music("a.wav");
        engine.play_looped_music("b.wav");
        assert!(
            engine
                .snapshot()
                .music
                .as_ref()
                .expect("fading old")
                .pending
                .is_some()
        );
        assert_eq!(engine.play_music(sentinel), ActionOutcome::Done);
        let snapshot = engine.snapshot();
        assert!(snapshot.music.is_none(), "sentinel {sentinel}");
        assert!(engine.events().iter().any(|event| matches!(
            &event.kind,
            AudioEventKind::MusicStopped {
                reason: MusicStopReason::StopCommand,
                ..
            }
        )));
        assert!(engine.backend().events().iter().any(|event| matches!(
            event,
            BackendEvent::MusicStop {
                reason: MusicStopReason::StopCommand,
                ..
            }
        )));
    }
    let mut engine = test_engine();
    engine.play_music("STOP!");
    assert!(engine.snapshot().music.is_none());
    assert!(
        !engine
            .events()
            .iter()
            .any(|event| matches!(&event.kind, AudioEventKind::MusicStarted { .. }))
    );
}

#[test]
fn audio_music_uses_asset_resolver_presence_and_probe_duration() {
    let dir = TempDir::new("music-assets");
    fs::create_dir_all(dir.path().join("data/wavs/music")).expect("dirs");
    fs::write(
        dir.path().join("data/wavs/music/short.wav"),
        build_wav(22_050, 2, &vec![0i16; 4410]),
    )
    .expect("write music");
    let mut engine = test_engine();
    engine.set_assets(AudioAssets::new(dir.path()));
    assert_eq!(engine.play_music("short.wav"), ActionOutcome::Done);
    let music = engine.snapshot().music.expect("music");
    assert_eq!(music.duration_ms, Some(100));
    assert_eq!(
        engine.play_music("rpg13.wav"),
        ActionOutcome::NoOp(NoOpReason::MissingAsset)
    );
    assert!(engine.snapshot().music.is_none());
}

// --- voice -----------------------------------------------------------------

#[test]
fn audio_voice_hooks_track_single_active_line_and_wait_semantics() {
    let mut config = AudioEngineConfig::default();
    config.voice_fallback_ms = 200;
    let mut engine = AudioEngine::new(config);

    assert_eq!(
        engine.say("as0001", None),
        VoiceCommandOutcome::WaitForVoice
    );
    assert!(engine.is_speaking());
    let voice = engine.snapshot().voice.expect("voice");
    assert_eq!(voice.line_id, "as0001");
    assert_eq!(voice.part, 'a');
    assert_eq!(voice.file_name, "as0001a.wav");
    assert_eq!(voice.duration_ms, 200);
    assert!(voice.has_audio);
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStart(request)
            if request.line_id == "as0001" && request.part == 'a' && request.file_name == "as0001a.wav"
    )));

    // QuickSay replaces the active line and does not wait.
    assert_eq!(
        engine.quick_say("as0002", Some(100)),
        VoiceCommandOutcome::Done
    );
    assert!(engine.is_speaking());
    assert_eq!(
        engine.snapshot().voice.expect("voice").file_name,
        "as0002a.wav"
    );
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::VoiceStopped {
            reason: VoiceStopReason::Replaced,
            ..
        }
    )));

    // UnimportantSay is dropped while speaking.
    assert_eq!(
        engine.unimportant_say("as0003", Some(100)),
        VoiceCommandOutcome::NoOp(NoOpReason::AlreadySpeaking)
    );
    assert_eq!(engine.snapshot().voice.expect("voice").line_id, "as0002");

    // UUSay waits while speaking.
    assert_eq!(engine.uu_say(), VoiceCommandOutcome::WaitForVoice);
    engine.advance(99);
    assert!(engine.is_speaking());
    engine.advance(1);
    assert!(!engine.is_speaking());
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::VoiceStopped {
            reason: VoiceStopReason::Finished,
            ..
        }
    )));
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStop {
            reason: VoiceStopReason::Finished,
            ..
        }
    )));

    // Now UnimportantSay works, UUSay does not wait when idle.
    assert_eq!(engine.uu_say(), VoiceCommandOutcome::Done);
    assert_eq!(
        engine.unimportant_say("as0003", Some(50)),
        VoiceCommandOutcome::Done
    );
    assert!(engine.is_speaking());
    engine.advance(50);
    assert!(!engine.is_speaking());

    // Multi-part advance naming.
    assert_eq!(
        engine.start_voice_part("as0006", 'b', Some(10)),
        VoiceCommandOutcome::Done
    );
    let voice = engine.snapshot().voice.expect("voice part b");
    assert_eq!(voice.part, 'b');
    assert_eq!(voice.file_name, "as0006b.wav");
    engine.advance(10);
    assert!(!engine.is_speaking());

    // Stop helper clears voice and notifies backend.
    engine.say("as0004", Some(100));
    engine.stop_voice(VoiceStopReason::StopCommand);
    assert!(!engine.is_speaking());
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStop {
            reason: VoiceStopReason::StopCommand,
            ..
        }
    )));
}

#[test]
fn audio_voice_resolution_uses_language_directory_and_missing_file_fallback() {
    let dir = TempDir::new("voice-assets");
    fs::create_dir_all(dir.path().join("data/wavs/vo/english")).expect("dirs");
    fs::write(dir.path().join("data/lang.dat"), b"english e\n").expect("lang");
    // as0002a.wav is a 100 ms 22050 Hz mono voice clip; as0001a.wav is absent.
    fs::write(
        dir.path().join("data/wavs/vo/english/AS0002A.WAV"),
        build_wav(22_050, 1, &vec![0i16; 2205]),
    )
    .expect("voice");

    let mut config = AudioEngineConfig::default();
    config.voice_language = Some("english".to_owned());
    let mut engine = AudioEngine::new(config);
    engine.set_assets(AudioAssets::new(dir.path()));

    assert_eq!(
        engine.say("as0001", None),
        VoiceCommandOutcome::WaitForVoice
    );
    let voice = engine
        .snapshot()
        .voice
        .expect("missing voice line still active");
    assert!(!voice.has_audio);
    assert_eq!(voice.duration_ms, engine.config().voice_fallback_ms);
    assert!(engine.events().iter().any(|event| matches!(
        &event.kind,
        AudioEventKind::VoiceMissing { file_name } if file_name == "as0001a.wav"
    )));
    assert!(
        !engine
            .backend()
            .events()
            .iter()
            .any(|event| matches!(event, BackendEvent::VoiceStart(_)))
    );
    engine.advance(engine.config().voice_fallback_ms);
    assert!(!engine.is_speaking());

    assert_eq!(
        engine.say("AS0002", None),
        VoiceCommandOutcome::WaitForVoice
    );
    let voice = engine.snapshot().voice.expect("voice resolved");
    assert!(voice.has_audio);
    assert_eq!(voice.duration_ms, 100);
    assert!(engine.backend().events().iter().any(|event| matches!(
        event,
        BackendEvent::VoiceStart(request) if request.duration_ms == 100
    )));
    engine.advance(99);
    assert!(engine.is_speaking());
    engine.advance(1);
    assert!(!engine.is_speaking());

    assert_eq!(
        engine.load_voice_language().expect("lang"),
        Some("english".to_owned())
    );
    assert_eq!(engine.set_voice_file_duration("as0001a.wav", 40), ());
    engine.say("as0001", None);
    assert_eq!(engine.snapshot().voice.expect("voice").duration_ms, 40);
}

// --- commands and predicates -----------------------------------------------

#[test]
fn audio_tokenizer_handles_quotes_comments_and_errors() {
    assert_eq!(
        tokenize_args("IG_175.WAV 50 fire1").expect("tokens"),
        vec!["IG_175.WAV", "50", "fire1"]
    );
    assert_eq!(
        tokenize_args("\"Treated Pigeon Cooing #2.wav\" pDOVE_START").expect("quoted"),
        vec!["Treated Pigeon Cooing #2.wav", "pDOVE_START"]
    );
    assert_eq!(
        tokenize_args("a.wav // comment here").expect("comment"),
        vec!["a.wav"]
    );
    assert!(tokenize_args("// only comment").expect("empty").is_empty());
    assert_eq!(tokenize_args("\"\"").expect("empty quoted"), vec![""]);
    assert_eq!(
        tokenize_args("\"\" x").expect("empty quoted token"),
        vec!["", "x"]
    );
    assert_eq!(
        tokenize_args("\"unterminated").expect_err("unterminated"),
        CommandError::UnterminatedQuote
    );
    assert!(tokenize_args("bad\"quote").is_err());
    assert!(tokenize_args("\"a\"b").is_err());
}

#[test]
fn audio_play_sfx_command_variants_map_arguments_to_targets() {
    let mut engine = test_engine();
    assert_eq!(
        engine
            .handle_command("PlaySFX", "IG_175.WAV")
            .expect("play"),
        CommandOutcome::Done
    );
    let slot = engine.snapshot().sfx_slots.last().cloned().expect("slot");
    assert_eq!(slot.name, "IG_175.WAV");
    assert_eq!(slot.target, SfxTarget::Listener);
    assert!(!slot.looped);
    assert_eq!(slot.percent, 100);

    assert_eq!(
        engine
            .handle_command("PLAYSFXPERSON", "ig_301.WAV BANE")
            .expect("person"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("PlaySFXPosid", "IG_135.WAV pASS_F_START")
            .expect("posid"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("PlaySFXArea", "ig_253.wav fire1")
            .expect("area"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("PlaySFXObject", "ig_190.wav Chest")
            .expect("object"),
        CommandOutcome::Done
    );
    let slots = engine.snapshot().sfx_slots;
    assert!(
        slots
            .iter()
            .any(|slot| slot.target == SfxTarget::Person("BANE".to_owned()))
    );
    assert!(
        slots
            .iter()
            .any(|slot| slot.target == SfxTarget::Posid("pASS_F_START".to_owned()))
    );
    assert!(
        slots
            .iter()
            .any(|slot| slot.target == SfxTarget::Area("fire1".to_owned()))
    );
    assert!(
        slots
            .iter()
            .any(|slot| slot.target == SfxTarget::Object("Chest".to_owned()))
    );

    let loop_variants = [
        ("PlayLoopSFX", "l0.wav"),
        ("PlayLoopSFXPerson", "l1.wav P"),
        ("PlayLoopSFXPosid", "l2.wav pX"),
        ("PlayLoopSFXArea", "l3.wav area1"),
        ("PlayLoopSFXObject", "l4.wav obj"),
    ];
    for (command, args) in loop_variants {
        assert_eq!(
            engine.handle_command(command, args).expect("loop cmd"),
            CommandOutcome::Done
        );
    }
    let slots = engine.snapshot().sfx_slots;
    for name in ["l0.wav", "l1.wav", "l2.wav", "l3.wav", "l4.wav"] {
        let slot = slots
            .iter()
            .find(|slot| slot.name == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert!(slot.looped, "{name} must be looped");
    }

    let err = engine.handle_command("PlaySFX", "").expect_err("no args");
    assert!(matches!(
        err,
        CommandError::WrongArgumentCount {
            expected: "1 (<wav>)",
            got: 0,
            ..
        }
    ));
    let err = engine
        .handle_command("PlaySFXPerson", "a.wav")
        .expect_err("missing person");
    assert!(matches!(
        err,
        CommandError::WrongArgumentCount {
            expected: "2 (<wav> <target>)",
            got: 1,
            ..
        }
    ));
    assert_eq!(
        engine
            .handle_command("PlaySFX", "\"Treated Pigeon Cooing #2.wav\"")
            .expect("quoted"),
        CommandOutcome::Done
    );
    assert!(engine.is_sfx_playing("Treated Pigeon Cooing #2.wav"));
}

#[test]
fn audio_attach_stop_fade_and_samples_commands() {
    let mut engine = test_engine();
    assert_eq!(
        engine
            .handle_command("AttachSFX", "a.wav")
            .expect("attach plain"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("AttachSFX", "b.wav 50")
            .expect("attach percent"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("AttachLoopSFXPerson", "c.wav BANE")
            .expect("attach person no percent"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("AttachLoopSFXArea", "ig_253.wav 50 fire1")
            .expect("attach area percent"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("AttachSFXPosid", "d.wav 75 pDOVE")
            .expect("attach posid"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("AttachLoopSFXObject", "e.wav 25 Chest")
            .expect("attach object"),
        CommandOutcome::Done
    );
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.attached.len(), 6);
    assert_eq!(snapshot.attached[0].target, SfxTarget::CurrentCell);
    assert_eq!(snapshot.attached[0].percent, 100);
    assert!(!snapshot.attached[0].looped);
    assert_eq!(snapshot.attached[1].percent, 50);
    assert_eq!(
        snapshot.attached[2].target,
        SfxTarget::Person("BANE".to_owned())
    );
    assert!(snapshot.attached[2].looped);
    assert_eq!(
        snapshot.attached[3].target,
        SfxTarget::Area("fire1".to_owned())
    );
    assert_eq!(snapshot.attached[3].percent, 50);
    assert!(snapshot.attached[3].looped);
    assert_eq!(
        snapshot.attached[4].target,
        SfxTarget::Posid("pDOVE".to_owned())
    );
    assert_eq!(
        snapshot.attached[5].target,
        SfxTarget::Object("Chest".to_owned())
    );
    assert_eq!(snapshot.attached[5].percent, 25);

    for (command, args, expected) in [
        ("AttachSFX", "", "WrongArgumentCount"),
        ("AttachSFX", "a.wav 50 extra", "WrongArgumentCount"),
        ("AttachSFX", "a.wav abc", "InvalidArgument"),
        ("AttachSFX", "a.wav 101", "InvalidArgument"),
        ("AttachSFXArea", "a.wav", "WrongArgumentCount"),
        ("AttachSFXArea", "a.wav 50 area extra", "WrongArgumentCount"),
        ("AttachSFXArea", "a.wav -1 area", "InvalidArgument"),
        ("StopSFX", "", "WrongArgumentCount"),
        ("FadeSFX", "a.wav extra", "WrongArgumentCount"),
        ("NextAreaSFXRandom", "extra", "WrongArgumentCount"),
        ("SamplesOn", "extra", "WrongArgumentCount"),
        ("SamplesOff", "extra", "WrongArgumentCount"),
    ] {
        let err = engine.handle_command(command, args).expect_err("bad args");
        let actual = match err {
            CommandError::WrongArgumentCount { .. } => "WrongArgumentCount",
            CommandError::InvalidArgument { .. } => "InvalidArgument",
            _ => "other",
        };
        assert_eq!(actual, expected, "{command} {args}");
    }

    engine.play_sfx("loop.wav", SfxPlayOptions::listener().with_looped(true));
    engine.attach_sfx("loop.wav", SfxTarget::Area("fire1".to_owned()), 100, false);
    assert_eq!(
        engine.handle_command("StopSFX", "loop.wav").expect("stop"),
        CommandOutcome::Done
    );
    assert!(!engine.is_sfx_playing("loop.wav"));
    assert!(
        engine
            .snapshot()
            .attached
            .iter()
            .all(|entry| entry.name != "loop.wav")
    );

    engine.play_sfx("fade.wav", SfxPlayOptions::listener().with_looped(true));
    assert_eq!(
        engine.handle_command("FadeSFX", "fade.wav").expect("fade"),
        CommandOutcome::Done
    );
    assert!(engine.snapshot().sfx_slots[0].fading);

    assert_eq!(
        engine
            .handle_command("NextAreaSFXRandom", "")
            .expect("random"),
        CommandOutcome::Done
    );
    assert!(engine.snapshot().next_area_sfx_random);

    assert_eq!(
        engine.handle_command("SamplesOff", "").expect("off"),
        CommandOutcome::Done
    );
    assert!(engine.snapshot().samples_off);
    assert_eq!(
        engine
            .handle_command("PlaySFX", "blocked.wav")
            .expect("blocked"),
        CommandOutcome::NoOp(NoOpReason::SamplesOff)
    );
    assert_eq!(
        engine.handle_command("SamplesOn", "").expect("on"),
        CommandOutcome::Done
    );
    assert!(!engine.snapshot().samples_off);
    assert_eq!(
        engine
            .handle_command("PlaySFX", "blocked.wav")
            .expect("allowed"),
        CommandOutcome::Done
    );
}

#[test]
fn audio_music_voice_and_predicate_commands() {
    let mut engine = test_engine();
    engine.set_music_duration("theme.wav", 100);
    assert_eq!(
        engine
            .handle_command("PlayMusic", "theme.wav")
            .expect("play music"),
        CommandOutcome::Done
    );
    assert_eq!(engine.snapshot().music.expect("music").name, "theme.wav");
    assert_eq!(
        engine
            .handle_command("playloopedmusic", "theme2.wav")
            .expect("looped music"),
        CommandOutcome::Done
    );
    assert!(
        engine
            .snapshot()
            .music
            .expect("music")
            .pending
            .expect("pending")
            .looped
    );
    engine.advance(600);
    assert_eq!(engine.snapshot().music.expect("music2").name, "theme2.wav");
    assert!(engine.snapshot().music.expect("music2").looped);
    assert_eq!(
        engine
            .handle_command("PlayMusic", "STOP!")
            .expect("stop music"),
        CommandOutcome::Done
    );
    assert!(engine.snapshot().music.is_none());

    assert_eq!(
        engine
            .handle_command("PlayMusic", "one.wav two.wav")
            .expect_err("bad music args"),
        CommandError::WrongArgumentCount {
            command: "PlayMusic".to_owned(),
            expected: "1 (<file>)",
            got: 2,
        }
    );

    assert_eq!(
        engine
            .handle_command("Say", "as0001 GARGSHMN.BIN")
            .expect("say"),
        CommandOutcome::WaitForVoice
    );
    assert_eq!(engine.snapshot().voice.expect("voice").line_id, "as0001");
    assert_eq!(
        engine
            .handle_command("UnimportantSay", "as0002")
            .expect("unimportant while speaking"),
        CommandOutcome::NoOp(NoOpReason::AlreadySpeaking)
    );
    assert_eq!(
        engine
            .handle_command("UUSay", "")
            .expect("uu while speaking"),
        CommandOutcome::WaitForVoice
    );
    assert!(engine.handle_predicate("SPEAKING").expect("speaking"));
    assert_eq!(
        engine.handle_command("QuickSay", "hxdr01").expect("quick"),
        CommandOutcome::Done
    );
    assert_eq!(engine.snapshot().voice.expect("voice").line_id, "hxdr01");
    engine.advance(engine.config().voice_fallback_ms);
    assert!(!engine.handle_predicate("SPEAKING").expect("not speaking"));
    assert_eq!(
        engine.handle_command("UUSay", "").expect("uu idle"),
        CommandOutcome::Done
    );
    assert_eq!(
        engine
            .handle_command("UnimportantSay", "as0002")
            .expect("unimportant idle"),
        CommandOutcome::Done
    );
    engine.advance(engine.config().voice_fallback_ms);

    assert!(
        engine
            .handle_command("Say", "")
            .expect_err("say missing args")
            .to_string()
            .contains("expects 1 or 2")
    );
    assert!(
        engine
            .handle_command("Say", "a b c")
            .expect_err("say extra args")
            .to_string()
            .contains("expects 1 or 2")
    );

    assert_eq!(
        engine
            .handle_command("PlaySFX", "loop.wav")
            .expect("play loop"),
        CommandOutcome::Done
    );
    // Make it loop so it stays active for the predicate.
    engine.play_sfx("loop2.wav", SfxPlayOptions::listener().with_looped(true));
    assert!(
        engine
            .handle_predicate("ISPLAYING-loop2.wav")
            .expect("predicate")
    );
    assert!(
        engine
            .handle_predicate("isplaying-LOOP2.WAV")
            .expect("case-insensitive")
    );
    assert!(
        !engine
            .handle_predicate("ISPLAYING-missing.wav")
            .expect("missing")
    );
    assert!(
        engine
            .handle_predicate("ISPLAYING-\"loop2.wav\"")
            .expect("quoted predicate")
    );
    engine.handle_command("StopSFX", "loop2.wav").expect("stop");
    assert!(
        !engine
            .handle_predicate("ISPLAYING-loop2.wav")
            .expect("stopped")
    );

    assert_eq!(
        engine
            .handle_predicate("ISPLAYING-")
            .expect_err("empty predicate"),
        CommandError::InvalidArgument {
            command: "ISPLAYING-".to_owned(),
            message: "missing wave name".to_owned(),
        }
    );
    assert_eq!(
        engine
            .handle_predicate("UNKNOWN")
            .expect_err("unknown predicate"),
        CommandError::UnsupportedPredicate {
            predicate: "UNKNOWN".to_owned()
        }
    );
    assert_eq!(
        engine
            .handle_command("Explode", "now")
            .expect_err("unknown command"),
        CommandError::UnsupportedCommand {
            command: "Explode".to_owned()
        }
    );
    assert!(is_audio_command("PlaySFX"));
    assert!(is_audio_command("playloopedmusic"));
    assert!(!is_audio_command("Wait"));
    assert!(is_audio_predicate("ISPLAYING-x.wav"));
    assert!(is_audio_predicate("SPEAKING"));
    assert!(!is_audio_predicate("MENUEXIT"));
}

#[test]
fn audio_handle_script_line_dispatches_only_audio_commands() {
    let mut engine = test_engine();
    assert_eq!(
        engine
            .handle_script_line("PlaySFX hex-stone-activation.wav")
            .expect("line"),
        Some(CommandOutcome::Done)
    );
    assert_eq!(
        engine
            .handle_script_line("  PlaySFXPosid \"Pigeon Wings #1.wav\" pDOVE")
            .expect("quoted line"),
        Some(CommandOutcome::Done)
    );
    assert!(engine.is_sfx_playing("Pigeon Wings #1.wav"));
    assert_eq!(
        engine
            .handle_script_line("// PlaySFX commented.wav")
            .expect("comment"),
        None
    );
    assert_eq!(engine.handle_script_line("Wait 1").expect("other"), None);
    assert_eq!(engine.handle_script_line("").expect("empty"), None);
    assert_eq!(
        engine
            .handle_script_line("SamplesOff // comment")
            .expect("samples"),
        Some(CommandOutcome::Done)
    );
    assert!(engine.snapshot().samples_off);
}

// --- deterministic tick/snapshot -------------------------------------------

fn run_deterministic_sequence(seed: u64) -> (AudioSnapshot, Vec<AudioEvent>, Vec<BackendEvent>) {
    let mut config = AudioEngineConfig::default();
    config.seed = seed;
    config.music_fade_ms = 100;
    config.sfx_fade_ms = 100;
    config.voice_fallback_ms = 200;
    let mut engine = AudioEngine::new(config);
    engine.set_sfx_duration("ig_301.wav", 30);
    engine.set_sfx_duration("shot.wav", 500);
    engine.set_music_duration("theme.wav", 300);
    engine.set_music_duration("next.wav", 200);
    engine
        .handle_command("PlaySFXPerson", "ig_301.wav BANE")
        .expect("compat");
    engine
        .handle_command("AttachLoopSFXArea", "ig_253.wav 50 fire1")
        .expect("attach");
    engine
        .handle_command("PlayMusic", "theme.wav")
        .expect("music");
    engine.advance(40);
    engine
        .handle_command("PlayLoopedMusic", "next.wav")
        .expect("next");
    engine.advance(120);
    engine.handle_command("Say", "as0001").expect("say");
    engine.advance(50);
    engine.handle_command("PlaySFX", "shot.wav").expect("shot");
    engine
        .handle_command("SamplesOff", "")
        .expect("samples off");
    engine
        .handle_command("PlaySFX", "blocked.wav")
        .expect("blocked");
    engine.advance(70);
    engine.set_master_volume(0.5);
    engine.handle_command("SamplesOn", "").expect("samples on");
    engine.advance(200);
    let snapshot = engine.snapshot();
    let events = engine.events().to_vec();
    let backend = engine.backend().events().to_vec();
    (snapshot, events, backend)
}

#[test]
fn audio_ticks_and_snapshots_are_deterministic() {
    let (snapshot_a, events_a, backend_a) = run_deterministic_sequence(123);
    let (snapshot_b, events_b, backend_b) = run_deterministic_sequence(123);
    assert_eq!(snapshot_a, snapshot_b);
    assert_eq!(events_a, events_b);
    assert_eq!(backend_a, backend_b);
    assert_eq!(snapshot_a.clock_ms, 40 + 120 + 50 + 70 + 200);
    assert_eq!(snapshot_a.event_count, events_a.len());
    let timestamps: Vec<u64> = events_a.iter().map(|event| event.at_ms).collect();
    assert!(timestamps.windows(2).all(|pair| pair[0] <= pair[1]));
    assert_eq!(snapshot_a.cutscene, None);
    assert!(!snapshot_a.speaking);
    assert!(snapshot_a.voice.is_none());
    assert!(!snapshot_a.samples_off);
    assert!(snapshot_a.music.is_some());
    assert_eq!(snapshot_a.sfx_slots.len(), 1);
    assert_eq!(snapshot_a.sfx_slots[0].name, "shot.wav");
    assert_eq!(snapshot_a.attached.len(), 1);
    assert_eq!(snapshot_a.music.as_ref().expect("music").name, "next.wav");
    assert_eq!(snapshot_a.music.as_ref().expect("music").elapsed_ms, 120);
    assert_eq!(snapshot_a.volumes.master, 0.5);
}
