//! Ignored original-data tests moved from the default suites. Run with --features real-data -- --ignored.


use std::fs;
use std::path::PathBuf;
use crate::common::Fixture;
use opensoulbringer::ai::ControllerLabel;
use opensoulbringer::combat::{AttackCommand, CombatEvent, RewardHook};
use opensoulbringer::entity::{CharacterId, CharacterSpawn, WorldPosition};
use opensoulbringer::session::{GameSession, SessionConfig, SessionError, SessionEvent};

fn game_root() -> PathBuf {
    std::env::var_os("SOULBRINGER_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            panic!("set SOULBRINGER_GAME_DIR to the original game root before running this test")
        })
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_eriv_ai_combat_tick_replay_is_deterministic() {
    let root = game_root();
    let mut a = GameSession::new(SessionConfig::new(&root).with_seed(777)).expect("session A");
    let mut b = GameSession::new(SessionConfig::new(&root).with_seed(777)).expect("session B");
    a.load_map("eriv").expect("load eriv A");
    b.load_map("eriv").expect("load eriv B");
    assert!(a.ai().actor_count() >= 4);
    assert_eq!(a.combat().snapshot().actors.len(), 0);
    a.advance_ticks(25);
    b.advance_ticks(25);
    assert_eq!(a.game_snapshot(), b.game_snapshot());
}

#[test]
#[ignore = "requires original game data in SOULBRINGER_GAME_DIR"]
fn original_save_ai_combat_state_loads() {
    let root = game_root();
    let save_dir = root.join("data").join("save").join("save-1");
    let mut session = GameSession::new(SessionConfig::new(&root).with_seed(1)).expect("session");
    session.load_from_path(&save_dir).expect("load save-1");
    assert_eq!(session.entities().character_count(), 4);
    assert_eq!(session.ai().actor_count(), 4);
    assert_eq!(session.combat().snapshot().actors.len(), 0);
    assert!(!session.ai().save_passthrough().is_empty());


}
