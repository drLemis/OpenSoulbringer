use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::common::utf16le_bom;
use opensoulbringer::data::lang::parse_uni;
use opensoulbringer::dialogue::{
    CHOICE_CAPACITY, ChoiceLayout, CommandOutcome, DEFAULT_CHOICE_PORTRAIT, DEFAULT_PORTRAIT_SLOT,
    DIALOGUE_COMMANDS, DIALOGUE_TICK_MS, Dialogue, DialogueError, MESSAGE_QUEUE_CAPACITY,
    PORTRAIT_CACHE_FIRST_SLOT, Profile, ProfileRegistry, TextDictionary, TimingModel,
    VOICE_SUBTITLE_CHUNK_CHARS, VoicePartMap, chars_for_part, handles_command, is_valid_key,
    load_stage1_dictionary, part_letter, split_subtitle_parts, voice_file_name, voice_file_path,
};
use opensoulbringer::script::commands;

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "opensoulbringer-dialogue-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn ash_dialogue() -> Dialogue {
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "First line"),
        ("as0002", "Second line"),
        ("as0003", "Third line"),
        ("Hx0001", "Special"),
        ("tx0001", "The Guild"),
        ("tx0002", "Show Contract"),
        ("tx0003", "Leave"),
    ]));
    dialogue.register_profile(Profile::new(
        "Scitizen_Ash",
        "AS",
        Some("ASH.BIN"),
        Some("Ash"),
    ));
    dialogue.register_profile(Profile::new(
        "Mcitizen_AllisHam",
        "AH",
        Some("ALLIS.BIN"),
        Some("Allis"),
    ));
    dialogue
}

fn command(
    dialogue: &mut Dialogue,
    name: &str,
    args: &[&str],
) -> Result<CommandOutcome, DialogueError> {
    dialogue.handle_command(name, args)
}

#[test]
fn dialogue_say_blocks_and_advances_by_character_ticks() {
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([("as0001", "Hi")]));
    assert_eq!(dialogue.tick_count(), 0);
    assert!(!dialogue.is_speaking());

    let outcome = dialogue.handle_command("Say", &["as0001"]).expect("say");
    assert_eq!(outcome, CommandOutcome::WaitSpeech);
    assert!(outcome.is_blocking());

    let view = dialogue.view();
    assert!(view.speaking);
    assert_eq!(view.current_text.as_deref(), Some("Hi"));
    let line = view.current_line.as_ref().expect("active line");
    assert_eq!(line.id, "as0001");
    assert_eq!(line.text_key, "as0001");
    assert_eq!(line.text, "Hi");
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.voice_file, "as0001a.wav");
    assert_eq!(line.part_index, 0);
    assert_eq!(line.part_count, 1);
    assert_eq!(line.part_elapsed_ticks, 0);
    assert_eq!(line.part_duration_ticks, 2);
    assert!(line.important);
    assert!(!line.hx_layout);

    dialogue.advance_ticks(1);
    assert!(dialogue.is_speaking());
    let line = dialogue.view().current_line.expect("still active");
    assert_eq!(line.part_elapsed_ticks, 1);
    assert_eq!(dialogue.tick_count(), 1);

    dialogue.advance_ticks(1);
    assert!(!dialogue.is_speaking());
    let view = dialogue.view();
    assert!(view.current_line.is_none());
    assert!(view.current_text.is_none());
    assert_eq!(view.tick, 2);
    assert_eq!(dialogue.tick_count(), 2);
}

#[test]
fn dialogue_quicksay_unimportant_say_and_uusay_rules() {
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "First line"),
        ("as0002", "Second line"),
        ("as0003", "Third line"),
    ]));

    assert_eq!(dialogue.uu_say(), CommandOutcome::Completed);

    // QuickSay starts a line and returns immediately.
    let outcome = dialogue
        .handle_command("QuickSay", &["as0001"])
        .expect("quick");
    assert_eq!(outcome, CommandOutcome::Completed);
    assert!(dialogue.is_speaking());
    assert_eq!(dialogue.view().current_text.as_deref(), Some("First line"));

    // UnimportantSay is dropped without touching the active line.
    let before = dialogue.view();
    let outcome = dialogue
        .handle_command("UnimportantSay", &["as0002"])
        .expect("unimportant");
    assert_eq!(outcome, CommandOutcome::Dropped);
    assert_eq!(dialogue.view(), before);

    // UUSay blocks while speech is active.
    assert_eq!(dialogue.uu_say(), CommandOutcome::WaitSpeech);
    dialogue.advance_ticks(10);
    assert!(!dialogue.is_speaking());
    assert_eq!(dialogue.uu_say(), CommandOutcome::Completed);

    // With no active line, UnimportantSay starts and does not block.
    let outcome = dialogue
        .handle_command("UnimportantSay", &["as0002"])
        .expect("unimportant start");
    assert_eq!(outcome, CommandOutcome::Completed);
    let view = dialogue.view();
    assert!(view.speaking);
    assert_eq!(view.current_text.as_deref(), Some("Second line"));
    assert!(!view.current_line.expect("line").important);
    assert_eq!(dialogue.uu_say(), CommandOutcome::WaitSpeech);

    // Important Say overrides an active line.
    dialogue.advance_ticks(100);
    let _ = dialogue.quick_say("as0001", None).expect("quick");
    let outcome = dialogue.say("as0003", None).expect("say override");
    assert_eq!(outcome, CommandOutcome::WaitSpeech);
    let view = dialogue.view();
    assert_eq!(view.current_text.as_deref(), Some("Third line"));
    assert!(view.current_line.expect("line").important);
}

#[test]
fn dialogue_timing_model_is_explicit_and_deterministic() {
    let timing = TimingModel::new(2, 1, 3);
    assert_eq!(timing.part_duration(0), 3);
    assert_eq!(timing.part_duration(1), 3);
    assert_eq!(timing.part_duration(2), 5);
    assert_eq!(timing.part_duration(10), 21);

    assert_eq!(chars_for_part(10, 3, 0), 4);
    assert_eq!(chars_for_part(10, 3, 1), 3);
    assert_eq!(chars_for_part(10, 3, 2), 3);
    assert_eq!(chars_for_part(10, 3, 3), 0);
    assert_eq!(chars_for_part(5, 0, 0), 0);

    let dictionary = TextDictionary::from_entries([("as0001", "abcd"), ("as0002", "abcdefgh")]);
    let mut a = Dialogue::with_dictionary(dictionary.clone()).with_timing(timing);
    let mut b = Dialogue::with_dictionary(dictionary).with_timing(timing);

    // 4 characters => 4 * 2 + 1 = 9 ticks.
    assert_eq!(a.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    assert_eq!(b.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    a.advance_ticks(8);
    b.advance_ticks(8);
    assert!(a.is_speaking());
    assert_eq!(a.view(), b.view());
    a.advance_ticks(1);
    b.advance_ticks(1);
    assert!(!a.is_speaking());
    assert_eq!(a.view(), b.view());
    assert_eq!(a.tick_count(), 9);

    // With a custom minimum, a 1-character line lasts the minimum of 3 ticks.
    let mut short = Dialogue::with_dictionary(TextDictionary::from_entries([("as0001", "x")]))
        .with_timing(TimingModel::new(1, 0, 3));
    let _ = short.say("as0001", None);
    short.advance_ticks(2);
    assert!(short.is_speaking());
    short.advance_ticks(1);
    assert!(!short.is_speaking());
}

#[test]
fn dialogue_multi_part_voices_advance_a_b_c_suffixes() {
    let mut parts = VoicePartMap::new();
    parts.insert("as0006", 3).expect("valid parts");
    assert_eq!(parts.get("AS0006"), 3);
    assert_eq!(parts.get("zz9999"), 1);

    let dictionary = TextDictionary::from_entries([("as0006", "abcdef")]);
    let mut dialogue = Dialogue::with_dictionary(dictionary)
        .with_voice_parts(parts)
        .with_language("english");

    assert_eq!(dialogue.say("as0006", None), Ok(CommandOutcome::WaitSpeech));
    let line = dialogue.view().current_line.expect("line");
    assert_eq!(line.part_count, 3);
    assert_eq!(line.part_index, 0);
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.voice_file, "as0006a.wav");
    assert_eq!(
        line.voice_path,
        PathBuf::from("data")
            .join("wavs")
            .join("vo")
            .join("english")
            .join("as0006a.wav")
    );
    assert_eq!(line.part_duration_ticks, 2);

    dialogue.advance_ticks(2);
    let line = dialogue.view().current_line.expect("part b");
    assert_eq!(line.part_index, 1);
    assert_eq!(line.voice_part, 'b');
    assert_eq!(line.voice_file, "as0006b.wav");
    assert_eq!(line.part_elapsed_ticks, 0);

    dialogue.advance_ticks(2);
    let line = dialogue.view().current_line.expect("part c");
    assert_eq!(line.part_index, 2);
    assert_eq!(line.voice_part, 'c');
    assert_eq!(line.voice_file, "as0006c.wav");

    dialogue.advance_ticks(1);
    assert!(dialogue.is_speaking());
    dialogue.advance_ticks(1);
    assert!(!dialogue.is_speaking());
    assert!(dialogue.view().current_line.is_none());

    assert_eq!(voice_file_name("ah004a", 'b'), "ah004ab.wav");
    assert_eq!(
        voice_file_path("french", "ah004a", 'c'),
        PathBuf::from("data")
            .join("wavs")
            .join("vo")
            .join("french")
            .join("ah004ac.wav")
    );
    assert_eq!(part_letter(0), Some('a'));
    assert_eq!(part_letter(25), Some('z'));
    assert_eq!(part_letter(26), None);
}

#[test]
fn dialogue_subtitle_splitter_matches_original_chunk_rules() {
    assert_eq!(VOICE_SUBTITLE_CHUNK_CHARS, 200);
    assert_eq!(split_subtitle_parts(""), vec![String::new()]);
    assert_eq!(
        split_subtitle_parts("Short line."),
        vec!["Short line.".to_owned()]
    );

    // Period wins inside the 200-character window; later periods past the
    // window stay in the next part. All three chunks concatenate unchanged.
    let first = format!("{}.", "A".repeat(99));
    let second = format!("{}.", "B".repeat(119));
    let third = format!("{}.", "C".repeat(119));
    let text = format!("{first}{second}{third}");
    assert_eq!(split_subtitle_parts(&text), vec![first, second, third]);

    // No period: last comma/question/exclamation in the window wins.
    let first = format!("{}?", "a".repeat(20));
    let tail = format!("{}{}", "b".repeat(119), format!("{}!", "c".repeat(70)));
    let text = format!("{first}{tail}");
    assert_eq!(
        split_subtitle_parts(&text),
        vec![first.clone(), tail.clone()]
    );

    // No sentence punctuation: last space in the window wins (inclusive).
    let text = format!("{}{}{}", "a".repeat(150), " ", "b".repeat(99));
    let parts = split_subtitle_parts(&text);
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].chars().count(), 151);
    assert_eq!(parts.concat(), text);

    // No break character: hard cut at the 200-character window edge.
    let text = "x".repeat(210);
    let parts = split_subtitle_parts(&text);
    assert_eq!(parts, vec!["x".repeat(201), "x".repeat(9)]);

    // A tail shorter than 10 characters stays in the current part.
    let text = "y".repeat(208);
    assert_eq!(split_subtitle_parts(&text), vec![text]);
}

#[test]
fn dialogue_subtitle_chunks_advance_parts_and_sync_voice_duration() {
    let first = format!("{}.", "A".repeat(99));
    let second = format!("{}.", "B".repeat(119));
    let third = format!("{}.", "C".repeat(119));
    let full = format!("{first}{second}{third}");
    let dictionary = TextDictionary::from_entries([("as0007", full.as_str())]);
    let mut dialogue = Dialogue::with_dictionary(dictionary);

    assert_eq!(dialogue.say("as0007", None), Ok(CommandOutcome::WaitSpeech));
    let view = dialogue.view();
    let line = view.current_line.expect("line");
    assert_eq!(line.part_count, 3);
    assert_eq!(line.part_index, 0);
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.voice_file, "as0007a.wav");
    assert_eq!(line.part_text, first);
    assert_eq!(view.current_text.as_deref(), Some(first.as_str()));
    assert_eq!(line.text, full);
    assert_eq!(line.part_duration_ticks, 100);
    assert_eq!(line.sequence, 1);

    dialogue.advance_ticks(99);
    assert_eq!(dialogue.view().current_line.expect("line").part_index, 0);
    dialogue.advance_ticks(1);
    let line = dialogue.view().current_line.expect("part b");
    assert_eq!(line.part_index, 1);
    assert_eq!(line.voice_part, 'b');
    assert_eq!(line.voice_file, "as0007b.wav");
    assert_eq!(line.part_text, second);
    assert_eq!(
        dialogue.view().current_text.as_deref(),
        Some(second.as_str())
    );
    assert_eq!(line.part_duration_ticks, 120);

    // Windowed play overrides the active part duration from the WAV length.
    assert!(dialogue.set_active_part_duration_ms(250));
    assert_eq!(
        dialogue
            .view()
            .current_line
            .expect("part b")
            .part_duration_ticks,
        250u64.div_ceil(DIALOGUE_TICK_MS)
    );
    dialogue.advance_ticks(2);
    assert_eq!(dialogue.view().current_line.expect("part b").part_index, 1);
    dialogue.advance_ticks(1);
    let line = dialogue.view().current_line.expect("part c");
    assert_eq!(line.part_index, 2);
    assert_eq!(line.voice_part, 'c');
    assert_eq!(line.voice_file, "as0007c.wav");
    assert_eq!(line.part_text, third);
    assert_eq!(line.part_duration_ticks, 120);

    dialogue.advance_ticks(119);
    assert!(dialogue.is_speaking());
    dialogue.advance_ticks(1);
    assert!(!dialogue.is_speaking());
    assert!(dialogue.view().current_text.is_none());

    // Repeating the same line gives a new sequence so audio restarts.
    assert_eq!(dialogue.say("as0007", None), Ok(CommandOutcome::WaitSpeech));
    let line = dialogue.view().current_line.expect("restarted line");
    assert_eq!(line.part_index, 0);
    assert_eq!(line.part_text, first);
    assert_eq!(line.sequence, 2);
    assert!(dialogue.set_active_part_duration_ms(0));
    assert_eq!(
        dialogue
            .view()
            .current_line
            .expect("restarted line")
            .part_duration_ticks,
        1
    );
    dialogue.skip_speech();
    assert!(!dialogue.set_active_part_duration_ms(500));
}

#[test]
fn dialogue_voice_part_map_scans_synthetic_voice_directory() {
    let dir = temp_dir("voice");
    for name in [
        "as0006a.wav",
        "AS0006B.WAV",
        "ah004aa.wav",
        "ah004ab.wav",
        "ah004ac.wav",
        "junk.wav",
        "as0001.wav",
        "as0001a.txt",
    ] {
        fs::write(dir.join(name), b"not audio").expect("write synthetic voice file");
    }
    let mut map = VoicePartMap::from_voice_dir(&dir).expect("scan voice dir");
    assert_eq!(map.get("as0006"), 2);
    assert_eq!(map.get("ah004a"), 3);
    assert_eq!(map.get("as0001"), 1);
    assert_eq!(map.len(), 2);

    assert_eq!(
        map.insert("as0001", 0),
        Err(DialogueError::InvalidVoicePartCount { count: 0 })
    );
    assert_eq!(
        map.insert("as0001", 27),
        Err(DialogueError::InvalidVoicePartCount { count: 27 })
    );
    assert!(matches!(
        map.insert("bad", 1),
        Err(DialogueError::InvalidKey {
            field: "line id",
            ..
        })
    ));

    let missing = dir.join("missing");
    assert!(matches!(
        VoicePartMap::from_voice_dir(&missing),
        Err(DialogueError::Data { .. })
    ));
    fs::remove_dir_all(&dir).expect("remove temp dir");
}

#[test]
fn dialogue_choice_script_flow_uses_declared_indices_and_menuexit() {
    let mut dialogue = ash_dialogue();
    dialogue.register_profile(Profile::new(
        "Mcitizen_Npc",
        "NP",
        Some("NPC.BIN"),
        Some("Npc"),
    ));
    dialogue
        .register_character("NPC", "Mcitizen_Npc")
        .expect("register character");

    dialogue.handle_command("ResetChoice", &[]).expect("reset");
    assert_eq!(dialogue.last_choice(), -1);
    assert!(!dialogue.menu_exit());
    assert!(!dialogue.view().menu_exit);

    // Canonical script loop: WHILE !MenuExit ... GetChoice ... SWITCH Choice.
    let mut iterations = 0usize;
    while !dialogue.menu_exit() {
        iterations += 1;
        assert!(iterations <= 3, "choice loop did not terminate");
        dialogue.handle_command("ClearChoices", &[]).expect("clear");
        dialogue
            .handle_command("AddChoice", &["5", "tx0002"])
            .expect("row 0");
        dialogue
            .handle_command("AddChoice", &["1", "tx0001"])
            .expect("row 1");
        dialogue
            .handle_command("AddChoice", &["0", "tx0003"])
            .expect("row 2");

        let outcome = dialogue
            .handle_command("GetChoice", &["NPC"])
            .expect("get choice");
        assert_eq!(outcome, CommandOutcome::WaitChoice);
        let view = dialogue.view();
        assert!(view.menu_active);
        assert_eq!(
            view.choices
                .iter()
                .map(|choice| (choice.row, choice.declared_index, choice.text.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (0, 5, "Show Contract"),
                (1, 1, "The Guild"),
                (2, 0, "Leave"),
            ]
        );

        // Hit-test row 1 with the default layout and select its declared index.
        let row_y = view.choices[1].y_top + 1;
        let selected = dialogue.click_choice_at(row_y).expect("click");
        assert_eq!(selected, Some(1));
        assert_eq!(dialogue.last_choice(), 1);
        assert!(!dialogue.menu_exit());
        let view = dialogue.view();
        assert!(!view.menu_active);
        assert_eq!(view.selected_row, Some(1));
        assert_eq!(view.selected_choice, Some(1));
        assert_eq!(view.last_choice, 1);

        if view.last_choice == 1 {
            dialogue
                .handle_command("SetChoiceToExit", &[])
                .expect("exit");
        }
    }
    assert_eq!(iterations, 1);
    assert_eq!(dialogue.last_choice(), 0);
    assert!(dialogue.menu_exit());
    // Unhandled branch for declared index 5: verify the selection value itself.
    assert_eq!(dialogue.view().last_choice, 0);

    // Row position and declared index are independent.
    dialogue.reset_choice();
    dialogue.clear_choices();
    dialogue.add_choice(5, "tx0002").expect("row 0");
    dialogue.add_choice(8, "tx0001").expect("row 1");
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert_eq!(dialogue.select_choice_row(1), Ok(8));
    assert_eq!(dialogue.last_choice(), 8);
    assert!(!dialogue.menu_exit());

    // Unknown character writes Choice=0, clears rows, and records the warning.
    dialogue.clear_choices();
    dialogue.add_choice(0, "tx0003").expect("row");
    assert_eq!(
        dialogue.handle_command("GetChoice", &["UNKNOWN"]),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(dialogue.last_choice(), 0);
    assert!(dialogue.menu_exit());
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    let warnings = dialogue.take_warnings();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("no player with name UNKNOWN found"));
    assert!(dialogue.warnings().is_empty());

    // Skip/abort during GetChoice forces result 0.
    dialogue.reset_choice();
    dialogue.add_choice(0, "tx0003").expect("row");
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert!(dialogue.cancel_choice());
    assert_eq!(dialogue.last_choice(), 0);
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert_eq!(
        dialogue.select_choice_row(0),
        Err(DialogueError::ChoiceMenuNotActive)
    );
}

#[test]
fn dialogue_choice_rows_clear_on_resolution_and_do_not_leak_between_conversations() {
    let mut dialogue = dialogue_with_npc();

    // First conversation: build a menu, pick a topic row, and verify that the
    // rows are gone before its branch line or the next conversation starts.
    dialogue.handle_command("ResetChoice", &[]).expect("reset");
    dialogue.handle_command("ClearChoices", &[]).expect("clear");
    dialogue
        .handle_command("AddChoice", &["1", "tx0001"])
        .expect("topic row");
    dialogue
        .handle_command("AddChoice", &["0", "tx0003"])
        .expect("leave row");
    assert_eq!(
        dialogue.handle_command("GetChoice", &["NPC"]),
        Ok(CommandOutcome::WaitChoice)
    );
    assert_eq!(dialogue.select_choice_declared(1), Ok(0));
    assert_eq!(dialogue.last_choice(), 1);
    assert_eq!(dialogue.choice_count(), 0);
    let view = dialogue.view();
    assert!(view.choices.is_empty());
    assert_eq!(view.selected_row, Some(0));
    assert_eq!(view.selected_choice, Some(1));

    // Branch line and the next conversation's greeting show no stale choices.
    assert_eq!(dialogue.say("as0002", None), Ok(CommandOutcome::WaitSpeech));
    assert!(dialogue.view().choices.is_empty());
    dialogue.skip_speech();
    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    assert!(dialogue.view().choices.is_empty());
    dialogue.skip_speech();

    // Second conversation builds its own menu without a stale first row.
    dialogue
        .handle_command("AddChoice", &["5", "tx0002"])
        .expect("second topic row");
    dialogue
        .handle_command("AddChoice", &["0", "tx0003"])
        .expect("second leave row");
    assert_eq!(
        dialogue.handle_command("GetChoice", &["NPC"]),
        Ok(CommandOutcome::WaitChoice)
    );
    let rows: Vec<(usize, u8, String)> = dialogue
        .view()
        .choices
        .iter()
        .map(|choice| (choice.row, choice.declared_index, choice.text.clone()))
        .collect();
    assert_eq!(
        rows,
        vec![
            (0, 5, "Show Contract".to_owned()),
            (1, 0, "Leave".to_owned())
        ]
    );

    // Choosing Leave sets Choice=0, exits the loop, and clears the rows.
    assert_eq!(dialogue.select_choice_declared(0), Ok(1));
    assert_eq!(dialogue.last_choice(), 0);
    assert!(dialogue.menu_exit());
    assert_eq!(dialogue.choice_count(), 0);
    let view = dialogue.view();
    assert!(view.choices.is_empty());
    assert_eq!(view.selected_row, Some(1));
    assert_eq!(view.selected_choice, Some(0));

    // Cancelling a later menu also removes its rows without changing Choice.
    dialogue
        .handle_command("AddChoice", &["7", "tx0001"])
        .expect("cancel row");
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert!(dialogue.cancel_choice());
    assert_eq!(dialogue.last_choice(), 0);
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());
}

#[test]
fn dialogue_choices_support_sixteen_rows_and_reject_invalid_additions() {
    let mut dialogue = Dialogue::new();
    for index in 0..CHOICE_CAPACITY {
        let key = format!("tx{index:04}");
        dialogue
            .add_choice(index as u8, &key)
            .unwrap_or_else(|err| panic!("row {index}: {err}"));
    }
    assert_eq!(dialogue.choice_count(), 16);
    let err = dialogue.add_choice(99, "tx9999").expect_err("17th row");
    assert_eq!(err, DialogueError::ChoiceListFull { capacity: 16 });
    assert_eq!(dialogue.choice_count(), 16);
    assert!(dialogue.view().choices[15].declared_index == 15);

    // Handle-command path parses the declared index byte.
    dialogue.clear_choices();
    assert_eq!(
        dialogue.handle_command("AddChoice", &["256", "tx0001"]),
        Err(DialogueError::InvalidChoiceIndex { index: 256 })
    );
    assert_eq!(
        dialogue.handle_command("AddChoice", &["-1", "tx0001"]),
        Err(DialogueError::InvalidChoiceIndex { index: -1 })
    );
    assert!(matches!(
        dialogue.handle_command("AddChoice", &["notint", "tx0001"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        dialogue.add_choice(1, "abc"),
        Err(DialogueError::InvalidKey {
            field: "choice text id",
            ..
        })
    ));
    assert!(matches!(
        dialogue.add_choice(1, "toolong1"),
        Err(DialogueError::InvalidKey {
            field: "choice text id",
            ..
        })
    ));
    assert_eq!(dialogue.choice_count(), 0, "failed additions do not append");
    dialogue
        .handle_command("AddChoice", &["255", "tx0001"])
        .expect("bounded declared index");
    assert_eq!(dialogue.view().choices[0].declared_index, 255);
    assert_eq!(dialogue.view().choices[0].text, "tx0001");
}

#[test]
fn dialogue_choice_hit_test_and_selection_helpers() {
    let mut dialogue = dialogue_with_npc();
    dialogue.set_choice_layout(ChoiceLayout {
        first_row_top: 100,
        row_height: 20,
    });
    dialogue.add_choice(7, "tx0001").expect("row 0");
    dialogue.add_choice(8, "tx0002").expect("row 1");
    dialogue.add_choice(9, "tx0003").expect("row 2");

    // Hit testing is disabled outside an active menu.
    assert_eq!(dialogue.hit_test_choice(105), None);
    assert_eq!(dialogue.choice_row_bounds(0), Some((100, 120)));
    assert_eq!(dialogue.choice_row_bounds(3), None);

    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert_eq!(dialogue.hit_test_choice(99), None);
    assert_eq!(dialogue.hit_test_choice(100), Some(0));
    assert_eq!(dialogue.hit_test_choice(119), Some(0));
    assert_eq!(dialogue.hit_test_choice(120), Some(1));
    assert_eq!(dialogue.hit_test_choice(139), Some(1));
    assert_eq!(dialogue.hit_test_choice(140), Some(2));
    assert_eq!(dialogue.hit_test_choice(159), Some(2));
    assert_eq!(dialogue.hit_test_choice(160), None);

    assert_eq!(dialogue.hover_choice_at(125), Some(1));
    let view = dialogue.view();
    assert!(view.choices[1].hovered);
    assert!(!view.choices[0].hovered);
    assert_eq!(dialogue.hover_choice_at(500), None);
    assert!(!dialogue.view().choices[1].hovered);

    assert_eq!(dialogue.click_choice_at(500), Ok(None));
    assert!(dialogue.menu_active());
    assert_eq!(dialogue.click_choice_at(145), Ok(Some(9)));
    assert_eq!(dialogue.last_choice(), 9);
    assert_eq!(dialogue.view().selected_row, Some(2));
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());

    // Invalid row and missing declared index are typed errors. Rebuild the
    // menu rows because resolving the previous menu cleared them.
    dialogue.add_choice(7, "tx0001").expect("row 0");
    dialogue.add_choice(8, "tx0002").expect("row 1");
    dialogue.add_choice(9, "tx0003").expect("row 2");
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert_eq!(
        dialogue.select_choice_row(3),
        Err(DialogueError::InvalidChoiceRow { row: 3, count: 3 })
    );
    assert_eq!(
        dialogue.select_choice_declared(99),
        Err(DialogueError::ChoiceNotFound { index: 99 })
    );
    assert!(
        dialogue.menu_active(),
        "failed selections leave menu active"
    );
    assert_eq!(dialogue.select_choice_declared(7), Ok(0));
    assert_eq!(dialogue.last_choice(), 7);
    assert_eq!(dialogue.choice_count(), 0);
}

fn dialogue_with_npc() -> Dialogue {
    let mut dialogue = ash_dialogue();
    dialogue.register_profile(Profile::new(
        "Mcitizen_Npc",
        "NP",
        Some("NPC.BIN"),
        Some("Npc"),
    ));
    dialogue
        .register_character("NPC", "Mcitizen_Npc")
        .expect("register character");
    dialogue
}

#[test]
fn dialogue_localization_lookup_uses_uni_dictionary_and_literal_fallback() {
    let text = concat!(
        "HEADING LINE\r\n",
        "e_as0001 - Ash Vo: \"Hello there\"\r\n",
        "e_tx0001 \"Leave\"\r\n",
        "e_Ab0001 - Speaker: \"Case Upper\"\r\n",
    );
    let uni = parse_uni(&utf16le_bom(text)).expect("parse synthetic uni");
    let dictionary = TextDictionary::from_uni(&uni, "e");
    assert_eq!(dictionary.lookup("as0001"), Some("Hello there"));
    assert_eq!(dictionary.lookup("AS0001"), Some("Hello there"));
    assert_eq!(dictionary.lookup("e_tx0001"), Some("Leave"));
    assert_eq!(dictionary.lookup("ab0001"), Some("Case Upper"));
    assert_eq!(dictionary.lookup("missing"), None);
    assert!(!dictionary.lookup("as0001").unwrap().contains("Ash Vo"));

    // Selected prefix entries win over English fallback entries.
    let localized = parse_uni(&utf16le_bom(concat!(
        "d_as0001 - \"Bonjour\"\r\n",
        "e_as0001 - \"Hello\"\r\n",
        "e_as0002 - \"Fallback\"\r\n",
    )))
    .expect("parse localized uni");
    let localized = TextDictionary::from_uni(&localized, "d");
    assert_eq!(localized.lookup("as0001"), Some("Bonjour"));
    assert_eq!(localized.lookup("as0002"), Some("Fallback"));

    let mut dialogue = Dialogue::with_dictionary(dictionary);
    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    assert_eq!(dialogue.view().current_text.as_deref(), Some("Hello there"));
    // Speaker text is not taken from the .uni label; no profile means no speaker.
    assert_eq!(dialogue.view().speaker, None);

    // Missing key falls back to the requested key string.
    dialogue.skip();
    assert_eq!(dialogue.say("zz9999", None), Ok(CommandOutcome::WaitSpeech));
    let view = dialogue.view();
    assert_eq!(view.current_text.as_deref(), Some("zz9999"));
    let line = view.current_line.expect("line");
    assert_eq!(line.text_key, "zz9999");

    dialogue.clear_choices();
    dialogue.add_choice(0, "tx9999").expect("fallback choice");
    assert_eq!(dialogue.view().choices[0].text, "tx9999");

    // Absent dictionary also resolves to literal key text.
    let mut empty = Dialogue::new();
    assert_eq!(empty.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    assert_eq!(empty.view().current_text.as_deref(), Some("as0001"));
    empty.clear_choices();
    empty.add_choice(0, "tx0003").expect("literal choice");
    assert_eq!(empty.view().choices[0].text, "tx0003");

    // Dictionary inserted with prefixed keys also normalizes.
    let mut injected = TextDictionary::from_entries([("e_as0002", "Prefixed")]);
    injected.insert("TX0001", "Injected");
    assert_eq!(injected.lookup("as0002"), Some("Prefixed"));
    assert_eq!(injected.lookup("tx0001"), Some("Injected"));

    assert!(is_valid_key("as0001"));
    assert!(!is_valid_key("as000"));
    assert!(!is_valid_key("as-001"));
    assert!(dialogue.say("bad", None).is_err_and(|err| matches!(
        err,
        DialogueError::InvalidKey {
            field: "line id",
            ..
        }
    )));
    assert!(
        dialogue
            .add_choice(0, "goodkey7")
            .is_err_and(|err| matches!(
                err,
                DialogueError::InvalidKey {
                    field: "choice text id",
                    ..
                }
            ))
    );
}

#[test]
fn dialogue_loads_stage1_dictionary_from_synthetic_game_root() {
    let root = temp_dir("root");
    let english = root.join("data").join("lang").join("english");
    fs::create_dir_all(&english).expect("create lang dir");
    fs::write(root.join("data").join("lang.dat"), b"english e\r\n").expect("write lang.dat");
    fs::write(
        english.join("E_Stage1.uni"),
        utf16le_bom("e_as0001 - Ash Vo: \"From disk\"\r\ne_tx0003 \"Leave\"\r\n"),
    )
    .expect("write uni");

    let dictionary = load_stage1_dictionary(&root).expect("load dictionary");
    assert_eq!(dictionary.lookup("as0001"), Some("From disk"));
    assert_eq!(dictionary.lookup("tx0003"), Some("Leave"));
    assert_eq!(dictionary.len(), 2);

    let missing = temp_dir("missing-root");
    assert!(matches!(
        load_stage1_dictionary(&missing),
        Err(DialogueError::Data { .. })
    ));
    fs::remove_dir_all(&root).expect("remove temp root");
    fs::remove_dir_all(&missing).expect("remove temp root");
}

#[test]
fn dialogue_voice_suffix_and_portrait_selection_use_profiles_and_cache() {
    let mut profiles = ProfileRegistry::new();
    profiles.register_profile(Profile::new(
        "Scitizen_Ash",
        "AS",
        Some("ASH.BIN"),
        Some("Ash"),
    ));
    profiles.register_profile(Profile::new(
        "Mcitizen_AllisHam",
        "AH",
        Some("ALLIS.BIN"),
        Some("Allis"),
    ));
    profiles.register_profile(Profile::new(
        "Mbrigand_Wuss",
        "BR",
        Some("BRIGAND1.BIN"),
        Some("Brigand"),
    ));
    profiles
        .register_character("ER_BRIG_2", "Mbrigand_Wuss")
        .expect("map character");

    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "Ash line"),
        ("as0002", "Ash again"),
        ("ah0001", "Allis line"),
        ("Hx0001", "Special layout"),
    ]))
    .with_profiles(profiles);

    let view = dialogue.view();
    assert_eq!(view.portrait, None);
    assert_eq!(view.portrait_slot, DEFAULT_PORTRAIT_SLOT);

    // Line prefix `as` resolves profile short code `AS`.
    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    let view = dialogue.view();
    let line = view.current_line.expect("line");
    assert_eq!(line.speaker.as_deref(), Some("Ash"));
    assert_eq!(line.portrait.as_deref(), Some("ASH.BIN"));
    assert_eq!(line.portrait_slot, PORTRAIT_CACHE_FIRST_SLOT);
    assert_eq!(view.portrait.as_deref(), Some("ASH.BIN"));
    assert_eq!(view.portrait_slot, 0x6d);
    assert_eq!(view.cached_portraits.len(), 1);
    assert_eq!(view.cached_portraits[0].file, "ASH.BIN");

    // Hx line prefix has no profile: default slot and special layout flag.
    assert_eq!(
        dialogue.quick_say("Hx0001", None),
        Ok(CommandOutcome::Completed)
    );
    let view = dialogue.view();
    let line = view.current_line.expect("line");
    assert!(line.hx_layout);
    assert!(view.hx_layout);
    assert_eq!(line.speaker, None);
    assert_eq!(line.portrait, None);
    assert_eq!(line.portrait_slot, DEFAULT_PORTRAIT_SLOT);
    assert_eq!(view.portrait_slot, DEFAULT_PORTRAIT_SLOT);
    assert_eq!(view.portrait, None);
    assert_eq!(view.cached_portraits.len(), 1);

    // Reusing the same portrait keeps the same slot.
    dialogue.skip();
    let _ = dialogue.say("as0002", None).expect("say");
    let view = dialogue.view();
    assert_eq!(view.portrait_slot, 0x6d);
    assert_eq!(view.cached_portraits.len(), 1);

    // Second profile portrait takes slot 0x6e.
    dialogue.skip();
    let _ = dialogue.say("ah0001", None).expect("say");
    assert_eq!(dialogue.view().portrait_slot, 0x6e);
    assert_eq!(dialogue.view().cached_portraits.len(), 2);

    // Explicit filename argument wins and takes slot 0x6f.
    dialogue.skip();
    let _ = dialogue.say("as0001", Some("HAMMER.BIN")).expect("say");
    let view = dialogue.view();
    let line = view.current_line.expect("line");
    assert_eq!(line.portrait.as_deref(), Some("HAMMER.BIN"));
    assert_eq!(line.portrait_slot, 0x6f);
    assert_eq!(line.speaker, None, "filename argument is not a profile");

    // Explicit character ID resolves through character -> profile -> portrait.
    // All three slots are occupied, so the least recently used slot is reused.
    dialogue.skip();
    let _ = dialogue.say("as0001", Some("ER_BRIG_2")).expect("say");
    let view = dialogue.view();
    let line = view.current_line.expect("line");
    assert_eq!(line.portrait.as_deref(), Some("BRIGAND1.BIN"));
    assert_eq!(line.speaker.as_deref(), Some("Brigand"));
    assert_eq!(line.portrait_slot, 0x6d);
    assert_eq!(
        view.cached_portraits
            .iter()
            .map(|slot| (slot.slot, slot.file.as_str()))
            .collect::<Vec<_>>(),
        vec![
            (0x6d, "BRIGAND1.BIN"),
            (0x6e, "ALLIS.BIN"),
            (0x6f, "HAMMER.BIN"),
        ]
    );

    // CachePortrait command behavior is deterministic and case-insensitive.
    let mut cache = Dialogue::new();
    assert_eq!(cache.cache_portrait("ASH.BIN"), Ok(0x6d));
    assert_eq!(cache.cache_portrait("ash.bin"), Ok(0x6d));
    assert_eq!(cache.cache_portrait("A.B16"), Ok(0x6e));
    assert_eq!(cache.cache_portrait("C.bin"), Ok(0x6f));
    assert_eq!(cache.cache_portrait("ASH.BIN"), Ok(0x6d));
    assert_eq!(cache.cache_portrait("D.BIN"), Ok(0x6e));
    let view = cache.view();
    assert_eq!(view.cached_portraits.len(), 3);
    assert_eq!(view.cached_portraits[0].file, "ASH.BIN");
    assert_eq!(view.cached_portraits[1].file, "D.BIN");
    assert_eq!(view.cached_portraits[2].file, "C.bin");

    // ChangeProfilePortrait replaces a profile portrait.
    let mut changed =
        Dialogue::with_dictionary(TextDictionary::from_entries([("Hx0001", "Player line")]));
    changed.register_profile(Profile::new("P", "HX", Some("pc0.bin"), Some("Player")));
    changed
        .change_profile_portrait("P", "PC1.BIN")
        .expect("change portrait");
    assert_eq!(
        changed.profiles().portrait_for_character("P"),
        Some("PC1.BIN")
    );
    let _ = changed.say("Hx0001", None).expect("say");
    let view = changed.view();
    assert_eq!(view.speaker.as_deref(), Some("Player"));
    assert_eq!(view.portrait.as_deref(), Some("PC1.BIN"));
    changed
        .change_profile_portrait("UNKNOWN", "X.BIN")
        .expect("override");
    assert_eq!(
        changed.profiles().portrait_for_character("UNKNOWN"),
        Some("X.BIN")
    );
}

#[test]
fn dialogue_get_choice_updates_portrait_and_caches_profile_or_explicit_file() {
    let mut dialogue = dialogue_with_npc();
    dialogue.add_choice(0, "tx0003").expect("row");
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    let view = dialogue.view();
    assert_eq!(view.portrait.as_deref(), Some("NPC.BIN"));
    assert_eq!(view.portrait_slot, 0x6d);
    assert!(dialogue.cancel_choice());
    assert_eq!(dialogue.choice_count(), 0);

    // Explicit portrait file is cached directly.
    dialogue.add_choice(0, "tx0003").expect("row");
    assert_eq!(
        dialogue.get_choice("NPC", Some("BARTH5.BIN")),
        Ok(CommandOutcome::WaitChoice)
    );
    let view = dialogue.view();
    assert_eq!(view.portrait.as_deref(), Some("BARTH5.BIN"));
    assert_eq!(view.portrait_slot, 0x6e);
    assert_eq!(view.cached_portraits[1].file, "BARTH5.BIN");
    assert!(dialogue.cancel_choice());

    // Known character without a profile uses the original tpage78.bin fallback.
    dialogue
        .register_character("NO_PROFILE", "MissingProfile")
        .expect("map");
    dialogue.add_choice(0, "tx0003").expect("row");
    assert_eq!(
        dialogue.get_choice("NO_PROFILE", None),
        Ok(CommandOutcome::WaitChoice)
    );
    assert_eq!(
        dialogue.view().portrait.as_deref(),
        Some(DEFAULT_CHOICE_PORTRAIT)
    );
    assert_eq!(dialogue.view().portrait_slot, 0x6f);
    assert!(dialogue.cancel_choice());
}

#[test]
fn dialogue_flags_message_queue_and_view_snapshot() {
    let mut dialogue = Dialogue::new();
    let initial = dialogue.view();
    assert!(!initial.widescreen);
    assert!(initial.player_control);
    assert!(!initial.speaking);
    assert!(!initial.menu_active);
    assert!(initial.choices.is_empty());
    assert!(initial.message_queue.is_empty());
    assert!(initial.frozen.is_empty());
    assert!(initial.cached_portraits.is_empty());
    assert_eq!(initial.last_choice, 0);
    assert!(initial.menu_exit);

    assert_eq!(
        dialogue.handle_command("Widescreen", &["TRUE"]),
        Ok(CommandOutcome::Completed)
    );
    assert!(dialogue.view().widescreen);
    assert_eq!(
        dialogue.handle_command("widescreen", &["false"]),
        Ok(CommandOutcome::Completed)
    );
    assert!(!dialogue.view().widescreen);

    assert_eq!(
        dialogue.handle_command("PlayerControl", &["Off"]),
        Ok(CommandOutcome::Completed)
    );
    assert!(!dialogue.view().player_control);
    assert_eq!(
        dialogue.handle_command("PlayerControl", &["on"]),
        Ok(CommandOutcome::Completed)
    );
    assert!(dialogue.view().player_control);

    dialogue
        .handle_command("FreezeC", &["ASH"])
        .expect("freeze");
    dialogue
        .handle_command("FreezeC", &["BARTH"])
        .expect("freeze");
    assert!(dialogue.is_frozen("ash"));
    assert!(dialogue.is_frozen("BARTH"));
    let view = dialogue.view();
    assert_eq!(view.frozen, vec!["ASH".to_owned(), "BARTH".to_owned()]);
    dialogue
        .handle_command("UnFreezeC", &["ash"])
        .expect("unfreeze");
    assert_eq!(dialogue.view().frozen, vec!["BARTH".to_owned()]);
    assert!(!dialogue.is_frozen("ASH"));

    // Message queue capacity and MSG- predicate matching.
    dialogue.post_message("iASH").expect("post");
    assert!(dialogue.matches_message_condition("MSG-iASH"));
    assert!(dialogue.matches_message_condition("msg-iash"));
    assert!(dialogue.matches_message_condition("iASH"));
    assert!(!dialogue.matches_message_condition("MSG-ASH"));
    assert!(!dialogue.matches_message_condition("MSG-iOTHER"));
    assert!(!dialogue.matches_message_condition("MSG-"));

    for index in 0..(MESSAGE_QUEUE_CAPACITY - 1) {
        dialogue
            .post_message(&format!("m_{index:02}"))
            .expect("post within capacity");
    }
    assert_eq!(dialogue.message_queue().len(), MESSAGE_QUEUE_CAPACITY);
    let err = dialogue.post_message("overflow").expect_err("17th message");
    assert_eq!(
        err,
        DialogueError::MessageQueueFull {
            capacity: MESSAGE_QUEUE_CAPACITY
        }
    );
    let view = dialogue.view();
    assert_eq!(view.message_queue.len(), MESSAGE_QUEUE_CAPACITY);
    assert_eq!(view.message_queue[0], "iASH");

    dialogue
        .handle_command("ClearMessageQueue", &[])
        .expect("clear queue");
    assert!(dialogue.view().message_queue.is_empty());
    assert!(!dialogue.matches_message_condition("MSG-iASH"));

    // A queued short topic matches both the literal and the `i<topic>` form.
    dialogue.post_message("ASH").expect("post short topic");
    assert!(dialogue.matches_message_condition("MSG-ASH"));
    assert!(dialogue.matches_message_condition("MSG-iASH"));
    dialogue.clear_message_queue();

    // Snapshot equality is stable and does not advance state.
    let before = dialogue.view();
    assert_eq!(before, dialogue.snapshot());
    assert_eq!(before, dialogue.view());
    assert_eq!(before.tick, 0);
    assert_eq!(before.tick, dialogue.tick_count());
}

#[test]
fn dialogue_errors_are_typed_for_invalid_state_keys_and_arguments() {
    let mut dialogue = dialogue_with_npc();

    assert_eq!(
        command(&mut dialogue, "Dance", &[]),
        Err(DialogueError::UnknownCommand {
            name: "Dance".to_owned()
        })
    );
    assert!(matches!(
        command(&mut dialogue, "Say", &[]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "Say", &["as0001", "a.bin", "extra"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "UUSay", &["x"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "ResetChoice", &["x"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "GetChoice", &[]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "Widescreen", &["maybe"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "PlayerControl", &["maybe"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert_eq!(
        command(&mut dialogue, "FreezeC", &[""]),
        Err(DialogueError::InvalidCharacterId {
            command: "FreezeC".to_owned(),
            value: String::new()
        })
    );
    assert!(matches!(
        command(&mut dialogue, "FreezeC", &["bad id"]),
        Err(DialogueError::InvalidCharacterId { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "CachePortrait", &[""]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "ChangeProfilePortrait", &["P", ""]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "PostMsg", &[""]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    let huge = "x".repeat(256);
    assert!(matches!(
        dialogue.handle_command("PostMsg", &[huge.as_str()]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    let max_len = "x".repeat(255);
    assert_eq!(
        dialogue.handle_command("PostMsg", &[max_len.as_str()]),
        Ok(CommandOutcome::Completed)
    );
    assert!(matches!(
        command(&mut dialogue, "UUComplete", &["P", "notnum"]),
        Err(DialogueError::InvalidArgument { .. })
    ));
    assert!(matches!(
        command(&mut dialogue, "UUComplete", &["P", "-1"]),
        Err(DialogueError::InvalidArgument { .. })
    ));

    // Empty choice list is an invalid GetChoice state.
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Err(DialogueError::EmptyChoiceList)
    );
    assert!(!dialogue.menu_active());

    // Selection helpers reject inactive menu and bad indices.
    assert_eq!(
        dialogue.select_choice_row(0),
        Err(DialogueError::ChoiceMenuNotActive)
    );
    assert_eq!(
        dialogue.select_choice_declared(0),
        Err(DialogueError::ChoiceMenuNotActive)
    );
    assert_eq!(dialogue.click_choice_at(0), Ok(None));

    // Invalid key errors are distinct and contain the field name.
    let err = dialogue.say("abc", None).expect_err("bad key");
    assert_eq!(
        err,
        DialogueError::InvalidKey {
            field: "line id",
            value: "abc".to_owned()
        }
    );
    assert!(err.to_string().contains("6 ASCII"));
    assert!(
        DialogueError::ChoiceListFull { capacity: 16 }
            .to_string()
            .contains("capacity 16")
    );
    assert!(
        DialogueError::InvalidChoiceIndex { index: 999 }
            .to_string()
            .contains("999")
    );
}

#[test]
fn dialogue_uucomplete_waits_for_character_control_action() {
    let mut dialogue = Dialogue::new();
    assert_eq!(
        dialogue.handle_command("UUComplete", &["P"]),
        Ok(CommandOutcome::Completed)
    );

    dialogue.begin_control_action("P").expect("begin");
    assert!(dialogue.has_pending_control("p"));
    assert_eq!(dialogue.pending_control_names(), vec!["p".to_owned()]);
    assert_eq!(
        dialogue.handle_command("UUComplete", &["P"]),
        Ok(CommandOutcome::WaitCharacter {
            char_id: "P".to_owned(),
            timeout_ticks: None,
        })
    );
    assert!(dialogue.complete_control_action("p"));
    assert!(!dialogue.has_pending_control("P"));
    assert_eq!(
        dialogue.handle_command("UUComplete", &["P"]),
        Ok(CommandOutcome::Completed)
    );

    dialogue.begin_control_action("ALLIS").expect("begin");
    assert_eq!(
        dialogue.handle_command("UUComplete", &["ALLIS", "3"]),
        Ok(CommandOutcome::WaitCharacter {
            char_id: "ALLIS".to_owned(),
            timeout_ticks: Some(3),
        })
    );
    dialogue.advance_ticks(2);
    assert!(dialogue.has_pending_control("ALLIS"));
    dialogue.advance_ticks(1);
    assert!(!dialogue.has_pending_control("ALLIS"));
    assert_eq!(
        dialogue.handle_command("UUComplete", &["ALLIS"]),
        Ok(CommandOutcome::Completed)
    );

    dialogue.begin_control_action("P").expect("begin");
    assert_eq!(
        dialogue.handle_command("UUComplete", &["P", "0"]),
        Ok(CommandOutcome::Completed)
    );
    assert!(!dialogue.has_pending_control("P"));

    assert!(matches!(
        dialogue.begin_control_action(""),
        Err(DialogueError::InvalidCharacterId { .. })
    ));
    assert_eq!(
        dialogue.handle_command("UUComplete", &["P", "10"]),
        Ok(CommandOutcome::Completed)
    );
    dialogue.complete_control_action("P");
    dialogue.begin_control_action("B").expect("begin B");
    dialogue.begin_control_action("A").expect("begin A");
    assert_eq!(
        dialogue.pending_control_names(),
        vec!["a".to_owned(), "b".to_owned()]
    );
    dialogue.clear_pending_controls();
    assert!(dialogue.pending_control_names().is_empty());
    assert!(!dialogue.has_pending_control("A"));
    assert_eq!(dialogue.tick_count(), 3);
}

#[test]
fn dialogue_command_registry_matches_script_action_commands() {
    assert_eq!(DIALOGUE_COMMANDS.len(), 18);
    assert!(DIALOGUE_COMMANDS.windows(2).all(|pair| pair[0] < pair[1]));
    assert!(handles_command("Say"));
    assert!(handles_command("quicksay"));
    assert!(!handles_command("Wait"));

    let mut dialogue = Dialogue::new();
    for name in DIALOGUE_COMMANDS {
        assert!(
            commands::is_action_command(name),
            "dialogue command {name} is missing from script action command registry"
        );
        let result = dialogue.handle_command(name, &[]);
        assert!(
            !matches!(result, Err(DialogueError::UnknownCommand { .. })),
            "dialogue command {name} was not recognized: {result:?}"
        );
    }

    // Non-blocking zero-argument commands complete with no arguments.
    let mut dialogue = Dialogue::new();
    for name in [
        "uUsAy",
        "ResetChoice",
        "SetChoiceToExit",
        "ClearChoices",
        "ClearMessageQueue",
    ] {
        assert_eq!(
            dialogue.handle_command(name, &[]),
            Ok(CommandOutcome::Completed),
            "zero-argument command {name}"
        );
    }
}

#[test]
fn dialogue_profile_registry_parses_cinfo_records() {
    let registry = ProfileRegistry::parse_cinfo(concat!(
        "START Scitizen_Ash na0012 ukn099 0 Ash AS ash.bin 0 1 1 1 END\r\n",
        "START Sspider_death spd666 ukn144 1 spiderdeth2 # # 2 0 0 2 END\r\n",
        "not a record\r\n",
    ));
    let ash = registry.profile_for_code("as").expect("ash code");
    assert_eq!(ash.id, "Scitizen_Ash");
    assert_eq!(ash.portrait.as_deref(), Some("ash.bin"));
    assert_eq!(ash.speaker.as_deref(), Some("Ash"));
    assert_eq!(registry.portrait_for_code("AS"), Some("ash.bin"));
    assert_eq!(registry.speaker_for_code("AS"), Some("Ash"));
    assert!(registry.is_known_character("Scitizen_Ash"));
    assert!(!registry.is_known_character("ASH"));
    let spider = registry.profile("Sspider_death").expect("spider");
    assert_eq!(spider.short_code, "");
    assert_eq!(spider.portrait, None);
    assert_eq!(spider.relation, 2);
    assert_eq!(registry.portrait_for_code("#"), None);

    let mut registry = registry;
    registry.register_profile(Profile::new(
        "Test_Rel",
        "TR",
        Some("tr.bin"),
        Some("Tester"),
    ));
    let full = ProfileRegistry::parse_cinfo(
        "START Test_Rel s a b speaker SR port.bin 3 0 0 0 0 0 7 0 0 0 0 42 0 0 END\r\n",
    );
    let parsed = full.profile("Test_Rel").expect("full profile");
    assert_eq!(parsed.relation, 3);
    assert_eq!(parsed.special_death_flag, 7);
    assert_eq!(parsed.change_xp_value, 42);
    assert!(registry.write_change_xp("test_rel", 99));
    assert_eq!(registry.profile("Test_Rel").unwrap().change_xp_value, 99);
    assert_eq!(
        registry.change_xp_values().get("test_rel").copied(),
        Some(99)
    );
    assert!(!registry.write_change_xp("missing", 5));
}

#[test]
fn dialogue_quicksay_overwrites_active_line_and_resets_voice_part() {
    let mut parts = VoicePartMap::new();
    parts.insert("as0001", 3).expect("parts");
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "First line"),
        ("as0002", "Second line"),
        ("as0003", "Third line"),
    ]))
    .with_voice_parts(parts);

    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::WaitSpeech));
    // "First line" (10 chars) over 3 parts => part 0 has 4 chars = 4 ticks.
    dialogue.advance_ticks(4);
    let advanced = dialogue.view();
    assert_eq!(advanced.current_line.as_ref().unwrap().voice_part, 'b');
    assert_eq!(advanced.current_line.as_ref().unwrap().part_index, 1);

    // QuickSay overwrites the active line and resets voice part to 'a'.
    assert_eq!(
        dialogue.quick_say("as0002", None),
        Ok(CommandOutcome::Completed)
    );
    let view = dialogue.view();
    let line = view.current_line.as_ref().expect("active line");
    assert_eq!(line.id, "as0002");
    assert_eq!(line.voice_part, 'a');
    assert_eq!(line.part_index, 0);
    assert_eq!(line.part_elapsed_ticks, 0);
    assert_eq!(line.voice_file, "as0002a.wav");
    assert!(line.important);

    // UnimportantSay is dropped while speaking without mutating state.
    let before = dialogue.view();
    assert_eq!(
        dialogue.unimportant_say("as0003", None),
        Ok(CommandOutcome::Dropped)
    );
    assert_eq!(dialogue.view(), before);

    // Say overwrites as an important line.
    assert_eq!(dialogue.say("as0003", None), Ok(CommandOutcome::WaitSpeech));
    assert_eq!(dialogue.view().current_text.as_deref(), Some("Third line"));
}

#[test]
fn dialogue_skip_and_abort_flags_follow_frame_set_clear_rules() {
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "First line"),
        ("as0002", "Second line"),
    ]));
    assert!(!dialogue.skip_flag());
    assert!(!dialogue.abort_flag());

    // Skip flag set while mode != 0 stays set across frames until mode == 0.
    dialogue.set_skip_flag(true);
    assert!(dialogue.skip_flag());
    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::Completed));
    assert_eq!(
        dialogue.quick_say("as0002", None),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(
        dialogue.unimportant_say("as0001", None),
        Ok(CommandOutcome::Dropped)
    );
    assert!(!dialogue.is_speaking());
    dialogue.update_input_flags(1, false, false);
    assert!(dialogue.skip_flag(), "skip clears only when mode == 0");
    dialogue.update_input_flags(0, false, false);
    assert!(!dialogue.skip_flag());
    assert_eq!(dialogue.say("as0001", None), Ok(CommandOutcome::WaitSpeech));

    // Abort flag clears speaking and blocks new lines until cleared.
    dialogue.update_input_flags(1, false, true);
    assert!(dialogue.abort_flag());
    assert!(!dialogue.is_speaking());
    assert!(dialogue.view().current_line.is_none());
    assert_eq!(dialogue.say("as0002", None), Ok(CommandOutcome::Completed));
    assert!(!dialogue.is_speaking());
    assert_eq!(dialogue.say("as0002", None), Ok(CommandOutcome::Completed));
    dialogue.update_input_flags(0, true, true);
    assert!(!dialogue.abort_flag() && !dialogue.skip_flag());
    assert_eq!(dialogue.say("as0002", None), Ok(CommandOutcome::WaitSpeech));

    // Mode != 0 with neither key held preserves existing flags.
    dialogue.update_input_flags(1, true, false);
    assert!(dialogue.skip_flag());
    dialogue.update_input_flags(1, false, false);
    assert!(dialogue.skip_flag());
    dialogue.clear_interrupt_flags();
    assert!(!dialogue.skip_flag() && !dialogue.abort_flag());
}

fn add_two_test_choice_rows(dialogue: &mut Dialogue) {
    dialogue.add_choice(5, "tx0001").expect("row 0");
    dialogue.add_choice(8, "tx0002").expect("row 1");
}

#[test]
fn dialogue_choice_mouse_only_default_skip_abort_and_over_16_safe_error() {
    let mut dialogue = dialogue_with_npc();
    add_two_test_choice_rows(&mut dialogue);
    dialogue.set_choice_layout(ChoiceLayout {
        first_row_top: 100,
        row_height: 20,
    });

    // Mouse-only default: ticks do not select a row until a mouse click.
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    dialogue.advance_ticks(5);
    assert!(dialogue.menu_active());
    assert_eq!(dialogue.view().selected_row, None);
    assert_eq!(dialogue.last_choice(), 0);
    assert_eq!(dialogue.click_choice_at(125), Ok(Some(8)));
    assert_eq!(dialogue.last_choice(), 8);
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());

    // Skip held while menu active forces Choice = 0 and closes the menu.
    dialogue.reset_choice();
    add_two_test_choice_rows(&mut dialogue);
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    dialogue.update_input_flags(1, true, false);
    assert!(dialogue.skip_flag());
    assert_eq!(dialogue.last_choice(), 0);
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());
    dialogue.update_input_flags(0, false, false);

    // Abort held while menu active also resolves with 0.
    dialogue.reset_choice();
    add_two_test_choice_rows(&mut dialogue);
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::WaitChoice)
    );
    dialogue.update_input_flags(1, false, true);
    assert_eq!(dialogue.last_choice(), 0);
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());
    assert!(
        !dialogue.abort_flag(),
        "abort flag is not set while menu active"
    );

    // GetChoice entry clears abort and forces result 0 on skip/abort.
    dialogue.add_choice(9, "tx0003").expect("row");
    dialogue.set_abort_flag(true);
    dialogue.reset_choice();
    assert_eq!(dialogue.last_choice(), -1);
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(dialogue.last_choice(), 0);
    assert!(!dialogue.menu_active());
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());
    assert!(!dialogue.abort_flag());
    dialogue.add_choice(9, "tx0003").expect("row");
    dialogue.set_skip_flag(true);
    dialogue.reset_choice();
    assert_eq!(
        dialogue.get_choice("NPC", None),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(dialogue.last_choice(), 0);
    assert_eq!(dialogue.choice_count(), 0);
    assert!(dialogue.view().choices.is_empty());
    assert!(dialogue.skip_flag());
    dialogue.clear_interrupt_flags();

    // 17th AddChoice through the command path returns a safe error, no panic.
    dialogue.clear_choices();
    for index in 0..CHOICE_CAPACITY {
        dialogue
            .add_choice(index as u8, "tx0001")
            .expect("row within capacity");
    }
    assert_eq!(dialogue.choice_count(), CHOICE_CAPACITY);
    assert_eq!(
        dialogue.handle_command("AddChoice", &["99", "tx0002"]),
        Err(DialogueError::ChoiceListFull { capacity: 16 })
    );
    assert_eq!(dialogue.choice_count(), CHOICE_CAPACITY);
    assert_eq!(dialogue.view().choices[15].declared_index, 15);
}
