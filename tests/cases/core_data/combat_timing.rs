//! Synthetic tests for P6.4 wave 1 attack timing and special death tail.

use opensoulbringer::ai::{
    ATTACK_APPROACH_EXIT_DISTANCE, ATTACK_APPROACH_START_DISTANCE, ATTACK_COOLDOWN_BASE,
    ATTACK_COOLDOWN_JITTER,
};
use opensoulbringer::combat::{
    ATTACK_WRAPPER_ATTACK_DISTANCE, ATTACK_WRAPPER_COOLDOWN_JITTER_MS, ATTACK_WRAPPER_COOLDOWN_MS,
    ATTACK_WRAPPER_ENGAGE_DISTANCE, ATTACK_WRAPPER_WINDOW_MS, AttackCommand, AttackIssueOutcome,
    AttackPhase, AttackTiming, CombatEvent, CombatRng, CombatState, CombatWorld, DefenseProfile,
    MsVcRand, StubRng, select_death_animation_code_with_flag, wrapper_attack_timing,
};

#[derive(Clone, Debug)]
struct World {
    hp: i16,
    max_hp: i16,
    relation: i32,
    special_flag: bool,
    death_style: i32,
    calls: Vec<String>,
}

impl World {
    fn new() -> Self {
        Self {
            hp: 100,
            max_hp: 100,
            relation: 0,
            special_flag: false,
            death_style: 0,
            calls: Vec::new(),
        }
    }
}

impl CombatWorld for World {
    fn resolve_name(&self, name: &str) -> Option<u32> {
        name.eq_ignore_ascii_case("A").then_some(0)
    }
    fn contains(&self, id: u32) -> bool {
        id == 0
    }
    fn defense_profile(&self, _id: u32) -> DefenseProfile {
        DefenseProfile::default()
    }
    fn elemental_resistance(&self, _id: u32, _element: opensoulbringer::combat::Element) -> f32 {
        0.0
    }
    fn hp(&self, _id: u32) -> i16 {
        self.hp
    }
    fn max_hp(&self, _id: u32) -> i16 {
        self.max_hp
    }
    fn set_hp(&mut self, _id: u32, hp: i16) {
        self.hp = hp;
    }
    fn damage_flags(&self, _id: u32) -> u8 {
        0
    }
    fn set_damaged(&mut self, _id: u32, _damaged: bool) {}
    fn is_player(&self, _id: u32) -> bool {
        false
    }
    fn damage_relation(&self, _id: u32) -> i32 {
        self.relation
    }
    fn special_death_flag(&self, _id: u32) -> bool {
        self.special_flag
    }
    fn death_animation_style(&self, _id: u32) -> i32 {
        self.death_style
    }
    fn notify_death_animation(&mut self, id: u32, code: u8) {
        self.calls.push(format!("death:{id}:{code}"));
    }
}

#[test]
fn attack_wrapper_constants_and_jitter_range_match_research() {
    assert_eq!(ATTACK_WRAPPER_ATTACK_DISTANCE, 1200.0);
    assert_eq!(ATTACK_WRAPPER_ENGAGE_DISTANCE, 2500.0);
    assert_eq!(ATTACK_WRAPPER_COOLDOWN_MS, 2500.0);
    assert_eq!(ATTACK_WRAPPER_WINDOW_MS, 1200.0);
    assert_eq!(ATTACK_WRAPPER_COOLDOWN_JITTER_MS, 1100.0);
    assert_eq!(AttackTiming::wrapper_cooldown_range_ms(), (2500.0, 3600.0));
    assert_eq!(AttackTiming::wrapper(), AttackTiming::default());
    let timing = wrapper_attack_timing(0.5);
    assert_eq!(timing.window_ms, 1200.0);
    assert_eq!(timing.cooldown_ms, 3050.0);
    assert_eq!(wrapper_attack_timing(0.0).cooldown_ms, 2500.0);
    assert_eq!(wrapper_attack_timing(1.0).cooldown_ms, 3600.0);
    assert_eq!(wrapper_attack_timing(2.0).cooldown_ms, 3600.0);
    assert_eq!(wrapper_attack_timing(-1.0).cooldown_ms, 2500.0);
    assert_eq!(wrapper_attack_timing(f64::NAN).cooldown_ms, 2500.0);

    // AI DLL wrapper object: +0x10 1200.0f, +0x14 2500.0f, +0x18 2500.0f;
    // jitter adds 1100.0 to the 2500 base.
    assert_eq!(ATTACK_APPROACH_EXIT_DISTANCE, 1200.0);
    assert_eq!(ATTACK_APPROACH_START_DISTANCE, 2500.0);
    assert_eq!(ATTACK_COOLDOWN_BASE, 2500.0);
    assert_eq!(ATTACK_COOLDOWN_JITTER, 1100.0);
}

#[test]
fn combat_timing_transitions_use_wrapper_cooldown_and_window() {
    let mut world = World::new();
    let mut state = CombatState::new();
    let outcome = state
        .issue_attack_with_wrapper_roll(&mut world, 0, AttackCommand::MeleeAttack, 0.5)
        .unwrap();
    assert!(matches!(outcome, AttackIssueOutcome::Started { .. }));
    let entry = state.attack_snapshot(0).unwrap();
    assert_eq!(entry.phase, AttackPhase::Active);
    assert_eq!(entry.window_remaining_ms, 1200.0);
    assert_eq!(entry.cooldown_ms, 3050.0);

    // 1199 ms: still active; 1 ms closes the window into a 3050 ms cooldown.
    let report = state.tick(1199.0).unwrap();
    assert!(report.events.is_empty());
    let report = state.tick(1.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackWindowClosed {
            actor: 0,
            command: AttackCommand::MeleeAttack
        }]
    );
    let entry = state.attack_snapshot(0).unwrap();
    assert_eq!(entry.phase, AttackPhase::Cooldown);
    assert_eq!(entry.cooldown_remaining_ms, 3050.0);

    // Busy for the full range; reject until cooldown finishes.
    assert!(state.is_busy(0));
    state.tick(3049.0).unwrap();
    assert_eq!(state.attack_snapshot(0).unwrap().cooldown_remaining_ms, 1.0);
    let report = state.tick(1.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackCooldownFinished {
            actor: 0,
            command: AttackCommand::MeleeAttack
        }]
    );
    assert!(!state.is_busy(0));
    assert_eq!(state.attack_phase(0), AttackPhase::Idle);
}

#[test]
fn special_death_flag_returns_code_four_without_rng_and_false_consumes_rng() {
    // Pure helper: special flag short-circuits without touching RNG.
    let mut rng = StubRng::new(&[1234]);
    let code = select_death_animation_code_with_flag(0, 0, true, &mut rng).unwrap();
    assert_eq!(code, Some(4));
    assert_eq!(rng.calls(), 0);

    let mut rng = StubRng::new(&[0]);
    let code = select_death_animation_code_with_flag(0, 0, false, &mut rng).unwrap();
    assert_eq!(code, Some(7));
    assert_eq!(rng.calls(), 1);

    // Combat path: lethal damage with special flag emits DeathAnimation 4 and
    // leaves deterministic RNG untouched.
    let mut world = World::new();
    world.special_flag = true;
    let mut state = CombatState::new();
    let mut combat_rng = MsVcRand::new(99);
    let before = combat_rng.state();
    let outcome = state
        .apply_normal_damage(&mut world, 0, 200, &mut combat_rng)
        .unwrap();
    assert!(outcome.died);
    assert_eq!(outcome.death_code, Some(4));
    assert_eq!(combat_rng.state(), before);
    assert_eq!(world.calls, vec!["death:0:4".to_owned()]);
    assert!(
        state
            .events()
            .iter()
            .any(|event| matches!(event, CombatEvent::DeathAnimation { target: 0, code: 4 }))
    );

    // Without the flag, generic death uses RNG and notifies the selected code.
    let mut world = World::new();
    world.special_flag = false;
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[0]);
    let outcome = state
        .apply_normal_damage(&mut world, 0, 200, &mut rng)
        .unwrap();
    assert_eq!(outcome.death_code, Some(7));
    assert_eq!(rng.calls(), 1);
    assert_eq!(world.calls, vec!["death:0:7".to_owned()]);
}

// Keep the trait import exercised for RNG types.
fn _assert_rng_trait<T: CombatRng>() {}
