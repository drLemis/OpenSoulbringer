//! Focused tests for the session-side debug console backend (#129 and #130).

use crate::common::Fixture;
use opensoulbringer::ai::{ControllerKind, ControllerLabel};
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::dialogue::{Profile, TextDictionary};
use opensoulbringer::entity::{
    CharacterSpawn, DoorState, ObjectSpawn, PlacementDef, WorldPosition,
};
use opensoulbringer::inventory::{EQUIP_SLOT_HEAD, EQUIP_SLOT_HELD, ItemEffectEvent};
use opensoulbringer::session::{
    DebugCommandOutput, DebugConsoleEffect, GameSession, SessionConfig, SessionEvent, SpellSchool,
    WorldTargetKind,
};

fn obj_line(
    bucket: u8,
    id: &str,
    class: u16,
    body_slot: u8,
    durability: i32,
    max_stack: u8,
    value: i32,
) -> String {
    let mut tokens = vec!["0".to_owned(); 130];
    tokens[0] = "START".to_owned();
    tokens[1] = bucket.to_string();
    tokens[2] = format!("na_{id}");
    tokens[3] = "ude999".to_owned();
    tokens[6] = class.to_string();
    tokens[7] = id.to_owned();
    tokens[8] = format!("icon_{id}");
    tokens[9] = format!("model_{id}");
    tokens[10] = "dei001".to_owned();
    tokens[11] = "ude999".to_owned();
    tokens[18] = durability.to_string();
    tokens[26] = "1".to_owned();
    tokens[27] = value.to_string();
    tokens[28] = max_stack.to_string();
    tokens[30] = "1".to_owned();
    tokens[31] = "25".to_owned();
    tokens[32] = body_slot.to_string();
    tokens[40] = "0".to_owned();
    tokens[121] = "10".to_owned();
    tokens[123] = ";".to_owned();
    tokens[124] = ";".to_owned();
    tokens[125] = ";".to_owned();
    tokens[126] = "5".to_owned();
    tokens[127] = "0.0".to_owned();
    tokens[128] = "1.0".to_owned();
    tokens[129] = "END".to_owned();
    tokens.join(" ")
}

#[allow(clippy::too_many_arguments)]
fn action_line(
    id: i32,
    object: &str,
    label: &str,
    weapon: &str,
    param5: i32,
    frame: u16,
    capture: &str,
    resource: i32,
    execution: u16,
    requirement: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} {label} ad0000 {param5} 0 0 0 0 0 0 0 0 {weapon} {frame} {capture} {resource} {execution} {requirement} {spell} 0 0 0 0 END"
    )
}

fn container_obj_line(id: &str) -> String {
    let base = obj_line(1, id, 0, 0, 0, 1, 5);
    let mut parts: Vec<String> = base.split_whitespace().map(str::to_owned).collect();
    parts[29] = "1".to_owned();
    parts[30] = "500".to_owned();
    parts[31] = "25".to_owned();
    parts.join(" ")
}

fn debug_fixture() -> Fixture {
    let fixture = Fixture::new();
    let obj = [
        obj_line(1, "apple", 2, 0, 100, 50, 3),
        obj_line(1, "helm", 0, 6, 1200, 1, 12),
        obj_line(5, "sword", 3, 0, 1000, 1, 100),
        obj_line(1, "ptn_heal_l", 4, 0, 20, 25, 20),
        obj_line(1, "ptn_haste", 4, 0, 20, 25, 70),
        obj_line(1, "mscroll_haste", 4, 0, 0, 4, 80),
        obj_line(1, "ptn_poison", 4, 0, 20, 25, 5),
        obj_line(1, "fish", 2, 0, 100, 50, 3),
        obj_line(1, "stone", 0, 0, 0, 10, 1),
        obj_line(1, "allis_key", 1, 0, 0, 1, 100),
        container_obj_line("sack"),
    ]
    .join("\r\n");
    fixture.write_text("data/obj.dat", &obj);
    let actions = [
        action_line(
            290, "#", "act044", "#", 15, 1, "MSP_1LB1", 364, 8, 12, "Dreams",
        ),
        action_line(
            320, "#", "act077", "#", 20, 1, "MSP_PER2", 715, 0, 11, "Dreams",
        ),
        action_line(
            274, "#", "act078", "#", 25, 1, "MSP_PER2", 715, 0, 13, "Dreams",
        ),
    ]
    .join("\r\n");
    fixture.write_text("data/actions.dat", &actions);
    // Add a named point whose center lies in blocked cell (1,1), and an entry
    // point for the thard map so map travel can resolve it.
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\n",
            "DM_start\r\n",
            "NULL\r\n",
            "150,250,0.25,64,64\r\n",
            "pP_START\r\n",
            "NULL\r\n",
            "300,420,0.0,64,64\r\n",
            "blk\r\n",
            "NULL\r\n",
        ),
    );
    fixture.write_text(
        "levels/thard/spos.dat",
        "340,200,0.0,64,64\r\nTD_TP\r\nNULL\r\n",
    );
    fixture
}

fn debug_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session =
        GameSession::new(SessionConfig::new(&fixture.root).with_seed(seed)).expect("session");
    session.load_map("demo").expect("load demo");
    {
        let player = session
            .entities_mut()
            .character_by_name_mut("P")
            .expect("player P");
        player.max_hp = 100;
        player.set_hp(50);
        player.secondary[0] = 100;
        player.stats[9] = 20;
        player.stats[8] = 20;
    }
    session
}

fn place_debug_player(session: &mut GameSession, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P")
        .position = WorldPosition::new(x, y, z);
}

fn item_count(session: &GameSession, object_id: &str) -> u32 {
    session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .count_item_recursive(session.items(), session.item_db(), object_id)
        .expect("count item")
}

fn p_move_to_controller(session: &GameSession) -> Option<(f32, f32, Option<String>, Option<bool>)> {
    let snapshot = session.game_snapshot();
    let p_actor = snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "P")?;
    match &p_actor.controllers.first()?.kind {
        ControllerKind::MoveTo(move_to) => Some((
            move_to.destination.x,
            move_to.destination.y,
            move_to.mode.clone(),
            move_to.force_run,
        )),
        _ => None,
    }
}

fn interaction_fixture() -> Fixture {
    let fixture = debug_fixture();
    fixture.write_text("levels/demo/rtr.dat", "100,100,ewcart\r\ncart1\r\n;\r\n");
    fixture.write_text(
        "data/nwobj.dat",
        concat!(
            "2\r\n",
            "fish f1 demo 1 300 400 0 1 0 100\r\n",
            "sack s1 demo 1 500 600 0 1 2 100\r\n",
            "\tfish f2 1 100\r\n",
            "\tstone st1 2 100\r\n",
        ),
    );
    fixture
}

fn run(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    session.execute_debug_command(command)
}

fn joined(output: &DebugCommandOutput) -> String {
    output.lines.join("\n")
}

fn assert_ok(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    let output = run(session, command);
    assert!(
        !output.lines.iter().any(|line| line.starts_with("error: ")),
        "{command} failed: {:?}",
        output.lines
    );
    output
}

fn assert_err(session: &mut GameSession, command: &str) -> DebugCommandOutput {
    let output = run(session, command);
    assert!(
        output
            .lines
            .first()
            .is_some_and(|line| line.starts_with("error: ")),
        "{command} should fail: {:?}",
        output.lines
    );
    output
}

fn advance_until_menu(session: &mut GameSession) {
    let mut guard = 0;
    while !session.dialogue().menu_active() && guard < 100 {
        session.tick();
        guard += 1;
    }
    assert!(session.dialogue().menu_active(), "menu did not appear");
}

fn advance_until_job_done(session: &mut GameSession) {
    let mut guard = 0;
    while session.game_snapshot().scripts.pending_job.is_some() && guard < 200 {
        session.tick();
        guard += 1;
    }
    assert!(
        session.game_snapshot().scripts.pending_job.is_none(),
        "script job did not finish"
    );
}

#[test]
fn debug_core_parser_help_status_pos_step_events_and_errors() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 129);

    let empty = run(&mut session, "   \t  ");
    assert!(empty.lines.is_empty());
    assert_eq!(empty.effect, DebugConsoleEffect::None);

    let unknown = assert_err(&mut session, "bogus arg");
    assert!(joined(&unknown).contains("unknown command 'bogus' (type 'help')"));

    let usage = assert_err(&mut session, "step 1 2");
    assert!(joined(&usage).starts_with("error: usage: step [ticks]"));

    let help = assert_ok(&mut session, "help");
    let help_text = joined(&help);
    for expected in [
        "clear",
        "history",
        "pause",
        "resume",
        "status",
        "item find",
        "quest addscroll",
        "map travel",
        "tp --raw",
        "vig try",
        "character spawn",
        "status apply",
        "affliction add",
        "magic cast",
        "flag set",
        "walk <pos> [walk|run]",
        "attack start <who> <target>",
        "attack stop <who> [target]",
        "interact [<target>] [with <item>]",
    ] {
        assert!(
            help_text.contains(expected),
            "missing help entry {expected}"
        );
    }
    let item_help = assert_ok(&mut session, "help item");
    assert!(
        joined(&item_help)
            .contains("usage: item <find|list|add|remove|use|equip|unequip|drop> ...")
    );
    assert!(joined(&item_help).contains("item find <text> [limit]"));
    let find_help = assert_ok(&mut session, "help item find");
    assert!(joined(&find_help).starts_with("usage: item find <text> [limit]"));
    assert!(joined(&find_help).contains("search item definitions"));
    assert_err(&mut session, "help no-such-command");

    let clear = assert_ok(&mut session, "clear");
    assert!(clear.lines.is_empty());
    assert_eq!(clear.effect, DebugConsoleEffect::ClearOutput);

    let history = assert_err(&mut session, "history 5");
    assert!(joined(&history).contains("console UI state"));

    let pause = assert_ok(&mut session, "pause");
    assert_eq!(pause.effect, DebugConsoleEffect::SetPause(true));
    assert!(joined(&pause).to_lowercase().contains("pause"));
    let resume = assert_ok(&mut session, "resume");
    assert_eq!(resume.effect, DebugConsoleEffect::SetPause(false));
    assert!(joined(&resume).to_lowercase().contains("resume"));

    let tick_before = session.tick_count();
    let default_step = assert_ok(&mut session, "step");
    assert_eq!(default_step.effect, DebugConsoleEffect::Step(1));
    assert!(joined(&default_step).contains("Stepping 1 tick(s)."));
    assert_eq!(
        session.tick_count(),
        tick_before,
        "step must return an effect and not advance the session directly"
    );
    let step_three = assert_ok(&mut session, "step 3");
    assert_eq!(step_three.effect, DebugConsoleEffect::Step(3));
    assert!(joined(&step_three).contains("Stepping 3 tick(s)."));
    assert_eq!(session.tick_count(), tick_before);
    for invalid in [
        "step 0",
        "step 100001",
        "step nope",
        "step -1",
        "step 99999999999999999999999",
    ] {
        let output = assert_err(&mut session, invalid);
        assert_eq!(output.effect, DebugConsoleEffect::None);
    }
    assert_eq!(session.tick_count(), tick_before);

    let status = assert_ok(&mut session, "status");
    let status_text = joined(&status);
    for expected in [
        "map: level=demo",
        "tick:",
        "player: tile=0.71,1.10 raw=182,282",
        "hp=50/100",
        "mana=100",
        "level=",
        "gold=",
        "skill_points=",
        "pending: job=- block=- wait=-",
    ] {
        assert!(
            status_text.contains(expected),
            "status missing {expected}: {status_text}"
        );
    }

    let pos = assert_ok(&mut session, "pos");
    let pos_text = joined(&pos);
    assert!(pos_text.contains("tile: x=0.711 y=1.102"));
    assert!(pos_text.contains("raw: x=182 y=282 z="));
    assert!(pos_text.contains("facing: 0.250"));
    assert!(pos_text.contains("walkable: true"));
    assert!(pos_text.contains("map_size: 5x5"));

    // Quoted arguments and escapes.
    let quoted = assert_ok(
        &mut session,
        r#"quest add "q one" "Title \"quoted\"" "Body with \\ slash""#,
    );
    assert!(joined(&quoted).contains("added quest 'q one'"));
    let shown = assert_ok(&mut session, r#"quest show "q one""#);
    assert!(joined(&shown).contains("title: Title \"quoted\""));
    assert!(joined(&shown).contains("body: Body with \\ slash"));
    let unterminated = assert_err(&mut session, r#"quest show "oops"#);
    assert!(joined(&unterminated).contains("unterminated"));

    // Events from a delivered message and script error listing/clearing.
    assert_ok(&mut session, r#"script Message "hello events" 2"#);
    session.tick();
    let events = assert_ok(&mut session, "events 5");
    assert!(joined(&events).contains("message \"hello events\""));
    assert!(joined(&events).contains("of"));
    assert_err(&mut session, "events 0");

    session
        .load_script_source("broken.s", "VIG Broken FALSE\n    ClearPCModel\nEND\n")
        .expect("load broken script");
    assert_err(&mut session, "vig run Broken");
    assert_eq!(session.script_errors().len(), 1);
    let errors = assert_ok(&mut session, "errors 5");
    let errors_text = joined(&errors);
    assert!(errors_text.contains("broken.s"));
    assert!(errors_text.to_lowercase().contains("broken"));
    assert!(errors_text.contains("clearpcmodel"));
    let cleared = assert_ok(&mut session, "clear-errors");
    assert!(joined(&cleared).contains("cleared 1"));
    assert!(joined(&assert_ok(&mut session, "errors")).contains("(no script errors)"));
}

#[test]
fn debug_items_find_add_list_equip_remove_use_and_drop() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 130);

    let found = assert_ok(&mut session, "item find apple");
    assert!(joined(&found).contains("apple"));
    assert!(joined(&found).contains("name_key=na_apple"));
    assert!(joined(&assert_ok(&mut session, "item find does_not_exist")).contains("no items"));

    // Limit and "... N more".
    let limited = assert_ok(&mut session, "item find p 1");
    let limited_text = joined(&limited);
    assert!(limited_text.contains("showing 1"));
    assert!(limited_text.contains("more"));
    assert_err(&mut session, "item find apple 0");
    assert_err(&mut session, "item find apple 999");

    let added = assert_ok(&mut session, "item add apple 3");
    assert!(joined(&added).contains("added 3x apple"));
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .expect("count apple"),
        3
    );
    assert_eq!(
        session.game_snapshot().inventory.characters[0]
            .backpack
            .slots[0]
            .as_ref()
            .map(|item| item.object_id.as_str()),
        Some("apple")
    );
    assert_ok(&mut session, "item add ptn_heal_l 1");
    assert_ok(&mut session, "item add helm 1");
    assert_ok(&mut session, "item add sword 1");
    assert_err(&mut session, "item add apple 0");
    assert_err(&mut session, "item add apple 100000");
    assert_err(&mut session, "item add missing_item");
    assert_err(&mut session, "item add apple 1 NOBODY");

    let list = assert_ok(&mut session, "item list");
    let list_text = joined(&list);
    assert!(list_text.contains("object_id=apple"));
    assert!(list_text.contains("count=3"));
    assert!(list_text.contains("object_id=helm"));
    assert!(list_text.contains("charges=0"));
    assert!(list_text.contains("durability="));

    // Equip armor, verify slot, unequip, equip a weapon into held/mirror.
    let equip_helm = assert_ok(&mut session, "item equip helm");
    assert!(joined(&equip_helm).contains("slot=1"));
    {
        let inventory = session.character_inventory("P").expect("P inventory");
        let head = inventory.equipment.slots[EQUIP_SLOT_HEAD].expect("helm equipped");
        assert_eq!(
            session
                .items()
                .get_active(head)
                .unwrap()
                .object_id(session.item_db())
                .unwrap(),
            "helm"
        );
    }
    let unequipped = assert_ok(&mut session, "item unequip helm");
    assert!(joined(&unequipped).contains("slot=1"));
    assert!(session.character_inventory("P").unwrap().equipment.slots[EQUIP_SLOT_HEAD].is_none());
    assert_err(&mut session, "item unequip helm");

    assert_ok(&mut session, "item equip sword");
    {
        let inventory = session.character_inventory("P").expect("P inventory");
        assert!(inventory.equipment.held.is_some());
        assert!(inventory.equipment.equipped_mirror.is_some());
    }
    let equip_sword = assert_ok(&mut session, "item equip sword");
    assert!(joined(&equip_sword).contains(&format!("slot={EQUIP_SLOT_HELD}")));
    // Remove the held sword: backpack copy, held pointer, and mirror clear.
    let removed_sword = assert_ok(&mut session, "item remove sword");
    assert!(joined(&removed_sword).contains("removed 1x sword"));
    {
        let inventory = session.character_inventory("P").expect("P inventory");
        assert!(inventory.equipment.held.is_none());
        assert!(inventory.equipment.equipped_mirror.is_none());
        assert!(inventory.equipment.left_hand.is_none());
    }

    // Equip helm then remove it; both backpack and equipment reference clear.
    assert_ok(&mut session, "item equip helm");
    let removed_helm = assert_ok(&mut session, "item remove helm 1");
    assert!(joined(&removed_helm).contains("removed 1x helm"));
    {
        let inventory = session.character_inventory("P").expect("P inventory");
        assert!(inventory.equipment.slots[EQUIP_SLOT_HEAD].is_none());
        assert!(
            !inventory.backpack.contains(
                inventory
                    .equipment
                    .slots
                    .iter()
                    .flatten()
                    .copied()
                    .next()
                    .unwrap_or(opensoulbringer::inventory::ItemId::NONE)
            )
        );
    }
    assert!(!joined(&assert_ok(&mut session, "item list")).contains("object_id=helm"));
    assert_err(&mut session, "item remove helm");

    // Partial stack removal keeps the remaining count.
    let partial = assert_ok(&mut session, "item remove apple 2");
    assert!(joined(&partial).contains("removed 2x apple"));
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        1
    );

    // Item use runs the session item-use pipeline and reports effects.
    assert_ok(&mut session, "item use ptn_heal_l");
    let hp_after_use = session.entities().find_character_by_name("P").unwrap().hp;
    assert!(hp_after_use > 50);
    let use_missing = assert_err(&mut session, "item use ptn_heal_l");
    assert!(
        joined(&use_missing).contains("cannot be used")
            || joined(&use_missing).contains("not found")
    );
    assert_err(&mut session, "item use no_such_item");

    // Drop two apples: one stack of 2 leaves with tag demo at player pos.
    let drop_pos = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    let dropped = assert_ok(&mut session, "item drop apple 1");
    assert!(joined(&dropped).contains("dropped 1x apple"));
    assert!(joined(&dropped).contains("raw=182,282"));
    let dropped_items: Vec<_> = session
        .items()
        .iter_active()
        .filter(|(_, instance)| {
            session
                .item_db()
                .get(instance.def_ref)
                .is_some_and(|def| def.id == "apple")
                && instance.tag == "demo"
        })
        .collect();
    assert_eq!(dropped_items.len(), 1);
    assert_eq!(dropped_items[0].1.world_x, drop_pos.x);
    assert_eq!(dropped_items[0].1.world_y, drop_pos.y);
    assert_eq!(dropped_items[0].1.stack_count, 1);
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        0
    );
    assert_err(&mut session, "item drop apple 1");

    // Dropping a larger stack splits the requested count.
    assert_ok(&mut session, "item add apple 4");
    let split_drop = assert_ok(&mut session, "item drop apple 2");
    assert!(joined(&split_drop).contains("dropped 2x apple"));
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        2
    );
}

#[test]
fn debug_quests_add_update_complete_reactivate_delete_list_and_show() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 131);

    assert!(joined(&assert_ok(&mut session, "quest list")).contains("0 entries"));
    let added = assert_ok(&mut session, r#"quest add q1 "Title One" "Body One""#);
    assert!(joined(&added).contains("added quest 'q1'"));
    assert_eq!(session.quest_log().len(), 1);
    assert_eq!(session.quest_log().entries()[0].field_a, 1);
    assert_eq!(session.quest_log().entries()[0].field_b, 0);

    let updated = assert_ok(&mut session, r#"quest add q1 "Title Two" "Body Two""#);
    assert!(joined(&updated).contains("updated quest 'q1'"));
    assert_eq!(session.quest_log().len(), 1);
    assert_eq!(session.quest_log().entries()[0].title, "Title Two");

    let scroll = assert_ok(
        &mut session,
        r#"quest addscroll q2 "Scroll Title" "Scroll Body""#,
    );
    assert!(joined(&scroll).contains("field_b=1"));
    assert_eq!(session.quest_log().entries()[1].id, "q2");
    assert_eq!(session.quest_log().entries()[1].field_b, 1);

    let list = assert_ok(&mut session, "quest list");
    let list_text = joined(&list);
    assert!(list_text.contains("2 entries (2 active, 0 completed)"));
    assert!(list_text.contains("[q1] state=active field_b=0 title=\"Title Two\""));
    assert!(list_text.contains("[q2] state=active field_b=1 title=\"Scroll Title\""));

    let show = assert_ok(&mut session, "quest show q1");
    let show_text = joined(&show);
    assert!(show_text.contains("state: active (field_a=1, field_b=0)"));
    assert!(show_text.contains("title: Title Two"));
    assert!(show_text.contains("body: Body Two"));

    let completed = assert_ok(&mut session, "quest complete q1");
    assert!(joined(&completed).contains("completed quest 'q1'"));
    assert!(session.quest_log().entries()[0].is_completed());
    assert_eq!(session.quest_log().entries()[0].field_b, 0);
    assert_eq!(session.quest_log().entries()[0].id, "q1");
    assert_err(&mut session, "quest complete missing");
    assert_err(&mut session, "quest delete missing");
    assert_err(&mut session, "quest show missing");

    // Completing q2 then addscroll reactivates it in place with field_b=1.
    assert_ok(&mut session, "quest complete q2");
    assert!(session.quest_log().entries()[1].is_completed());
    let reactivated = assert_ok(
        &mut session,
        r#"quest addscroll q2 "Reactivated" "New Body""#,
    );
    assert!(joined(&reactivated).contains("updated quest 'q2'"));
    assert_eq!(session.quest_log().len(), 2);
    assert_eq!(session.quest_log().entries()[1].id, "q2");
    assert_eq!(session.quest_log().entries()[1].field_a, 1);
    assert_eq!(session.quest_log().entries()[1].field_b, 1);
    assert_eq!(session.quest_log().entries()[1].title, "Reactivated");

    let deleted = assert_ok(&mut session, "quest delete q1");
    assert!(joined(&deleted).contains("deleted quest 'q1'"));
    assert_eq!(session.quest_log().len(), 1);
    assert_eq!(session.quest_log().entries()[0].id, "q2");

    // Optional title/body are omitted cleanly.
    assert_ok(&mut session, "quest add q3");
    let show_q3 = assert_ok(&mut session, "quest show q3");
    assert!(joined(&show_q3).contains("title: \nbody: "));
}

#[test]
fn debug_maps_info_travel_load_goto_and_teleport() {
    let fixture = debug_fixture();
    fixture.write_text("levels/demo/rtr.dat", "100,100,ewcart\r\ncart1\r\n;\r\n");
    let mut session = debug_session(&fixture, 132);

    let maps = assert_ok(&mut session, "map list");
    let maps_text = joined(&maps);
    assert!(maps_text.contains("demo code=DM"));
    assert!(maps_text.contains("thard code=TD"));
    assert!(maps_text.contains("(active)"));
    let filtered = assert_ok(&mut session, "map list thard");
    assert!(joined(&filtered).contains("thard"));
    assert!(!joined(&filtered).contains("demo"));
    assert!(joined(&assert_ok(&mut session, "map list zzz")).contains("no maps"));

    let info = assert_ok(&mut session, "map info");
    let info_text = joined(&info);
    assert!(info_text.contains("level=demo"));
    assert!(info_text.contains("dimensions: 5x5"));
    assert!(info_text.contains("spos=3 tele=1 doors=2"));
    assert!(info_text.contains("player: tile=0.71,1.10 raw=182,282"));

    // Tile teleport, raw teleport, roundtrip with pos.
    let expected_z = session.map().unwrap().height_at(128, 128).unwrap_or(0);
    let tp_tile = assert_ok(&mut session, "tp 0.5 0.5");
    assert!(joined(&tp_tile).contains(&format!("raw=128,128,{expected_z}")));
    assert!(joined(&tp_tile).contains("walkable=true"));
    {
        let player = session.entities().find_character_by_name("P").unwrap();
        assert_eq!(player.position, WorldPosition::new(128, 128, expected_z));
        assert!((player.facing - 0.25).abs() < 1e-6);
        let actor_id = session.ai().find_actor_by_name("P").expect("P AI actor");
        let actor = session.ai().actor(actor_id).expect("actor");
        assert!((actor.position.x - 128.0).abs() < 1e-3);
        assert!((actor.position.y - 128.0).abs() < 1e-3);
    }
    let pos_after = assert_ok(&mut session, "pos");
    assert!(joined(&pos_after).contains("tile: x=0.500 y=0.500"));
    assert!(joined(&pos_after).contains("raw: x=128 y=128 z="));

    let tp_raw = assert_ok(&mut session, "tp --raw 384 256");
    let raw_expected_z = session.map().unwrap().height_at(384, 256).unwrap_or(0);
    assert!(joined(&tp_raw).contains(&format!("raw=384,256,{raw_expected_z}")));
    let raw_pos = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    assert_eq!((raw_pos.x, raw_pos.y), (384, 256));
    // Explicit z is clamped to u16.
    let tp_high_z = assert_ok(&mut session, "tp --raw 128 256 70000");
    assert!(joined(&tp_high_z).contains("raw=128,256,65535"));
    let tp_low_z = assert_ok(&mut session, "tp --raw 128 256 -5");
    assert!(joined(&tp_low_z).contains("raw=128,256,0"));

    // Bounds and malformed coordinates.
    assert_err(&mut session, "tp 5 0");
    assert_err(&mut session, "tp --raw 65535 65535");
    assert_err(&mut session, "tp --raw 1300 0");
    assert_err(&mut session, "tp --raw -1 0");
    assert_err(&mut session, "tp onlyone");
    assert_err(&mut session, "tp abc 1");

    // Non-walkable destination warns but still moves; stepping over a teleport
    // rectangle does not bounce because the tracker records the destination.
    assert_ok(&mut session, "tp --raw 128 256");
    let blocked = assert_ok(&mut session, "tp 1.5 1.8");
    let blocked_text = joined(&blocked);
    assert!(blocked_text.contains("walkable=false"));
    assert!(blocked_text.contains("warning: destination is not walkable"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position
            .x,
        384
    );
    let map_before = session.map().unwrap().entry().level.clone();
    session.tick();
    assert_eq!(session.map().unwrap().entry().level, map_before);

    // Named point placement.
    let goto = assert_ok(&mut session, "goto pP_START");
    assert!(joined(&goto).contains("placed P at named point 'pP_START'"));
    let goto_z = session.map().unwrap().height_at(182, 282).unwrap_or(0);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position,
        WorldPosition::new(182, 282, goto_z)
    );
    let goto_missing = assert_err(&mut session, "goto no_such_point");
    assert!(joined(&goto_missing).contains("not found"));
    let goto_blocked = assert_err(&mut session, "goto blk");
    assert!(joined(&goto_blocked).contains("not walkable"));

    // goto clears stale riding-cart, interaction target, and transition lock
    // state like tp.
    assert_ok(&mut session, "tp --raw 100 100");
    let boarded = session.interact_with_cart(1);
    assert!(matches!(
        boarded,
        opensoulbringer::session::WorldInteractionOutcome::CartBoarded { id: 1, .. }
    ));
    assert_eq!(session.riding_cart(), Some(1));
    let _ = session.refresh_world_target();
    let stale_goto = assert_ok(&mut session, "goto pP_START");
    assert!(joined(&stale_goto).contains("placed P at named point 'pP_START'"));
    assert_eq!(session.riding_cart(), None);
    assert!(session.open_container().is_none());
    assert!(
        !matches!(
            session.world_target().map(|target| target.kind()),
            Some(WorldTargetKind::Cart)
        ),
        "goto must refresh the world target away from the stale cart"
    );

    // Travel preserves inventory and refreshes derived view state; goto on the
    // destination clears the transition input lock.
    assert_ok(&mut session, "item add apple 1");
    let travel = assert_ok(&mut session, "map travel thard");
    let travel_text = joined(&travel);
    assert!(travel_text.contains("travelled demo -> thard via TD_TP"));
    assert_eq!(session.map().unwrap().entry().level, "thard");
    assert!(session.transition_input_locked());
    assert_eq!(
        session.world_target().cloned(),
        session.nearest_world_target()
    );
    let escaped = assert_ok(&mut session, "goto TD_TP");
    assert!(joined(&escaped).contains("placed P at named point 'TD_TP'"));
    assert_eq!(session.transition_input_lock_ticks(), 0);
    assert!(!session.transition_input_locked());
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        1
    );
    let load = assert_ok(&mut session, "map load demo");
    assert!(joined(&load).contains("loaded map demo"));
    assert_eq!(session.map().unwrap().entry().level, "demo");
    assert_eq!(
        session.world_target().cloned(),
        session.nearest_world_target()
    );
    assert_err(&mut session, "map load no_such_map");
    assert_err(&mut session, "map travel no_such_map");
    assert_err(&mut session, "map info extra");

    // Teleport works without a map loaded only as a clear error.
    let fixture_empty = Fixture::new();
    let mut empty = GameSession::new(
        SessionConfig::new(&fixture_empty.root)
            .with_seed(1)
            .without_scripts(),
    )
    .expect("empty session");
    assert!(joined(&assert_err(&mut empty, "others")).contains("unknown command"));
    let no_map = assert_err(&mut empty, "pos");
    assert!(joined(&no_map).contains("no map"));
    assert_err(&mut empty, "tp 0 0");
    assert_err(&mut empty, "map info");
    let no_map_step = assert_err(&mut empty, "step 2");
    assert!(joined(&no_map_step).contains("no map"));
    assert_eq!(no_map_step.effect, DebugConsoleEffect::None);
}

#[test]
fn debug_dialogue_vigs_and_script_commands() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 133);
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
        .load_script_source(
            "probe.s",
            r#"
VIG TalkToNpc MSG-iNPC
    Add gg_talked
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

VIG ProbeAlways TRUE
    Add gg_probe_always
END

VIG ProbeFalse FALSE
    Add gg_probe_false
END
"#,
        )
        .expect("load probe script");

    // Spawn a nearby NPC through the console.
    let spawn = assert_ok(&mut session, "character spawn NPC Tcitizen_Npc 0.75 1.1");
    assert!(joined(&spawn).contains("spawned NPC"));
    assert!(
        session
            .dialogue()
            .profiles()
            .profile("Tcitizen_Npc")
            .is_some()
    );

    // Choice helpers with no active dialogue report errors/info cleanly.
    assert_err(&mut session, "choose 0");
    assert_err(&mut session, "choose-declared 999");
    assert!(joined(&assert_ok(&mut session, "cancel-choice")).contains("no active"));
    assert!(joined(&assert_ok(&mut session, "skip-speech")).contains("no active"));
    assert!(joined(&assert_ok(&mut session, "skip-cutscene")).contains("no active"));
    assert_err(&mut session, "talk MISSING");

    // talk posts iNPC; next tick runs the talk VIG and starts speech.
    let talk = assert_ok(&mut session, "talk NPC");
    assert!(joined(&talk).contains("posted iNPC"));
    assert!(session.flag("gg_talked").is_none());
    session.tick();
    assert!(session.flag("gg_talked").is_some());
    assert!(session.dialogue().is_speaking());

    // skip-speech advances to the choice menu.
    let skip = assert_ok(&mut session, "skip-speech");
    assert!(joined(&skip).contains("skipped active speech"));
    advance_until_menu(&mut session);
    assert_eq!(session.dialogue().choice_count(), 2);

    // choose row 0 == declared 1 -> co_TOPIC path.
    let choose = assert_ok(&mut session, "choose 0");
    assert!(joined(&choose).contains("selected choice row 0"));
    let mut guard = 0;
    while session.flag("co_TOPIC").is_none() && guard < 100 {
        session.tick();
        guard += 1;
    }
    assert!(session.flag("co_TOPIC").is_some());
    advance_until_job_done(&mut session);

    // postmsg/tick + choose-declared 0 (Leave) exits the loop.
    let postmsg = assert_ok(&mut session, "postmsg iNPC");
    assert!(joined(&postmsg).contains("queued message topic 'iNPC'"));
    session.tick();
    assert!(session.dialogue().is_speaking());
    advance_until_menu(&mut session);
    let declared = assert_ok(&mut session, "choose-declared 1");
    assert!(joined(&declared).contains("selected declared choice 1"));
    assert_eq!(session.dialogue().last_choice(), 1);
    advance_until_job_done(&mut session);
    assert!(session.dialogue().menu_exit());

    // cancel-choice cancels an active menu.
    assert_ok(&mut session, "postmsg iNPC");
    session.tick();
    advance_until_menu(&mut session);
    let cancel = assert_ok(&mut session, "cancel-choice");
    assert!(joined(&cancel).contains("cancelled active choice menu"));
    assert!(!session.dialogue().menu_active());
    let _ = session.skip_cutscene();
    session.tick();

    // skip-cutscene cancels an active scripted talk job.
    session.clear_dialogue_history();
    session.reset_dialogue_transient();
    assert_ok(&mut session, "postmsg iNPC");
    session.tick();
    assert!(session.dialogue().is_speaking());
    let skipped_cutscene = assert_ok(&mut session, "skip-cutscene");
    assert!(joined(&skipped_cutscene).contains("skipped active cutscene"));
    assert!(!session.dialogue().is_speaking());

    // VIG listing and execution semantics.
    let vigs = assert_ok(&mut session, "vig list");
    let vigs_text = joined(&vigs);
    assert!(vigs_text.contains("TalkToNpc"));
    assert!(vigs_text.contains("ProbeAlways"));
    assert!(vigs_text.contains("ProbeFalse"));
    assert!(vigs_text.contains("probe.s:"));
    let filtered_vigs = assert_ok(&mut session, "vig list always");
    assert!(joined(&filtered_vigs).contains("ProbeAlways"));
    assert!(!joined(&filtered_vigs).contains("TalkToNpc"));
    assert!(joined(&assert_ok(&mut session, "vig list zzz")).contains("no VIGs"));

    let run = assert_ok(&mut session, "vig run ProbeAlways");
    assert!(joined(&run).contains("ran VIG 'ProbeAlways'"));
    assert!(session.flag("gg_probe_always").is_some());
    let try_true = assert_ok(&mut session, "vig try ProbeAlways");
    assert!(joined(&try_true).contains("condition true"));
    let try_false = assert_ok(&mut session, "vig try ProbeFalse");
    assert!(joined(&try_false).contains("condition is false"));
    assert!(session.flag("gg_probe_false").is_none());
    let try_unknown = assert_err(&mut session, "vig try MissingVig");
    assert!(joined(&try_unknown).contains("unknown VIG"));
    let run_unknown = assert_err(&mut session, "vig run MissingVig");
    assert!(joined(&run_unknown).contains("unknown VIG"));

    // Raw script command/exec alias and error reporting.
    let script_ok = assert_ok(&mut session, "script SetHP NPC 40");
    assert_eq!(script_ok.lines[0], "ok");
    assert_eq!(
        session.entities().find_character_by_name("NPC").unwrap().hp,
        40
    );
    assert_eq!(
        session.world_target().cloned(),
        session.nearest_world_target(),
        "raw script execution refreshes the paused world target"
    );
    let exec_ok = assert_ok(&mut session, r#"exec Message "from exec" 2"#);
    assert_eq!(exec_ok.lines[0], "ok");
    session.tick();
    assert!(joined(&assert_ok(&mut session, "events 5")).contains("from exec"));
    let script_err = assert_err(&mut session, "script ClearPCModel");
    assert!(joined(&script_err).contains("unsupported script command"));
    assert_err(&mut session, "script");
    assert_err(&mut session, "exec help");
}

#[test]
fn debug_characters_set_stats_damage_heal_status_and_affliction() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 134);

    assert!(joined(&assert_ok(&mut session, "character list")).contains("P id="));
    let spawn = assert_ok(
        &mut session,
        "character spawn TARGET target_profile 1.5 0.5",
    );
    let spawn_z = session.map().unwrap().height_at(384, 128).unwrap_or(0);
    let spawn_text = joined(&spawn);
    assert!(spawn_text.contains("spawned TARGET"));
    assert!(spawn_text.contains(&format!("raw=384,128,{spawn_z}")));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .unwrap()
            .position,
        WorldPosition::new(384, 128, spawn_z)
    );
    assert!(session.ai().find_actor_by_name("TARGET").is_some());
    assert!(
        session
            .dialogue()
            .profiles()
            .profile("target_profile")
            .is_some()
    );
    assert!(session.character_inventory("TARGET").is_some());
    assert_err(&mut session, "character spawn TARGET target_profile");
    assert_err(&mut session, "character spawn BAD bad 99 99");
    assert_err(&mut session, "character spawn BAD bad 1");
    assert_err(&mut session, "character spawn BAD! bad 1 1");
    let blocked_spawn = assert_ok(
        &mut session,
        "character spawn ONBLOCK blocked_profile 1.5 1.8",
    );
    let blocked_spawn_text = joined(&blocked_spawn);
    assert!(blocked_spawn_text.contains("spawned ONBLOCK"));
    assert!(blocked_spawn_text.contains("warning: destination is not walkable"));
    let player_position = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    let nearby = assert_ok(&mut session, "character spawn BUDDY buddy");
    assert!(joined(&nearby).contains("spawned BUDDY"));
    let buddy_position = session
        .entities()
        .find_character_by_name("BUDDY")
        .unwrap()
        .position;
    assert_ne!(
        buddy_position, player_position,
        "near-player fallback must choose a deterministic walkable adjacent tile"
    );
    assert!(
        session
            .map()
            .unwrap()
            .walkable_for_actor_at(i32::from(buddy_position.x), i32::from(buddy_position.y))
    );
    assert_err(&mut session, "character remove P");

    let list = assert_ok(&mut session, "character list TARGET");
    assert!(joined(&list).contains("TARGET id="));
    assert!(joined(&list).contains("profile=target_profile"));
    assert!(!joined(&list).contains("BUDDY"));
    let info = assert_ok(&mut session, "character info TARGET");
    let info_text = joined(&info);
    assert!(info_text.contains("name: TARGET"));
    assert!(info_text.contains("hp=100/100"));
    assert!(info_text.contains("stats: combat=0 strength=0 speed=0 magic=0 health=0"));
    assert!(info_text.contains("target: (none)"));
    let p_info = assert_ok(&mut session, "character info");
    assert!(joined(&p_info).contains("name: P"));

    // set fields: clamping, sync, old->new.
    let set_hp_high = assert_ok(&mut session, "set P hp 999");
    assert!(joined(&set_hp_high).contains("P hp: 50 -> 100 (clamped from 999)"));
    let _ = session.target_select("TARGET");
    let set_hp_zero = assert_ok(&mut session, "set P hp 0");
    assert!(joined(&set_hp_zero).contains("P hp: 100 -> 0"));
    assert!(session.player_is_dead());
    assert!(
        session.recent_combat_events().iter().any(|event| matches!(
            event,
            opensoulbringer::combat::CombatEvent::PlayerDied { .. }
                | opensoulbringer::combat::CombatEvent::DamageApplied { died: true, .. }
        )),
        "set hp 0 must use the coherent death pipeline"
    );
    let death_animation = session.character_animation("P").expect("player animation");
    assert_eq!(death_animation.kind, AnimationClipKind::Death);
    assert!(death_animation.dead);
    assert_eq!(
        session.take_game_over_request(),
        Some(opensoulbringer::session::GameOverRequest::PlayerDied)
    );
    assert_eq!(session.combat_target(), None);
    let set_hp_revive = assert_ok(&mut session, "set P hp 25");
    assert!(joined(&set_hp_revive).contains("P hp: 0 -> 25"));
    assert!(session.player_is_alive());
    let revived_animation = session.character_animation("P").expect("player animation");
    assert!(!revived_animation.dead);
    assert_ne!(revived_animation.kind, AnimationClipKind::Death);
    assert_ne!(revived_animation.kind, AnimationClipKind::Hurt);
    assert_eq!(revived_animation.kind, AnimationClipKind::Idle);
    let revived_player = session.entities().find_character_by_name("P").expect("P");
    assert_eq!(revived_player.unknown_a8 & 1, 0);
    let p_actor_id = session.ai().find_actor_by_name("P").expect("P actor");
    let p_actor = session.ai().actor(p_actor_id).expect("P actor state");
    assert!(!p_actor.damaged);
    assert!(!p_actor.animation.hurt_requested);
    assert_eq!(p_actor.animation.hurt_code, 0);
    assert_eq!(session.take_game_over_request(), None);
    assert_eq!(session.combat_target(), None);

    let mana = assert_ok(&mut session, "set P mana 250");
    assert!(joined(&mana).contains("P mana: 100 -> 250"));
    let mana_clamp = assert_ok(&mut session, "set P mana 99999");
    assert!(joined(&mana_clamp).contains("P mana: 250 -> 32767"));
    assert_ok(&mut session, "set P mana 100");

    let ep = assert_ok(&mut session, "set P ep 1234");
    assert!(joined(&ep).contains("P ep: 0 -> 1234"));
    assert_err(&mut session, "set P ep -1");
    let level = assert_ok(&mut session, "set P level 10");
    assert!(joined(&level).contains("P level: 1 -> 10"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .level(),
        10
    );
    assert_err(&mut session, "set P level 42");
    assert_err(&mut session, "set P level -1");
    let gold = assert_ok(&mut session, "set P gold 777");
    assert!(joined(&gold).contains("P gold: 0 -> 777"));
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().gold,
        777
    );
    assert_eq!(session.character_inventory("P").unwrap().gold, 777);
    assert_err(&mut session, "set P gold -1");
    assert_err(&mut session, "set NOBODY hp 1");
    assert_err(&mut session, "set P unknown 1");

    // Panel stats.
    let stat = assert_ok(&mut session, "set-stat P magic 25");
    assert!(joined(&stat).contains("P stat magic: 20 -> 25"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .panel_stats(),
        [20, 0, 0, 25, 0]
    );
    let stat_clamp = assert_ok(&mut session, "set-stat P strength 99999");
    assert!(joined(&stat_clamp).contains("(clamped from 99999)"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .panel_stats()[1],
        u16::MAX
    );
    assert_err(&mut session, "set-stat P nope 1");
    assert_err(&mut session, "set-stat NOBODY magic 1");

    // damage/heal combat pipeline.
    let damage = assert_ok(&mut session, "damage TARGET 30");
    let damage_text = joined(&damage);
    assert!(damage_text.contains("hp 100 -> 70"));
    assert!(damage_text.contains("died=false alive=true"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .unwrap()
            .hp,
        70
    );
    let kill = assert_ok(&mut session, "damage TARGET 999");
    let kill_text = joined(&kill);
    assert!(kill_text.contains("hp 70 -> 0"));
    assert!(kill_text.contains("died=true alive=false"));
    let target_death = session
        .character_animation("TARGET")
        .expect("target animation");
    assert_eq!(target_death.kind, AnimationClipKind::Death);
    assert!(target_death.dead);
    assert_err(&mut session, "heal TARGET 10");
    assert_err(&mut session, "damage TARGET 0");

    let combat_events_before_heal = session.recent_combat_events().len();
    let pending_before_heal = session.pending_events().len();
    let hud_before_heal = session.presentation().hud_messages.len();
    let heal = assert_ok(&mut session, "heal P 50");
    assert!(joined(&heal).contains("healed P: hp 25 -> 75 (+50)"));
    assert_eq!(
        session.recent_combat_events().len(),
        combat_events_before_heal
    );
    assert_eq!(session.pending_events().len(), pending_before_heal);
    let hud_messages = &session.presentation().hud_messages;
    assert!(hud_messages.len() > hud_before_heal);
    assert!(
        hud_messages
            .last()
            .unwrap()
            .text
            .contains("Healed 50 HP (75 HP)")
    );
    // Extreme positive amount saturates at max HP without overflow/panic.
    let heal_huge = assert_ok(&mut session, "heal P 2147483647");
    assert!(joined(&heal_huge).contains("hp 75 -> 100 (+25)"));
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        100
    );
    assert_eq!(
        session.recent_combat_events().len(),
        combat_events_before_heal
    );
    assert!(
        session
            .presentation()
            .hud_messages
            .last()
            .unwrap()
            .text
            .contains("Healed 25 HP (100 HP)")
    );
    // i64::MAX also saturates without arithmetic overflow.
    assert_ok(&mut session, "set P hp 25");
    let heal_i64_max = assert_ok(&mut session, "heal P 9223372036854775807");
    assert!(joined(&heal_i64_max).contains("hp 25 -> 100 (+75)"));
    assert_err(&mut session, "heal P 0");
    assert_err(&mut session, "heal P -1");
    assert_err(&mut session, "heal P 99999999999999999999999");
    assert_err(&mut session, "heal NOBODY 10");
    let heal_clamp = assert_ok(&mut session, "heal P 999");
    assert!(joined(&heal_clamp).contains("hp 100 -> 100 (+0)"));
    // Heal clamps above-cap HP down to max_hp instead of preserving it.
    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.max_hp = 50;
        player.hp = 100;
        player.alive = true;
    }
    let over_cap_heal = assert_ok(&mut session, "heal P 1");
    assert!(joined(&over_cap_heal).contains("healed P: hp 100 -> 50 (-50)"));
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        50
    );
    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.max_hp = 100;
        player.set_hp(100);
    }

    // Reviving a dead NPC clears death/hurt animation and damaged state.
    let target_revive = assert_ok(&mut session, "set TARGET hp 40");
    assert!(joined(&target_revive).contains("TARGET hp: 0 -> 40"));
    let target_revived = session
        .character_animation("TARGET")
        .expect("target animation");
    assert!(!target_revived.dead);
    assert_ne!(target_revived.kind, AnimationClipKind::Death);
    assert_ne!(target_revived.kind, AnimationClipKind::Hurt);
    assert_eq!(target_revived.kind, AnimationClipKind::Idle);
    let revived_target = session.entities().find_character_by_name("TARGET").unwrap();
    assert_eq!(revived_target.hp, 40);
    assert_eq!(revived_target.unknown_a8 & 1, 0);
    let target_actor_id = session
        .ai()
        .find_actor_by_name("TARGET")
        .expect("TARGET actor");
    let target_actor = session
        .ai()
        .actor(target_actor_id)
        .expect("TARGET actor state");
    assert!(!target_actor.damaged);
    assert!(!target_actor.animation.hurt_requested);
    assert_eq!(target_actor.animation.hurt_code, 0);

    // Status and affliction lifecycle.
    let apply = assert_ok(&mut session, "status apply haste 50 1.5");
    let apply_text = joined(&apply);
    assert!(apply_text.contains("applied status 'haste' to P"));
    assert!(apply_text.contains("duration_ms=50000"));
    assert!(session.item_effects().has_status("P", "haste"));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::StatusApplied { owner, name, .. })
            if owner == "P" && name == "haste"
    )));
    let status_list = assert_ok(&mut session, "status list");
    let status_text = joined(&status_list);
    assert!(status_text.contains("status haste strength=1.50 remaining_ms=50000"));
    assert_err(&mut session, "status apply bad 0 1");
    assert_err(&mut session, "status apply bad 10 -1");
    assert_err(&mut session, "status apply bad 10 1 NOBODY");

    let affliction = assert_ok(&mut session, "affliction add poison 20 2");
    assert!(joined(&affliction).contains("applied affliction 'poison' to P"));
    assert!(
        session
            .item_effects()
            .has_affliction("P", opensoulbringer::inventory::AfflictionKind::Poison)
    );
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::AfflictionApplied { owner, .. })
            if owner == "P"
    )));
    let both = assert_ok(&mut session, "status list");
    let both_text = joined(&both);
    assert!(both_text.contains("1 status effect(s), 1 affliction(s)"));
    assert!(both_text.contains("affliction poison strength=2.00 remaining_ms=20000"));
    assert_err(&mut session, "affliction add bogus");
    assert_err(&mut session, "affliction add poison 0");

    let info_with_status = assert_ok(&mut session, "character info P");
    let info_status_text = joined(&info_with_status);
    assert!(info_status_text.contains("statuses: haste"));
    assert!(info_status_text.contains("afflictions: poison"));

    let remove = assert_ok(&mut session, "status remove haste");
    assert!(joined(&remove).contains("removed status 'haste' from P"));
    assert!(!session.item_effects().has_status("P", "haste"));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::StatusExpired { owner, name })
            if owner == "P" && name == "haste"
    )));
    assert_err(&mut session, "status remove haste");

    assert_ok(&mut session, "status apply shield 10 2 P");
    let clear = assert_ok(&mut session, "status clear");
    assert!(joined(&clear).contains("cleared 1 status(s) and 1 affliction(s) from P"));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::StatusExpired { name, .. }) if name == "shield"
    )));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::AfflictionRemoved { kind, .. })
            if *kind == opensoulbringer::inventory::AfflictionKind::Poison
    )));
    assert!(!session.item_effects().has_status("P", "shield"));
    assert!(
        !session
            .item_effects()
            .has_affliction("P", opensoulbringer::inventory::AfflictionKind::Poison)
    );
    assert!(joined(&assert_ok(&mut session, "status list")).contains("(no active statuses)"));

    // kill/remove paths.
    assert_err(&mut session, "character remove P");
    assert!(session.entities().find_character_by_name("P").is_some());
    let killed = assert_ok(&mut session, "character kill TARGET");
    assert!(joined(&killed).contains("killed character 'TARGET'"));
    assert!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .is_none()
    );
    assert_err(&mut session, "character kill TARGET");
    let removed = assert_ok(&mut session, "character remove BUDDY");
    assert!(joined(&removed).contains("removed character 'BUDDY'"));
    assert!(session.entities().find_character_by_name("BUDDY").is_none());
    assert_err(&mut session, "character remove BUDDY");
    assert_err(&mut session, "character info BUDDY");
}

#[test]
fn debug_magic_commands_and_flags_including_attunement_sync() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 135);
    assert_ok(
        &mut session,
        "character spawn TARGET target_profile 0.85 1.1",
    );

    let attune = assert_ok(&mut session, "magic attune dreams");
    assert!(joined(&attune).contains("attuned P to Dreams"));
    assert!(
        session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Dreams)
    );
    assert_err(&mut session, "magic attune nonsense");

    let learn1 = assert_ok(&mut session, "magic learn act044");
    assert!(joined(&learn1).contains("learned act044"));
    assert_ok(&mut session, "magic learn E_ACT077");
    assert_ok(&mut session, "magic learn 274");
    assert_err(&mut session, "magic learn 9999");
    assert_err(&mut session, "magic learn no_such_spell");
    assert_err(&mut session, "magic learn act044 NOBODY");

    let list = assert_ok(&mut session, "magic list dreams");
    let list_text = joined(&list);
    assert!(list_text.contains("spells for P in Dreams: 3 entries"));
    assert!(list_text.contains(
        "action_id=290 name_key=e_act044 cost=15 requirement=12 learned=true enabled=true target=Target"
    ));
    assert!(list_text.contains("action_id=320 name_key=e_act077"));
    assert!(list_text.contains("element=Fire"));
    assert_err(&mut session, "magic list nonsense");

    // Cast targeted Fire Bolt, then no-target Minor Heal with explicit character.
    let cast_damage = assert_ok(&mut session, "magic cast act044 TARGET");
    let cast_text = joined(&cast_damage);
    assert!(cast_text.contains("cast act044 (e_act044, id=290) by P"));
    assert!(cast_text.contains("mana 100 -> 85"));
    assert!(cast_text.contains("target=TARGET"));
    assert!(cast_text.contains("effect:"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .secondary[0],
        85
    );
    let target_hp = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .hp;
    assert!(target_hp < 100);

    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.set_hp(50);
    }
    // Explicit '-' means no target so the third argument can be the caster.
    let cast_heal = assert_ok(&mut session, "magic cast e_act077 - P");
    let heal_text = joined(&cast_heal);
    assert!(heal_text.contains("mana 85 -> 65"));
    assert!(heal_text.contains("cast act077"));
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        75
    );

    // Self status spell with one argument (no target).
    let cast_shield = assert_ok(&mut session, "magic cast act078");
    assert!(joined(&cast_shield).contains("mana 65 -> 40"));
    assert!(session.item_effects().has_status("P", "shield"));
    assert_err(&mut session, "magic cast act044 MISSING_TARGET");
    assert_err(&mut session, "magic cast no_such_spell");

    // Seculorum biases, sense availability, and resistance floats.
    assert_ok(&mut session, "set P mana 0");
    assert_err(&mut session, "magic cast act077");
    assert_ok(&mut session, "set P mana 100");
    let seculorum = assert_ok(&mut session, "magic seculorum");
    let seculorum_text = joined(&seculorum);
    assert!(seculorum_text.contains("character: P"));
    assert!(
        seculorum_text
            .contains("seculorum: fire=-1 earth=0 air=0 water=1 spirit=0 total=0 balanced=true")
    );
    assert!(seculorum_text.contains("sense_seculorum: available"));
    assert!(
        seculorum_text
            .contains("resistances: fire=-0.010 spirit=0.000 air=0.000 earth=0.000 water=0.010")
    );
    let target_seculorum = assert_ok(&mut session, "magic seculorum TARGET");
    assert!(joined(&target_seculorum).contains("sense_seculorum: unavailable"));
    assert_err(&mut session, "magic seculorum NOBODY");

    // Flags: list/get/set/remove and f_ATTUNED_* sync.
    let set = assert_ok(&mut session, "flag set test_flag 5");
    assert!(joined(&set).contains("test_flag: <not set> -> 5"));
    assert_eq!(session.flag("test_flag"), Some(5));
    let set0 = assert_ok(&mut session, "flag set other_flag");
    assert!(joined(&set0).contains("other_flag: <not set> -> 0"));
    assert!(joined(&assert_ok(&mut session, "flag get test_flag")).contains("test_flag = 5"));
    assert!(joined(&assert_ok(&mut session, "flag get missing_flag")).contains("<not set>"));
    let flag_list = assert_ok(&mut session, "flag list");
    let flags_text = joined(&flag_list);
    assert!(flags_text.contains("test_flag=5"));
    assert!(flags_text.contains("other_flag=0"));
    assert!(joined(&assert_ok(&mut session, "flag list test_")).contains("test_flag=5"));
    assert!(!joined(&assert_ok(&mut session, "flag list test_")).contains("other_flag"));
    assert!(joined(&assert_ok(&mut session, "flag list zzz")).contains("no flags"));
    assert_err(&mut session, "flag set bad 99999");
    assert_err(&mut session, "flag get");

    assert_ok(&mut session, "flag set f_ATTUNED_STORMS");
    assert!(
        session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Storms)
    );
    assert!(
        joined(&assert_ok(&mut session, "magic seculorum")).contains("sense_seculorum: available")
    );
    let remove_attuned = assert_ok(&mut session, "flag remove f_ATTUNED_STORMS");
    assert!(joined(&remove_attuned).contains("removed flag 'f_ATTUNED_STORMS'"));
    assert_eq!(session.flag("f_ATTUNED_STORMS"), None);
    assert!(
        !session
            .spellbook("P")
            .attuned_schools
            .contains(&SpellSchool::Storms)
    );

    // Removing f_ATTUNED_DREAMS clears the attuned school and its named
    // spells from the stored spellbook.
    let mut flag_session = debug_session(&fixture, 136);
    assert_ok(&mut flag_session, "flag set f_ATTUNED_DREAMS");
    let flagged_book = flag_session.spellbook("P");
    assert!(flagged_book.attuned_schools.contains(&SpellSchool::Dreams));
    assert!(flagged_book.learned_spells.contains(&290));
    assert!(flagged_book.learned_spells.contains(&320));
    assert!(flagged_book.learned_spells.contains(&274));
    let removed_dreams = assert_ok(&mut flag_session, "flag remove f_ATTUNED_DREAMS");
    assert!(joined(&removed_dreams).contains("removed flag 'f_ATTUNED_DREAMS'"));
    let cleared_book = flag_session.spellbook("P");
    assert!(!cleared_book.attuned_schools.contains(&SpellSchool::Dreams));
    assert!(!cleared_book.learned_spells.contains(&290));
    assert!(!cleared_book.learned_spells.contains(&320));
    assert!(!cleared_book.learned_spells.contains(&274));
    assert_err(&mut flag_session, "magic learn act044");
    // Removing the flag also clears independently learned spells in that
    // school while attuned through stored state.
    assert_ok(&mut flag_session, "magic attune dreams");
    assert_ok(&mut flag_session, "magic learn act044");
    assert_ok(&mut flag_session, "flag set f_ATTUNED_DREAMS");
    assert_ok(&mut flag_session, "flag remove f_ATTUNED_DREAMS");
    let cleared_again = flag_session.spellbook("P");
    assert!(!cleared_again.attuned_schools.contains(&SpellSchool::Dreams));
    assert!(!cleared_again.learned_spells.contains(&290));

    let remove = assert_ok(&mut session, "flag remove test_flag");
    assert!(joined(&remove).contains("removed flag 'test_flag' (was 5)"));
    assert_eq!(session.flag("test_flag"), None);
    let remove_missing = assert_ok(&mut session, "flag remove test_flag");
    assert!(joined(&remove_missing).contains("was not set"));
    assert!(joined(&assert_ok(&mut session, "flag get test_flag")).contains("<not set>"));
}

#[test]
fn debug_item_add_transaction_nested_drop_and_missing_inventory() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 140);
    assert_ok(&mut session, "character spawn PACK pack_profile 0.85 1.1");

    // Non-stackable helm: 26 units cannot fit in 25 slots. The failed command
    // must not leave partial stacks or orphan pool instances.
    let active_before = session.items().active_count();
    let pool_len_before = session.items().len();
    let pack_before = session.character_inventory("PACK").unwrap().clone();
    let failed_all = assert_err(&mut session, "item add helm 26 PACK");
    assert!(joined(&failed_all).contains("could not add item"));
    assert_eq!(session.items().active_count(), active_before);
    assert_eq!(session.items().len(), pool_len_before);
    assert_eq!(session.character_inventory("PACK").unwrap(), &pack_before);

    assert_ok(&mut session, "item add helm 25 PACK");
    let active_full = session.items().active_count();
    let pool_len_full = session.items().len();
    let pack_full = session.character_inventory("PACK").unwrap().clone();
    let failed_one = assert_err(&mut session, "item add helm 1 PACK");
    assert!(joined(&failed_one).contains("could not add item"));
    assert_eq!(session.items().active_count(), active_full);
    assert_eq!(session.items().len(), pool_len_full);
    assert_eq!(session.character_inventory("PACK").unwrap(), &pack_full);

    // Nested container stack: a partial drop is rejected before any mutation.
    assert_ok(&mut session, "item add sack 1");
    session
        .execute_action(
            "AwardObjToContainerInBackpack",
            &["apple", "inner", "5", "P", "sack", "sack"],
        )
        .expect("award nested apples");
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        5
    );
    let nested_reject = assert_err(&mut session, "item drop apple 2");
    assert!(
        joined(&nested_reject).contains("cannot partially drop nested stack"),
        "{:?}",
        nested_reject.lines
    );
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        5
    );
    assert!(
        !session
            .items()
            .iter_active()
            .any(|(_, instance)| instance.tag == "demo"),
        "rejected nested drop must not move items to the world"
    );
    let drop_all = assert_ok(&mut session, "item drop apple 5");
    assert!(joined(&drop_all).contains("dropped 5x apple"));
    assert_eq!(
        session
            .character_inventory("P")
            .unwrap()
            .backpack
            .count_item_recursive(session.items(), session.item_db(), "apple")
            .unwrap(),
        0
    );
    let dropped = session
        .items()
        .iter_active()
        .filter(|(_, instance)| instance.tag == "demo")
        .collect::<Vec<_>>();
    assert_eq!(dropped.len(), 1);
    assert_eq!(dropped[0].1.stack_count, 5);

    // A valid entity without an inventory entry: failed add restores exact
    // prior absence of the inventory entry with no pool changes.
    let mut spawn = CharacterSpawn::new("RAW", "raw_profile");
    spawn.position = WorldPosition::new(182, 282, 0);
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn raw character");
    assert!(session.character_inventory("RAW").is_none());
    let active_before_raw = session.items().active_count();
    let pool_len_before_raw = session.items().len();
    let raw_failed = assert_err(&mut session, "item add helm 1000 RAW");
    assert!(joined(&raw_failed).contains("could not add item"));
    assert!(
        session.character_inventory("RAW").is_none(),
        "failed transactional add must remove the newly created inventory entry"
    );
    assert_eq!(session.items().active_count(), active_before_raw);
    assert_eq!(session.items().len(), pool_len_before_raw);
    assert!(session.entities().find_character_by_name("RAW").is_some());
    let missing = assert_err(&mut session, "item remove apple 1 RAW");
    assert!(
        joined(&missing).contains("has no item"),
        "{:?}",
        missing.lines
    );
}

#[test]
fn debug_status_capacity_rejection_and_event_stream() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 141);
    for index in 0..32 {
        assert_ok(&mut session, &format!("status apply cap{index} 10 1"));
    }
    assert_eq!(session.active_statuses("P").len(), 32);
    assert!(
        session
            .pending_events()
            .iter()
            .filter(|event| matches!(
                event,
                SessionEvent::ItemEffect(ItemEffectEvent::StatusApplied { .. })
            ))
            .count()
            >= 32
    );
    let recent_before = session.item_effects().recent_events().len();
    let pending_before = session.pending_events().len();
    let overflow = assert_err(&mut session, "status apply overflow 10 1");
    assert!(joined(&overflow).contains("capacity"));
    assert!(!session.item_effects().has_status("P", "overflow"));
    assert_eq!(session.item_effects().recent_events().len(), recent_before);
    assert_eq!(session.pending_events().len(), pending_before);

    // Refreshing an existing status still works at capacity.
    assert_ok(&mut session, "status apply cap0 20 2");
    assert_eq!(session.pending_events().len(), pending_before + 1);
    assert_eq!(session.active_statuses("P").len(), 32);

    for _ in 0..64 {
        assert_ok(&mut session, "affliction add poison 10 1");
    }
    assert_eq!(session.active_afflictions("P").len(), 64);
    let recent_before = session.item_effects().recent_events().len();
    let pending_before = session.pending_events().len();
    let affliction_overflow = assert_err(&mut session, "affliction add poison 10 1");
    assert!(joined(&affliction_overflow).contains("capacity"));
    assert_eq!(session.item_effects().recent_events().len(), recent_before);
    assert_eq!(session.pending_events().len(), pending_before);
    assert_eq!(session.active_afflictions("P").len(), 64);

    let clear = assert_ok(&mut session, "status clear");
    assert!(joined(&clear).contains("32 status(s) and 64 affliction(s)"));
    assert!(session.active_statuses("P").is_empty());
    assert!(session.active_afflictions("P").is_empty());
    session.tick();
    let drained = assert_ok(&mut session, "events 200");
    let event_text = joined(&drained);
    assert!(event_text.contains("StatusExpired"));
    assert!(event_text.contains("AfflictionRemoved"));
}

#[test]
fn debug_vig_active_map_registration_and_duplicate_resolution() {
    let fixture = debug_fixture();
    fixture.write_text(
        "data/script/demo.s",
        concat!(
            "VIG ActiveVig TRUE\r\n",
            "    Add gg_active\r\n",
            "END\r\n",
            "VIG Compound ONESEC && !gg_done\r\n",
            "    Add gg_compound\r\n",
            "END\r\n",
        ),
    );
    fixture.write_text(
        "data/script/thard.s",
        "VIG InactiveVig TRUE\r\n    Add gg_inactive\r\nEND\r\n",
    );
    fixture.write_text(
        "data/script/dup_a.s",
        "VIG DupVig TRUE\r\n    Add gg_dup_a\r\nEND\r\n",
    );
    fixture.write_text(
        "data/script/dup_b.s",
        "VIG DupVig FALSE\r\n    Add gg_dup_b\r\nEND\r\n",
    );
    let mut session = debug_session(&fixture, 142);

    let vigs = assert_ok(&mut session, "vig list");
    let vigs_text = joined(&vigs);
    assert!(vigs_text.contains("VIGs: 3 entry(ies)"));
    assert!(vigs_text.contains("ActiveVig"));
    assert!(vigs_text.contains("Compound"));
    assert!(vigs_text.contains("ONESEC && !gg_done"));
    assert!(vigs_text.contains("DupVig"));
    assert!(vigs_text.contains("dup_b.s:1"));
    assert!(vigs_text.contains("condition=FALSE"));
    assert!(
        vigs_text.contains("warning: duplicate VIG 'dupvig'")
            || vigs_text.contains("warning: duplicate VIG 'DupVig'"),
        "{vigs_text}"
    );
    assert!(vigs_text.contains("dup_a.s:1"));
    assert!(vigs_text.contains("dup_b.s:1"));
    assert!(vigs_text.contains("registered=dup_b.s:1"));
    assert!(!vigs_text.contains("InactiveVig"));
    assert!(!vigs_text.contains("Atom("));
    let script_filtered = joined(&assert_ok(&mut session, "vig list dup_b.s"));
    assert!(script_filtered.contains("DupVig"));
    assert!(script_filtered.contains("warning: duplicate VIG"));
    let condition_filtered = joined(&assert_ok(&mut session, "vig list FALSE"));
    assert!(condition_filtered.contains("DupVig"));
    assert!(condition_filtered.contains("warning: duplicate VIG"));

    let inactive_run = assert_err(&mut session, "vig run InactiveVig");
    assert!(joined(&inactive_run).contains("unknown VIG"));
    let inactive_try = assert_err(&mut session, "vig try InactiveVig");
    assert!(joined(&inactive_try).contains("unknown VIG"));

    // The registered duplicate is the last definition (dup_b, condition
    // FALSE); try reports the false condition and run executes dup_b only.
    let dup_try = assert_ok(&mut session, "vig try DupVig");
    assert!(joined(&dup_try).contains("condition is false"));
    let dup_run = assert_ok(&mut session, "vig run DupVig");
    assert!(joined(&dup_run).contains("ran VIG 'DupVig'"));
    assert!(session.flag("gg_dup_b").is_some());
    assert!(session.flag("gg_dup_a").is_none());

    let active_run = assert_ok(&mut session, "vig run ActiveVig");
    assert!(joined(&active_run).contains("ran VIG 'ActiveVig'"));
    assert!(session.flag("gg_active").is_some());

    // Loading the inactive map swaps the registered active level VIG set.
    assert_ok(&mut session, "map load thard");
    let thard_vigs = joined(&assert_ok(&mut session, "vig list"));
    assert!(thard_vigs.contains("InactiveVig"));
    assert!(!thard_vigs.contains("ActiveVig"));
    let thard_run = assert_ok(&mut session, "vig run InactiveVig");
    assert!(joined(&thard_run).contains("ran VIG 'InactiveVig'"));
    assert!(session.flag("gg_inactive").is_some());
}

#[test]
fn debug_status_capacity_blocks_item_spell_and_scroll_false_events() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 150);
    for index in 0..32 {
        assert_ok(&mut session, &format!("status apply fill{index} 100 1"));
    }
    assert_eq!(session.active_statuses("P").len(), 32);
    assert_ok(&mut session, "item add ptn_haste 1");
    assert_ok(&mut session, "item add mscroll_haste 1");
    assert_ok(&mut session, "magic attune dreams");

    let has_status_applied = |session: &GameSession, name: &str| {
        session.pending_events().iter().any(|event| {
            matches!(
                event,
                SessionEvent::ItemEffect(ItemEffectEvent::StatusApplied { name: event_name, .. })
                    if event_name.eq_ignore_ascii_case(name)
            )
        }) || session.item_effects().recent_events().iter().any(|event| {
            matches!(
                event,
                ItemEffectEvent::StatusApplied { name: event_name, .. }
                    if event_name.eq_ignore_ascii_case(name)
            )
        })
    };

    // Status potion at capacity: consumed, no StatusApplied, status unchanged.
    let hp_before = session.entities().find_character_by_name("P").unwrap().hp;
    let potion = assert_ok(&mut session, "item use ptn_haste");
    assert!(joined(&potion).contains("used ptn_haste"));
    assert!(!session.item_effects().has_status("P", "haste"));
    assert_eq!(session.active_statuses("P").len(), 32);
    assert!(!has_status_applied(&session, "haste"));
    assert_eq!(
        session.entities().find_character_by_name("P").unwrap().hp,
        hp_before
    );

    // Named spell Status at capacity: mana/SpellCast semantics continue, no
    // false StatusApplied, truthful outcome text.
    let mana_before = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .secondary[0];
    let cast = assert_ok(&mut session, "magic cast act078");
    let cast_text = joined(&cast);
    assert!(cast_text.contains("not applied"));
    assert!(cast_text.contains("capacity reached"));
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .secondary[0],
        mana_before - 25
    );
    assert!(!session.item_effects().has_status("P", "shield"));
    assert_eq!(session.active_statuses("P").len(), 32);
    assert!(!has_status_applied(&session, "shield"));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::SpellCast { spell, source, .. })
            if spell == "act078" && source == "spell"
    )));

    // Scroll status spell at capacity: no false StatusApplied event and the
    // status table remains full and unchanged.
    let scroll = assert_ok(&mut session, "item use mscroll_haste");
    assert!(joined(&scroll).contains("used mscroll_haste"));
    assert!(!session.item_effects().has_status("P", "haste"));
    assert_eq!(session.active_statuses("P").len(), 32);
    assert!(!has_status_applied(&session, "haste"));
    assert!(session.pending_events().iter().any(|event| matches!(
        event,
        SessionEvent::ItemEffect(ItemEffectEvent::SpellCast { spell, source, .. })
            if spell == "haste" && source == "scroll"
    )));
}

#[test]
fn debug_set_hp_guards_respawn_and_player_death_ai_notification() {
    let fixture = debug_fixture();

    // Relation-3 guarded target rejects set hp 0 without false change.
    let mut session = debug_session(&fixture, 151);
    let mut warded = Profile::new(
        "Warded_Profile",
        "WP",
        Option::<String>::None,
        Option::<String>::None,
    );
    warded.relation = 3;
    session
        .dialogue_mut()
        .profiles_mut()
        .register_profile(warded);
    assert_ok(
        &mut session,
        "character spawn WARDED Warded_Profile 1.5 0.5",
    );
    let guarded = assert_err(&mut session, "set WARDED hp 0");
    let guarded_text = joined(&guarded);
    assert!(guarded_text.contains("skipped"), "{guarded_text}");
    assert!(guarded_text.contains("RelationBlocked"), "{guarded_text}");
    let warded_char = session.entities().find_character_by_name("WARDED").unwrap();
    assert_eq!(warded_char.hp, 100);
    assert!(warded_char.is_alive());

    // Player flag-2 guard rejects set hp 0 without false change.
    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.unknown_a8 |= 2;
    }
    let flag2 = assert_err(&mut session, "set P hp 0");
    let flag2_text = joined(&flag2);
    assert!(flag2_text.contains("skipped"), "{flag2_text}");
    assert!(flag2_text.contains("PlayerFlag2Guard"), "{flag2_text}");
    let player = session.entities().find_character_by_name("P").unwrap();
    assert_eq!(player.hp, 50);
    assert!(player.is_alive());
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .unknown_a8 &= !2;

    // Player respawn-on-zero uses the damage/respawn pipeline and coherent
    // cleanup: truthful old -> max HP output, respawn event, no stale state.
    let mut respawn = debug_session(&fixture, 152);
    respawn.set_player_respawn_on_zero(true);
    assert_ok(
        &mut respawn,
        "character spawn TARGET target_profile 0.85 1.1",
    );
    assert!(matches!(
        respawn.target_select("TARGET"),
        opensoulbringer::session::TargetSelectionOutcome::Selected { .. }
    ));
    let p_id = respawn.entities().find_character_by_name("P").unwrap().id;
    let respawn_out = assert_ok(&mut respawn, "set P hp 0");
    let respawn_text = joined(&respawn_out);
    assert!(respawn_text.contains("P hp: 50 -> 100 (respawned)"));
    let revived_player = respawn.entities().find_character_by_name("P").unwrap();
    assert_eq!(revived_player.hp, 100);
    assert!(revived_player.is_alive());
    assert_eq!(revived_player.unknown_a8 & 1, 0);
    assert!(respawn.recent_combat_events().iter().any(|event| matches!(
        event,
        opensoulbringer::combat::CombatEvent::PlayerRespawned { .. }
    )));
    assert!(!respawn.recent_combat_events().iter().any(|event| matches!(
        event,
        opensoulbringer::combat::CombatEvent::PlayerDied { .. }
    )));
    let p_actor_id = respawn.ai().find_actor_by_name("P").expect("P actor");
    let p_actor = respawn.ai().actor(p_actor_id).expect("P actor state");
    assert!(p_actor.alive);
    assert!(!p_actor.damaged);
    assert!(!p_actor.animation.hurt_requested);
    assert_eq!(p_actor.target, None);
    assert_eq!(respawn.combat_target(), None);
    assert!(respawn.combat().attack_snapshot(p_id.0).is_none());
    assert_eq!(respawn.take_game_over_request(), None);
    let respawn_anim = respawn.character_animation("P").expect("P animation");
    assert!(!respawn_anim.dead);
    assert_ne!(respawn_anim.kind, AnimationClipKind::Hurt);
    assert_ne!(respawn_anim.kind, AnimationClipKind::Death);

    // Player lethal damage notifies AI death and clears other actors' target
    // pointers in both `damage P` and `set P hp 0` paths.
    let mut lethal = debug_session(&fixture, 153);
    assert_ok(&mut lethal, "character spawn NPC npc_profile 0.85 1.1");
    let p_id = lethal.entities().find_character_by_name("P").unwrap().id;
    let npc_actor = lethal.ai().find_actor_by_name("NPC").expect("NPC actor");
    lethal
        .entities_mut()
        .character_by_name_mut("NPC")
        .unwrap()
        .ai
        .target = Some(p_id);
    let killed = assert_ok(&mut lethal, "damage P 999");
    assert!(joined(&killed).contains("died=true"));
    assert!(lethal.player_is_dead());
    assert_eq!(
        lethal.ai().actor(npc_actor).expect("NPC actor").target,
        None
    );
    assert_eq!(
        lethal
            .entities()
            .find_character_by_name("NPC")
            .unwrap()
            .ai
            .target,
        None
    );

    assert_ok(&mut lethal, "set P hp 25");
    assert!(lethal.player_is_alive());
    lethal
        .entities_mut()
        .character_by_name_mut("NPC")
        .unwrap()
        .ai
        .target = Some(p_id);
    let set_dead = assert_ok(&mut lethal, "set P hp 0");
    assert!(joined(&set_dead).contains("P hp: 25 -> 0"));
    assert!(lethal.player_is_dead());
    assert_eq!(
        lethal.ai().actor(npc_actor).expect("NPC actor").target,
        None
    );
    assert_eq!(
        lethal
            .entities()
            .find_character_by_name("NPC")
            .unwrap()
            .ai
            .target,
        None
    );
}

#[test]
fn debug_walk_command_controllers_movement_modes_and_errors() {
    let fixture = debug_fixture();
    fixture.write_text(
        "levels/demo/spos.dat",
        concat!(
            "100,200,0.5,64,64\r\n",
            "DM_start\r\n",
            "NULL\r\n",
            "150,250,0.25,64,64\r\n",
            "pP_START\r\n",
            "NULL\r\n",
            "300,420,0.0,64,64\r\n",
            "blk\r\n",
            "NULL\r\n",
            "820,60,0.0,64,64\r\n",
            "far\r\n",
            "NULL\r\n",
        ),
    );
    let mut session = debug_session(&fixture, 170);
    let walk_help = assert_ok(&mut session, "help walk");
    assert!(joined(&walk_help).contains("usage: walk <pos> [walk|run]"));

    let start = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    let out = assert_ok(&mut session, "walk far");
    let text = joined(&out);
    assert!(text.contains("P walking to far"), "{text}");
    assert!(text.contains("simulation paused"), "{text}");
    let snapshot = session.game_snapshot();
    let p_actor = snapshot
        .ai
        .actors
        .iter()
        .find(|actor| actor.script_name == "P")
        .expect("P actor");
    assert_eq!(p_actor.active_controller, ControllerLabel::MoveTo);
    assert_eq!(p_actor.target, None);
    match &p_actor.controllers[0].kind {
        ControllerKind::MoveTo(move_to) => {
            let expected_x = 820.0 + 32.0;
            let expected_y = 60.0 + 32.0;
            assert!((move_to.destination.x - expected_x).abs() < 1e-3);
            assert!((move_to.destination.y - expected_y).abs() < 1e-3);
            assert_eq!(move_to.mode.as_deref(), Some("walk"));
            assert_eq!(move_to.force_run, Some(false));
        }
        other => panic!("expected MoveTo controller, got {other:?}"),
    }

    let expected_walk = Some((852.0, 92.0, Some("walk".to_owned()), Some(false)));
    assert_eq!(p_move_to_controller(&session), expected_walk);

    // Failed walk attempts preserve the active controller.
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .locked = true;
    let locked_active = assert_err(&mut session, "walk blk");
    assert!(joined(&locked_active).contains("locked"));
    assert_eq!(p_move_to_controller(&session), expected_walk);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .locked = false;

    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .frozen = true;
    let frozen_active = assert_err(&mut session, "walk blk");
    assert!(joined(&frozen_active).contains("frozen"));
    assert_eq!(p_move_to_controller(&session), expected_walk);
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .frozen = false;

    let p_actor_id = session.ai().find_actor_by_name("P").expect("P actor");
    session
        .ai_mut()
        .set_busy_guard(p_actor_id, true)
        .expect("set busy guard");
    let busy_active = assert_err(&mut session, "walk blk");
    assert!(
        joined(&busy_active).contains("busy"),
        "{:?}",
        busy_active.lines
    );
    session
        .ai_mut()
        .set_busy_guard(p_actor_id, false)
        .expect("clear busy guard");
    assert_eq!(p_move_to_controller(&session), expected_walk);

    let destination = WorldPosition::new(852, 92, 0);
    let start_dist = (((f64::from(start.x) - f64::from(destination.x)).powi(2))
        + ((f64::from(start.y) - f64::from(destination.y)).powi(2)))
    .sqrt();
    let mut moved = false;
    let mut arrived = false;
    for _ in 0..600 {
        session.tick();
        let position = session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .position;
        if position != start {
            moved = true;
        }
        let idle = session
            .game_snapshot()
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor")
            .idle;
        if idle {
            arrived = true;
            break;
        }
    }
    assert!(moved, "MoveTo controller must move the player");
    let end = session
        .entities()
        .find_character_by_name("P")
        .unwrap()
        .position;
    let end_dist = (((f64::from(end.x) - f64::from(destination.x)).powi(2))
        + ((f64::from(end.y) - f64::from(destination.y)).powi(2)))
    .sqrt();
    assert!(end_dist < start_dist, "player must move toward destination");
    assert!(arrived, "MoveTo controller must finish on arrival");
    assert!(
        end_dist <= 70.0 + 1e-3,
        "MoveTo controller must finish within the arrival radius of the named point: {end:?} vs {destination:?}"
    );

    // Case-insensitive command and run mode.
    let run_out = assert_ok(&mut session, "WALK FAR RUN");
    assert!(
        joined(&run_out).contains("P running to far"),
        "{:?}",
        run_out.lines
    );
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert_eq!(p_actor.active_controller, ControllerLabel::MoveTo);
        match &p_actor.controllers[0].kind {
            ControllerKind::MoveTo(move_to) => {
                assert_eq!(move_to.mode.as_deref(), Some("run"));
                assert_eq!(move_to.force_run, Some(true));
            }
            other => panic!("expected MoveTo controller, got {other:?}"),
        }
    }

    let missing = assert_err(&mut session, "walk missing_point");
    assert!(joined(&missing).contains("not found"));
    let bad_mode = assert_err(&mut session, "walk far sprint");
    assert!(joined(&bad_mode).starts_with("error: usage: walk <pos> [walk|run]"));
    assert_err(&mut session, "walk");
    assert_err(&mut session, "walk far extra");

    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .frozen = true;
    let frozen = assert_err(&mut session, "walk far");
    assert!(joined(&frozen).contains("frozen"));
    {
        let player = session.entities_mut().character_by_name_mut("P").unwrap();
        player.ai.frozen = false;
        player.ai.locked = true;
    }
    let locked = assert_err(&mut session, "walk far");
    assert!(joined(&locked).contains("locked"));
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .locked = false;

    assert_ok(&mut session, "set P hp 0");
    let dead = assert_err(&mut session, "walk far");
    assert!(joined(&dead).contains("dead"));

    let empty_fixture = Fixture::new();
    let mut empty = GameSession::new(
        SessionConfig::new(&empty_fixture.root)
            .with_seed(1)
            .without_scripts(),
    )
    .expect("empty session");
    let no_map_walk = assert_err(&mut empty, "walk far");
    assert!(joined(&no_map_walk).contains("no map"));
}

#[test]
fn debug_attack_start_stop_controllers_errors_and_combat() {
    let fixture = debug_fixture();
    let mut session = debug_session(&fixture, 171);
    assert_ok(
        &mut session,
        "character spawn TARGET target_profile 0.85 1.1",
    );
    let attack_help = assert_ok(&mut session, "help attack");
    assert!(joined(&attack_help).contains("attack start <who> <target>"));
    assert!(joined(&attack_help).contains("attack stop <who> [target]"));

    let start = assert_ok(&mut session, "attack start P TARGET");
    let start_text = joined(&start);
    assert!(start_text.contains("P attacking TARGET"), "{start_text}");
    assert!(start_text.contains("controller=Attack"), "{start_text}");
    let target_id = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .id;
    let p_id = session.entities().find_character_by_name("P").unwrap().id;
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert_eq!(p_actor.active_controller, ControllerLabel::Attack);
        assert_eq!(p_actor.target, session.ai().find_actor_by_name("TARGET"));
        match &p_actor.controllers[0].kind {
            ControllerKind::Attack(attack) => {
                assert_eq!(attack.style, opensoulbringer::ai::AttackStyle::AttackDemo2);
                assert_eq!(attack.target, session.ai().find_actor_by_name("TARGET"));
            }
            other => panic!("expected Attack controller, got {other:?}"),
        }
    }
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .ai
            .target,
        Some(target_id)
    );
    let duplicate = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&duplicate).contains("already attacking"));

    // Advance ticks: controller emits attacks and damages the target.
    let hp_before = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .hp;
    let requests_before = session
        .game_snapshot()
        .ai_combat
        .recent_attack_requests
        .len();
    session.advance_ticks(30);
    let hp_after = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .hp;
    assert!(
        hp_after < hp_before
            || session.recent_combat_events().iter().any(|event| matches!(
                event,
                opensoulbringer::combat::CombatEvent::DamageApplied { .. }
            )),
        "attack controller must produce combat activity"
    );
    assert!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .len()
            > requests_before
    );

    let stop = assert_ok(&mut session, "attack stop P TARGET");
    let stop_text = joined(&stop);
    assert!(
        stop_text.contains("stopped P attack (target TARGET)"),
        "{stop_text}"
    );
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert!(p_actor.idle, "stopped actor must be idle");
        assert!(p_actor.controllers.is_empty());
        assert_eq!(p_actor.target, None);
        assert_eq!(p_actor.velocity.x, 0.0);
        assert_eq!(p_actor.velocity.y, 0.0);
    }
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .unwrap()
            .ai
            .target,
        None
    );
    assert!(session.combat().attack_snapshot(p_id.0).is_none());
    let hp_stopped = session
        .entities()
        .find_character_by_name("TARGET")
        .unwrap()
        .hp;
    let requests_stopped = session
        .game_snapshot()
        .ai_combat
        .recent_attack_requests
        .len();
    session.advance_ticks(25);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("TARGET")
            .unwrap()
            .hp,
        hp_stopped,
        "stopped attack must not deal more damage"
    );
    assert_eq!(
        session
            .game_snapshot()
            .ai_combat
            .recent_attack_requests
            .len(),
        requests_stopped,
        "stopped attack must not emit more requests"
    );

    let idle_stop = assert_err(&mut session, "attack stop P TARGET");
    assert!(
        joined(&idle_stop).contains("is not attacking 'TARGET'"),
        "{:?}",
        idle_stop.lines
    );

    // Case-insensitive start/stop with canonical target matching.
    let lower_start = assert_ok(&mut session, "ATTACK START p target");
    assert!(joined(&lower_start).contains("P attacking TARGET"));
    let mismatch = assert_err(&mut session, "attack stop p p");
    assert!(
        joined(&mismatch).contains("is attacking 'TARGET', not 'P'"),
        "{:?}",
        mismatch.lines
    );
    {
        let snapshot = session.game_snapshot();
        let p_actor = snapshot
            .ai
            .actors
            .iter()
            .find(|actor| actor.script_name == "P")
            .expect("P actor");
        assert_eq!(p_actor.active_controller, ControllerLabel::Attack);
        assert_eq!(p_actor.target, session.ai().find_actor_by_name("TARGET"));
    }
    let lower_stop = assert_ok(&mut session, "attack STOP p target");
    assert!(joined(&lower_stop).contains("stopped P attack (target TARGET)"));
    assert!(joined(&assert_err(&mut session, "attack stop P MISSING")).contains("not found"));

    assert!(joined(&assert_err(&mut session, "attack start P P")).contains("cannot attack self"));
    assert!(joined(&assert_err(&mut session, "attack start P MISSING")).contains("not found"));
    assert!(joined(&assert_err(&mut session, "attack start MISSING P")).contains("not found"));
    assert!(
        joined(&assert_err(&mut session, "attack start P"))
            .starts_with("error: usage: attack start <who> <target>")
    );
    assert!(
        joined(&assert_err(&mut session, "attack stop"))
            .starts_with("error: usage: attack stop <who> [target]")
    );
    let unknown_sub = assert_err(&mut session, "attack dance P");
    assert!(joined(&unknown_sub).contains("unknown command 'attack dance'"));
    assert!(joined(&unknown_sub).contains("type 'help'"));
    assert!(joined(&assert_err(&mut session, "attack stop NOBODY")).contains("not found"));

    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .frozen = true;
    let frozen = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&frozen).contains("frozen"));
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .frozen = false;

    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .locked = true;
    let locked = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&locked).contains("locked"));
    session
        .entities_mut()
        .character_by_name_mut("P")
        .unwrap()
        .ai
        .locked = false;

    let p_actor_id = session.ai().find_actor_by_name("P").expect("P actor");
    session
        .ai_mut()
        .set_busy_guard(p_actor_id, true)
        .expect("set busy guard");
    let busy = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&busy).contains("busy"));
    session
        .ai_mut()
        .set_busy_guard(p_actor_id, false)
        .expect("clear busy guard");

    assert_ok(&mut session, "damage TARGET 9999");
    let dead_target = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&dead_target).contains("dead"));
    assert_ok(&mut session, "set TARGET hp 50");
    assert_ok(&mut session, "set P hp 0");
    let dead_who = assert_err(&mut session, "attack start P TARGET");
    assert!(joined(&dead_who).contains("dead"));
    assert_ok(&mut session, "set P hp 100");

    let npc_start = assert_ok(&mut session, "attack start TARGET P");
    assert!(joined(&npc_start).contains("TARGET attacking P"));
    let p_actor_id = session.ai().find_actor_by_name("P").expect("P actor");
    let target_actor_id = session
        .ai()
        .find_actor_by_name("TARGET")
        .expect("TARGET actor");
    assert_eq!(
        session.ai().actor(target_actor_id).unwrap().target,
        Some(p_actor_id)
    );
    let npc_stop = assert_ok(&mut session, "attack stop TARGET");
    assert!(joined(&npc_stop).contains("stopped TARGET attack (target P)"));
    assert!(session.ai().actor(target_actor_id).unwrap().is_idle());
    assert_eq!(session.ai().actor(target_actor_id).unwrap().target, None);
}

#[test]
fn debug_interact_targets_doors_keys_objects_and_errors() {
    let fixture = interaction_fixture();
    let mut session = debug_session(&fixture, 172);
    let interact_help = assert_ok(&mut session, "help interact");
    let interact_help_text = joined(&interact_help);
    assert!(interact_help_text.contains("usage: interact [<target>] [with <item>]"));
    assert!(interact_help_text.contains("interact dallis with allis_key"));
    assert!(interact_help_text.contains("interact <object>"));
    assert!(!interact_help_text.contains("lever"));

    // Named character interaction uses the normal talk path.
    assert_ok(&mut session, "character spawn NPC npc_profile 0.75 1.1");
    let talk = assert_ok(&mut session, "interact npc");
    let talk_text = joined(&talk);
    assert!(
        talk_text.contains("interact: Talking to NPC"),
        "{talk_text}"
    );
    assert!(talk_text.contains("dialogue starts"), "{talk_text}");
    assert!(
        session
            .dialogue()
            .message_queue()
            .iter()
            .any(|message| message == "iNPC")
    );
    assert!(joined(&assert_err(&mut session, "interact P")).contains("cannot interact"));
    assert!(joined(&assert_err(&mut session, "interact MISSING")).contains("not found"));

    // Named door toggles case-insensitively.
    session
        .entities_mut()
        .door_by_map_name_mut("demo", "d1")
        .unwrap()
        .close_direct();
    place_debug_player(&mut session, 120, 300);
    let open = assert_ok(&mut session, "interact D1");
    assert!(
        joined(&open).contains("interact: Opened d1"),
        "{:?}",
        open.lines
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Open
    );
    let close = assert_ok(&mut session, "interact d1");
    assert!(joined(&close).contains("interact: Closed d1"));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Closed
    );

    // Locked door + item-on-target key flow.
    {
        let door = session
            .entities_mut()
            .door_by_map_name_mut("demo", "d1")
            .unwrap();
        door.lock_direct();
        if !door.keys.iter().any(|key| key == "allis_key") {
            door.keys.push("allis_key".to_owned());
        }
    }
    let locked = assert_err(&mut session, "interact d1");
    assert!(joined(&locked).contains("locked"));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Locked
    );
    assert!(
        joined(&assert_err(&mut session, "interact d1 with no_such_item")).contains("not found")
    );
    assert!(
        joined(&assert_err(&mut session, "interact d1 with allis_key"))
            .contains("not in player P inventory")
    );
    assert_ok(&mut session, "item add apple 1");
    let wrong_key = assert_err(&mut session, "interact d1 with apple");
    assert!(joined(&wrong_key).contains("does not unlock door"));
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Locked
    );
    assert_ok(&mut session, "item add allis_key 1");
    let pending_before = session.pending_events().len();
    let item_log_before = session.item_use_log().len();
    let unlock = assert_ok(&mut session, "interact D1 WITH ALLIS_KEY");
    assert!(
        joined(&unlock).contains("interact: Unlocked d1 with allis_key"),
        "{:?}",
        unlock.lines
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Open
    );
    assert_eq!(item_count(&session, "allis_key"), 1);
    {
        let new_events = &session.pending_events()[pending_before..];
        let key_hooks = new_events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    SessionEvent::ItemEffect(ItemEffectEvent::KeyDoorHook {
                        owner,
                        marker,
                        ..
                    }) if owner == "P" && marker == "nf_tdoor"
                )
            })
            .count();
        let transitions = new_events
            .iter()
            .filter(|event| {
                matches!(
                    event,
                    SessionEvent::DoorTransition { name, .. } if name == "d1"
                )
            })
            .count();
        assert_eq!(key_hooks, 1, "key use must emit one KeyDoorHook event");
        assert_eq!(
            transitions, 1,
            "targeted key unlock must emit one DoorTransition"
        );
        assert_eq!(session.item_use_log().len(), item_log_before + 1);
        let logged = session.item_use_log().last().expect("item-use log entry");
        assert!(logged.applied);
        assert_eq!(logged.spec.object_id, "allis_key");
        assert_eq!(logged.consumed_units, 0);
        assert!(
            session
                .item_effect_snapshot()
                .recent_events
                .iter()
                .any(|event| matches!(
                    event,
                    ItemEffectEvent::KeyDoorHook { owner, marker, .. }
                        if owner == "P" && marker == "nf_tdoor"
                ))
        );
    }
    let not_locked = assert_err(&mut session, "interact d1 with allis_key");
    assert!(joined(&not_locked).contains("not locked"));
    let unsupported = assert_err(&mut session, "interact NPC with allis_key");
    assert!(joined(&unsupported).contains("unsupported target type"));

    // A key held in equipment (not the backpack) also works and is not consumed.
    session
        .entities_mut()
        .door_by_map_name_mut("demo", "d1")
        .unwrap()
        .lock_direct();
    let key_id = session
        .character_inventory("P")
        .expect("P inventory")
        .backpack
        .find_by_id_recursive(session.items(), session.item_db(), "allis_key")
        .expect("find key")
        .expect("key in backpack");
    let mut inventory = session
        .character_inventory("P")
        .expect("P inventory")
        .clone();
    inventory
        .backpack
        .remove_item_recursive(session.items_mut(), key_id)
        .expect("move key out of backpack");
    inventory.equipment.make_held(Some(key_id));
    *session.character_inventory_mut("P").expect("P inventory") = inventory;
    assert_eq!(item_count(&session, "allis_key"), 0);
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .equipment
            .held,
        Some(key_id)
    );
    let pending_before = session.pending_events().len();
    let item_log_before = session.item_use_log().len();
    let held_unlock = assert_ok(&mut session, "interact d1 with allis_key");
    assert!(
        joined(&held_unlock).contains("interact: Unlocked d1 with allis_key"),
        "{:?}",
        held_unlock.lines
    );
    assert_eq!(
        session
            .entities()
            .door_by_map_name("demo", "d1")
            .unwrap()
            .state,
        DoorState::Open
    );
    assert_eq!(item_count(&session, "allis_key"), 0);
    assert_eq!(
        session
            .character_inventory("P")
            .expect("P inventory")
            .equipment
            .held,
        Some(key_id),
        "unlocking must not consume an equipped key"
    );
    assert_eq!(session.item_use_log().len(), item_log_before + 1);
    {
        let new_events = &session.pending_events()[pending_before..];
        assert_eq!(
            new_events
                .iter()
                .filter(|event| matches!(
                    event,
                    SessionEvent::ItemEffect(ItemEffectEvent::KeyDoorHook { .. })
                ))
                .count(),
            1
        );
        assert_eq!(
            new_events
                .iter()
                .filter(|event| matches!(
                    event,
                    SessionEvent::DoorTransition { name, .. } if name == "d1"
                ))
                .count(),
            1
        );
    }

    // Named world object pickup (normal object interaction).
    place_debug_player(&mut session, 1250, 1250);
    let out_of_range = assert_err(&mut session, "interact f1");
    assert!(joined(&out_of_range).contains("out of interaction range"));
    place_debug_player(&mut session, 300, 380);
    let pickup = assert_ok(&mut session, "interact F1");
    assert!(joined(&pickup).contains("interact: Picked up fish"));
    assert_eq!(item_count(&session, "fish"), 1);
    assert!(session.entities().objects_named("f1").is_empty());

    // Named container search via item type alias.
    place_debug_player(&mut session, 500, 580);
    let container = assert_ok(&mut session, "interact sack");
    assert!(
        joined(&container).contains("Searched sack"),
        "{:?}",
        container.lines
    );
    assert!(session.open_container().is_some());

    // World-item targets resolve by name/object ID and pick up.
    assert_eq!(item_count(&session, "apple"), 1);
    assert_ok(&mut session, "item drop apple");
    assert_eq!(item_count(&session, "apple"), 0);
    let world_item = assert_ok(&mut session, "interact apple");
    assert!(
        joined(&world_item).contains("interact: Picked up apple"),
        "{:?}",
        world_item.lines
    );
    assert_eq!(item_count(&session, "apple"), 1);

    // Ambiguous named targets are rejected.
    session
        .entities_mut()
        .spawn_object(
            ObjectSpawn::new("crate", "apple")
                .with_map("demo")
                .with_position(380, 380, 0),
        )
        .expect("first crate object");
    session
        .entities_mut()
        .spawn_object(
            ObjectSpawn::new("crate", "apple")
                .with_map("demo")
                .with_position(400, 380, 0),
        )
        .expect("second crate object");
    let ambiguous = assert_err(&mut session, "interact crate");
    assert!(joined(&ambiguous).contains("ambiguous target 'crate'"));
    assert!(joined(&assert_err(&mut session, "interact impossible")).contains("not found"));

    // Placement names resolve separately from the object instance name.
    let placement_key = session
        .entities_mut()
        .register_placement(0, PlacementDef::new("crate_1", "apple"))
        .expect("register placement");
    session
        .entities_mut()
        .spawn_object(
            ObjectSpawn::new("crate_obj", "apple")
                .with_map("demo")
                .with_position(380, 380, 0)
                .with_placement(placement_key),
        )
        .expect("spawn placement object");
    place_debug_player(&mut session, 380, 380);
    let placement_out = assert_ok(&mut session, "interact CRATE_1");
    assert!(
        joined(&placement_out).contains("Picked up apple"),
        "{:?}",
        placement_out.lines
    );
    assert!(session.entities().objects_named("crate_obj").is_empty());

    // Cart targets resolve by cart name and numeric ID.
    place_debug_player(&mut session, 120, 120);
    let board = assert_ok(&mut session, "interact CART1");
    assert!(
        joined(&board).contains("interact: Boarded cart1"),
        "{:?}",
        board.lines
    );
    assert_eq!(session.riding_cart(), Some(1));
    let leave = assert_ok(&mut session, "interact 1");
    assert!(
        joined(&leave).contains("interact: Left cart1"),
        "{:?}",
        leave.lines
    );
    assert_eq!(session.riding_cart(), None);

    // Bare interact runs the nearest interaction.
    let nearest_fixture = interaction_fixture();
    let mut nearest = debug_session(&nearest_fixture, 173);
    place_debug_player(&mut nearest, 300, 380);
    let nearest_out = assert_ok(&mut nearest, "interact");
    assert!(joined(&nearest_out).contains("Picked up fish"));
    assert_eq!(item_count(&nearest, "fish"), 1);

    // No target in range on an empty map.
    assert_ok(&mut nearest, "map load thard");
    let none = assert_err(&mut nearest, "interact");
    assert!(joined(&none).contains("nothing in interaction range"));
    assert!(
        joined(&assert_err(&mut nearest, "interact a b c"))
            .starts_with("error: usage: interact [<target>] [with <item>]")
    );
}
