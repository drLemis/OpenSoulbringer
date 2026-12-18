use std::collections::{BTreeMap, BTreeSet, HashMap};

use opensoulbringer::combat::{
    ATTACK_COMMANDS, AttackCommand, AttackIssueOutcome, AttackPhase, AttackRequest, AttackTiming,
    COMBAT_COMMANDS, COMBAT_PREDICATE_PREFIXES, CONTACT_198_BASE_DAMAGE, CONTACT_198_WEIGHTS,
    CONTACT_C8_BASE_DAMAGE, CONTACT_C8_WEIGHTS, CombatCommandResult, CombatError, CombatEvent,
    CombatRng, CombatSnapshot, CombatState, CombatWorld, DamageMode, DamageSkipReason,
    DamageWeights, DefenseGroup, DefenseProfile, Element, MsVcRand, RewardHook, StubRng,
    armored_damage, elemental_resistance_delta, handles_command, handles_predicate,
    level_variance_range, select_death_animation_code, weapon_damage_mode,
};

#[derive(Clone, Debug)]
struct TestCharacter {
    name: String,
    hp: i16,
    max_hp: i16,
    player: bool,
    flags: u8,
    profile: DefenseProfile,
    fire: f32,
    earth: f32,
    water: f32,
    air: f32,
    spirit: f32,
    actor_kind: i32,
    relation: i32,
    death_style: i32,
}

impl TestCharacter {
    fn new(name: &str, hp: i16) -> Self {
        Self {
            name: name.to_owned(),
            hp,
            max_hp: hp,
            player: false,
            flags: 0,
            profile: DefenseProfile::default(),
            fire: 0.0,
            earth: 0.0,
            water: 0.0,
            air: 0.0,
            spirit: 0.0,
            actor_kind: 0,
            relation: -1,
            death_style: 0,
        }
    }
}

#[derive(Clone, Debug)]
struct TestWorld {
    chars: BTreeMap<u32, TestCharacter>,
    ai_busy: BTreeSet<u32>,
    respawn: bool,
    generic_player_death: bool,
    script_flags: HashMap<String, i16>,
    in_combat: BTreeSet<u32>,
    calls: Vec<String>,
}

impl TestWorld {
    fn new() -> Self {
        Self {
            chars: BTreeMap::new(),
            ai_busy: BTreeSet::new(),
            respawn: false,
            generic_player_death: false,
            script_flags: HashMap::new(),
            in_combat: BTreeSet::new(),
            calls: Vec::new(),
        }
    }

    fn add(&mut self, name: &str, hp: i16) -> u32 {
        let id = self.chars.len() as u32;
        self.chars.insert(id, TestCharacter::new(name, hp));
        id
    }

    fn char_mut(&mut self, id: u32) -> &mut TestCharacter {
        self.chars.get_mut(&id).expect("character exists")
    }

    fn char(&self, id: u32) -> &TestCharacter {
        self.chars.get(&id).expect("character exists")
    }

    fn set_profile(&mut self, id: u32, profile: DefenseProfile) {
        self.char_mut(id).profile = profile;
    }

    fn set_resistance(&mut self, id: u32, element: Element, value: f32) {
        let c = self.char_mut(id);
        match element {
            Element::Normal => {}
            Element::Fire => c.fire = value,
            Element::Earth => c.earth = value,
            Element::Water => c.water = value,
            Element::Air => c.air = value,
            Element::Spirit => c.spirit = value,
        }
    }

    fn set_flags(&mut self, id: u32, flags: u8) {
        self.char_mut(id).flags = flags;
    }
}

impl CombatWorld for TestWorld {
    fn resolve_name(&self, name: &str) -> Option<u32> {
        if self.chars.len() == 0 {
            return None;
        }
        self.chars
            .iter()
            .find(|(_, c)| c.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| *id)
    }

    fn contains(&self, id: u32) -> bool {
        self.chars.contains_key(&id)
    }

    fn defense_profile(&self, id: u32) -> DefenseProfile {
        self.char(id).profile
    }

    fn elemental_resistance(&self, id: u32, element: Element) -> f32 {
        let c = self.char(id);
        match element {
            Element::Normal => 0.0,
            Element::Fire => c.fire,
            Element::Earth => c.earth,
            Element::Water => c.water,
            Element::Air => c.air,
            Element::Spirit => c.spirit,
        }
    }

    fn hp(&self, id: u32) -> i16 {
        self.char(id).hp
    }

    fn max_hp(&self, id: u32) -> i16 {
        self.char(id).max_hp
    }

    fn set_hp(&mut self, id: u32, hp: i16) {
        self.calls.push(format!("set_hp:{id}:{hp}"));
        self.char_mut(id).hp = hp;
    }

    fn damage_flags(&self, id: u32) -> u8 {
        self.char(id).flags
    }

    fn set_damaged(&mut self, id: u32, damaged: bool) {
        self.calls.push(format!("set_damaged:{id}:{damaged}"));
        let c = self.char_mut(id);
        if damaged {
            c.flags |= 1;
        } else {
            c.flags &= !1;
        }
    }

    fn is_player(&self, id: u32) -> bool {
        self.char(id).player
    }

    fn actor_kind(&self, id: u32) -> i32 {
        self.char(id).actor_kind
    }

    fn ai_busy(&self, id: u32) -> bool {
        self.ai_busy.contains(&id)
    }

    fn clear_controller(&mut self, id: u32) {
        self.calls.push(format!("clear_controller:{id}"));
    }

    fn on_attack_started(&mut self, id: u32, request: &AttackRequest) {
        self.calls.push(format!(
            "attack_started:{id}:{}:{:?}",
            request.command.script_name(),
            request.timing
        ));
    }

    fn notify_damaged(&mut self, id: u32, delta: i32) {
        self.calls.push(format!("notify_damaged:{id}:{delta}"));
    }

    fn notify_death_animation(&mut self, id: u32, code: u8) {
        self.calls.push(format!("death_anim:{id}:{code}"));
    }

    fn damage_relation(&self, id: u32) -> i32 {
        self.char(id).relation
    }

    fn death_animation_style(&self, id: u32) -> i32 {
        self.char(id).death_style
    }

    fn player_respawn_on_zero(&self) -> bool {
        self.respawn
    }

    fn generic_death_on_player_zero(&self) -> bool {
        self.generic_player_death
    }

    fn on_player_died(&mut self, id: u32) {
        self.calls.push(format!("player_died:{id}"));
    }

    fn in_combat(&self, id: u32) -> bool {
        self.in_combat.contains(&id)
    }

    fn lookup_flag(&self, key: &str) -> Option<i16> {
        self.script_flags.get(key).copied()
    }

    fn on_award_ep(&mut self, key: &str) {
        self.calls.push(format!("award_ep:{key}"));
    }

    fn on_change_xp(&mut self, target: &str, key: &str) {
        self.calls.push(format!("change_xp:{target}:{key}"));
    }

    fn on_damaged_cleared(&mut self, id: u32) {
        self.calls.push(format!("damaged_cleared:{id}"));
    }
}

fn mode_group(stat: i16, f0: f32, f1: f32, f2: f32) -> DefenseGroup {
    DefenseGroup::new(stat, f0, f1, f2)
}

fn all_modes() -> DefenseProfile {
    DefenseProfile {
        level: 0,
        groups: [
            mode_group(10, 0.2, 0.4, 0.6),
            mode_group(10, 1.0, 1.2, 1.4),
            mode_group(10, 0.5, 0.7, 0.9),
            mode_group(10, 1.6, 1.8, 2.0),
        ],
    }
}

// ---------------------------------------------------------------------------
// RNG and formula math
// ---------------------------------------------------------------------------

#[test]
fn msvc_rand_matches_reference_sequence() {
    let mut rng = MsVcRand::new(1);
    let values: Vec<i32> = (0..5).map(|_| rng.next_rand()).collect();
    assert_eq!(values, vec![41, 18467, 6334, 26500, 19169]);
    assert_eq!(MsVcRand::default().next_rand(), 41);
}

#[test]
fn stub_rng_records_calls_and_fallback() {
    let mut rng = StubRng::new(&[7, 8]).with_fallback(9);
    assert_eq!(rng.next_rand(), 7);
    assert_eq!(rng.next_rand(), 8);
    assert_eq!(rng.next_rand(), 9);
    assert_eq!(rng.calls(), 3);
    assert_eq!(rng.remaining(), 0);
}

#[test]
fn level_variance_table_and_high_level_clamp() {
    assert_eq!(level_variance_range(0), 0);
    assert_eq!(level_variance_range(1), 0); // 0.5 truncates to 0
    assert_eq!(level_variance_range(2), 1);
    assert_eq!(level_variance_range(13), 6); // 6.5 truncates to 6
    assert_eq!(level_variance_range(20), 10);
    assert_eq!(level_variance_range(21), 11);
    assert_eq!(level_variance_range(69), 159);
    assert_eq!(level_variance_range(70), 164);
    assert_eq!(level_variance_range(71), 169);
    assert_eq!(level_variance_range(100), 159 + 5 * 31);
}

#[test]
fn armored_damage_na_bypass_returns_negative_base_and_no_rng() {
    let profile = DefenseProfile::uniform(69, DefenseGroup::new(1000, 100.0, 100.0, 100.0));
    let mut rng = StubRng::new(&[40000]); // would fail if consumed
    let delta = armored_damage(
        &profile,
        DamageMode::Mode1,
        30,
        CONTACT_198_WEIGHTS,
        &mut rng,
        true,
    )
    .unwrap();
    assert_eq!(delta, -30);
    assert_eq!(rng.calls(), 0);
}

#[test]
fn armored_damage_variance_uses_one_roll_and_truncates() {
    let profile = DefenseProfile {
        level: 10, // table 5.0 -> R = 5
        groups: [DefenseGroup::ZERO; 4],
    };
    let weights = DamageWeights::new(1.0, 0.0, 0.0);

    let mut rng = StubRng::new(&[16384, 0, 0, 0]);
    let delta = armored_damage(&profile, DamageMode::Mode0, 30, weights, &mut rng, false).unwrap();
    // variance = trunc(5 * 16384 / 32768 = 2.5) = 2; d0 = 28; sum = 28
    assert_eq!(delta, -28);
    assert_eq!(rng.calls(), 4);

    let mut rng = StubRng::new(&[32767, 0, 0, 0]);
    let delta = armored_damage(&profile, DamageMode::Mode0, 30, weights, &mut rng, false).unwrap();
    // variance = trunc(5 * 32767 / 32768 = 4.9998) = 4; d0 = 26
    assert_eq!(delta, -26);
}

#[test]
fn armored_damage_weights_channel_mapping_and_fractional_truncation() {
    // Mode 1 group: stat 10, factors 1.0 / 2.0 / 0.5.
    // Weights (st0=0.5, s1=0.2, s2=0.3):
    // C0 = 100*0.5 = 50 (def0 = 5)
    // C1 = 100*0.3 = 30 (def1 = 10)
    // C2 = 100*0.2 = 20 (def2 = 2.5)
    let profile = DefenseProfile {
        level: 0,
        groups: [
            DefenseGroup::ZERO,
            DefenseGroup::new(10, 1.0, 2.0, 0.5),
            DefenseGroup::ZERO,
            DefenseGroup::ZERO,
        ],
    };
    let weights = DamageWeights::new(0.5, 0.2, 0.3);
    let mut rng = StubRng::new(&[0, 16384, 8192, 32767]);
    let delta = armored_damage(&profile, DamageMode::Mode1, 100, weights, &mut rng, false).unwrap();
    // c0 = 50 - trunc(5*0.5) - 5 = 50 - 2 - 5 = 43
    // c1 = 30 - trunc(10*0.25) - 10 = 30 - 2 - 10 = 18
    // c2 = 20 - trunc(2*32767/32768) - 2.5 = 20 - 1 - 2.5 = 16.5
    // sum = 77.5 -> trunc 77 -> -77
    assert_eq!(delta, -77);
    assert_eq!(rng.calls(), 4);
}

#[test]
fn armored_damage_modes_select_four_defense_groups() {
    let profile = all_modes();
    let weights = DamageWeights::new(0.4, 0.3, 0.3); // bases 40 / 30 / 30
    let expected = [
        (DamageMode::Mode0, -93),
        (DamageMode::Mode1, -75),
        (DamageMode::Mode2, -87),
        (DamageMode::Mode3, -62),
    ];
    for (mode, want) in expected {
        let mut rng = StubRng::new(&[0, 32767, 16384, 0]);
        let delta = armored_damage(&profile, mode, 100, weights, &mut rng, false).unwrap();
        assert_eq!(delta, want, "mode {mode:?}");
        assert_eq!(rng.calls(), 4);
    }
}

#[test]
fn armored_damage_clamps_negative_channels_to_zero() {
    let profile = DefenseProfile::uniform(0, DefenseGroup::new(100, 100.0, 100.0, 100.0));
    let mut rng = StubRng::new(&[0, 0, 0, 0]);
    let delta = armored_damage(
        &profile,
        DamageMode::Mode1,
        30,
        CONTACT_198_WEIGHTS,
        &mut rng,
        false,
    )
    .unwrap();
    assert_eq!(delta, 0);

    // Only channel 0 clamps; channels 1 and 2 remain and are summed.
    let profile = DefenseProfile::uniform(0, DefenseGroup::new(10, 20.0, 0.2, 0.2));
    let weights = DamageWeights::new(0.5, 0.25, 0.25);
    let mut rng = StubRng::new(&[0, 0, 0, 0]);
    let delta = armored_damage(&profile, DamageMode::Mode0, 100, weights, &mut rng, false).unwrap();
    // c0 = 50 - 100 -> clamped 0; c1/c2 = 25 - (10*0.2f32*0.5) ≈ 23.99999998;
    // the sum is just below 48, so truncation gives 47.
    assert_eq!(delta, -47);
}

#[test]
fn armored_damage_uses_high_level_variance_above_69() {
    let profile = DefenseProfile {
        level: 70,
        groups: [DefenseGroup::ZERO; 4],
    };
    let weights = DamageWeights::new(1.0, 0.0, 0.0);
    let mut rng = StubRng::new(&[16384, 0, 0, 0]);
    let delta = armored_damage(&profile, DamageMode::Mode1, 200, weights, &mut rng, false).unwrap();
    // R = 164; variance = trunc(164 / 2) = 82; 200 - 82 = 118
    assert_eq!(delta, -118);
}

#[test]
fn weapon_damage_mode_mapping_matches_41b4e0() {
    assert_eq!(weapon_damage_mode(false, 0), DamageMode::Mode1);
    assert_eq!(weapon_damage_mode(false, 99), DamageMode::Mode1);
    assert_eq!(weapon_damage_mode(true, 0), DamageMode::Mode0);
    assert_eq!(weapon_damage_mode(true, 1), DamageMode::Mode2);
    assert_eq!(weapon_damage_mode(true, 4), DamageMode::Mode2);
    assert_eq!(weapon_damage_mode(true, 5), DamageMode::Mode3);
    assert_eq!(weapon_damage_mode(true, 10), DamageMode::Mode3);
    assert_eq!(weapon_damage_mode(true, 11), DamageMode::Mode1);
}

#[test]
fn elemental_resistance_core_matches_hand_calculation() {
    let mut rng = StubRng::new(&[0]);
    assert_eq!(elemental_resistance_delta(0.0, 50, &mut rng).unwrap(), -112);
    assert_eq!(rng.calls(), 1);

    let mut rng = StubRng::new(&[32767]);
    assert_eq!(elemental_resistance_delta(0.0, 50, &mut rng).unwrap(), -148);
    assert_eq!(rng.calls(), 1);

    // 0.2f32 truncates the 0.25-scaled intermediate to 14, so the final
    // -44.999... truncates toward zero to -44.
    let mut rng = StubRng::new(&[0]);
    assert_eq!(elemental_resistance_delta(0.2, 50, &mut rng).unwrap(), -44);

    // [1/3, 1/2] yields zero delta and still consumes one RNG call.
    let mut rng = StubRng::new(&[12345]);
    assert_eq!(elemental_resistance_delta(0.5, 10, &mut rng).unwrap(), 0);
    assert_eq!(rng.calls(), 1);

    // Resistance >= 1 follows the verified negative local formula: delta +22.
    let mut rng = StubRng::new(&[0]);
    assert_eq!(elemental_resistance_delta(1.0, 10, &mut rng).unwrap(), 22);
}

#[test]
fn elemental_resistance_rejects_out_of_range_rng() {
    let mut rng = StubRng::new(&[40000]);
    assert_eq!(
        elemental_resistance_delta(0.0, 10, &mut rng),
        Err(CombatError::RngOutOfRange { value: 40000 })
    );
}

// ---------------------------------------------------------------------------
// Hit callbacks, scripted damage, HP/death/respawn
// ---------------------------------------------------------------------------

#[test]
fn callback_198_applies_base_30_with_weights_and_four_rng_calls() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[0, 0, 0, 0]);
    let outcome = state.apply_hit_198(&mut world, target, &mut rng).unwrap();
    assert_eq!(outcome.delta, -30);
    assert_eq!(outcome.hp_after, 70);
    assert!(outcome.applied);
    assert!(world.char(target).flags & 1 != 0);
    assert_eq!(rng.calls(), 4);
    assert_eq!(CONTACT_198_BASE_DAMAGE, 30);
    assert_eq!(CONTACT_198_WEIGHTS, DamageWeights::new(0.1, 0.1, 0.8));
}

#[test]
fn callback_c8_requires_actor_kind_4_and_applies_base_50() {
    let mut world = TestWorld::new();
    let source = world.add("Trap", 10);
    let target = world.add("GOB", 100);
    world.char_mut(source).actor_kind = 3;
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[0, 0, 0, 0]);
    let skipped = state
        .apply_hit_c8(&mut world, source, target, &mut rng)
        .unwrap();
    assert!(!skipped.applied);
    assert_eq!(
        skipped.skip_reason,
        Some(DamageSkipReason::ActorKindNotFour)
    );
    assert_eq!(skipped.hp_after, 100);
    assert_eq!(rng.calls(), 0);

    world.char_mut(source).actor_kind = 4;
    let mut rng = StubRng::new(&[0, 0, 0, 0]);
    let outcome = state
        .apply_hit_c8(&mut world, source, target, &mut rng)
        .unwrap();
    assert_eq!(outcome.delta, -50);
    assert_eq!(outcome.hp_after, 50);
    assert_eq!(rng.calls(), 4);
    assert_eq!(CONTACT_C8_BASE_DAMAGE, 50);
    assert_eq!(CONTACT_C8_WEIGHTS, DamageWeights::new(0.0, 1.0, 0.0));
}

#[test]
fn hit_on_dead_target_consumes_no_rng() {
    let mut world = TestWorld::new();
    let target = world.add("DEAD", 0);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[40000]);
    let outcome = state.apply_hit_198(&mut world, target, &mut rng).unwrap();
    assert!(!outcome.applied);
    assert_eq!(outcome.skip_reason, Some(DamageSkipReason::AlreadyDead));
    assert_eq!(rng.calls(), 0);
}

#[test]
fn scripted_normal_and_na_damage_are_flat() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 100);
    world.set_profile(
        target,
        DefenseProfile::uniform(69, DefenseGroup::new(500, 10.0, 10.0, 10.0)),
    );
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[40000]);
    let outcome = state
        .apply_normal_damage(&mut world, target, 25, &mut rng)
        .unwrap();
    assert_eq!(outcome.delta, -25);
    assert_eq!(outcome.hp_after, 75);
    assert_eq!(rng.calls(), 0);

    let outcome = state.handle_command("NormalDamageNA", &["GOB", "10"], &mut world, &mut rng);
    match outcome.unwrap() {
        CombatCommandResult::Damage(outcome) => {
            assert_eq!(outcome.delta, -10);
            assert_eq!(outcome.hp_after, 65);
        }
        other => panic!("unexpected result {other:?}"),
    }
}

#[test]
fn scripted_elemental_damage_uses_resistance_and_na_bypasses_it() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 200);
    world.set_resistance(target, Element::Fire, 0.2);
    let mut state = CombatState::new();

    let mut rng = StubRng::new(&[0]);
    let outcome = state
        .apply_elemental_damage(&mut world, target, Element::Fire, 50, false, &mut rng)
        .unwrap();
    assert_eq!(outcome.delta, -44);
    assert_eq!(outcome.hp_after, 156);
    assert_eq!(rng.calls(), 1);

    let mut rng = StubRng::new(&[0]);
    let outcome = state
        .apply_elemental_damage(&mut world, target, Element::Fire, 50, true, &mut rng)
        .unwrap();
    assert_eq!(outcome.delta, -50);
    assert_eq!(outcome.hp_after, 106);
    assert_eq!(rng.calls(), 0);

    assert_eq!(Element::Fire.resistance_offset(), Some(0x90));
    assert_eq!(Element::Spirit.resistance_offset(), Some(0x94));
    assert_eq!(Element::Air.resistance_offset(), Some(0x98));
    assert_eq!(Element::Earth.resistance_offset(), Some(0x9c));
    assert_eq!(Element::Water.resistance_offset(), Some(0xa0));
    assert_eq!(Element::Normal.resistance_offset(), None);
}

#[test]
fn scripted_commands_apply_all_element_names() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 1000);
    let mut state = CombatState::new();
    let commands = [
        ("FireDamage", "firedamage"),
        ("EarthDamage", "earthdamage"),
        ("WaterDamage", "waterdamage"),
        ("AirDamage", "airdamage"),
        ("SpiritDamage", "spiritdamage"),
        ("FireDamageNA", "firedamagena"),
        ("EarthDamageNA", "earthdamagena"),
        ("WaterDamageNA", "waterdamagena"),
        ("AirDamageNA", "airdamagena"),
        ("SpiritDamageNA", "spiritdamagena"),
    ];
    for (script, canonical) in commands {
        assert!(COMBAT_COMMANDS.contains(&canonical));
        let mut rng = StubRng::new(&[0]);
        let result = state
            .handle_command(script, &["GOB", "10"], &mut world, &mut rng)
            .unwrap();
        assert!(matches!(result, CombatCommandResult::Damage(_)));
    }
    // Resistance 0.0 non-NA delta is -22 for amount 10; NA delta is -10.
    assert_eq!(world.char(target).hp, 1000 - 5 * 22 - 5 * 10);
}

#[test]
fn subtract_hp_command_passes_signed_delta_directly() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);
    match state
        .handle_command("SubtractHP", &["GOB", "-20"], &mut world, &mut rng)
        .unwrap()
    {
        CombatCommandResult::Damage(outcome) => {
            assert_eq!(outcome.delta, -20);
            assert_eq!(outcome.hp_after, 80);
        }
        other => panic!("unexpected result {other:?}"),
    }
    match state
        .handle_command("SubtractHP", &["GOB", "10"], &mut world, &mut rng)
        .unwrap()
    {
        CombatCommandResult::Damage(outcome) => {
            assert_eq!(outcome.delta, 10);
            assert_eq!(outcome.hp_after, 90);
        }
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(world.char(target).hp, 90);
}

#[test]
fn subtract_hp_sets_damaged_flag_notifies_ai_then_clamps_to_zero() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 50);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[0]);
    let outcome = state
        .subtract_hp(&mut world, target, -200, None, &mut rng)
        .unwrap();
    assert!(outcome.applied);
    assert_eq!(outcome.hp_before, 50);
    assert_eq!(outcome.hp_after, 0);
    assert!(outcome.died);
    assert_eq!(outcome.death_code, Some(7));
    assert_eq!(world.char(target).hp, 0);
    assert_eq!(world.char(target).flags & 1, 1);
    assert_eq!(rng.calls(), 1);

    let calls = &world.calls;
    let set_damaged = calls
        .iter()
        .position(|c| c == "set_damaged:0:true")
        .unwrap();
    let notify = calls
        .iter()
        .position(|c| c == "notify_damaged:0:-200")
        .unwrap();
    let set_hp = calls.iter().position(|c| c == "set_hp:0:0").unwrap();
    let death_anim = calls.iter().position(|c| c == "death_anim:0:7").unwrap();
    assert!(set_damaged < notify && notify < set_hp && set_hp < death_anim);
}

#[test]
fn death_animation_codes_cover_styles_and_rng_buckets() {
    // Default style 0: buckets 0/1 -> codes 7/5.
    let mut rng = StubRng::new(&[0]);
    assert_eq!(
        select_death_animation_code(0, 0, &mut rng).unwrap(),
        Some(7)
    );
    let mut rng = StubRng::new(&[16384]);
    assert_eq!(
        select_death_animation_code(0, 0, &mut rng).unwrap(),
        Some(5)
    );

    // Style -1/1/3: bucket 0..3 -> codes 0, 3, 4, 6.
    for (r, want) in [(0, 0), (8192, 3), (16384, 4), (32767, 6)] {
        let mut rng = StubRng::new(&[r]);
        assert_eq!(
            select_death_animation_code(0, 1, &mut rng).unwrap(),
            Some(want)
        );
    }

    // Style 2: bucket 0/1 -> 3/2.
    let mut rng = StubRng::new(&[0]);
    assert_eq!(
        select_death_animation_code(0, 2, &mut rng).unwrap(),
        Some(3)
    );
    let mut rng = StubRng::new(&[20000]);
    assert_eq!(
        select_death_animation_code(0, 2, &mut rng).unwrap(),
        Some(2)
    );

    // Style 4: code = trunc(rand * 8 * 2^-15), 0..=7.
    for (r, want) in [(0, 0), (4096, 1), (32767, 7)] {
        let mut rng = StubRng::new(&[r]);
        assert_eq!(
            select_death_animation_code(0, 4, &mut rng).unwrap(),
            Some(want)
        );
    }

    // Relation branches: 1/2/4 -> code 0; 3/5 -> no AI+0xa8 call.
    for relation in [1, 2, 4] {
        let mut rng = StubRng::new(&[40000]);
        assert_eq!(
            select_death_animation_code(relation, 0, &mut rng).unwrap(),
            Some(0)
        );
    }
    for relation in [3, 5] {
        let mut rng = StubRng::new(&[40000]);
        assert_eq!(
            select_death_animation_code(relation, 0, &mut rng).unwrap(),
            None
        );
    }
}

#[test]
fn player_respawn_at_zero_restores_max_hp_without_death_animation() {
    let mut world = TestWorld::new();
    let player = world.add("P", 10);
    world.char_mut(player).player = true;
    world.char_mut(player).max_hp = 50;
    world.respawn = true;
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[40000]);
    let outcome = state
        .subtract_hp(&mut world, player, -20, None, &mut rng)
        .unwrap();
    assert!(outcome.applied);
    assert!(outcome.respawned);
    assert!(!outcome.died);
    assert_eq!(outcome.hp_after, 50);
    assert_eq!(world.char(player).hp, 50);
    assert_eq!(world.char(player).flags & 1, 1);
    assert_eq!(rng.calls(), 0);
    assert!(world.calls.iter().any(|c| c == "notify_damaged:0:-20"));
    assert!(!world.calls.iter().any(|c| c.starts_with("death_anim")));
    assert!(
        state
            .events()
            .iter()
            .any(|e| matches!(e, CombatEvent::PlayerRespawned { target: 0, hp: 50 }))
    );
}

#[test]
fn player_death_handler_path_emits_player_died() {
    let mut world = TestWorld::new();
    let player = world.add("P", 10);
    world.char_mut(player).player = true;
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[40000]);
    let outcome = state
        .subtract_hp(&mut world, player, -20, None, &mut rng)
        .unwrap();
    assert!(outcome.died);
    assert!(!outcome.respawned);
    assert_eq!(outcome.hp_after, 0);
    assert_eq!(outcome.death_code, None);
    assert_eq!(rng.calls(), 0);
    assert!(world.calls.iter().any(|c| c == "player_died:0"));
    assert!(
        state
            .events()
            .iter()
            .any(|e| matches!(e, CombatEvent::PlayerDied { target: 0 }))
    );
}

#[test]
fn skip_conditions_do_not_mutate_state_or_consume_rng() {
    let mut world = TestWorld::new();
    let dead = world.add("DEAD", 0);
    let player = world.add("P", 100);
    world.char_mut(player).player = true;
    world.set_flags(player, 2);
    let blocked = world.add("BLOCKED", 100);
    world.char_mut(blocked).relation = 3;
    let mut state = CombatState::new();

    let mut rng = StubRng::new(&[40000]);
    let outcome = state
        .subtract_hp(&mut world, dead, -10, None, &mut rng)
        .unwrap();
    assert_eq!(outcome.skip_reason, Some(DamageSkipReason::AlreadyDead));
    assert_eq!(world.char(dead).flags, 0);
    assert!(!world.calls.iter().any(|c| c.contains("notify_damaged:0")));

    let outcome = state
        .apply_normal_damage(&mut world, player, 10, &mut rng)
        .unwrap();
    assert_eq!(
        outcome.skip_reason,
        Some(DamageSkipReason::PlayerFlag2Guard)
    );
    assert_eq!(world.char(player).hp, 100);
    assert_eq!(world.char(player).flags, 2);

    let outcome = state
        .apply_normal_damage(&mut world, blocked, 10, &mut rng)
        .unwrap();
    assert_eq!(outcome.skip_reason, Some(DamageSkipReason::RelationBlocked));
    assert_eq!(world.char(blocked).hp, 100);
    assert_eq!(rng.calls(), 0);
}

#[test]
fn clear_damaged_command_clears_only_bit_zero() {
    let mut world = TestWorld::new();
    let target = world.add("GOB", 100);
    world.set_flags(target, 3);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);
    match state
        .handle_command("ClearDamaged", &["GOB"], &mut world, &mut rng)
        .unwrap()
    {
        CombatCommandResult::DamagedCleared {
            target: id,
            was_damaged,
        } => {
            assert_eq!(id, target);
            assert!(was_damaged);
        }
        other => panic!("unexpected result {other:?}"),
    }
    assert_eq!(world.char(target).flags, 2);
    assert!(world.calls.iter().any(|c| c == "damaged_cleared:0"));
    assert!(matches!(
        state
            .handle_command("ClearDamaged", &["GOB"], &mut world, &mut rng)
            .unwrap(),
        CombatCommandResult::DamagedCleared {
            was_damaged: false,
            ..
        }
    ));
}

// ---------------------------------------------------------------------------
// Attack commands, busy guard, ticks, snapshots
// ---------------------------------------------------------------------------

#[test]
fn all_seven_attack_commands_parse_and_start() {
    assert_eq!(ATTACK_COMMANDS.len(), 7);
    for command in ATTACK_COMMANDS {
        assert!(handles_command(command.script_name()));
        assert_eq!(
            AttackCommand::from_script_name(&command.script_name().to_ascii_uppercase()),
            Some(command)
        );
    }
    for (index, command) in ATTACK_COMMANDS.iter().enumerate() {
        let mut world = TestWorld::new();
        let actor = world.add(&format!("A{index}"), 100);
        let mut state = CombatState::new();
        let mut rng = StubRng::new(&[]);
        let result = state
            .handle_command(
                command.script_name(),
                &[&format!("A{index}")],
                &mut world,
                &mut rng,
            )
            .unwrap();
        match result {
            CombatCommandResult::Attack(AttackIssueOutcome::Started {
                actor: started_actor,
                command: started_command,
            }) => {
                assert_eq!(started_actor, actor);
                assert_eq!(started_command, *command);
            }
            other => panic!("unexpected result {other:?}"),
        }
    }
}

#[test]
fn attackdemo_accepts_optional_extra_token_other_attacks_reject_it() {
    let mut world = TestWorld::new();
    world.add("A", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);
    assert!(matches!(
        state
            .handle_command("AttackDemo", &["A", "ignored"], &mut world, &mut rng)
            .unwrap(),
        CombatCommandResult::Attack(AttackIssueOutcome::Started {
            command: AttackCommand::AttackDemo,
            ..
        })
    ));

    let mut state = CombatState::new();
    assert!(matches!(
        state.handle_command("AttackDemo2", &["A", "extra"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("AttackDemo", &[], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("AttackDemo", &["A", "x", "y"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("MeleeAttack", &["MISSING"], &mut world, &mut rng),
        Err(CombatError::UnknownCharacter { .. })
    ));
}

#[test]
fn attack_busy_guard_rejects_until_window_and_cooldown_finish() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    let mut state = CombatState::new();
    let started = state
        .issue_attack(&mut world, actor, AttackCommand::AttackDemo)
        .unwrap();
    assert_eq!(
        started,
        AttackIssueOutcome::Started {
            actor,
            command: AttackCommand::AttackDemo
        }
    );
    assert_eq!(state.attack_phase(actor), AttackPhase::Active);
    assert!(state.is_busy(actor));
    assert!(world.calls.iter().any(|c| c == "clear_controller:0"));
    assert!(
        world
            .calls
            .iter()
            .any(|c| c.starts_with("attack_started:0:attackdemo"))
    );

    let snapshot = state.snapshot();
    assert_eq!(snapshot.actors.len(), 1);
    let entry = &snapshot.actors[0];
    assert_eq!(entry.actor, actor);
    assert_eq!(entry.command, AttackCommand::AttackDemo);
    assert_eq!(entry.phase, AttackPhase::Active);
    assert!(entry.busy);
    assert!(entry.controller_active);
    assert_eq!(entry.elapsed_ms, 0.0);
    assert_eq!(entry.window_remaining_ms, 1200.0);
    assert_eq!(entry.cooldown_remaining_ms, 0.0);
    assert_eq!(entry.cooldown_ms, 2500.0);

    let rejected = state
        .issue_attack(&mut world, actor, AttackCommand::AttackDemo2)
        .unwrap();
    assert_eq!(
        rejected,
        AttackIssueOutcome::RejectedBusy {
            actor,
            command: AttackCommand::AttackDemo2,
            active: Some(AttackCommand::AttackDemo)
        }
    );

    let report = state.tick(600.0).unwrap();
    assert!(report.events.is_empty());
    let entry = state.attack_snapshot(actor).unwrap();
    assert_eq!(entry.phase, AttackPhase::Active);
    assert_eq!(entry.elapsed_ms, 600.0);
    assert_eq!(entry.window_remaining_ms, 600.0);

    let report = state.tick(600.0).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackWindowClosed {
            actor,
            command: AttackCommand::AttackDemo
        }]
    );
    let entry = state.attack_snapshot(actor).unwrap();
    assert_eq!(entry.phase, AttackPhase::Cooldown);
    assert!(entry.busy);
    assert!(!entry.controller_active);
    assert_eq!(entry.elapsed_ms, 1200.0);
    assert_eq!(entry.window_remaining_ms, 0.0);
    assert_eq!(entry.cooldown_remaining_ms, 2500.0);

    let rejected = state
        .issue_attack(&mut world, actor, AttackCommand::MeleeAttack)
        .unwrap();
    assert_eq!(
        rejected,
        AttackIssueOutcome::RejectedBusy {
            actor,
            command: AttackCommand::MeleeAttack,
            active: Some(AttackCommand::AttackDemo)
        }
    );

    let report = state.tick(2499.5).unwrap();
    assert!(report.events.is_empty());
    assert_eq!(
        state.attack_snapshot(actor).unwrap().cooldown_remaining_ms,
        0.5
    );
    let report = state.tick(0.5).unwrap();
    assert_eq!(
        report.events,
        vec![CombatEvent::AttackCooldownFinished {
            actor,
            command: AttackCommand::AttackDemo
        }]
    );
    assert!(state.snapshot().actors.is_empty());
    assert_eq!(state.attack_phase(actor), AttackPhase::Idle);
    assert!(!state.is_busy(actor));

    let started = state
        .issue_attack(&mut world, actor, AttackCommand::AttackDemo2)
        .unwrap();
    assert!(matches!(started, AttackIssueOutcome::Started { .. }));
}

#[test]
fn single_large_tick_closes_window_and_cooldown_in_order() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    let mut state = CombatState::new();
    state
        .issue_attack(&mut world, actor, AttackCommand::StaticAttack)
        .unwrap();
    let report = state.tick(3700.0).unwrap();
    assert_eq!(
        report.events,
        vec![
            CombatEvent::AttackWindowClosed {
                actor,
                command: AttackCommand::StaticAttack
            },
            CombatEvent::AttackCooldownFinished {
                actor,
                command: AttackCommand::StaticAttack
            }
        ]
    );
    assert!(state.snapshot().actors.is_empty());
}

#[test]
fn external_ai_busy_guard_rejects_attack() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    world.ai_busy.insert(actor);
    let mut state = CombatState::new();
    let outcome = state
        .issue_attack(&mut world, actor, AttackCommand::MeleeAttack)
        .unwrap();
    assert_eq!(
        outcome,
        AttackIssueOutcome::RejectedBusy {
            actor,
            command: AttackCommand::MeleeAttack,
            active: None
        }
    );
    assert!(state.snapshot().actors.is_empty());
}

#[test]
fn attack_request_validation_rejects_bad_timing_and_unknown_actor() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    let mut state = CombatState::new();
    let bad = AttackRequest {
        actor,
        command: AttackCommand::AttackDemo,
        timing: AttackTiming {
            window_ms: 0.0,
            cooldown_ms: 0.0,
        },
    };
    assert!(matches!(
        state.issue_attack_request(&mut world, bad),
        Err(CombatError::InvalidArgument { .. })
    ));
    let missing = AttackRequest {
        actor: 999,
        command: AttackCommand::AttackDemo,
        timing: AttackTiming::default(),
    };
    assert_eq!(
        state.issue_attack_request(&mut world, missing),
        Err(CombatError::UnknownCombatant { id: 999 })
    );
}

#[test]
fn tick_rejects_negative_and_non_finite_deltas() {
    let mut state = CombatState::new();
    assert!(matches!(
        state.tick(-1.0),
        Err(CombatError::InvalidTickDelta { .. })
    ));
    assert!(matches!(
        state.tick(f64::NAN),
        Err(CombatError::InvalidTickDelta { .. })
    ));
}

#[test]
fn damage_interrupts_active_attack_controller() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    let mut state = CombatState::new();
    state
        .issue_attack(&mut world, actor, AttackCommand::AttackDemo)
        .unwrap();
    let mut rng = StubRng::new(&[]);
    let outcome = state
        .apply_normal_damage(&mut world, actor, 5, &mut rng)
        .unwrap();
    assert!(outcome.applied);
    assert!(state.snapshot().actors.is_empty());
    assert!(state.events().iter().any(|event| matches!(
        event,
        CombatEvent::AttackControllerInterrupted {
            actor: 0,
            command: AttackCommand::AttackDemo
        }
    )));
}

#[test]
fn snapshots_and_events_are_deterministic_and_drainable() {
    fn run() -> (CombatSnapshot, CombatState) {
        let mut world = TestWorld::new();
        let a = world.add("A", 100);
        let b = world.add("B", 60);
        world.char_mut(a).actor_kind = 4;
        let mut state = CombatState::new();
        let mut rng = StubRng::new(&[0, 0, 0, 0, 0]);
        state
            .handle_command("AttackDemo", &["A"], &mut world, &mut rng)
            .unwrap();
        state.tick(600.0).unwrap();
        state.apply_hit_c8(&mut world, a, b, &mut rng).unwrap();
        state
            .handle_command("AwardEP", &["xp_X"], &mut world, &mut rng)
            .unwrap();
        (state.snapshot(), state)
    }

    let (snapshot_a, mut state_a) = run();
    let (snapshot_b, _) = run();
    assert_eq!(snapshot_a, snapshot_b);
    assert_eq!(snapshot_a.actors.len(), 1);
    assert!(!snapshot_a.pending_events.is_empty());
    let drained = state_a.drain_events();
    assert_eq!(drained, snapshot_a.pending_events);
    assert!(state_a.snapshot().pending_events.is_empty());
    assert_eq!(state_a.snapshot().actors, snapshot_a.actors);
}

// ---------------------------------------------------------------------------
// Predicates, rewards, command registry, and errors
// ---------------------------------------------------------------------------

#[test]
fn predicates_damaged_isdead_incombat() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);
    assert_eq!(state.handle_predicate("DAMAGED-A", &world).unwrap(), false);
    assert_eq!(state.handle_predicate("ISDEAD-A", &world).unwrap(), false);
    assert_eq!(
        state.handle_predicate("ISDEAD-MISSING", &world).unwrap(),
        true
    );
    assert_eq!(
        state.handle_predicate("damaged-missing", &world).unwrap(),
        false
    );
    assert_eq!(state.handle_predicate("INCOMBAT-A", &world).unwrap(), false);
    assert_eq!(
        state.handle_predicate("incombat-missing", &world).unwrap(),
        false
    );

    state
        .apply_normal_damage(&mut world, actor, 10, &mut rng)
        .unwrap();
    assert_eq!(state.handle_predicate("damaged-A", &world).unwrap(), true);
    assert_eq!(state.handle_predicate("DAMAGED-a", &world).unwrap(), true);
    state
        .handle_command("ClearDamaged", &["A"], &mut world, &mut rng)
        .unwrap();
    assert_eq!(state.handle_predicate("DAMAGED-A", &world).unwrap(), false);

    state
        .issue_attack(&mut world, actor, AttackCommand::AttackDemo)
        .unwrap();
    assert_eq!(state.handle_predicate("INCOMBAT-A", &world).unwrap(), true);
    state.tick(3700.0).unwrap();
    assert_eq!(state.handle_predicate("INCOMBAT-A", &world).unwrap(), false);

    world.char_mut(actor).hp = 0;
    assert_eq!(state.handle_predicate("ISDEAD-A", &world).unwrap(), true);

    assert_eq!(
        state.handle_predicate("SPEAKING", &world),
        Err(CombatError::UnknownPredicate {
            atom: "SPEAKING".to_owned()
        })
    );
    assert!(matches!(
        state.handle_predicate("damaged-", &world),
        Err(CombatError::InvalidArgument { .. })
    ));
}

#[test]
fn in_combat_host_hook_is_consulted() {
    let mut world = TestWorld::new();
    let actor = world.add("A", 100);
    world.in_combat.insert(actor);
    let state = CombatState::new();
    assert_eq!(state.handle_predicate("INCOMBAT-A", &world).unwrap(), true);
}

#[test]
fn reward_commands_store_pending_hooks_and_call_host_hooks() {
    let mut world = TestWorld::new();
    world.add("A", 100);
    world.script_flags.insert("xp_FOUND".to_owned(), 25);
    world.script_flags.insert("xp_BONUS".to_owned(), -5);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);

    let result = state
        .handle_command("AwardEP", &["xp_FOUND"], &mut world, &mut rng)
        .unwrap();
    assert_eq!(
        result,
        CombatCommandResult::RewardRecorded {
            hook: RewardHook::AwardEp {
                key: "xp_FOUND".to_owned(),
                value: Some(25)
            }
        }
    );

    let result = state
        .handle_command("ChangeXP", &["A", "xp_BONUS"], &mut world, &mut rng)
        .unwrap();
    assert_eq!(
        result,
        CombatCommandResult::RewardRecorded {
            hook: RewardHook::ChangeXp {
                target: "A".to_owned(),
                key: "xp_BONUS".to_owned(),
                value: Some(-5)
            }
        }
    );

    assert_eq!(
        state.pending_rewards(),
        vec![
            RewardHook::AwardEp {
                key: "xp_FOUND".to_owned(),
                value: Some(25)
            },
            RewardHook::ChangeXp {
                target: "A".to_owned(),
                key: "xp_BONUS".to_owned(),
                value: Some(-5)
            }
        ]
    );
    assert_eq!(state.pending_rewards()[0].value(), Some(25));
    assert!(world.calls.iter().any(|c| c == "award_ep:xp_FOUND"));
    assert!(world.calls.iter().any(|c| c == "change_xp:A:xp_BONUS"));
    assert!(state.snapshot().pending_events.iter().any(|e| matches!(
        e,
        CombatEvent::Reward {
            hook: RewardHook::ChangeXp { .. }
        }
    )));
    assert!(matches!(
        state.handle_command("AwardEP", &[], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("ChangeXP", &["A"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
}

#[test]
fn command_registry_is_sorted_and_case_insensitive() {
    assert!(COMBAT_COMMANDS.windows(2).all(|w| w[0] < w[1]));
    assert!(COMBAT_PREDICATE_PREFIXES.windows(2).all(|w| w[0] < w[1]));
    assert!(handles_command("SubtractHP"));
    assert!(handles_command("attackdemona") == false);
    assert!(handles_predicate("ISDEAD-P"));
    assert!(!handles_predicate("HPLESSTHAN-P-1"));
    for name in COMBAT_COMMANDS {
        assert!(handles_command(name));
    }
}

#[test]
fn unknown_commands_and_bad_arguments_return_errors() {
    let mut world = TestWorld::new();
    world.add("A", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);

    assert!(matches!(
        state.handle_command("Explode", &["A"], &mut world, &mut rng),
        Err(CombatError::UnknownCommand { .. })
    ));
    assert!(matches!(
        state.handle_command("NormalDamage", &["A"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("NormalDamage", &["", "10"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command("NormalDamage", &["A", "abc"], &mut world, &mut rng),
        Err(CombatError::InvalidArgument { .. })
    ));
    assert!(matches!(
        state.handle_command(
            "NormalDamage",
            &["A", "999999999999999999999999"],
            &mut world,
            &mut rng
        ),
        Err(CombatError::ArgumentOverflow { .. })
    ));
    assert!(matches!(
        state.handle_command("NormalDamage", &["MISSING", "10"], &mut world, &mut rng),
        Err(CombatError::UnknownCharacter { .. })
    ));
    assert!(matches!(
        state.handle_command("ClearDamaged", &["MISSING"], &mut world, &mut rng),
        Err(CombatError::UnknownCharacter { .. })
    ));
}

#[test]
fn damage_overflow_and_invalid_rng_are_errors() {
    let mut world = TestWorld::new();
    let target = world.add("A", 100);
    let mut state = CombatState::new();
    let mut rng = StubRng::new(&[]);

    // NormalDamage negates the amount, so -i32::MAX becomes a huge positive
    // delta that overflows i16 HP.
    assert_eq!(
        state.handle_command("NormalDamage", &["A", "-2147483647"], &mut world, &mut rng),
        Err(CombatError::DamageOverflow)
    );
    assert_eq!(
        state.handle_command("SubtractHP", &["A", "40000"], &mut world, &mut rng),
        Err(CombatError::DamageOverflow)
    );
    assert_eq!(world.char(target).hp, 100);

    let profile = DefenseProfile::default();
    let mut rng = StubRng::new(&[40000]);
    assert_eq!(
        armored_damage(
            &profile,
            DamageMode::Mode1,
            30,
            CONTACT_198_WEIGHTS,
            &mut rng,
            false
        ),
        Err(CombatError::RngOutOfRange { value: 40000 })
    );

    let mut rng = StubRng::new(&[]);
    assert_eq!(
        armored_damage(
            &profile,
            DamageMode::Mode1,
            i32::MIN,
            CONTACT_198_WEIGHTS,
            &mut rng,
            true
        ),
        Err(CombatError::DamageOverflow)
    );
}
