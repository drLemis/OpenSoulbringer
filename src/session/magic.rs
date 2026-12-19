//! Session magic state: learned spells, attuned schools, Seculorum,
//! spell-panel requests, and deterministic spell-cast resolution.
//!
//! ## Clean-room approximations
//!
//! The original `actions.dat` numeric spell coefficients are not decoded. This
//! module routes the deterministic clean-room [`SpellEffect`] table from
//! `inventory::spell` through the existing combat, item-effect, status, and
//! script-state pipelines:
//!
//! - Damage spells use [`crate::combat::CombatState::apply_elemental_damage`]
//!   when the effect has an element and
//!   [`crate::combat::CombatState::apply_normal_damage`] otherwise, then drain
//!   combat events and mirror AI state.
//! - Heal clamps to the target's maximum HP.
//! - Status applies through [`ItemEffectRuntime::apply_status`].
//! - Cure reuses the existing `ptn_curing` item-use cure callback with its
//!   timed-slot allocation suppressed.
//! - Teleport moves the caster to a living target's location only when the
//!   active map exists and reports that tile walkable. A targetless Teleport
//!   (`mscroll_passage`) never moves the caster and records a `no_destination`
//!   effect marker. A missing map or blocked destination records a marker
//!   and returns outcome text that states no movement occurred.
//! - Banish resolves a living target with the same deterministic target
//!   resolver as damage and destroys that target through the normal-damage
//!   combat/death pipeline (damage equal to remaining HP). `undead_only`
//!   requires the conservative [`is_undead_character`] rule; an explicit
//!   ineligible target returns `InvalidTarget` before mana mutation, and an
//!   auto-target cast with no eligible target returns `TargetRequired`.
//! - Light, Detect, and Utility record deterministic presentation effect
//!   markers and return descriptive outcome strings. They have no additional
//!   decoded world effect.
//! - Spell target selection picks an explicit target, else the current combat
//!   target, else the deterministic nearest living character (distance then
//!   entity id). The caster itself is never selected. The player `P` is
//!   excluded only when the caster is `P`, so non-player casters can select
//!   `P` explicitly or automatically.
//! - Damage area radius is measured in clean-room tile-like units from the
//!   clean-room spell table and converts to raw 24.8 entity coordinates at
//!   [`SPELL_AREA_RADIUS_WORLD_UNITS`] (256 raw units) per radius unit. A
//!   positive radius damages every living character within that distance of
//!   the primary target, in ascending character-id order, excluding the
//!   caster and without repeating the primary hit. `undead_only` filters both
//!   primary and area targets through [`is_undead_character`].
//! - [`is_undead_character`] is a conservative token rule over `script_id`,
//!   `profile`, and `actor_model.profile_name` (`undead`, `skeleton`/`skel`,
//!   `zombie`, `vampire`, `wraith`, `lich`, `ghost`, `ghoul`, `mummy`,
//!   `revenant`, `spectre`). It matches retail names such as
//!   `Rundead_Skel1`, `undead_zombie_bow`, `VampireMale`, and `ElsbethGhost`,
//!   but it is not an extracted engine flag.
//! - Scroll and wand item spell world effects do not change Seculorum. Only
//!   named spellbook casts (`cast_spell`) apply the per-element Seculorum
//!   shift.
//!
//! ## Seculorum
//!
//! `Seculorum::adjust` is a documented zero-sum rule: the adjusted element
//! moves by the clamped delta, and the other four elements absorb the negated
//! delta evenly with any integer remainder distributed in `SpellElement::ALL`
//! order. The requested element shift is preserved on clamped adjustment; any
//! capacity shortfall is absorbed by the other elements. `set_spellbook`
//! normalizes out-of-range or unbalanced Seculorum input: it clamps each
//! element to `±MAX_SECULORUM_BIAS` and balances the residual through
//! `Earth`, `Air`, `Water`, `Spirit`, then `Fire`. Sidecar load validation
//! rejects invalid persisted Seculorum instead of normalizing it.
//! Casting a named spell whose effect has an element raises that element by
//! `SPELL_SECULORUM_SHIFT` (one point). Each point of bias shifts the matching
//! character elemental-resistance float (`profile_floats[20..25]`, fire /
//! spirit / air / earth / water order) by [`RESISTANCE_PER_SECULORUM`],
//! clamped to `[-1.0, 1.0]`. This is an approximation used to make the
//! resistance shift deterministic and testable, not an extracted formula.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::combat::Element;
use crate::entity::{Character, CharacterId, WorldPosition};
use crate::inventory::{
    ACTION_SKILL_REQUIREMENT_DISABLED, ActionRecord, ActionRequirementStat,
    DEFAULT_TIMED_DURATION_SECONDS, ItemEffectEvent, SpellEffect, SpellElement, SpellSchool,
    StatusEffect, item_spell_effect, item_use_spec,
};

use super::{GameSession, SessionEvent};

/// Largest absolute Seculorum element bias accepted by validation and
/// `Seculorum::adjust`.
pub const MAX_SECULORUM_BIAS: i16 = 10_000;
/// Elemental-resistance float shift per Seculorum bias point.
pub const RESISTANCE_PER_SECULORUM: f32 = 0.01;
/// Point shift applied to a spell's element on each named spell cast.
pub const SPELL_SECULORUM_SHIFT: i16 = 1;
/// Raw 24.8 entity-coordinate distance per clean-room spell radius unit.
/// One unit equals one 256-unit map cell.
pub const SPELL_AREA_RADIUS_WORLD_UNITS: f32 = 256.0;

/// Documented approximation: attack damage bonus per active status name.
pub const STATUS_ATTACK_BONUS: [(&str, i32); 4] =
    [("strength", 2), ("herb_str", 1), ("rage", 4), ("slow", -2)];
/// Documented approximation: defense stat bonus per active status name.
pub const STATUS_DEFENSE_BONUS: [(&str, i32); 5] = [
    ("shield", 4),
    ("minor_shield", 2),
    ("elemental_shield", 2),
    ("stone_skin", 3),
    ("weaken", -2),
];

mod spell_school_set_serde_impl {
    use super::*;
    use serde::{Deserializer, Serializer};

    pub fn serialize<S>(set: &BTreeSet<SpellSchool>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let labels: BTreeSet<&'static str> = set.iter().map(|school| school.label()).collect();
        labels.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<BTreeSet<SpellSchool>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let labels = BTreeSet::<String>::deserialize(deserializer)?;
        let mut schools = BTreeSet::new();
        for label in labels {
            let school = SpellSchool::from_label(&label).ok_or_else(|| {
                serde::de::Error::custom(format!("unknown spell school label {label:?}"))
            })?;
            schools.insert(school);
        }
        Ok(schools)
    }
}

/// Five-element Seculorum balance. `adjust` keeps the sum zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Seculorum {
    pub fire: i16,
    pub earth: i16,
    pub air: i16,
    pub water: i16,
    pub spirit: i16,
}

impl Seculorum {
    /// Balanced state: all element biases are zero.
    pub fn balanced() -> Self {
        Self::default()
    }

    /// Signed sum of all five element biases.
    pub fn total(&self) -> i16 {
        let total: i32 = i32::from(self.fire)
            + i32::from(self.earth)
            + i32::from(self.air)
            + i32::from(self.water)
            + i32::from(self.spirit);
        total.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
    }

    /// True when the element biases are zero-sum (the balanced invariant).
    pub fn is_balanced(&self) -> bool {
        self.total() == 0
    }

    /// Bias value for one element.
    pub fn element(&self, element: SpellElement) -> i16 {
        match element {
            SpellElement::Fire => self.fire,
            SpellElement::Earth => self.earth,
            SpellElement::Air => self.air,
            SpellElement::Water => self.water,
            SpellElement::Spirit => self.spirit,
        }
    }

    fn set_element(&mut self, element: SpellElement, value: i16) {
        match element {
            SpellElement::Fire => self.fire = value,
            SpellElement::Earth => self.earth = value,
            SpellElement::Air => self.air = value,
            SpellElement::Water => self.water = value,
            SpellElement::Spirit => self.spirit = value,
        }
    }

    /// Clamp each element to `±MAX_SECULORUM_BIAS` and balance any residual
    /// total through the other elements. `set_spellbook` uses this rule.
    pub fn normalized(&self) -> Self {
        let mut values = [
            i32::from(self.fire),
            i32::from(self.earth),
            i32::from(self.air),
            i32::from(self.water),
            i32::from(self.spirit),
        ];
        let bound = i32::from(MAX_SECULORUM_BIAS);
        for value in &mut values {
            *value = (*value).clamp(-bound, bound);
        }
        let mut delta: i32 = -values.iter().sum::<i32>();
        // Preserve Fire when possible and absorb the residual in
        // Earth/Air/Water/Spirit order, matching SpellElement::ALL minus Fire.
        for index in [1usize, 2, 3, 4, 0] {
            if delta == 0 {
                break;
            }
            let current = values[index];
            let next = (current + delta).clamp(-bound, bound);
            let applied = next - current;
            values[index] = next;
            delta -= applied;
        }
        Self {
            fire: values[0] as i16,
            earth: values[1] as i16,
            air: values[2] as i16,
            water: values[3] as i16,
            spirit: values[4] as i16,
        }
    }

    /// Move `element` by `delta` (clamped to `±MAX_SECULORUM_BIAS`) and
    /// distribute the negated change across the other four elements in
    /// `SpellElement::ALL` order so the total stays zero.
    ///
    /// The requested shift of `element` is preserved. If an even share hits
    /// an element bound, the remaining residual is absorbed by the other
    /// elements in the same deterministic order.
    pub fn adjust(&mut self, element: SpellElement, delta: i16) {
        if delta == 0 {
            return;
        }
        let old = self.element(element);
        let target = (i32::from(old) + i32::from(delta)).clamp(
            -i32::from(MAX_SECULORUM_BIAS),
            i32::from(MAX_SECULORUM_BIAS),
        ) as i16;
        let actual = i32::from(target) - i32::from(old);
        if actual == 0 {
            return;
        }
        self.set_element(element, target);
        let others: [SpellElement; 4] = match element {
            SpellElement::Fire => [
                SpellElement::Earth,
                SpellElement::Air,
                SpellElement::Water,
                SpellElement::Spirit,
            ],
            SpellElement::Earth => [
                SpellElement::Fire,
                SpellElement::Air,
                SpellElement::Water,
                SpellElement::Spirit,
            ],
            SpellElement::Air => [
                SpellElement::Fire,
                SpellElement::Earth,
                SpellElement::Water,
                SpellElement::Spirit,
            ],
            SpellElement::Water => [
                SpellElement::Fire,
                SpellElement::Earth,
                SpellElement::Air,
                SpellElement::Spirit,
            ],
            SpellElement::Spirit => [
                SpellElement::Fire,
                SpellElement::Earth,
                SpellElement::Air,
                SpellElement::Water,
            ],
        };
        let mut need = -actual;
        let base = need / 4;
        let mut extra = need - base * 4;
        for &other in &others {
            let mut share = base;
            if extra > 0 {
                share += 1;
                extra -= 1;
            } else if extra < 0 {
                share -= 1;
                extra += 1;
            }
            let current = i32::from(self.element(other));
            let next = (current + share).clamp(
                -i32::from(MAX_SECULORUM_BIAS),
                i32::from(MAX_SECULORUM_BIAS),
            );
            let applied = next - current;
            self.set_element(other, next as i16);
            need -= applied;
        }
        // Absorb any clamping residual through the other elements only. The
        // adjusted element keeps its requested clamped shift.
        if need != 0 {
            for &other in &others {
                if need == 0 {
                    break;
                }
                let current = i32::from(self.element(other));
                let next = (current + need).clamp(
                    -i32::from(MAX_SECULORUM_BIAS),
                    i32::from(MAX_SECULORUM_BIAS),
                );
                let applied = next - current;
                self.set_element(other, next as i16);
                need -= applied;
            }
        }
    }
}

/// Per-character learned-spell and attunement state persisted in `s_live.json`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpellbookState {
    #[serde(
        with = "spell_school_set_serde_impl",
        skip_serializing_if = "BTreeSet::is_empty"
    )]
    pub attuned_schools: BTreeSet<SpellSchool>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub learned_spells: BTreeSet<i32>,
    #[serde(skip_serializing_if = "Seculorum::is_zero")]
    pub seculorum: Seculorum,
}

impl Seculorum {
    fn is_zero(&self) -> bool {
        *self == Self::default()
    }
}

impl SpellbookState {
    /// True when no attunement, spells, or Seculorum bias are recorded.
    pub fn is_empty(&self) -> bool {
        self.attuned_schools.is_empty()
            && self.learned_spells.is_empty()
            && self.seculorum == Seculorum::default()
    }
}

/// One spell row in the `SpellPanel` UI model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellPanelEntry {
    pub action_id: i32,
    pub school: SpellSchool,
    /// Localization key for the spell name (for example `e_act044`).
    pub name_key: String,
    /// Localization key for the description (for example `e_ad0042`).
    pub description_key: Option<String>,
    pub element: Option<SpellElement>,
    pub mana_cost: u16,
    pub magic_requirement: u16,
    pub learned: bool,
    pub enabled: bool,
    /// Human target label (`Self` / `Target` / `Area` / `World`), derived
    /// from the clean-room spell effect (execution mode fallback).
    pub target: String,
}

/// Failure returned by [`GameSession::cast_spell`] and
/// [`GameSession::learn_spell`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpellCastError {
    UnknownSpell,
    NotLearned,
    NoCharacter,
    InsufficientMana { cost: u16, available: i16 },
    RequirementNotMet { required: u16, actual: u16 },
    TargetRequired,
    TargetNotFound(String),
    TargetDead(String),
    InvalidTarget(String),
}

impl fmt::Display for SpellCastError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownSpell => f.write_str("unknown spell action"),
            Self::NotLearned => f.write_str("spell is not learned"),
            Self::NoCharacter => f.write_str("caster character does not exist"),
            Self::InsufficientMana { cost, available } => write!(
                f,
                "insufficient mana: requires {cost}, only {available} available"
            ),
            Self::RequirementNotMet { required, actual } => write!(
                f,
                "spell requirement not met: requires {required}, character has {actual}"
            ),
            Self::TargetRequired => f.write_str("spell requires a target"),
            Self::TargetNotFound(name) => write!(f, "target '{name}' was not found"),
            Self::TargetDead(name) => write!(f, "target '{name}' is dead"),
            Self::InvalidTarget(name) => write!(f, "invalid spell target '{name}'"),
        }
    }
}

impl std::error::Error for SpellCastError {}

/// Result of one successful [`GameSession::cast_spell`] call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpellCastOutcome {
    pub action_id: i32,
    /// Action record label (for example `act044`).
    pub spell: String,
    /// Localization key for the spell name (for example `e_act044`).
    pub name_key: String,
    pub school: SpellSchool,
    pub mana_cost: u16,
    pub mana_before: i16,
    pub mana_after: i16,
    pub target: Option<String>,
    /// Deterministic description of the resolved effect.
    pub effect: String,
}

/// Conservative clean-room undead classification for `undead_only` spells and
/// Banish. Checks case-insensitive substrings in `script_id`, `profile`, and
/// `actor_model.profile_name`. This is an approximation over retail naming
/// conventions, not an extracted engine flag.
pub fn is_undead_character(character: &Character) -> bool {
    const TOKENS: [&str; 12] = [
        "undead", "skeleton", "skel", "zombie", "vampire", "wraith", "lich", "ghost", "ghoul",
        "mummy", "revenant", "spectre",
    ];
    [
        character.script_id.as_str(),
        character.profile.as_str(),
        character.actor_model.profile_name.as_str(),
    ]
    .into_iter()
    .any(|value| {
        let lower = value.to_ascii_lowercase();
        TOKENS.iter().any(|token| lower.contains(token))
    })
}

/// Elemental-resistance float index (`profile_floats`) for `element`.
pub(crate) fn resistance_index(element: SpellElement) -> usize {
    match element {
        SpellElement::Fire => 20,
        SpellElement::Spirit => 21,
        SpellElement::Air => 22,
        SpellElement::Earth => 23,
        SpellElement::Water => 24,
    }
}

fn combat_element(element: SpellElement) -> Element {
    match element {
        SpellElement::Fire => Element::Fire,
        SpellElement::Earth => Element::Earth,
        SpellElement::Air => Element::Air,
        SpellElement::Water => Element::Water,
        SpellElement::Spirit => Element::Spirit,
    }
}

fn spell_status_duration_ms(duration_seconds: f32) -> u64 {
    if duration_seconds.is_finite() && duration_seconds > 0.0 {
        (f64::from(duration_seconds) * 1000.0)
            .round()
            .clamp(1.0, u64::MAX as f64) as u64
    } else {
        (DEFAULT_TIMED_DURATION_SECONDS as f64 * 1000.0).round() as u64
    }
}

/// Attack damage bonus contributed by active statuses on `owner`.
pub(crate) fn status_attack_bonus_for_statuses(statuses: &[StatusEffect], owner: &str) -> i32 {
    let mut bonus = 0i32;
    for status in statuses {
        if !status.owner.eq_ignore_ascii_case(owner) {
            continue;
        }
        if let Some((_, value)) = STATUS_ATTACK_BONUS
            .iter()
            .find(|(name, _)| status.name.eq_ignore_ascii_case(name))
        {
            bonus = bonus.saturating_add(*value);
        }
    }
    bonus
}

/// Defense stat bonus contributed by active statuses on `owner`.
pub(crate) fn status_defense_bonus_for_statuses(statuses: &[StatusEffect], owner: &str) -> i32 {
    let mut bonus = 0i32;
    for status in statuses {
        if !status.owner.eq_ignore_ascii_case(owner) {
            continue;
        }
        if let Some((_, value)) = STATUS_DEFENSE_BONUS
            .iter()
            .find(|(name, _)| status.name.eq_ignore_ascii_case(name))
        {
            bonus = bonus.saturating_add(*value);
        }
    }
    bonus
}

fn spell_target_label(record: &ActionRecord) -> String {
    if let Some(effect) = record.spell_effect() {
        return match effect {
            SpellEffect::Damage { radius, .. } => {
                if radius.is_finite() && radius > 0.0 {
                    "Area".to_owned()
                } else {
                    "Target".to_owned()
                }
            }
            SpellEffect::Banish { .. } => "Target".to_owned(),
            SpellEffect::Heal { .. }
            | SpellEffect::Status { .. }
            | SpellEffect::Cure
            | SpellEffect::Light
            | SpellEffect::Detect
            | SpellEffect::Teleport => "Self".to_owned(),
            SpellEffect::Utility(_) => "World".to_owned(),
        };
    }
    match record.execution_mode() {
        1..=3 | 7..=9 => "Target".to_owned(),
        4..=6 => "Self".to_owned(),
        _ => "World".to_owned(),
    }
}

fn magic_key(character: &str) -> String {
    character.trim().to_ascii_lowercase()
}

impl GameSession {
    fn magic_entry_mut(&mut self, character: &str) -> &mut SpellbookState {
        self.magic_books.entry(magic_key(character)).or_default()
    }

    fn magic_entry(&self, character: &str) -> Option<&SpellbookState> {
        self.magic_books.get(&magic_key(character))
    }

    /// Spellbook state for `character` merged with currently present
    /// `f_ATTUNED_*` script flags for the player `P` (which may not have been
    /// synced into stored state yet).
    pub(crate) fn effective_spellbook(&self, character: &str) -> SpellbookState {
        let mut state = self.magic_entry(character).cloned().unwrap_or_default();
        if character.eq_ignore_ascii_case("P") {
            for school in SpellSchool::ALL {
                if self.flag(school.attuned_flag()).is_some() {
                    state.attuned_schools.insert(school);
                    for record in self.actions.spells_for_school(school) {
                        state.learned_spells.insert(record.id);
                    }
                }
            }
        }
        state
    }

    /// True when the character is attuned to `school` through stored state or
    /// a currently present `f_ATTUNED_*` flag.
    pub(crate) fn school_is_attuned(&self, character: &str, school: SpellSchool) -> bool {
        self.effective_spellbook(character)
            .attuned_schools
            .contains(&school)
    }

    /// True when `record` is learned for `character`.
    pub(crate) fn record_is_learned(&self, character: &str, record: &ActionRecord) -> bool {
        if !record.is_named_spell() {
            return false;
        }
        let Some(school) = record.spell_school() else {
            return false;
        };
        let book = self.effective_spellbook(character);
        book.attuned_schools.contains(&school) || book.learned_spells.contains(&record.id)
    }

    fn update_seculorum_resistance(&mut self, character: &str, old: Seculorum, new: Seculorum) {
        let Ok(entity) = self.entities.character_by_name_mut(character) else {
            return;
        };
        for element in SpellElement::ALL {
            let delta = i32::from(new.element(element)) - i32::from(old.element(element));
            if delta == 0 {
                continue;
            }
            let index = resistance_index(element);
            if let Some(value) = entity.profile_floats.get_mut(index) {
                let shifted = *value + delta as f32 * RESISTANCE_PER_SECULORUM;
                *value = shifted.clamp(-1.0, 1.0);
            }
        }
    }

    fn adjust_seculorum_for_element(&mut self, character: &str, element: SpellElement) {
        let old = self
            .magic_entry(character)
            .map(|state| state.seculorum)
            .unwrap_or_default();
        let new = {
            let entry = self.magic_entry_mut(character);
            entry.seculorum.adjust(element, SPELL_SECULORUM_SHIFT);
            entry.seculorum
        };
        if old != new {
            self.update_seculorum_resistance(character, old, new);
        }
    }

    fn learned_spell_insert(&mut self, character: &str, action_id: i32) {
        let _ = self.magic_entry_mut(character);
        self.magic_entry_mut(character)
            .learned_spells
            .insert(action_id);
    }

    /// Read the stored/effective spellbook state for `character`.
    pub fn spellbook(&self, character: &str) -> SpellbookState {
        self.effective_spellbook(character)
    }

    /// Replace the spellbook state for `character`. Seculorum input is
    /// normalized with [`Seculorum::normalized`] (clamp to bounds, then
    /// balance the residual). The resistance-float shift caused by the
    /// Seculorum delta is applied to the live character.
    pub fn set_spellbook(&mut self, character: &str, mut state: SpellbookState) {
        let old = self
            .magic_entry(character)
            .map(|stored| stored.seculorum)
            .unwrap_or_default();
        state.seculorum = state.seculorum.normalized();
        let new = state.seculorum;
        self.synced_attuned_flags = None;
        if state.is_empty() {
            self.magic_books.remove(&magic_key(character));
        } else {
            self.magic_books.insert(magic_key(character), state);
        }
        if old != new {
            self.update_seculorum_resistance(character, old, new);
        }
    }

    /// Seculorum balance for `character` (balanced/default when untrained).
    pub fn seculorum(&self, character: &str) -> Seculorum {
        self.magic_entry(character)
            .map(|state| state.seculorum)
            .unwrap_or_default()
    }

    /// Sense the Seculorum only when the character has attunement, a learned
    /// spell, or the `f_SECULORUM` lore flag.
    pub fn sense_seculorum(&self, character: &str) -> Option<Seculorum> {
        let book = self.effective_spellbook(character);
        let trained = !book.attuned_schools.is_empty()
            || !book.learned_spells.is_empty()
            || self.flag("f_SECULORUM").is_some();
        trained.then_some(book.seculorum)
    }

    /// Attune `character` to `school`, marking all named spells of that school
    /// learned. Returns false when the character entity does not exist.
    pub fn attune_school(&mut self, character: &str, school: SpellSchool) -> bool {
        if self.entities.find_character_by_name(character).is_none() {
            return false;
        }
        self.attune_school_state(character, school);
        true
    }

    fn attune_school_state(&mut self, character: &str, school: SpellSchool) {
        let spell_ids: Vec<i32> = self
            .actions
            .spells_for_school(school)
            .into_iter()
            .map(|record| record.id)
            .collect();
        let entry = self.magic_entry_mut(character);
        entry.attuned_schools.insert(school);
        entry.learned_spells.extend(spell_ids);
    }

    /// Attune the player `P` to all schools whose `f_ATTUNED_*` script flag is
    /// present in the VM variable table. The script flags are global player
    /// flags, so calls for any non-player character do nothing and never
    /// teach NPCs or allies player spell schools. `Add f_ATTUNED_X` stores
    /// zero, so presence (not a nonzero value) matches the original bare-flag
    /// condition. A check for already-recorded schools/spells is a cheap
    /// early-out.
    pub fn sync_attuned_schools_from_flags(&mut self, character: &str) {
        if !character.eq_ignore_ascii_case("P") {
            return;
        }
        let mut mask = 0u16;
        for (bit, school) in SpellSchool::ALL.into_iter().enumerate() {
            if self.flag(school.attuned_flag()).is_some() {
                mask |= 1u16 << bit;
            }
        }
        if self.synced_attuned_flags == Some(mask) {
            return;
        }
        let mut missing_ids: Vec<(SpellSchool, i32)> = Vec::new();
        let mut missing_schools: Vec<SpellSchool> = Vec::new();
        for school in SpellSchool::ALL {
            if self.flag(school.attuned_flag()).is_none() {
                continue;
            }
            let entry = self.magic_entry(character);
            let already_attuned =
                entry.is_some_and(|entry| entry.attuned_schools.contains(&school));
            if !already_attuned {
                missing_schools.push(school);
            }
            for record in self.actions.spells_for_school(school) {
                let learned = entry.is_some_and(|entry| entry.learned_spells.contains(&record.id));
                if !learned {
                    missing_ids.push((school, record.id));
                }
            }
        }
        if !missing_schools.is_empty() || !missing_ids.is_empty() {
            let entry = self.magic_entry_mut(character);
            entry.attuned_schools.extend(missing_schools);
            entry
                .learned_spells
                .extend(missing_ids.into_iter().map(|(_, id)| id));
        }
        self.synced_attuned_flags = Some(mask);
    }

    /// Learn one named spell for an already-attuned character.
    ///
    /// Exact teacher/dialogue requirements beyond the `f_ATTUNED_*` flags and
    /// the record's Magic requirement are not decoded; this checks attunement
    /// and the record's requirement stat. Returns `NotLearned` when the school
    /// is not attuned.
    pub fn learn_spell(&mut self, character: &str, action_id: i32) -> Result<(), SpellCastError> {
        let Some(record) = self.actions.spell_by_id(action_id).cloned() else {
            return Err(SpellCastError::UnknownSpell);
        };
        if !record.is_named_spell() {
            return Err(SpellCastError::UnknownSpell);
        }
        let Some(school) = record.spell_school() else {
            return Err(SpellCastError::UnknownSpell);
        };
        let Some(entity) = self.entities.find_character_by_name(character).cloned() else {
            return Err(SpellCastError::NoCharacter);
        };
        if !self.school_is_attuned(character, school) {
            return Err(SpellCastError::NotLearned);
        }
        let combat = entity.stats.get(8).copied().unwrap_or(0);
        let magic = entity.stats.get(9).copied().unwrap_or(0);
        let required = record
            .skill_requirement()
            .unwrap_or(ACTION_SKILL_REQUIREMENT_DISABLED as u16);
        if record.skill_requirement().is_none() {
            return Err(SpellCastError::RequirementNotMet {
                required,
                actual: magic,
            });
        }
        let actual = match record.requirement_stat() {
            ActionRequirementStat::Magic => magic,
            ActionRequirementStat::Combat => combat,
        };
        if actual < required {
            return Err(SpellCastError::RequirementNotMet { required, actual });
        }
        self.learned_spell_insert(character, action_id);
        Ok(())
    }

    /// Clone the current `SpellPanel` request and mark it inactive so it is
    /// one-shot. `request_count` is preserved.
    pub fn take_spell_panel_request(&mut self) -> Option<super::SpellPanelState> {
        let panel = self.presentation.spell_panel.as_mut()?;
        if !panel.active {
            return None;
        }
        let request = panel.clone();
        panel.active = false;
        Some(request)
    }

    /// Sorted spell-panel rows for `character` and `school`.
    pub fn spell_panel_entries(
        &self,
        character: &str,
        school: SpellSchool,
    ) -> Vec<SpellPanelEntry> {
        let book = self.effective_spellbook(character);
        let entity = self.entities.find_character_by_name(character);
        let mut entries: Vec<SpellPanelEntry> = self
            .actions
            .spells_for_school(school)
            .into_iter()
            .map(|record| {
                let learned = book.attuned_schools.contains(&school)
                    || book.learned_spells.contains(&record.id);
                let enabled = learned
                    && entity.is_some_and(|character| {
                        record.usable_with(
                            character.stats.get(8).copied().unwrap_or(0),
                            character.stats.get(9).copied().unwrap_or(0),
                            character.secondary[0],
                        )
                    });
                SpellPanelEntry {
                    action_id: record.id,
                    school,
                    name_key: record.spell_name_key(),
                    description_key: record.description_key(),
                    element: record.spell_element(),
                    mana_cost: record.resource_cost(),
                    magic_requirement: record
                        .skill_requirement()
                        .unwrap_or(ACTION_SKILL_REQUIREMENT_DISABLED as u16),
                    learned,
                    enabled,
                    target: spell_target_label(record),
                }
            })
            .collect();
        entries.sort_by_key(|entry| entry.action_id);
        entries
    }

    /// Active status effects for `character` in slot order.
    pub fn active_statuses(&self, character: &str) -> Vec<StatusEffect> {
        self.item_effects
            .statuses()
            .iter()
            .filter(|status| status.owner.eq_ignore_ascii_case(character))
            .cloned()
            .collect()
    }

    /// Strength of one active status on `character` (case-insensitive name).
    pub fn status_strength(&self, character: &str, name: &str) -> Option<f32> {
        self.item_effects
            .statuses()
            .iter()
            .find(|status| {
                status.owner.eq_ignore_ascii_case(character)
                    && status.name.eq_ignore_ascii_case(name)
            })
            .map(|status| status.strength)
    }

    /// Deterministic movement-speed multiplier from active statuses:
    /// `haste` = 1.5, `slow` = 0.5, otherwise 1.0.
    pub fn status_move_multiplier(&self, character: &str) -> f32 {
        let mut multiplier = 1.0f32;
        for status in self.item_effects.statuses() {
            if !status.owner.eq_ignore_ascii_case(character) {
                continue;
            }
            if status.name.eq_ignore_ascii_case("haste") {
                multiplier = multiplier.max(1.5);
            } else if status.name.eq_ignore_ascii_case("slow") {
                multiplier = multiplier.min(0.5);
            }
        }
        multiplier
    }

    /// True when the deterministic slow-status parity rule skips movement for
    /// `character` on the current tick. Mirrors the check in `move_player`.
    pub fn movement_tick_delayed(&self, character: &str) -> bool {
        self.status_move_multiplier(character) < 1.0 && self.tick % 2 == 1
    }

    fn resolve_self_target(&self, owner: &str) -> Result<String, SpellCastError> {
        let Some(target) = self.entities.find_character_by_name(owner) else {
            return Err(SpellCastError::NoCharacter);
        };
        if !target.is_alive() {
            return Err(SpellCastError::TargetDead(owner.to_owned()));
        }
        Ok(target.script_id.clone())
    }

    fn resolve_existing_target(
        &self,
        owner: &str,
        name: &str,
        allow_self: bool,
    ) -> Result<String, SpellCastError> {
        let Some(target) = self.entities.find_character_by_name(name) else {
            return Err(SpellCastError::TargetNotFound(name.to_owned()));
        };
        if !allow_self && target.script_id.eq_ignore_ascii_case(owner) {
            return Err(SpellCastError::InvalidTarget(name.to_owned()));
        }
        if !target.is_alive() {
            return Err(SpellCastError::TargetDead(name.to_owned()));
        }
        Ok(target.script_id.clone())
    }

    fn resolve_damage_target(
        &self,
        owner: &str,
        explicit: Option<&str>,
        undead_only: bool,
    ) -> Result<String, SpellCastError> {
        if let Some(name) = explicit {
            let resolved = self.resolve_existing_target(owner, name, false)?;
            let target = self
                .entities
                .find_character_by_name(&resolved)
                .ok_or_else(|| SpellCastError::TargetNotFound(name.to_owned()))?;
            if undead_only && !is_undead_character(target) {
                return Err(SpellCastError::InvalidTarget(name.to_owned()));
            }
            return Ok(resolved);
        }
        if let Some(selected) = self.combat_target() {
            if let Some(target) = self.entities.find_character(selected) {
                if target.is_alive()
                    && !target.script_id.eq_ignore_ascii_case(owner)
                    && (!undead_only || is_undead_character(target))
                {
                    return Ok(target.script_id.clone());
                }
            }
        }
        let Some(owner_entity) = self.entities.find_character_by_name(owner) else {
            return Err(SpellCastError::TargetRequired);
        };
        let origin = owner_entity.position;
        let mut best: Option<(i64, CharacterId, String)> = None;
        for target in self.entities.characters() {
            if !target.is_alive() || target.script_id.eq_ignore_ascii_case(owner) {
                continue;
            }
            if undead_only && !is_undead_character(target) {
                continue;
            }
            let dx = i64::from(i32::from(target.position.x)) - i64::from(i32::from(origin.x));
            let dy = i64::from(i32::from(target.position.y)) - i64::from(i32::from(origin.y));
            let distance = dx.saturating_mul(dx).saturating_add(dy.saturating_mul(dy));
            let better = match &best {
                None => true,
                Some((best_distance, best_id, _)) => {
                    distance < *best_distance
                        || (distance == *best_distance && target.id < *best_id)
                }
            };
            if better {
                best = Some((distance, target.id, target.script_id.clone()));
            }
        }
        best.map(|(_, _, name)| name)
            .ok_or(SpellCastError::TargetRequired)
    }

    fn plan_spell_target(
        &self,
        owner: &str,
        effect: &SpellEffect,
        explicit: Option<&str>,
    ) -> Result<Option<String>, SpellCastError> {
        let owner_target = self.resolve_self_target(owner)?;
        match effect {
            SpellEffect::Damage { undead_only, .. } => self
                .resolve_damage_target(owner, explicit, *undead_only)
                .map(Some),
            SpellEffect::Heal { .. } | SpellEffect::Status { .. } | SpellEffect::Cure => {
                match explicit {
                    Some(name) => self.resolve_existing_target(owner, name, true).map(Some),
                    None => Ok(Some(owner_target)),
                }
            }
            SpellEffect::Teleport
            | SpellEffect::Light
            | SpellEffect::Detect
            | SpellEffect::Utility(_) => match explicit {
                Some(name) => self.resolve_existing_target(owner, name, true).map(Some),
                None => Ok(None),
            },
            SpellEffect::Banish { undead_only } => self
                .resolve_damage_target(owner, explicit, *undead_only)
                .map(Some),
        }
    }

    /// Execute a scroll/wand spell world effect after the item-use event has
    /// been recorded. Failures (for example no living target) leave the
    /// already-recorded `SpellCast` event and consumption semantics intact and
    /// record a `spell_no_effect` marker. Scroll/wand casts do not alter
    /// Seculorum.
    pub(crate) fn apply_item_spell_world_effect(&mut self, owner: &str, spell: &str) {
        let effect = item_spell_effect(spell);
        // `apply_item_use` already attempted the canonical scroll/wand status
        // names through `try_apply_status`; do not emit a duplicate
        // StatusApplied event here. If capacity rejected it, record one clear
        // no-effect marker instead of fabricating an event.
        if let SpellEffect::Status { name, .. } = &effect
            && self.item_effects.has_status(owner, name)
        {
            return;
        }
        let planned = match self.plan_spell_target(owner, &effect, None) {
            Ok(planned) => planned,
            Err(error) => {
                self.record_spell_effect_marker(
                    "spell_no_effect",
                    vec![owner.to_owned(), spell.to_owned(), error.to_string()],
                );
                return;
            }
        };
        if let Err(error) = self.apply_spell_effect_plan(owner, spell, effect, None, planned, false)
        {
            self.record_spell_effect_marker(
                "spell_no_effect",
                vec![owner.to_owned(), spell.to_owned(), error.to_string()],
            );
        }
    }

    fn record_spell_effect_marker(&mut self, name: &str, args: Vec<String>) {
        self.presentation.effects.push(super::EffectRecord {
            name: name.to_owned(),
            args,
        });
        if self.presentation.effects.len() > 512 {
            let drain = self.presentation.effects.len() - 512;
            self.presentation.effects.drain(0..drain);
        }
    }

    fn apply_spell_effect_plan(
        &mut self,
        owner: &str,
        spell_name: &str,
        effect: SpellEffect,
        element_hint: Option<SpellElement>,
        planned_target: Option<String>,
        adjust_seculorum: bool,
    ) -> Result<String, SpellCastError> {
        let outcome = match effect {
            SpellEffect::Damage {
                element,
                amount,
                radius,
                undead_only,
            } => {
                let target_name = planned_target.ok_or(SpellCastError::TargetRequired)?;
                let Some(primary) = self.entities.find_character_by_name(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !primary.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                if undead_only && !is_undead_character(primary) {
                    return Err(SpellCastError::InvalidTarget(target_name));
                }
                let primary_id = primary.id;
                let primary_position = primary.position;
                let mut targets: Vec<(CharacterId, String)> =
                    vec![(primary_id, target_name.clone())];
                if radius.is_finite() && radius > 0.0 {
                    let radius_world = f64::from(radius) * f64::from(SPELL_AREA_RADIUS_WORLD_UNITS);
                    let radius_sq = radius_world * radius_world;
                    let mut extras: Vec<(CharacterId, String)> = self
                        .entities
                        .characters()
                        .filter(|character| {
                            if character.id == primary_id
                                || !character.is_alive()
                                || character.script_id.eq_ignore_ascii_case(owner)
                            {
                                return false;
                            }
                            if undead_only && !is_undead_character(character) {
                                return false;
                            }
                            let dx = f64::from(i32::from(character.position.x))
                                - f64::from(i32::from(primary_position.x));
                            let dy = f64::from(i32::from(character.position.y))
                                - f64::from(i32::from(primary_position.y));
                            dx * dx + dy * dy <= radius_sq
                        })
                        .map(|character| (character.id, character.script_id.clone()))
                        .collect();
                    extras.sort_by_key(|(id, _)| id.0);
                    targets.extend(extras);
                }
                let amount = amount.max(0);
                let label = element.map(SpellElement::label).unwrap_or("normal");
                let mut parts = Vec::new();
                for (index, (target_id, name)) in targets.into_iter().enumerate() {
                    let result = match element {
                        Some(element) => self.apply_session_elemental_damage(
                            target_id,
                            combat_element(element),
                            amount,
                            false,
                        ),
                        None => self.apply_session_normal_damage(target_id, amount),
                    };
                    match result {
                        Ok(result) => {
                            let applied = i32::from(result.hp_before)
                                .saturating_sub(i32::from(result.hp_after));
                            parts.push(format!(
                                "{applied} {label} damage to {name} ({} HP)",
                                result.hp_after
                            ));
                        }
                        Err(error) if index == 0 => {
                            return Err(SpellCastError::InvalidTarget(error));
                        }
                        Err(_) => {}
                    }
                }
                parts.join("; ")
            }
            SpellEffect::Heal { amount } => {
                let target_name = planned_target.unwrap_or_else(|| owner.to_owned());
                let Ok(entity) = self.entities.character_by_name_mut(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !entity.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                let before = entity.hp;
                let max_hp = i32::from(entity.max_hp).max(0);
                let next = (i32::from(entity.hp) + amount.max(0)).clamp(0, max_hp) as i16;
                entity.set_hp(next);
                let healed = i32::from(next) - i32::from(before);
                format!("healed {healed} HP on {target_name} ({next} HP)")
            }
            SpellEffect::Status {
                name,
                strength,
                duration_seconds,
            } => {
                let target_name = planned_target.unwrap_or_else(|| owner.to_owned());
                let Some(target) = self.entities.find_character_by_name(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !target.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                let duration_ms = spell_status_duration_ms(duration_seconds);
                let strength = if strength.is_finite() { strength } else { 0.0 };
                match self
                    .item_effects
                    .try_apply_status(&target_name, name, strength, duration_ms)
                {
                    Some(event) => {
                        self.pending_events.push(SessionEvent::ItemEffect(event));
                        format!("{name} applied to {target_name} for {duration_ms} ms")
                    }
                    None => {
                        self.record_spell_effect_marker(
                            "status_rejected",
                            vec![target_name.clone(), name.to_owned(), "capacity".to_owned()],
                        );
                        format!("{name} not applied to {target_name}: status capacity reached")
                    }
                }
            }
            SpellEffect::Cure => {
                let target_name = planned_target.unwrap_or_else(|| owner.to_owned());
                let Some(target) = self.entities.find_character_by_name(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !target.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                let mut spec =
                    item_use_spec(16).ok_or(SpellCastError::InvalidTarget(target_name.clone()))?;
                spec.timed_status_effects = 0;
                spec.cures_affliction = true;
                let events = self.item_effects.apply_item_use(&target_name, &spec);
                for event in events {
                    self.pending_events.push(SessionEvent::ItemEffect(event));
                }
                format!("cured affliction on {target_name}")
            }
            SpellEffect::Teleport => {
                let Some(target_name) = planned_target else {
                    self.record_spell_effect_marker(
                        "spell_teleport",
                        vec![
                            owner.to_owned(),
                            spell_name.to_owned(),
                            "no_destination".to_owned(),
                        ],
                    );
                    return Ok("teleport not moved: no destination".to_owned());
                };
                let Some(target) = self.entities.find_character_by_name(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !target.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                let target_position = target.position;
                let Some(world) = self.world.as_ref() else {
                    self.record_spell_effect_marker(
                        "spell_teleport",
                        vec![
                            owner.to_owned(),
                            spell_name.to_owned(),
                            target_name.clone(),
                            "no_map".to_owned(),
                        ],
                    );
                    return Ok(format!(
                        "teleport to {target_name} not moved: no active map"
                    ));
                };
                let walkable = world.walkable_for_actor_at(
                    i32::from(target_position.x),
                    i32::from(target_position.y),
                );
                let z = world
                    .height_at(i32::from(target_position.x), i32::from(target_position.y))
                    .unwrap_or(target_position.z);
                if !walkable {
                    self.record_spell_effect_marker(
                        "spell_teleport",
                        vec![
                            owner.to_owned(),
                            spell_name.to_owned(),
                            target_name.clone(),
                            "blocked".to_owned(),
                        ],
                    );
                    return Ok(format!("teleport to {target_name} blocked"));
                }
                if !self
                    .entities
                    .find_character_by_name(owner)
                    .is_some_and(|target| target.is_alive())
                {
                    return Err(SpellCastError::TargetDead(owner.to_owned()));
                }
                if let Ok(entity) = self.entities.character_by_name_mut(owner) {
                    let owner_id = entity.id;
                    entity.position = WorldPosition::new(target_position.x, target_position.y, z);
                    self.mark_character_discontinuity(owner_id);
                }
                self.sync_ai_from_entities();
                self.record_spell_effect_marker(
                    "spell_teleport",
                    vec![
                        owner.to_owned(),
                        spell_name.to_owned(),
                        target_name.clone(),
                        "moved".to_owned(),
                    ],
                );
                format!("teleported {owner} to {target_name}")
            }
            SpellEffect::Banish { undead_only } => {
                let target_name = planned_target.ok_or(SpellCastError::TargetRequired)?;
                let Some(target) = self.entities.find_character_by_name(&target_name) else {
                    return Err(SpellCastError::TargetNotFound(target_name));
                };
                if !target.is_alive() {
                    return Err(SpellCastError::TargetDead(target_name));
                }
                if undead_only && !is_undead_character(target) {
                    return Err(SpellCastError::InvalidTarget(target_name));
                }
                let target_id = target.id;
                let hp = target.hp;
                let result = self
                    .apply_session_normal_damage(target_id, i32::from(hp.max(1)))
                    .map_err(SpellCastError::InvalidTarget)?;
                self.record_spell_effect_marker(
                    "spell_banish",
                    vec![owner.to_owned(), spell_name.to_owned(), target_name.clone()],
                );
                if result.died {
                    format!("banished {target_name} (defeated)")
                } else {
                    format!("banish failed for {target_name} ({} HP)", result.hp_after)
                }
            }
            SpellEffect::Light => {
                self.record_spell_effect_marker(
                    "spell_light",
                    vec![owner.to_owned(), spell_name.to_owned()],
                );
                "light".to_owned()
            }
            SpellEffect::Detect => {
                self.record_spell_effect_marker(
                    "spell_detect",
                    vec![owner.to_owned(), spell_name.to_owned()],
                );
                "detect".to_owned()
            }
            SpellEffect::Utility(text) => {
                self.record_spell_effect_marker(
                    "spell_utility",
                    vec![owner.to_owned(), text.clone()],
                );
                format!("utility: {text}")
            }
        };
        if adjust_seculorum && let Some(element) = element_hint {
            self.adjust_seculorum_for_element(owner, element);
        }
        Ok(outcome)
    }

    /// Cast a named spell for `character`.
    ///
    /// All validation (named record, character, learned state, Magic or
    /// requirement stat, mana cost, and target selection) runs before any mana,
    /// HP, or event mutation.
    pub fn cast_spell(
        &mut self,
        character: &str,
        action_id: i32,
        target: Option<&str>,
    ) -> Result<SpellCastOutcome, SpellCastError> {
        let Some(record) = self.actions.spell_by_id(action_id).cloned() else {
            return Err(SpellCastError::UnknownSpell);
        };
        if !record.is_named_spell() {
            return Err(SpellCastError::UnknownSpell);
        }
        let school = record.spell_school().ok_or(SpellCastError::UnknownSpell)?;
        let Some(entity) = self.entities.find_character_by_name(character).cloned() else {
            return Err(SpellCastError::NoCharacter);
        };
        if entity.is_dead() {
            return Err(SpellCastError::TargetDead(character.to_owned()));
        }
        if !self.record_is_learned(character, &record) {
            return Err(SpellCastError::NotLearned);
        }
        let combat = entity.stats.get(8).copied().unwrap_or(0);
        let magic = entity.stats.get(9).copied().unwrap_or(0);
        let required = record
            .skill_requirement()
            .unwrap_or(ACTION_SKILL_REQUIREMENT_DISABLED as u16);
        if record.skill_requirement().is_none() {
            return Err(SpellCastError::RequirementNotMet {
                required,
                actual: magic,
            });
        }
        let actual_requirement = match record.requirement_stat() {
            ActionRequirementStat::Magic => magic,
            ActionRequirementStat::Combat => combat,
        };
        if actual_requirement < required {
            return Err(SpellCastError::RequirementNotMet {
                required,
                actual: actual_requirement,
            });
        }
        let cost = record.resource_cost();
        let mana_before = entity.secondary[0];
        if i32::from(mana_before) < i32::from(cost) {
            return Err(SpellCastError::InsufficientMana {
                cost,
                available: mana_before,
            });
        }
        if !record.usable_with(combat, magic, mana_before) {
            return Err(SpellCastError::RequirementNotMet {
                required,
                actual: actual_requirement,
            });
        }
        let effect = record
            .spell_effect()
            .unwrap_or_else(|| SpellEffect::Utility(record.spell_name_key()));
        let element_hint = record.spell_element().or_else(|| match &effect {
            SpellEffect::Damage { element, .. } => *element,
            _ => None,
        });
        let planned_target = self.plan_spell_target(character, &effect, target)?;
        let mana_after =
            (i32::from(mana_before) - i32::from(cost)).clamp(0, i32::from(i16::MAX)) as i16;
        if let Ok(entity) = self.entities.character_by_name_mut(character) {
            entity.secondary[0] = mana_after;
        }
        self.learned_spell_insert(character, action_id);
        let spell_name = if record.label.trim().is_empty() {
            record.spell_name_key()
        } else {
            record.label.clone()
        };
        let cast_event = ItemEffectEvent::SpellCast {
            owner: character.to_owned(),
            spell: spell_name.clone(),
            source: "spell".to_owned(),
        };
        self.item_effects.record(&cast_event);
        self.pending_events
            .push(SessionEvent::ItemEffect(cast_event));
        let name_key = record.spell_name_key();
        let effect_text = self.apply_spell_effect_plan(
            character,
            &spell_name,
            effect,
            element_hint,
            planned_target.clone(),
            true,
        )?;
        Ok(SpellCastOutcome {
            action_id,
            spell: spell_name,
            name_key,
            school,
            mana_cost: cost,
            mana_before,
            mana_after,
            target: planned_target.or_else(|| target.map(str::to_owned)),
            effect: effect_text,
        })
    }

    /// Afflictions active on `character` as lowercase labels.
    pub fn active_afflictions(&self, character: &str) -> Vec<String> {
        self.item_effects
            .afflictions()
            .iter()
            .filter(|affliction| affliction.owner.eq_ignore_ascii_case(character))
            .map(|affliction| affliction.kind.as_str().to_owned())
            .collect()
    }
}
