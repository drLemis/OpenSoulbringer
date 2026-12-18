use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use opensoulbringer::app::common::draw_session_dialogue_overlay_with_options;
use opensoulbringer::dialogue::{
    ProfileRegistry, TextDictionary, VoicePartMap, load_stage1_dictionary, split_subtitle_parts,
    voice_file_name, voice_file_path,
};
use opensoulbringer::renderer::{Color, RenderConfig, Renderer};
use opensoulbringer::session::{GameSession, SessionConfig};
use opensoulbringer::text::{DialogueRenderOptions, TextUiAssets};

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn dialogue_real_english_dictionary_and_profiles_resolve_eriv_and_ash_lines() {
    let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let root = PathBuf::from(root);

    let dictionary = load_stage1_dictionary(&root).expect("load selected Stage1 dictionary");
    assert!(
        dictionary.len() > 1_000,
        "expected full English Stage1 dictionary, got {} entries",
        dictionary.len()
    );

    // Real ash.s and eriv.s dialogue keys.
    let as0001 = dictionary.lookup("as0001").expect("as0001 exists");
    assert!(
        as0001.contains("I'm Ash, by the way"),
        "as0001 = {as0001:?}"
    );
    assert!(
        !as0001.contains("Ash Vo:"),
        "speaker label must be discarded"
    );
    assert_eq!(dictionary.lookup("ah0001"), Some("Wake up, sir!"));
    assert_eq!(dictionary.lookup("tx0003"), Some("Leave"));
    assert!(
        dictionary.lookup("AS0001").is_some(),
        "case-insensitive lookup"
    );
    let br011b = dictionary.lookup("br011b").expect("br011b exists");
    assert!(br011b.contains("More scum for the mines"));
    assert_eq!(dictionary.lookup("zz9999"), None);

    // The voice naming helper matches the shipped vo layout.
    let voice_rel = voice_file_path("english", "ah0001", 'a');
    assert_eq!(voice_file_name("ah0001", 'a'), "ah0001a.wav");
    assert!(root.join(voice_rel).is_file(), "expected ah0001a.wav");

    let voice_dir = root.join("data").join("wavs").join("vo").join("english");
    let parts = VoicePartMap::from_voice_dir(&voice_dir).expect("scan voice directory");
    assert!(
        parts.get("as0006") >= 2,
        "as0006 is a multi-part voice line, got {} part(s)",
        parts.get("as0006")
    );

    // The profile table resolves the line-ID prefix `as` to Ash's portrait.
    let profiles =
        ProfileRegistry::load_cinfo(&root.join("data").join("cinfo.dat")).expect("load cinfo.dat");
    let ash = profiles.profile_for_code("AS").expect("profile code AS");
    assert_eq!(ash.id, "Scitizen_Ash");
    assert_eq!(ash.speaker.as_deref(), Some("Ash"));
    assert_eq!(
        ash.portrait.as_deref().map(str::to_ascii_lowercase),
        Some("ash.bin".to_owned())
    );
    assert!(profiles.is_known_character("P"));

    let empty = TextDictionary::new();
    assert!(empty.is_empty());
}

fn voice_groups(voice_dir: &Path) -> BTreeMap<String, Vec<char>> {
    let mut groups: BTreeMap<String, Vec<char>> = BTreeMap::new();
    for entry in fs::read_dir(voice_dir).expect("read voice dir") {
        let entry = entry.expect("voice entry");
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        let Some(stem) = lower.strip_suffix(".wav") else {
            continue;
        };
        let bytes = stem.as_bytes();
        if bytes.len() != 7 {
            continue;
        }
        let Ok(line_id) = std::str::from_utf8(&bytes[..6]) else {
            continue;
        };
        if !line_id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            continue;
        }
        let letter = bytes[6] as char;
        if !letter.is_ascii_lowercase() {
            continue;
        }
        groups.entry(line_id.to_owned()).or_default().push(letter);
    }
    for letters in groups.values_mut() {
        letters.sort_unstable();
        letters.dedup();
    }
    groups
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn dialogue_real_split_subtitle_chunks_match_shipped_voice_parts() {
    let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let root = PathBuf::from(root);
    let dictionary = load_stage1_dictionary(&root).expect("load selected Stage1 dictionary");
    let voice_dir = root.join("data").join("wavs").join("vo").join("english");
    let groups = voice_groups(&voice_dir);
    assert_eq!(groups.len(), 1055, "distinct voiced line ids");
    let multi = groups.values().filter(|letters| letters.len() > 1).count();
    assert_eq!(multi, 180, "multi-part voiced lines");
    let three = groups.values().filter(|letters| letters.len() == 3).count();
    assert_eq!(three, 27, "three-part voiced lines");
    let four = groups.values().filter(|letters| letters.len() == 4).count();
    assert_eq!(four, 1, "four-part voiced lines");

    for (line_id, letters) in &groups {
        let expected: Vec<char> = (0..letters.len())
            .map(|index| char::from(b'a' + index as u8))
            .collect();
        assert_eq!(letters, &expected, "{line_id} part letters contiguous");
        let text = dictionary.lookup(line_id).unwrap_or_else(|| {
            panic!("{line_id} should resolve in the Stage1 dictionary");
        });
        let chunks = split_subtitle_parts(text);
        assert_eq!(
            chunks.len(),
            letters.len(),
            "{line_id} chunks {} vs voice files {}: {chunks:?}",
            chunks.len(),
            letters.len()
        );
        assert_eq!(chunks.concat(), text, "{line_id} chunks preserve full text");
    }

    // Affected Eriv lines: long multi-part Hx/ah style lines split on the same
    // sentence boundaries as the shipped voice files.
    let ah004b = dictionary.lookup("ah004b").expect("ah004b");
    let chunks = split_subtitle_parts(ah004b);
    assert_eq!(chunks.len(), 3);
    assert!(chunks[0].ends_with("uncle's cabin."), "{:?}", chunks[0]);
    assert!(chunks[1].ends_with("road north."), "{:?}", chunks[1]);
    assert!(chunks[2].ends_with("can't miss it."), "{:?}", chunks[2]);
    let ah004d = dictionary.lookup("ah004d").expect("ah004d");
    let chunks = split_subtitle_parts(ah004d);
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].ends_with("trinket I found."));
    assert!(chunks[1].ends_with("comes back!"));
    let hx0001 = dictionary.lookup("Hx0001").expect("Hx0001");
    assert_eq!(split_subtitle_parts(hx0001).len(), 1);
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn dialogue_real_session_long_line_splits_and_advances_parts_headless() {
    let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    session
        .dialogue_mut()
        .say("ah004b", None)
        .expect("start ah004b");
    let view = session.dialogue_view();
    let line = view.current_line.expect("active line");
    assert_eq!(line.part_count, 3);
    assert_eq!(line.part_index, 0);
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.voice_file, "ah004ba.wav");
    assert_eq!(line.part_text.chars().count(), 83);
    assert!(line.part_text.ends_with("uncle's cabin."));
    assert_eq!(view.current_text.as_deref(), Some(line.part_text.as_str()));
    assert_eq!(line.part_duration_ticks, 83);
    assert_eq!(line.text.chars().count(), 344);

    session.advance_ticks(82);
    assert_eq!(
        session
            .dialogue_view()
            .current_line
            .expect("part a")
            .part_index,
        0
    );
    session.advance_ticks(1);
    let line = session.dialogue_view().current_line.expect("part b");
    assert_eq!(line.part_index, 1);
    assert_eq!(line.voice_part, 'b');
    assert_eq!(line.voice_file, "ah004bb.wav");
    assert_eq!(line.part_text.chars().count(), 191);
    assert!(line.part_text.ends_with("road north."));
    assert_eq!(line.part_duration_ticks, 191);

    session.advance_ticks(190);
    assert_eq!(
        session
            .dialogue_view()
            .current_line
            .expect("part b")
            .part_index,
        1
    );
    session.advance_ticks(1);
    let line = session.dialogue_view().current_line.expect("part c");
    assert_eq!(line.part_index, 2);
    assert_eq!(line.voice_part, 'c');
    assert_eq!(line.voice_file, "ah004bc.wav");
    assert_eq!(line.part_text.chars().count(), 70);
    assert!(line.part_text.ends_with("can't miss it."));
    assert_eq!(line.part_duration_ticks, 70);

    session.advance_ticks(70);
    assert!(!session.dialogue().is_speaking());
    assert!(session.dialogue_view().current_text.is_none());
}

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn dialogue_real_portrait_loads_caches_and_draws_without_placeholder() {
    let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    session
        .dialogue_mut()
        .say("ah2003", None)
        .expect("start Allis dialogue line");
    let view = session.dialogue_view();
    let portrait = view.portrait.clone();
    assert_eq!(
        portrait.as_deref().map(str::to_ascii_lowercase),
        Some("allis.bin".to_owned())
    );

    let mut renderer = Renderer::new(&RenderConfig::headless(640, 480)).expect("headless renderer");
    let assets = TextUiAssets::load(&mut renderer, &root.join("data")).expect("load UI assets");
    let texture = assets
        .portrait_texture(&mut renderer, portrait.as_deref())
        .expect("upload allis.bin portrait");
    assert_eq!(
        assets.portrait_texture(&mut renderer, portrait.as_deref()),
        Some(texture),
        "second request should reuse the cached portrait texture"
    );
    assert_eq!(
        assets.portrait_texture(&mut renderer, Some("mmm_missing.bin")),
        None
    );

    // Draw the overlay twice and ensure the portrait region is not the
    // placeholder fill (26, 24, 34) or border.
    renderer.begin_frame().expect("begin frame");
    renderer.clear(Color::BLACK).expect("clear");
    draw_session_dialogue_overlay_with_options(
        &mut renderer,
        &session,
        Some(&assets),
        None,
        false,
        DialogueRenderOptions::default(),
    )
    .expect("draw dialogue overlay");
    let frame = renderer.end_frame().expect("end frame");
    let mut has_portrait_color = false;
    for y in 24..158 {
        for x in 475..610 {
            let at = ((y * frame.width() + x) * 4) as usize;
            let pixel = &frame.pixels()[at..at + 4];
            if pixel[0] > 120 && pixel[1] > 90 && pixel[2] < 120 {
                has_portrait_color = true;
            }
        }
    }
    assert!(
        has_portrait_color,
        "Allis portrait should draw warm skin/hat colors over the placeholder"
    );
    assets.release(&mut renderer);
}
