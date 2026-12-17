use std::path::PathBuf;

use opensoulbringer::dialogue::{
    ProfileRegistry, TextDictionary, VoicePartMap, load_stage1_dictionary, voice_file_name,
    voice_file_path,
};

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
