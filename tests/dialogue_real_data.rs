use std::path::PathBuf;

use opensoulbringer::app::common::draw_session_dialogue_overlay_with_options;
use opensoulbringer::dialogue::{
    ProfileRegistry, TextDictionary, VoicePartMap, load_stage1_dictionary, voice_file_name,
    voice_file_path,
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

#[test]
#[ignore = "requires original game data; set SOULBRINGER_GAME_DIR to run"]
fn dialogue_real_portrait_loads_caches_and_draws_without_placeholder() {
    let Ok(root) = std::env::var("SOULBRINGER_GAME_DIR") else {
        eprintln!("skipped: SOULBRINGER_GAME_DIR is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut session =
        GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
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

    let mut renderer =
        Renderer::new(&RenderConfig::headless(640, 480)).expect("headless renderer");
    let assets =
        TextUiAssets::load(&mut renderer, &root.join("data")).expect("load UI assets");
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
