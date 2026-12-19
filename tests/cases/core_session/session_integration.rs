use std::fs;

use crate::common::Fixture;
use opensoulbringer::dialogue::TextDictionary;
use opensoulbringer::inventory::EQUIP_SLOT_HEAD;
use opensoulbringer::script::parser::parse_script;
use opensoulbringer::script::{ScriptHost, ScriptVM, Value, VmError};
use opensoulbringer::session::{
    GameSession, SessionConfig, SessionError, SessionEvent, SessionInventorySnapshot,
};

fn obj_line(
    bucket: u8,
    id: &str,
    class: u16,
    durability: i32,
    weight: i32,
    value: i32,
    max_stack: u8,
    body_slot: u8,
    armor_rating: i32,
) -> String {
    let mut tokens = vec!["0".to_string(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = "na0001".to_owned();
    tokens[3] = "ude999".to_owned();
    tokens[4] = "0".to_owned();
    tokens[5] = "0".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("{id}_icon");
    tokens[9] = format!("{id}_model");
    tokens[10] = "de0001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = weight.to_string();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[31] = "25".to_owned();
    tokens[32] = body_slot.to_string();
    tokens[33] = "0".to_owned();
    tokens[36] = armor_rating.to_string();
    tokens[37] = "1.0".to_owned();
    tokens[38] = "0.6".to_owned();
    tokens[39] = "0.2".to_owned();
    tokens[121] = "0".to_owned();
    tokens[122] = "0".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

fn write_synthetic_data(fixture: &Fixture) {
    let obj = [
        obj_line(1, "apple", 2, 100, 1, 3, 10, 0, 0),
        obj_line(6, "helm", 0, 1200, 3, 12, 1, 6, 10),
    ]
    .join("\n");
    fixture.write_text("data/obj.dat", &obj);
    let script = r#"
SETUP
    Add gg_setup_ran
    AddCharacter P P
    Set gg_counter 5
    AwardOb P apple "Apple"
END

VIG TalkToNpc MSG-iNPC
    Widescreen TRUE
    Say as0001
    ResetChoice
    WHILE !MenuExit
        ClearChoices
        AddChoice 1 tx0001
        AddChoice 0 tx0003
        GetChoice NPC
        SWITCH Choice
            CASE 1
                Add co_TOPIC
                Say as0002
                SetChoiceToExit
            CASE 0
                Say as0003
        ENDSWITCH
    ENDWHILE
    Widescreen FALSE
    ClearChoices
    ClearMessageQueue
END

VIG TimedPulse ONESEC && !gg_pulsed
    Add gg_pulsed
    AddTo gg_counter 2
END
"#;
    fixture.write_text("data/script/demo.s", script);
}

fn session_config(fixture: &Fixture, seed: u64) -> SessionConfig {
    SessionConfig::new(&fixture.root).with_seed(seed)
}

fn configured_session(fixture: &Fixture, seed: u64) -> GameSession {
    write_synthetic_data(fixture);
    let mut session = GameSession::new(session_config(fixture, seed)).expect("session");
    session
        .dialogue_mut()
        .set_dictionary(TextDictionary::from_entries([
            ("as0001", "Hello"),
            ("as0002", "Topic reply"),
            ("as0003", "Leave reply"),
            ("tx0001", "The Guild"),
            ("tx0003", "Leave"),
        ]));
    session
        .dialogue_mut()
        .profiles_mut()
        .register_character("NPC", "Tcitizen_Npc")
        .expect("register NPC profile");
    session
}

fn active_item_by_object_id(
    session: &GameSession,
    object_id: &str,
) -> Option<opensoulbringer::inventory::ItemId> {
    session.items().iter_active().find_map(|(id, instance)| {
        let def = session.item_db().get(instance.def_ref)?;
        def.id.eq_ignore_ascii_case(object_id).then_some(id)
    })
}

fn advance_until_menu(session: &mut GameSession) {
    let mut guard = 0usize;
    while !session.dialogue().menu_active() {
        session.tick();
        guard += 1;
        assert!(guard < 100, "choice menu did not appear");
    }
}

fn advance_until_job_done(session: &mut GameSession) {
    let mut guard = 0usize;
    while session.game_snapshot().scripts.pending_job.is_some() {
        session.tick();
        guard += 1;
        assert!(guard < 200, "script job did not finish");
    }
}

fn run_talk_scenario(session: &mut GameSession, declared: u8) {
    session
        .post_message("iNPC")
        .expect("post interaction message");
    session.tick();
    assert!(session.dialogue().is_speaking(), "Say starts speech");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(opensoulbringer::session::PendingWaitSnapshot::Speech)
    );
    advance_until_menu(session);
    assert_eq!(session.dialogue().choice_count(), 2);
    let view = session.dialogue_view();
    assert_eq!(view.choices[0].declared_index, 1);
    assert_eq!(view.choices[0].text, "The Guild");
    assert_eq!(view.choices[1].declared_index, 0);
    assert_eq!(view.choices[1].text, "Leave");
    session.choose_declared(declared).expect("choose declared");
    assert_eq!(session.dialogue().last_choice(), i32::from(declared));
    advance_until_job_done(session);
}

#[test]
fn session_setup_vig_dialogue_choice_item_save_and_reload_round_trip() {
    let fixture = Fixture::new();
    let mut session = configured_session(&fixture, 42);
    assert_eq!(session.script_count(), 1);
    assert_eq!(session.script_parse_issue_count(), 0);
    assert_eq!(session.script_errors().len(), 0);

    session.load_map("demo").expect("load demo");
    assert_eq!(session.map().expect("map").dimensions(), (5, 5));
    assert!(session.entities().find_character_by_name("P").is_some());
    assert!(session.entities().object_count() > 0);
    assert_eq!(session.entities().door_count(), 2);
    assert_eq!(session.flag("gg_setup_ran"), Some(0));
    assert_eq!(session.flag("gg_counter"), Some(5));
    assert_eq!(
        session
            .entities()
            .definition("P")
            .map(|def| def.script_id.as_str()),
        Some("P")
    );
    let apple = active_item_by_object_id(&session, "apple").expect("apple awarded");
    assert_eq!(
        session
            .items()
            .get_active(apple)
            .expect("apple active")
            .stack_count,
        1
    );
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .slot(0)
            .expect("slot 0"),
        Some(apple)
    );

    run_talk_scenario(&mut session, 1);
    assert_eq!(session.flag("co_TOPIC"), Some(0));
    assert_eq!(session.dialogue().last_choice(), 0);
    assert!(session.dialogue().menu_exit());
    assert!(!session.dialogue().widescreen());
    assert_eq!(session.dialogue().choice_count(), 0);
    assert!(session.dialogue().message_queue().is_empty());
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        None,
        "dialogue waits resume through ticks"
    );

    let mut guard = 0usize;
    while session.flag("gg_pulsed").is_none() {
        session.tick();
        guard += 1;
        assert!(guard < 50, "ONESEC VIG did not fire");
    }
    assert_eq!(session.flag("gg_counter"), Some(7));

    session
        .execute_action("AwardOb", &["P", "helm", "Helm"])
        .expect("award helm");
    let helm = active_item_by_object_id(&session, "helm").expect("helm item");
    let outcome = session.equip_item("P", helm).expect("equip helm");
    assert_eq!(outcome.slot, EQUIP_SLOT_HEAD);
    let inventory = session.character_inventory("P").expect("P inventory");
    assert_eq!(inventory.equipment.slots[EQUIP_SLOT_HEAD], Some(helm));
    assert!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .contains(helm)
    );

    // Dialogue state is transient; reset it before comparing persistent state.
    session.take_pending_events();
    session.reset_dialogue_transient();
    let before = session.game_snapshot().persistent_snapshot();
    assert_eq!(before.save.area.as_deref(), Some("demo"));
    assert_eq!(before.save.item_slots, 2);
    assert_eq!(before.save.character_count, 1);
    assert_eq!(before.save.door_count, 2);
    assert_eq!(before.save.last_teleport, "");

    let save_dir = fixture.path("manual_save");
    session.save_to_path(&save_dir).expect("save to path");
    assert!(save_dir.join("s_main.sav").is_file());
    assert!(save_dir.join("s_script.sav").is_file());
    assert!(save_dir.join("s_ai.sav").is_file());

    let mut reloaded =
        GameSession::new(session_config(&fixture, 999)).expect("fresh session for reload");
    reloaded.load_from_path(&save_dir).expect("load from path");
    assert_eq!(reloaded.map().expect("map").entry().level, "demo");
    assert_eq!(reloaded.items().len(), 2);
    assert_eq!(
        reloaded
            .entities()
            .find_character_by_name("P")
            .expect("P restored")
            .script_id,
        "P"
    );
    assert_eq!(reloaded.entities().door_count(), 2);
    assert_eq!(reloaded.flag("co_TOPIC"), Some(0));
    assert_eq!(reloaded.flag("gg_counter"), Some(7));
    let reloaded_inv = reloaded
        .character_inventory("P")
        .expect("P inventory restored");
    let reloaded_helm = active_item_by_object_id(&reloaded, "helm").expect("helm restored");
    assert_eq!(
        reloaded_inv.equipment.slots[EQUIP_SLOT_HEAD],
        Some(reloaded_helm)
    );

    let after = reloaded.game_snapshot().persistent_snapshot();
    assert_eq!(before, after, "reloaded persistent snapshot must match");
}

#[test]
fn session_tick_flow_is_deterministic_for_same_seed_and_inputs() {
    let fixture = Fixture::new();
    let mut a = configured_session(&fixture, 1234);
    let mut b = configured_session(&fixture, 1234);
    let mut c = configured_session(&fixture, 5678);
    for session in [&mut a, &mut b, &mut c] {
        session.load_map("demo").expect("load demo");
    }
    for session in [&mut a, &mut b] {
        run_talk_scenario(session, 0);
        session.advance_ticks(25);
    }
    let snap_a = a.game_snapshot();
    let snap_b = b.game_snapshot();
    assert_eq!(snap_a.persistent_snapshot(), snap_b.persistent_snapshot());
    assert_eq!(snap_a, snap_b);
    c.advance_ticks(1);
    assert_ne!(a.rng_state(), c.rng_state());

    // Direct host checks for RNG, choice and message behavior.
    assert_eq!(snap_a.flags.get("co_topic"), None);
    assert!(snap_a.dialogue.menu_exit);
}

#[test]
fn session_errors_cover_missing_and_bad_scripts_maps_entities_items_and_commands() {
    let fixture = Fixture::new();
    write_synthetic_data(&fixture);
    let mut session = GameSession::new(session_config(&fixture, 1)).expect("session");

    let err = session.load_map("no_such_map").expect_err("missing map");
    assert!(matches!(err, SessionError::Map(_)));
    assert!(session.world().is_none());

    assert!(matches!(
        session.load_script_file("no_such_script.s"),
        Err(SessionError::MissingScript { .. })
    ));
    assert!(matches!(
        session.load_script_source("bad.s", "SETUP\nIF ((\nEND\n"),
        Err(SessionError::BadScript { .. })
    ));
    assert!(matches!(
        session.execute_action("AwardOb", &["P", "missing_item", "X"]),
        Err(SessionError::MissingItem { .. })
    ));
    assert!(matches!(
        session.execute_action("SetHP", &["Ghost", "10"]),
        Err(SessionError::Entity(_))
    ));
    assert!(matches!(
        session.execute_action("ClearPCModel", &[]),
        Err(SessionError::UnsupportedCommand { .. })
    ));
    assert!(matches!(
        session.equip_item("Ghost", opensoulbringer::inventory::ItemId(0)),
        Err(SessionError::MissingEntity { .. })
    ));

    let missing_save = fixture.path("save_missing");
    assert!(matches!(
        session.load_from_path(&missing_save),
        Err(SessionError::Save(_))
    ));

    // Bad script on scan fails strict session creation.
    fixture.write_text("data/script/broken.s", "SETUP\nIF (\nEND\n");
    let err = GameSession::new(session_config(&fixture, 1)).expect_err("bad script");
    assert!(matches!(err, SessionError::BadScript { .. }));
    assert!(err.to_string().contains("broken.s"));
}

#[test]
fn session_unsupported_action_is_recorded_as_script_error() {
    let fixture = Fixture::new();
    write_synthetic_data(&fixture);
    let mut session = GameSession::new(session_config(&fixture, 3)).expect("session");
    session
        .load_script_source("unsupported.s", "VIG BadVig FALSE\n ClearPCModel\nEND\n")
        .expect("load script");
    let err = session
        .run_vig_now("BadVig")
        .expect_err("unsupported command must fail");
    assert!(matches!(err, SessionError::Script(_)));
    assert_eq!(session.script_errors().len(), 1);
    let record = &session.script_errors()[0];
    assert_eq!(record.command.as_deref(), Some("clearpcmodel"));
    assert!(record.message.to_lowercase().contains("unsupported"));
}

#[test]
fn session_execute_action_dialogue_waits_advance_with_input_and_ticks() {
    let fixture = Fixture::new();
    let mut session = configured_session(&fixture, 5);
    session.load_map("demo").expect("load map");
    session
        .execute_action("Say", &["as0001"])
        .expect("Say accepted");
    assert_eq!(
        session.game_snapshot().scripts.pending_wait,
        Some(opensoulbringer::session::PendingWaitSnapshot::Speech)
    );
    // The dialogue module itself advances on session ticks.
    let mut guard = 0usize;
    while session.dialogue().is_speaking() {
        session.tick();
        guard += 1;
        assert!(guard < 20);
    }
    session
        .execute_action("ResetChoice", &[])
        .expect("reset choice");
    session
        .execute_action("AddChoice", &["1", "tx0001"])
        .expect("add choice 1");
    session
        .execute_action("AddChoice", &["0", "tx0003"])
        .expect("add choice 0");
    session
        .execute_action("GetChoice", &["NPC"])
        .expect("get choice");
    assert!(session.dialogue().menu_active());
    session.choose(1).expect("choose row 1");
    assert_eq!(session.dialogue().last_choice(), 0);
    assert!(!session.dialogue().menu_active());
}

#[test]
fn session_dialogue_choice_rows_do_not_leak_across_resolved_menus_or_conversations() {
    let fixture = Fixture::new();
    let mut session = configured_session(&fixture, 13);
    session.load_map("demo").expect("load map");

    // First conversation menu.
    session
        .execute_action("ResetChoice", &[])
        .expect("reset choice");
    session
        .execute_action("AddChoice", &["1", "tx0001"])
        .expect("add topic row");
    session
        .execute_action("AddChoice", &["0", "tx0003"])
        .expect("add leave row");
    session
        .execute_action("GetChoice", &["NPC"])
        .expect("get choice");
    assert!(session.dialogue().menu_active());
    assert_eq!(session.dialogue_view().choices.len(), 2);
    session.choose(0).expect("pick topic row");
    assert_eq!(session.dialogue().last_choice(), 1);
    assert_eq!(session.dialogue().choice_count(), 0);
    assert!(session.dialogue_view().choices.is_empty());

    // The picked branch line and a later conversation line show no rows.
    session
        .execute_action("Say", &["as0002"])
        .expect("branch line");
    assert!(session.dialogue_view().choices.is_empty());
    while session.dialogue().is_speaking() {
        session.tick();
    }
    session
        .execute_action("Say", &["as0001"])
        .expect("greeting line");
    assert!(session.dialogue_view().choices.is_empty());
    while session.dialogue().is_speaking() {
        session.tick();
    }

    // A second menu built without explicit ClearChoices only has its own rows.
    session
        .execute_action("AddChoice", &["4", "tx0001"])
        .expect("second topic row");
    session
        .execute_action("AddChoice", &["0", "tx0003"])
        .expect("second leave row");
    session
        .execute_action("GetChoice", &["NPC"])
        .expect("second get choice");
    let rows: Vec<(usize, u8)> = session
        .dialogue_view()
        .choices
        .iter()
        .map(|choice| (choice.row, choice.declared_index))
        .collect();
    assert_eq!(rows, vec![(0, 4), (1, 0)]);
    session.choose_declared(0).expect("choose Leave");
    assert_eq!(session.dialogue().last_choice(), 0);
    assert!(session.dialogue().menu_exit());
    assert_eq!(session.dialogue().choice_count(), 0);
    assert!(session.dialogue_view().choices.is_empty());
}

#[test]
fn session_slot_helpers_write_save_paths_and_metadata() {
    let fixture = Fixture::new();
    let mut session = configured_session(&fixture, 9);
    session.load_map("demo").expect("load map");
    session
        .execute_action("AwardOb", &["P", "helm", "Helm"])
        .expect("award helm");
    let paths = session
        .save_slot_with_metadata(0, "Slot Zero", 12, 123_456)
        .expect("save slot");
    assert!(paths.slot_dir.ends_with("save0"));
    assert!(paths.main.is_file());
    assert!(paths.script.is_file());
    assert!(paths.ai.is_file());
    let metadata = session.slot_metadata(0).expect("slot metadata");
    assert_eq!(metadata.slot, 0);
    assert_eq!(metadata.name(), "Slot Zero");
    assert_eq!(metadata.level, 12);
    assert_eq!(metadata.timestamp, 123_456);

    let mut loaded = GameSession::new(session_config(&fixture, 1)).expect("fresh");
    loaded.load_slot(0).expect("load slot");
    assert_eq!(
        loaded
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .script_id,
        "P"
    );
    assert_eq!(loaded.items().len(), 2);
    assert_eq!(loaded.flag("gg_setup_ran"), Some(0));
}

#[test]
fn script_vm_resumable_smoke_with_session_like_host() {
    // Direct script VM check for the new resumable cursor API using a minimal
    // host; ensures existing synchronous VM behavior is unchanged.
    struct Host {
        yielded: bool,
        action_count: usize,
    }
    impl ScriptHost for Host {
        fn predicate(&mut self, atom: &str) -> Result<bool, VmError> {
            Ok(atom.eq_ignore_ascii_case("READY"))
        }
        fn action(&mut self, command: &str, _args: &[Value]) -> Result<(), VmError> {
            self.action_count += 1;
            if command == "message" {
                self.yielded = true;
            }
            Ok(())
        }
        fn take_yield_request(&mut self) -> bool {
            let value = self.yielded;
            self.yielded = false;
            value
        }
    }
    let script = parse_script(
        "SETUP\nSet gg_n 1\nIF READY\nmessage \"hi\"\nAddTo gg_n 2\nENDIF\nWHILE gg_n<5\nAddTo gg_n 1\nENDWHILE\nEND\n",
    )
    .expect("parses");
    let mut vm = ScriptVM::new();
    let mut cursor = vm.start_block(&script.blocks[0]);
    let mut host = Host {
        yielded: false,
        action_count: 0,
    };
    assert_eq!(
        vm.resume(&mut cursor, &mut host).expect("resume"),
        opensoulbringer::script::StepOutcome::Yielded
    );
    assert_eq!(vm.variable("gg_n"), 1);
    assert_eq!(
        vm.resume(&mut cursor, &mut host).expect("resume"),
        opensoulbringer::script::StepOutcome::Completed
    );
    assert_eq!(vm.variable("gg_n"), 5);
    assert_eq!(host.action_count, 1);
}

#[allow(dead_code)]
fn _keep_event_shape(_: SessionEvent, _: SessionInventorySnapshot, _: &fs::Metadata) {}
