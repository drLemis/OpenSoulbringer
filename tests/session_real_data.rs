use std::fs;
use std::path::PathBuf;

use opensoulbringer::session::{GameSession, SessionConfig};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_and_tpalace_load_with_all_scripts_and_entities() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    assert_eq!(session.script_count(), 69);
    assert_eq!(session.script_parse_issue_count(), 0);

    let world = session.load_map("eriv").expect("load eriv");
    assert_eq!(world.entry().level, "eriv");
    assert_eq!(world.dimensions(), (128, 128));
    assert_eq!(session.script_errors().len(), 0);
    assert!(session.entities().find_character_by_name("P").is_some());
    assert!(session.entities().character_count() >= 1);
    assert!(session.entities().object_count() > 0);
    assert!(session.entities().door_count() >= 4);
    assert_eq!(
        session
            .entities()
            .characters()
            .map(|character| character.script_id.as_str())
            .collect::<Vec<_>>(),
        ["P", "ALLIS", "ER_BRIG_2", "ER_SPIDER_2"]
    );

    let tpalace = session.load_map("tpalace").expect("load tpalace");
    assert_eq!(tpalace.entry().level, "tpalace");
    assert_eq!(tpalace.dimensions(), (128, 128));
    assert!(session.entities().find_character_by_name("P").is_some());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_loads_coherently_and_resaves_byte_identically() {
    let root = game_root();
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(0)).expect("session");
    let save_dir = root.join("data").join("save").join("save-1");
    session.load_from_path(&save_dir).expect("load save-1");

    assert_eq!(session.map().expect("map").entry().level, "eriv");
    let snapshot = session.game_snapshot();
    assert_eq!(snapshot.save.area.as_deref(), Some("eriv"));
    assert_eq!(snapshot.save.world_map.as_deref(), Some("east.map"));
    assert_eq!(snapshot.save.last_teleport, "ER_JETTY");
    assert_eq!(session.entities().character_count(), 4);
    assert_eq!(
        session
            .entities()
            .characters()
            .map(|character| character.script_id.as_str())
            .collect::<Vec<_>>(),
        ["P", "ALLIS", "ER_BRIG_2", "ER_SPIDER_2"]
    );
    assert_eq!(session.items().len(), 199);
    assert_eq!(
        session
            .items()
            .get_active(opensoulbringer::inventory::ItemId(0))
            .expect("item0")
            .name,
        "erh1n3"
    );
    assert_eq!(
        session
            .items()
            .get_active(opensoulbringer::inventory::ItemId(0))
            .expect("item0")
            .stack_count,
        1
    );
    assert_eq!(
        session
            .items()
            .get_active(opensoulbringer::inventory::ItemId(198))
            .expect("item198")
            .name,
        "comoro-letter"
    );
    assert!(session.entities().door_count() >= 159);
    assert_eq!(session.entities().door_count(), 182);
    assert_eq!(session.flags().len(), 128);
    assert_eq!(session.shops().len(), 20);
    assert_eq!(
        session.character_inventory("P").expect("P inventory").gold,
        7
    );

    let out_dir = std::env::temp_dir().join(format!(
        "opensoulbringer_session_real_save_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&out_dir);
    session.save_to_path(&out_dir).expect("resave");
    for file in ["s_main.sav", "s_script.sav", "s_ai.sav"] {
        let original = fs::read(save_dir.join(file)).expect("read original");
        let resaved = fs::read(out_dir.join(file)).expect("read resaved");
        assert_eq!(
            resaved, original,
            "{file} must be byte-identical for an untouched loaded save"
        );
    }
    let _ = fs::remove_dir_all(&out_dir);
}
