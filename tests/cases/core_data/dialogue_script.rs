use std::collections::VecDeque;

use opensoulbringer::dialogue::{
    CommandOutcome, Dialogue, Profile, TextDictionary, handles_command,
};
use opensoulbringer::script::parser::parse_script;
use opensoulbringer::script::{ScriptHost, ScriptVM, Value, VmError};

struct DialogueHost {
    dialogue: Dialogue,
    selections: VecDeque<u8>,
    transcript: Vec<String>,
    menu_rows: Vec<Vec<u8>>,
}

impl DialogueHost {
    fn new(dialogue: Dialogue, selections: &[u8]) -> Self {
        Self {
            dialogue,
            selections: selections.iter().copied().collect(),
            transcript: Vec::new(),
            menu_rows: Vec::new(),
        }
    }
}

impl ScriptHost for DialogueHost {
    fn predicate(&mut self, atom: &str) -> Result<bool, VmError> {
        let lower = atom.to_ascii_lowercase();
        if lower == "speaking" {
            return Ok(self.dialogue.is_speaking());
        }
        if lower == "menuexit" {
            return Ok(self.dialogue.menu_exit());
        }
        if lower.starts_with("msg-") {
            return Ok(self.dialogue.matches_message_condition(atom));
        }
        Ok(false)
    }

    fn action(&mut self, command: &str, args: &[Value]) -> Result<(), VmError> {
        if command.eq_ignore_ascii_case("wait") {
            let ticks = args.first().and_then(Value::as_int).unwrap_or(1).max(1) as u64;
            self.dialogue.advance_ticks(ticks.min(100));
            return Ok(());
        }
        if !handles_command(command) {
            return Ok(());
        }

        let text_args: Vec<String> = args
            .iter()
            .map(|value| match value {
                Value::Word(text) | Value::Text(text) => text.clone(),
                Value::Int(int) => int.to_string(),
            })
            .collect();
        let arg_refs: Vec<&str> = text_args.iter().map(String::as_str).collect();
        let outcome = self
            .dialogue
            .handle_command(command, &arg_refs)
            .map_err(|err| VmError::new(0, Some(command), err.to_string()))?;

        let lower = command.to_ascii_lowercase();
        if (lower == "say" || lower == "quicksay" || lower == "unimportantsay")
            && outcome != CommandOutcome::Dropped
            && self.dialogue.is_speaking()
        {
            self.transcript.push(
                self.dialogue
                    .view()
                    .current_line
                    .map(|line| line.id)
                    .unwrap_or_default(),
            );
        }

        match outcome {
            CommandOutcome::Completed | CommandOutcome::Dropped => {}
            CommandOutcome::WaitSpeech => {
                let mut guard = 0usize;
                while self.dialogue.is_speaking() {
                    self.dialogue.tick();
                    guard += 1;
                    if guard > 100_000 {
                        return Err(VmError::new(0, Some(command), "speech never ended"));
                    }
                }
            }
            CommandOutcome::WaitChoice => {
                self.menu_rows.push(
                    self.dialogue
                        .view()
                        .choices
                        .iter()
                        .map(|choice| choice.declared_index)
                        .collect(),
                );
                let declared = self.selections.pop_front().unwrap_or(0);
                self.dialogue
                    .select_choice_declared(declared)
                    .map_err(|err| VmError::new(0, Some(command), err.to_string()))?;
            }
            CommandOutcome::WaitCharacter {
                char_id,
                timeout_ticks,
            } => match timeout_ticks {
                Some(ticks) => {
                    self.dialogue.advance_ticks(ticks);
                }
                None => {
                    self.dialogue.complete_control_action(&char_id);
                }
            },
        }
        Ok(())
    }

    fn last_choice(&self) -> i64 {
        i64::from(self.dialogue.last_choice())
    }
}

fn dialogue_fixture() -> Dialogue {
    let mut dialogue = Dialogue::with_dictionary(TextDictionary::from_entries([
        ("as0001", "Hello"),
        ("as0002", "Topic reply"),
        ("as0003", "Leave reply"),
        ("tx0001", "The Guild"),
        ("tx0003", "Leave"),
    ]));
    dialogue.register_profile(Profile::new(
        "Scitizen_Ash",
        "AS",
        Some("ASH.BIN"),
        Some("Ash"),
    ));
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

const TALK_SCRIPT: &str = "\
SETUP
END

VIG TalkToNpc MSG-iNPC
\tWidescreen TRUE
\tSay as0001
\tResetChoice
\tWHILE !MenuExit
\t\tClearChoices
\t\tAddChoice 1 tx0001
\t\tAddChoice 0 tx0003
\t\tGetChoice NPC
\t\tSWITCH Choice
\t\t\tCASE 1
\t\t\t\tAdd co_TOPIC
\t\t\t\tSay as0002
\t\t\t\tSetChoiceToExit
\t\t\tCASE 0
\t\t\t\tSay as0003
\t\tENDSWITCH
\tENDWHILE
\tWidescreen FALSE
END
";

fn run_talk(selection: u8) -> (DialogueHost, ScriptVM) {
    let script = parse_script(TALK_SCRIPT).expect("talk script parses");
    let mut host = DialogueHost::new(dialogue_fixture(), &[selection]);
    host.dialogue
        .post_message("iNPC")
        .expect("post interaction message");
    let mut vm = ScriptVM::new();
    vm.register_script(&script);
    let ran = vm.run_vig("TalkToNpc", &mut host).expect("run talk vig");
    assert!(ran);
    (host, vm)
}

#[test]
fn dialogue_script_talk_flow_selects_declared_index_and_exits_loop() {
    let (host, vm) = run_talk(1);
    assert_eq!(host.transcript, vec!["as0001", "as0002"]);
    assert!(vm.variables().contains_key("co_topic"));
    assert_eq!(host.dialogue.last_choice(), 0, "SetChoiceToExit sets 0");
    assert!(host.dialogue.menu_exit());
    assert!(!host.dialogue.widescreen());
    let view = host.dialogue.view();
    assert!(!view.menu_active);
    assert_eq!(view.selected_row, Some(0));
    assert_eq!(view.selected_choice, Some(1));
    // GetChoice cached NPC.BIN in 0x6e, then Say as0002 resolved prefix `as`
    // back to Ash's cached portrait in slot 0x6d.
    assert_eq!(view.portrait.as_deref(), Some("ASH.BIN"));
    assert_eq!(view.portrait_slot, 0x6d);
    assert_eq!(view.cached_portraits.len(), 2);
    assert_eq!(view.cached_portraits[1].file, "NPC.BIN");
    assert!(host.selections.is_empty());
}

#[test]
fn dialogue_script_talk_flow_exit_choice_ends_loop_via_menuexit() {
    let (host, vm) = run_talk(0);
    assert_eq!(host.transcript, vec!["as0001", "as0003"]);
    assert!(!vm.variables().contains_key("co_topic"));
    assert_eq!(host.dialogue.last_choice(), 0);
    assert!(host.dialogue.menu_exit());
    assert!(!host.dialogue.widescreen());
    let view = host.dialogue.view();
    assert_eq!(view.selected_row, Some(1));
    assert_eq!(view.selected_choice, Some(0));
    assert_eq!(
        host.dialogue.choice_count(),
        0,
        "resolved menu rows do not leak after the conversation"
    );
    assert!(view.choices.is_empty());
    assert_eq!(host.menu_rows, vec![vec![1, 0]]);
}

#[test]
fn dialogue_script_ask_again_loop_rebuilds_clean_menus_without_stale_rows() {
    let script = parse_script(
        "SETUP\nEND\n\n\
         VIG TalkLoop MSG-iNPC\n\
         \tResetChoice\n\
         \tWHILE !MenuExit\n\
         \t\tClearChoices\n\
         \t\tAddChoice 1 tx0001\n\
         \t\tAddChoice 0 tx0003\n\
         \t\tGetChoice NPC\n\
         \t\tSWITCH Choice\n\
         \t\t\tCASE 1\n\
         \t\t\t\tSay as0002\n\
         \t\t\tCASE 0\n\
         \t\t\t\tSay as0003\n\
         \t\tENDSWITCH\n\
         \tENDWHILE\n\
         END\n",
    )
    .expect("ask-again script parses");
    let mut host = DialogueHost::new(dialogue_fixture(), &[1, 0]);
    host.dialogue
        .post_message("iNPC")
        .expect("post interaction message");
    let mut vm = ScriptVM::new();
    vm.register_script(&script);
    assert!(
        vm.run_vig("TalkLoop", &mut host)
            .expect("run ask-again vig")
    );
    assert_eq!(host.transcript, vec!["as0002", "as0003"]);
    assert_eq!(host.menu_rows, vec![vec![1, 0], vec![1, 0]]);
    assert_eq!(host.dialogue.last_choice(), 0);
    assert!(host.dialogue.menu_exit());
    assert_eq!(host.dialogue.choice_count(), 0);
    assert!(host.dialogue.view().choices.is_empty());
    assert!(host.selections.is_empty());
}

#[test]
fn dialogue_script_quicksay_speaking_predicate_wait_and_uusay() {
    let script = parse_script(
        "VIG IdleTalk FALSE\n\
         \tQuickSay as0001\n\
         \tWHILE SPEAKING\n\
         \t\tWait 1\n\
         \tENDWHILE\n\
         \tUUSay\n\
         \tUnimportantSay as0002\n\
         \tUUSay\n\
         END\n",
    )
    .expect("idle script parses");
    let mut host = DialogueHost::new(dialogue_fixture(), &[]);
    let mut vm = ScriptVM::new();
    vm.register_script(&script);
    assert_eq!(vm.run_vig("IdleTalk", &mut host), Ok(true));
    // "Hello" is 5 characters, and each Wait 1 advances one dialogue tick.
    assert_eq!(host.dialogue.tick_count(), 5 + 11);
    assert!(!host.dialogue.is_speaking());
    assert_eq!(host.transcript, vec!["as0001", "as0002"]);
}

#[test]
fn dialogue_script_command_outcomes_can_be_observed_without_auto_completion() {
    // Direct handle_command use matches the ScriptHost integration path.
    let mut dialogue = dialogue_fixture();
    assert_eq!(
        dialogue.handle_command("SimulateUnknown", &[]),
        Err(opensoulbringer::dialogue::DialogueError::UnknownCommand {
            name: "SimulateUnknown".to_owned()
        })
    );
    assert_eq!(
        dialogue.handle_command("Say", &["as0001"]),
        Ok(CommandOutcome::WaitSpeech)
    );
    assert_eq!(
        dialogue.handle_command("UUSay", &[]),
        Ok(CommandOutcome::WaitSpeech)
    );
    dialogue.advance_ticks(5);
    assert_eq!(
        dialogue.handle_command("UUSay", &[]),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(
        dialogue.handle_command("QuickSay", &["as0001"]),
        Ok(CommandOutcome::Completed)
    );
    assert_eq!(
        dialogue.handle_command("UnimportantSay", &["as0002"]),
        Ok(CommandOutcome::Dropped)
    );
}
