//! Focused tests for the character panel (#75) and player death/game-over
//! flow (#72) using synthetic fixture data.

use crate::common::Fixture;
use opensoulbringer::animation::AnimationClipKind;
use opensoulbringer::app::input::InputAction;
use opensoulbringer::app::parity::{
    CharacterPanelState, CharacterStat, PanelScreen, ScreenShortcut, screen_shortcut_for_actions,
};
use opensoulbringer::app::screens::{
    GameOverReason, GameOverState, Screen, ScreenInput, ScreenOpen, ScreenOutcome, ScreenStack,
    character_panel_state_from_session, character_screen_view_from_state,
};
use opensoulbringer::combat::CombatEvent;
use opensoulbringer::entity::{
    CHARACTER_PANEL_STAT_SLOTS, CharacterSpawn, WorldPosition, ep_level_threshold,
};
use opensoulbringer::session::{
    GameOverRequest, GameSession, LightRadiusState, PlayerAttackOutcome, SessionConfig,
};
use opensoulbringer::text::{
    OVERLAY_CLOSE_RECT, character_stat_minus_rect, character_stat_plus_rect,
    character_stat_row_rect, game_over_item_rect,
};

fn demo_session(fixture: &Fixture, seed: u64) -> GameSession {
    let mut session = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(seed)
            .without_scripts(),
    )
    .expect("session");
    session.load_map("demo").expect("load demo");
    session
}

fn place_player(session: &mut GameSession, x: u16, y: u16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    let player = session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P");
    player.position = WorldPosition::new(x, y, z);
}

fn spawn_character(session: &mut GameSession, name: &str, x: u16, y: u16, hp: i16, max_hp: i16) {
    let z = session
        .map()
        .and_then(|world| world.height_at(i32::from(x), i32::from(y)))
        .unwrap_or(0);
    let mut spawn = CharacterSpawn::new(name, name.to_ascii_lowercase());
    spawn.position = WorldPosition::new(x, y, z);
    spawn.hp = hp;
    spawn.max_hp = max_hp;
    session
        .entities_mut()
        .spawn_character(spawn)
        .expect("spawn character");
}

fn grant_level_two_points(session: &mut GameSession) {
    let player = session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("player P");
    player.ep = 74;
    player.set_level(1);
    session.set_flag("xp_panel", 1);
    session
        .execute_action("AwardEP", &["xp_panel"])
        .expect("AwardEP");
}

fn panel_stat_index(stat: CharacterStat) -> usize {
    CHARACTER_PANEL_STAT_SLOTS[stat.index()]
}

#[test]
fn character_panel_spends_points_locks_and_persists_stats() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 75);
    grant_level_two_points(&mut session);
    assert_eq!(session.skill_points(), 6);

    let mut panel = character_panel_state_from_session(&session);
    assert_eq!(panel.level, 2);
    assert_eq!(panel.experience, 75);
    assert_eq!(panel.next_level_experience, Some(ep_level_threshold(2)));
    assert_eq!(panel.advancement_points, 6);
    assert_eq!(panel.stats, [0; 5]);
    assert_eq!(panel.hit_points, 100);
    assert_eq!(panel.max_hit_points, 100);
    assert!(
        panel
            .status_line
            .as_deref()
            .is_some_and(|line| line.contains("6"))
    );

    panel.select_stat(CharacterStat::Strength);
    assert!(panel.increment_selected());
    assert!(panel.increment_selected());
    panel.select_stat(CharacterStat::Speed);
    assert!(panel.increment_selected());
    assert!(panel.decrement_selected());
    assert!(panel.increment_selected());
    assert_eq!(panel.advancement_points, 3);
    assert_eq!(panel.stats[CharacterStat::Strength.index()], 2);
    assert_eq!(panel.stats[CharacterStat::Speed.index()], 1);

    // Displayed stats change immediately while the panel is still open.
    let view = character_screen_view_from_state(&panel);
    assert_eq!(view.title, "Character");
    assert_eq!(view.points_text, "3");
    assert_eq!(view.level_text, "2/41");
    assert_eq!(view.experience_text, "75 / 150");
    assert_eq!(view.stat_rows.len(), 5);
    assert_eq!(view.stat_rows[1].value, 2);
    assert_eq!(view.stat_rows[1].pending_spent, 2);
    assert!(view.stat_rows[CharacterStat::Speed.index()].selected);

    // Leaving locks spending and carries three unspent points forward.
    let commit = panel.leave_panel();
    assert_eq!(commit.locked_points, 3);
    assert_eq!(commit.carried_points, 3);
    assert_eq!(commit.stats[CharacterStat::Strength.index()], 2);
    assert!(
        session
            .apply_character_advancement(commit.stats, commit.carried_points)
            .is_ok()
    );
    assert_eq!(session.skill_points(), 3);

    let player = session.entities().find_character_by_name("P").expect("P");
    assert_eq!(player.panel_stats(), commit.stats);
    assert_eq!(player.stats[panel_stat_index(CharacterStat::Strength)], 2);
    assert_eq!(player.stats[panel_stat_index(CharacterStat::Speed)], 1);

    // Invalid commits are rejected without changing live state.
    let mut lowered = commit.stats;
    lowered[CharacterStat::Strength.index()] = 1;
    assert!(session.apply_character_advancement(lowered, 3).is_err());
    assert!(
        session
            .apply_character_advancement(commit.stats, 5)
            .is_err()
    );
    assert_eq!(session.skill_points(), 3);
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .panel_stats(),
        commit.stats
    );

    // Save and reload keep both native character stats and sidecar points.
    let save_dir = fixture.path("character_save");
    session.save_to_path(&save_dir).expect("save");
    let mut reloaded = GameSession::new(
        SessionConfig::new(&fixture.root)
            .with_seed(75)
            .without_scripts(),
    )
    .expect("reload session");
    reloaded.load_from_path(&save_dir).expect("load");
    assert_eq!(reloaded.skill_points(), 3);
    let player = reloaded
        .entities()
        .find_character_by_name("P")
        .expect("P after reload");
    assert_eq!(player.level(), 2);
    assert_eq!(player.ep, 75);
    assert_eq!(player.panel_stats(), commit.stats);
}

#[test]
fn character_screen_keyboard_pointer_and_commit_flow() {
    // C opens the character panel through the manual shortcut router.
    assert_eq!(
        screen_shortcut_for_actions(&[InputAction::ToggleCharacter], false, false),
        Some(ScreenShortcut::OpenPanel(PanelScreen::Character))
    );
    assert!(InputAction::ToggleCharacter.support_status().is_handled());

    let mut stack = ScreenStack::new();
    stack.push(Screen::Character(
        CharacterPanelState::new("P")
            .with_points(2)
            .with_stats([1, 2, 3, 4, 5]),
    ));

    // Keyboard: Down selects Strength; Right/Confirm spends; Left refunds.
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Right), ScreenOutcome::None);
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::None
    );
    assert_eq!(stack.handle_input(ScreenInput::Left), ScreenOutcome::None);
    let Some(Screen::Character(state)) = stack.top() else {
        panic!("character screen");
    };
    assert_eq!(state.selected_stat(), CharacterStat::Strength);
    assert_eq!(state.stats[CharacterStat::Strength.index()], 3);
    assert_eq!(state.advancement_points, 1);
    assert_eq!(state.pending_spent(CharacterStat::Strength), 1);

    // Pointer: hover/select a row, click plus/minus buttons, and close.
    let speed_index = CharacterStat::Speed.index();
    let row = character_stat_row_rect(speed_index);
    stack.pointer_move(row.x + 2.0, row.y + 2.0);
    stack.pointer_click(row.x + 2.0, row.y + 2.0);
    let plus = character_stat_plus_rect(speed_index);
    stack.pointer_click(plus.x + 2.0, plus.y + 2.0);
    let minus = character_stat_minus_rect(speed_index);
    stack.pointer_click(minus.x + 2.0, minus.y + 2.0);
    let Some(Screen::Character(state)) = stack.top() else {
        panic!("character screen");
    };
    assert_eq!(state.selected_stat(), CharacterStat::Speed);
    assert_eq!(state.stats[speed_index], 3);
    assert_eq!(state.pending_spent(CharacterStat::Speed), 0);
    assert_eq!(state.advancement_points, 1);

    let plus = character_stat_plus_rect(speed_index);
    stack.pointer_click(plus.x + 2.0, plus.y + 2.0);
    let outcome = stack.pointer_click(OVERLAY_CLOSE_RECT.x + 2.0, OVERLAY_CLOSE_RECT.y + 2.0);
    let ScreenOutcome::CharacterPanelClosed(commit) = outcome else {
        panic!("expected character commit, got {outcome:?}");
    };
    assert_eq!(commit.locked_points, 2);
    assert_eq!(commit.carried_points, 0);
    assert_eq!(commit.stats[CharacterStat::Strength.index()], 3);
    assert_eq!(commit.stats[speed_index], 4);
    assert!(stack.is_empty());

    // Back also commits and leaves the panel.
    stack.push(Screen::Character(
        CharacterPanelState::new("P").with_points(1),
    ));
    assert!(matches!(
        stack.handle_input(ScreenInput::Back),
        ScreenOutcome::CharacterPanelClosed(_)
    ));
    assert!(stack.is_empty());
}

#[test]
fn game_over_prompt_keyboard_pointer_and_outcomes() {
    let mut stack = ScreenStack::new();
    stack.push(Screen::GameOver(GameOverState::new(
        GameOverReason::PlayerDied,
    )));

    // Back does not silently dismiss the game-over prompt.
    assert_eq!(stack.handle_input(ScreenInput::Back), ScreenOutcome::None);
    assert_eq!(stack.handle_input(ScreenInput::Down), ScreenOutcome::None);
    let Some(Screen::GameOver(state)) = stack.top() else {
        panic!("game over screen");
    };
    assert_eq!(state.selected, 1);

    // Pointer hover/click opens the Load Game screen from the prompt.
    let load_rect = game_over_item_rect(1);
    stack.pointer_move(load_rect.x + 2.0, load_rect.y + 2.0);
    let Some(Screen::GameOver(state)) = stack.top() else {
        panic!("game over screen");
    };
    assert_eq!(state.hovered, Some(1));
    assert_eq!(
        stack.pointer_click(load_rect.x + 2.0, load_rect.y + 2.0),
        ScreenOutcome::OpenScreen(ScreenOpen::LoadGame)
    );

    // Retry pops the prompt and asks the caller to respawn/clear.
    stack.clear();
    stack.push(Screen::GameOver(GameOverState::new(
        GameOverReason::PlayerDied,
    )));
    let retry_rect = game_over_item_rect(0);
    assert_eq!(
        stack.pointer_click(retry_rect.x + 2.0, retry_rect.y + 2.0),
        ScreenOutcome::PlayerRespawn
    );
    assert!(stack.is_empty());
    stack.push(Screen::GameOver(GameOverState::new(
        GameOverReason::PlayerDied,
    )));
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::PlayerRespawn
    );
    assert!(stack.is_empty());

    // Quit is the third prompt choice.
    stack.push(Screen::GameOver(GameOverState::new(
        GameOverReason::ScriptGameOver,
    )));
    assert_eq!(stack.handle_input(ScreenInput::Up), ScreenOutcome::None);
    assert_eq!(
        stack.handle_input(ScreenInput::Confirm),
        ScreenOutcome::QuitConfirmed
    );
}

#[test]
fn dead_player_cannot_move_or_attack_and_retry_restores_safe_state() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 72);
    place_player(&mut session, 182, 282);
    spawn_character(&mut session, "BRIGAND", 220, 282, 10, 10);
    assert_eq!(
        session.target_select("BRIGAND"),
        opensoulbringer::session::TargetSelectionOutcome::Selected {
            target: session
                .entities()
                .find_character_by_name("BRIGAND")
                .expect("BRIGAND")
                .id,
            target_name: "BRIGAND".to_owned(),
        }
    );
    assert!(session.move_player(0, 96));

    // Non-lethal damage triggers the hurt animation and HUD feedback.
    session
        .execute_action("NormalDamage", &["P", "10"])
        .expect("hurt player");
    let hurt = session.character_animation("P").expect("player animation");
    assert_eq!(hurt.kind, AnimationClipKind::Hurt);
    assert!(
        session
            .presentation()
            .hud_messages
            .iter()
            .any(|message| message.text.contains("Took 10 damage"))
    );

    // Zero HP follows the player death path: death animation, locked input,
    // and one visible game-over request.
    session
        .execute_action("NormalDamage", &["P", "200"])
        .expect("kill player");
    let player = session.entities().find_character_by_name("P").expect("P");
    assert!(player.is_dead());
    assert_eq!(player.hp, 0);
    assert!(session.player_is_dead());
    let death = session.character_animation("P").expect("player animation");
    assert_eq!(death.kind, AnimationClipKind::Death);
    assert!(death.dead);
    assert!(session.recent_combat_events().iter().any(|event| matches!(
        event,
        CombatEvent::PlayerDied { .. } | CombatEvent::DamageApplied { died: true, .. }
    )));

    let before = player.position;
    assert!(!session.move_player(96, 0), "dead player cannot move");
    assert_eq!(
        session
            .entities()
            .find_character_by_name("P")
            .expect("P")
            .position,
        before
    );
    assert_eq!(
        session.player_attack_current(),
        PlayerAttackOutcome::PlayerDead
    );

    assert_eq!(
        session.take_game_over_request(),
        Some(GameOverRequest::PlayerDied)
    );
    assert_eq!(session.take_game_over_request(), None);

    // Retry restores max HP, clears death animation and combat locks.
    assert!(session.retry_after_game_over());
    let player = session.entities().find_character_by_name("P").expect("P");
    assert!(player.is_alive());
    assert_eq!(player.hp, player.max_hp);
    let revived = session.character_animation("P").expect("player animation");
    assert!(!revived.dead);
    assert_ne!(revived.kind, AnimationClipKind::Death);
    assert_eq!(session.take_game_over_request(), None);
    assert!(
        session.move_player(0, -96),
        "respawned player can move again"
    );
}

#[test]
fn retry_after_game_over_clears_light_radius_state() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 77);
    session
        .execute_action("SetInsideLightRadius", &["512", "0"])
        .expect("SetInsideLightRadius");
    session
        .execute_action("SetOutsideLightRadius", &["1024", "3"])
        .expect("SetOutsideLightRadius");
    assert_eq!(session.presentation().light_radii.inside_value, Some(512));
    assert_eq!(session.presentation().light_radii.outside_value, Some(1024));
    assert!(session.retry_after_game_over());
    assert_eq!(
        session.presentation().light_radii,
        LightRadiusState::default(),
        "retry_after_game_over must clear light-radius state"
    );
}

#[test]
fn respawn_and_generic_death_player_zero_flags_are_observed() {
    let fixture = Fixture::new();
    let mut respawn_session = demo_session(&fixture, 73);
    respawn_session.set_player_respawn_on_zero(true);
    assert!(respawn_session.player_respawn_on_zero());
    respawn_session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .set_hp(10);
    respawn_session
        .execute_action("NormalDamage", &["P", "200"])
        .expect("zero hp respawn");
    let player = respawn_session
        .entities()
        .find_character_by_name("P")
        .expect("P");
    assert!(player.is_alive());
    assert_eq!(player.hp, player.max_hp);
    assert!(
        respawn_session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::PlayerRespawned { .. }))
    );
    assert!(
        !respawn_session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::PlayerDied { .. }))
    );
    assert_eq!(respawn_session.take_game_over_request(), None);

    let mut generic_session = demo_session(&fixture, 74);
    generic_session.set_generic_death_on_player_zero(true);
    assert!(generic_session.generic_death_on_player_zero());
    generic_session
        .entities_mut()
        .character_by_name_mut("P")
        .expect("P")
        .set_hp(10);
    generic_session
        .execute_action("NormalDamage", &["P", "200"])
        .expect("generic death");
    assert!(generic_session.player_is_dead());
    assert!(
        generic_session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DeathAnimation { .. }))
    );
    assert!(
        !generic_session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::PlayerDied { .. }))
    );
    assert_eq!(
        generic_session.take_game_over_request(),
        Some(GameOverRequest::PlayerDied)
    );
}

#[test]
fn enemy_death_animates_clears_target_and_script_game_over_is_consumed() {
    let fixture = Fixture::new();
    let mut session = demo_session(&fixture, 76);
    place_player(&mut session, 182, 282);
    spawn_character(&mut session, "TARGET", 220, 282, 20, 20);
    session
        .execute_action("NormalDamage", &["TARGET", "5"])
        .expect("hurt enemy");
    let hurt = session
        .character_animation("TARGET")
        .expect("enemy animation");
    assert_eq!(hurt.kind, AnimationClipKind::Hurt);

    let target_id = session
        .entities()
        .find_character_by_name("TARGET")
        .expect("TARGET")
        .id;
    assert!(matches!(
        session.target_select("TARGET"),
        opensoulbringer::session::TargetSelectionOutcome::Selected { .. }
    ));
    assert_eq!(session.combat_target(), Some(target_id));
    let player_id = session
        .entities()
        .find_character_by_name("P")
        .expect("P")
        .id;
    session
        .entities_mut()
        .character_by_name_mut("TARGET")
        .expect("TARGET")
        .ai
        .target = Some(player_id);

    // Lethal damage triggers death animation/tail and clears target state.
    session
        .execute_action("NormalDamage", &["TARGET", "100"])
        .expect("kill enemy");
    let target = session
        .entities()
        .find_character_by_name("TARGET")
        .expect("TARGET");
    assert!(target.is_dead());
    assert_eq!(session.combat_target(), None);
    assert_eq!(target.ai.target, None);
    assert!(
        session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DeathAnimation { .. }))
    );
    assert!(
        session
            .recent_combat_events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DamageApplied { died: true, .. }))
    );
    assert!(
        session
            .presentation()
            .hud_messages
            .iter()
            .any(|message| message.text.contains("TARGET defeated"))
    );
    let death = session
        .character_animation("TARGET")
        .expect("enemy animation");
    assert_eq!(death.kind, AnimationClipKind::Death);
    assert!(death.dead);
    for _ in 0..12 {
        session.tick();
    }
    let tail = session
        .character_animation("TARGET")
        .expect("enemy animation");
    assert!(tail.completed);
    assert_eq!(tail.frame_index, tail.frame_count - 1);

    // Script GameOver opens a consumable request and clears back to safe state.
    session.execute_action("gameover", &[]).expect("gameover");
    assert_eq!(
        session.take_game_over_request(),
        Some(GameOverRequest::ScriptGameOver)
    );
    assert_eq!(session.take_game_over_request(), None);
    assert!(!session.presentation().epilogue.game_over_requested);
    assert!(session.retry_after_game_over());
    assert!(!session.presentation().epilogue.active);
    assert_eq!(session.take_game_over_request(), None);
}
