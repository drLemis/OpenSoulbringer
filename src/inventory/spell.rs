//! Clean-room spell catalog and deterministic spell-effect table.
//!
//! Retail `actions.dat` stores 63 named spell records with IDs inside
//! `256..=327`: 13 schools are represented, with `Cloaks` and `Corpses`
//! carrying four records each and the other schools carrying five. Nine
//! `Poos` records inside the same ID range have cost `0`, label `ad0000`,
//! no capture token, and no spell name; they are excluded from named spells.
//!
//! The original numeric damage, healing, radius, and status formulas are not
//! decoded. Every numeric value in [`ActionRecord::spell_effect`] and
//! [`item_spell_effect`] is therefore a deterministic clean-room
//! approximation, not an extracted retail coefficient.
//!
//! Spell elements come from the manual for the 11 listed manual spells. A few
//! extra elements are marked in comments as approximate retail-name/
//! description inferences. Other spells return `None` (unknown/untyped).

use super::actions::{ActionRecord, ActionsFile};

/// One of the 13 retail spell schools (token 20 / `record.spell_label`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpellSchool {
    Arrows,
    Breaths,
    Cloaks,
    Corpses,
    Dreams,
    Fears,
    Glyphs,
    Knives,
    Manipulations,
    Medicines,
    Stones,
    Storms,
    Trinkets,
}

impl SpellSchool {
    /// All schools in canonical alphabetical order.
    pub const ALL: [Self; 13] = [
        Self::Arrows,
        Self::Breaths,
        Self::Cloaks,
        Self::Corpses,
        Self::Dreams,
        Self::Fears,
        Self::Glyphs,
        Self::Knives,
        Self::Manipulations,
        Self::Medicines,
        Self::Stones,
        Self::Storms,
        Self::Trinkets,
    ];

    /// Parse a school label case-insensitively.
    pub fn from_label(label: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|school| label.eq_ignore_ascii_case(school.label()))
    }

    /// Canonical retail label (token 20 spelling).
    pub const fn label(self) -> &'static str {
        match self {
            Self::Arrows => "Arrows",
            Self::Breaths => "Breaths",
            Self::Cloaks => "Cloaks",
            Self::Corpses => "Corpses",
            Self::Dreams => "Dreams",
            Self::Fears => "Fears",
            Self::Glyphs => "Glyphs",
            Self::Knives => "Knives",
            Self::Manipulations => "Manipulations",
            Self::Medicines => "Medicines",
            Self::Stones => "Stones",
            Self::Storms => "Storms",
            Self::Trinkets => "Trinkets",
        }
    }

    /// `obj.dat` book object ID (`<school>_book`).
    pub const fn book_object_id(self) -> &'static str {
        match self {
            Self::Arrows => "arrows_book",
            Self::Breaths => "breaths_book",
            Self::Cloaks => "cloaks_book",
            Self::Corpses => "corpses_book",
            Self::Dreams => "dreams_book",
            Self::Fears => "fears_book",
            Self::Glyphs => "glyphs_book",
            Self::Knives => "knives_book",
            Self::Manipulations => "manipulations_book",
            Self::Medicines => "medicines_book",
            Self::Stones => "stones_book",
            Self::Storms => "storms_book",
            Self::Trinkets => "trinkets_book",
        }
    }

    /// `e_stage1.uni` book title key (`e_txspNN`).
    pub const fn title_key(self) -> &'static str {
        match self {
            Self::Arrows => "e_txsp13",
            Self::Breaths => "e_txsp12",
            Self::Cloaks => "e_txsp11",
            Self::Corpses => "e_txsp10",
            Self::Dreams => "e_txsp09",
            Self::Fears => "e_txsp04",
            Self::Glyphs => "e_txsp08",
            Self::Knives => "e_txsp07",
            Self::Manipulations => "e_txsp06",
            Self::Medicines => "e_txsp05",
            Self::Stones => "e_txsp03",
            Self::Storms => "e_txsp02",
            Self::Trinkets => "e_txsp01",
        }
    }

    /// `obj.dat` rune object ID (`<school>_rune`).
    pub const fn rune_object_id(self) -> &'static str {
        match self {
            Self::Arrows => "arrows_rune",
            Self::Breaths => "breaths_rune",
            Self::Cloaks => "cloaks_rune",
            Self::Corpses => "corpses_rune",
            Self::Dreams => "dreams_rune",
            Self::Fears => "fears_rune",
            Self::Glyphs => "glyphs_rune",
            Self::Knives => "knives_rune",
            Self::Manipulations => "manipulations_rune",
            Self::Medicines => "medicines_rune",
            Self::Stones => "stones_rune",
            Self::Storms => "storms_rune",
            Self::Trinkets => "trinkets_rune",
        }
    }

    /// Script attunement flag verified in `newhex.s`.
    ///
    /// `Fears` is gated on `f_ATTUNED_SHADOWS`; the same script block also
    /// sets `f_ATTUNED_FEARS` when attuning the `fears_rune`.
    pub const fn attuned_flag(self) -> &'static str {
        match self {
            Self::Arrows => "f_ATTUNED_ARROWS",
            Self::Breaths => "f_ATTUNED_BREATHS",
            Self::Cloaks => "f_ATTUNED_CLOAKS",
            Self::Corpses => "f_ATTUNED_CORPSES",
            Self::Dreams => "f_ATTUNED_DREAMS",
            Self::Fears => "f_ATTUNED_SHADOWS",
            Self::Glyphs => "f_ATTUNED_GLYPHS",
            Self::Knives => "f_ATTUNED_KNIVES",
            Self::Manipulations => "f_ATTUNED_MANIPULATIONS",
            Self::Medicines => "f_ATTUNED_MEDICINES",
            Self::Stones => "f_ATTUNED_STONES",
            Self::Storms => "f_ATTUNED_STORMS",
            Self::Trinkets => "f_ATTUNED_TRINKETS",
        }
    }
}

/// One of the five Seculorum elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpellElement {
    Fire,
    Earth,
    Air,
    Water,
    Spirit,
}

impl SpellElement {
    /// All elements in manual order.
    pub const ALL: [Self; 5] = [
        Self::Fire,
        Self::Earth,
        Self::Air,
        Self::Water,
        Self::Spirit,
    ];

    /// Display label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fire => "Fire",
            Self::Earth => "Earth",
            Self::Air => "Air",
            Self::Water => "Water",
            Self::Spirit => "Spirit",
        }
    }

    /// `e_panel.uni` localization key.
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Fire => "e_pan095",
            Self::Spirit => "e_pan096",
            Self::Air => "e_pan097",
            Self::Earth => "e_pan098",
            Self::Water => "e_pan099",
        }
    }
}

/// Deterministic clean-room spell outcome.
///
/// Numeric fields are documented approximations (see the module docs).
#[derive(Debug, Clone, PartialEq)]
pub enum SpellEffect {
    Damage {
        element: Option<SpellElement>,
        amount: i32,
        radius: f32,
        undead_only: bool,
    },
    Heal {
        amount: i32,
    },
    Status {
        name: &'static str,
        strength: f32,
        duration_seconds: f32,
    },
    Cure,
    Light,
    Detect,
    Teleport,
    Banish {
        undead_only: bool,
    },
    Utility(String),
}

impl ActionRecord {
    /// Spell school parsed from token 20 (`spell_label`), case-insensitive.
    pub fn spell_school(&self) -> Option<SpellSchool> {
        self.spell_label
            .as_deref()
            .and_then(SpellSchool::from_label)
    }

    /// True for a retail named spell record.
    ///
    /// Named spells have no object binding, a recognized school, a capture
    /// animation, a nonzero cost, and an `actNNN` (or `e_actNNN`) label. This
    /// excludes the nine `Poos` records and item/weapon records that also carry
    /// a school token.
    pub fn is_named_spell(&self) -> bool {
        self.object_id.is_none()
            && self.spell_school().is_some()
            && self.capture.is_some()
            && self.resource_cost() > 0
            && is_spell_act_key(&self.spell_name_key())
    }

    /// Localization key for the spell name (`actNNN` -> `e_actNNN`).
    ///
    /// Already-prefixed `e_*` labels are preserved; other labels are returned
    /// unchanged.
    pub fn spell_name_key(&self) -> String {
        let label = self.label.as_str();
        if label
            .get(..2)
            .is_some_and(|head| head.eq_ignore_ascii_case("e_"))
        {
            label.to_owned()
        } else if matches_prefixed_digits(label, "act") {
            format!("e_{label}")
        } else {
            label.to_owned()
        }
    }

    /// Localization key for the spell description (`adNNNN` -> `e_adNNNN`).
    ///
    /// Already-prefixed `e_*` sound keys are preserved. `#` and empty keys
    /// return `None`.
    pub fn description_key(&self) -> Option<String> {
        let sound = self.sound_key.as_deref()?;
        if sound.is_empty() || sound == "#" {
            return None;
        }
        if sound
            .get(..2)
            .is_some_and(|head| head.eq_ignore_ascii_case("e_"))
        {
            Some(sound.to_owned())
        } else if matches_prefixed_digits(sound, "ad") {
            Some(format!("e_{sound}"))
        } else {
            Some(sound.to_owned())
        }
    }

    /// Element of a named spell, when known.
    ///
    /// The 11 manual spells use the exact manual mapping (`Fire Bolt`,
    /// `Minor Shield`, `Death's Recollection`, `Flare`, `Minor Heal`,
    /// `Poison Blade`, `Spirit Knives`, `Firefly`, `Soul Seeker`,
    /// `Fear Bolt`, `Fools Gold`). `Poison Blade`, `Firefly`, and
    /// `Fools Gold` have no manual element and return `None`. Additional
    /// approximate mappings are marked in the helper.
    pub fn spell_element(&self) -> Option<SpellElement> {
        if !self.is_named_spell() {
            return None;
        }
        spell_element_for_key(&self.spell_name_key())
    }

    /// Deterministic clean-room effect of a named spell.
    ///
    /// Returns `None` for records that are not named spells. Numeric fields
    /// are approximations (see the module docs).
    pub fn spell_effect(&self) -> Option<SpellEffect> {
        if !self.is_named_spell() {
            return None;
        }
        spell_effect_for_key(&self.spell_name_key())
    }
}

impl ActionsFile {
    /// Named spells of `school`, sorted by action ID.
    pub fn spells_for_school(&self, school: SpellSchool) -> Vec<&ActionRecord> {
        let mut spells: Vec<&ActionRecord> = self
            .records_by_id()
            .filter(|record| record.is_named_spell() && record.spell_school() == Some(school))
            .collect();
        spells.sort_by_key(|record| record.id);
        spells
    }

    /// All named spells in the table, sorted by action ID.
    pub fn named_spells(&self) -> Vec<&ActionRecord> {
        let mut spells: Vec<&ActionRecord> = self
            .records_by_id()
            .filter(|record| record.is_named_spell())
            .collect();
        spells.sort_by_key(|record| record.id);
        spells
    }

    /// Look up a named spell by action ID.
    pub fn spell_by_id(&self, id: i32) -> Option<&ActionRecord> {
        self.get(id).filter(|record| record.is_named_spell())
    }
}

/// Deterministic clean-room effect for a scroll/wand spell routine label.
///
/// Covers every `spec.spell` label in [`super::item_use`] (plus the `lgtning`
/// spelling used by the scroll object ID). Status names match the existing
/// item-effect spell status names. Numeric fields are approximations; unknown
/// labels return [`SpellEffect::Utility`] containing the original label.
pub fn item_spell_effect(label: &str) -> SpellEffect {
    match label.to_ascii_lowercase().as_str() {
        "banish" => SpellEffect::Banish { undead_only: false },
        "rundead" | "rip" => SpellEffect::Banish { undead_only: true },
        "fireball" => SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 45,
            radius: 2.5,
            undead_only: false,
        },
        "shards" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 30,
            radius: 0.0,
            undead_only: false,
        },
        "lightning" | "lgtning" => SpellEffect::Damage {
            element: Some(SpellElement::Air),
            amount: 70,
            radius: 0.0,
            undead_only: false,
        },
        "haste" => SpellEffect::Status {
            name: "haste",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "strength" => SpellEffect::Status {
            name: "strength",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "shield" => SpellEffect::Status {
            name: "shield",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "rage" => SpellEffect::Status {
            name: "rage",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "firefly" => SpellEffect::Status {
            name: "firefly",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "passage" => SpellEffect::Teleport,
        _ => SpellEffect::Utility(label.to_owned()),
    }
}

fn matches_prefixed_digits(value: &str, prefix: &str) -> bool {
    value
        .get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        && value
            .get(prefix.len()..)
            .is_some_and(|tail| !tail.is_empty() && tail.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_spell_act_key(key: &str) -> bool {
    key.get(..2)
        .is_some_and(|head| head.eq_ignore_ascii_case("e_"))
        && matches_prefixed_digits(key.get(2..).unwrap_or_default(), "act")
}

/// Element lookup keyed by canonical `e_actNNN` label.
///
/// Manual-exact spells: `e_act044` Fire Bolt (Fire), `e_act078` Minor Shield
/// (Earth), `e_act027` Death's Recollection (Spirit), `e_act051` Flare (Air),
/// `e_act077` Minor Heal (Water), `e_act093` Poison Blade (manual states no
/// element), `e_act121` Spirit Knives (Spirit), `e_act046` Firefly (manual
/// states no element), `e_act119` Soul Seeker (Spirit), `e_act042` Fear Bolt
/// (Spirit), `e_act054` Fools Gold (manual states no element).
///
/// Approximate entries below are inferred from retail spell names or
/// descriptions, not from the manual. Multi-element or balance-dependent
/// spells (`Magma`, `Magma Glyph`, `Wall of Elements`, `Elemental Glyph`)
/// remain `None`.
fn spell_element_for_key(key: &str) -> Option<SpellElement> {
    match key {
        // Manual-exact elements.
        "e_act044" => Some(SpellElement::Fire),
        "e_act078" => Some(SpellElement::Earth),
        "e_act027" => Some(SpellElement::Spirit),
        "e_act051" => Some(SpellElement::Air),
        "e_act077" => Some(SpellElement::Water),
        "e_act121" => Some(SpellElement::Spirit),
        "e_act119" => Some(SpellElement::Spirit),
        "e_act042" => Some(SpellElement::Spirit),
        // Manual-exact "no element": Poison Blade, Firefly, Fools Gold.
        "e_act093" | "e_act046" | "e_act054" => None,
        // Approximate from retail name/description.
        "e_act045" | "e_act050" | "e_act047" | "e_act106" => Some(SpellElement::Fire),
        "e_act070" | "e_act090" => Some(SpellElement::Air),
        "e_act138" | "e_act056" => Some(SpellElement::Water),
        "e_act017" | "e_act111" | "e_act127" | "e_act034" | "e_act128" => Some(SpellElement::Earth),
        _ => None,
    }
}

/// Deterministic spell-effect table keyed by canonical `e_actNNN` label.
///
/// All numeric values are clean-room deterministic approximations; the
/// original formulas are not decoded.
fn spell_effect_for_key(key: &str) -> Option<SpellEffect> {
    let effect = match key {
        // Arrows
        "e_act108" => SpellEffect::Damage {
            element: None,
            amount: 35,
            radius: 0.0,
            undead_only: false,
        },
        "e_act111" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 30,
            radius: 0.0,
            undead_only: false,
        },
        "e_act045" => SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 45,
            radius: 2.5,
            undead_only: false,
        },
        "e_act065" => SpellEffect::Status {
            name: "fear",
            strength: 0.5,
            duration_seconds: 30.0,
        },
        "e_act092" => SpellEffect::Status {
            name: "poison",
            strength: 10.0,
            duration_seconds: 120.0,
        },
        // Breaths
        "e_act057" => SpellEffect::Status {
            name: "poison",
            strength: 15.0,
            duration_seconds: 30.0,
        },
        "e_act099" => SpellEffect::Status {
            name: "rage",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act062" => SpellEffect::Status {
            name: "haste",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act131" => SpellEffect::Status {
            name: "strength",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act087" => SpellEffect::Status {
            name: "pacify",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        // Cloaks
        "e_act129" => SpellEffect::Status {
            name: "stone_skin",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act037" => SpellEffect::Status {
            name: "elemental_shield",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act112" => SpellEffect::Status {
            name: "shield",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act041" => SpellEffect::Status {
            name: "fear_cloak",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        // Corpses
        "e_act103" => SpellEffect::Status {
            name: "turn_undead",
            strength: 0.4,
            duration_seconds: 30.0,
        },
        "e_act066" => SpellEffect::Damage {
            element: Some(SpellElement::Spirit),
            amount: 80,
            radius: 3.0,
            undead_only: true,
        },
        "e_act110" => SpellEffect::Detect,
        "e_act097" => SpellEffect::Banish { undead_only: true },
        // Dreams
        "e_act051" => SpellEffect::Light,
        "e_act078" => SpellEffect::Status {
            name: "shield",
            strength: 0.25,
            duration_seconds: 60.0,
        },
        "e_act044" => SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 18,
            radius: 0.0,
            undead_only: false,
        },
        "e_act027" => SpellEffect::Utility("speak_with_dead".to_owned()),
        "e_act077" => SpellEffect::Heal { amount: 25 },
        // Fears
        "e_act070" => SpellEffect::Damage {
            element: Some(SpellElement::Air),
            amount: 70,
            radius: 0.0,
            undead_only: false,
        },
        "e_act054" => SpellEffect::Utility("fools_gold".to_owned()),
        "e_act042" => SpellEffect::Status {
            name: "fear",
            strength: 0.6,
            duration_seconds: 30.0,
        },
        "e_act109" => SpellEffect::Status {
            name: "confusion",
            strength: 0.5,
            duration_seconds: 30.0,
        },
        "e_act138" => SpellEffect::Damage {
            element: Some(SpellElement::Water),
            amount: 55,
            radius: 2.0,
            undead_only: false,
        },
        // Glyphs
        "e_act036" => SpellEffect::Damage {
            element: None,
            amount: 50,
            radius: 2.0,
            undead_only: false,
        },
        "e_act058" => SpellEffect::Status {
            name: "poison",
            strength: 20.0,
            duration_seconds: 30.0,
        },
        "e_act127" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 80,
            radius: 2.0,
            undead_only: false,
        },
        "e_act074" => SpellEffect::Damage {
            element: None,
            amount: 70,
            radius: 2.0,
            undead_only: false,
        },
        "e_act063" => SpellEffect::Status {
            name: "fear",
            strength: 0.7,
            duration_seconds: 30.0,
        },
        // Knives
        "e_act121" => SpellEffect::Damage {
            element: Some(SpellElement::Spirit),
            amount: 35,
            radius: 0.0,
            undead_only: false,
        },
        "e_act090" => SpellEffect::Damage {
            element: Some(SpellElement::Air),
            amount: 25,
            radius: 0.0,
            undead_only: false,
        },
        "e_act017" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 70,
            radius: 0.0,
            undead_only: false,
        },
        "e_act050" => SpellEffect::Status {
            name: "flaming_sword",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act093" => SpellEffect::Status {
            name: "poison_blade",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        // Manipulations
        "e_act152" => SpellEffect::Status {
            name: "weaken",
            strength: 0.5,
            duration_seconds: 30.0,
        },
        "e_act101" => SpellEffect::Heal { amount: 50 },
        "e_act117" => SpellEffect::Status {
            name: "slow",
            strength: 0.5,
            duration_seconds: 30.0,
        },
        "e_act040" => SpellEffect::Status {
            name: "fatal_flaw",
            strength: 0.5,
            duration_seconds: 60.0,
        },
        "e_act059" => SpellEffect::Heal { amount: 150 },
        // Medicines
        "e_act102" => SpellEffect::Status {
            name: "regenerate",
            strength: 0.5,
            duration_seconds: 100.0,
        },
        "e_act018" => SpellEffect::Heal { amount: 60 },
        "e_act064" => SpellEffect::Heal { amount: 80 },
        "e_act069" => SpellEffect::Damage {
            element: None,
            amount: 40,
            radius: 0.0,
            undead_only: false,
        },
        "e_act024" => SpellEffect::Cure,
        // Stones
        "e_act151" => SpellEffect::Status {
            name: "fear",
            strength: 0.6,
            duration_seconds: 60.0,
        },
        "e_act034" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 120,
            radius: 4.0,
            undead_only: false,
        },
        "e_act150" => SpellEffect::Status {
            name: "wall_of_sand",
            strength: 0.5,
            duration_seconds: 60.0,
        },
        "e_act073" => SpellEffect::Damage {
            element: None,
            amount: 90,
            radius: 2.0,
            undead_only: false,
        },
        "e_act149" => SpellEffect::Damage {
            element: None,
            amount: 60,
            radius: 3.0,
            undead_only: false,
        },
        // Storms
        "e_act128" => SpellEffect::Damage {
            element: Some(SpellElement::Earth),
            amount: 100,
            radius: 3.0,
            undead_only: false,
        },
        "e_act106" => SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 60,
            radius: 1.5,
            undead_only: false,
        },
        "e_act047" => SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 160,
            radius: 4.0,
            undead_only: false,
        },
        "e_act067" => SpellEffect::Damage {
            element: None,
            amount: 50,
            radius: 2.0,
            undead_only: false,
        },
        "e_act056" => SpellEffect::Damage {
            element: Some(SpellElement::Water),
            amount: 45,
            radius: 2.0,
            undead_only: false,
        },
        // Trinkets
        "e_act085" => SpellEffect::Detect,
        "e_act130" => SpellEffect::Utility("clear_weather".to_owned()),
        "e_act122" => SpellEffect::Detect,
        "e_act046" => SpellEffect::Light,
        "e_act119" => SpellEffect::Detect,
        _ => return None,
    };
    Some(effect)
}
