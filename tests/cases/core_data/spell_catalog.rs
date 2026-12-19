//! Synthetic tests for the clean-room spell catalog and effect table (#76).

use std::collections::BTreeSet;

use opensoulbringer::inventory::{
    ActionsFile, SpellEffect, SpellElement, SpellSchool, item_spell_effect, item_use_spec,
};

fn action_line(
    id: i32,
    object: &str,
    label: &str,
    sound: &str,
    cost: i32,
    capture: &str,
    mode: u16,
    requirement: i32,
    spell: &str,
) -> String {
    format!(
        "START {id} {object} {label} {sound} {cost} 0 0 0 0 0 0 0 0 # 0 {capture} 0 {mode} {requirement} {spell} 0 0 0 0 END"
    )
}

fn spell_line(id: i32, label: &str, school: &str) -> String {
    action_line(id, "#", label, "ad0001", 10, "MSP_LGT2", 0, 0, school)
}

// Retail named spell IDs/labels/schools (63 total; Cloaks and Corpses carry
// four records each, the other schools carry five).
const CATALOG: &[(i32, &str, &str)] = &[
    (260, "act108", "Arrows"),
    (272, "act111", "Arrows"),
    (289, "act045", "Arrows"),
    (303, "act065", "Arrows"),
    (318, "act092", "Arrows"),
    (258, "act057", "Breaths"),
    (261, "act099", "Breaths"),
    (266, "act062", "Breaths"),
    (287, "act131", "Breaths"),
    (315, "act087", "Breaths"),
    (270, "act129", "Cloaks"),
    (277, "act037", "Cloaks"),
    (284, "act112", "Cloaks"),
    (292, "act041", "Cloaks"),
    (268, "act103", "Corpses"),
    (299, "act066", "Corpses"),
    (304, "act110", "Corpses"),
    (324, "act097", "Corpses"),
    (267, "act051", "Dreams"),
    (274, "act078", "Dreams"),
    (290, "act044", "Dreams"),
    (301, "act027", "Dreams"),
    (320, "act077", "Dreams"),
    (263, "act070", "Fears"),
    (282, "act054", "Fears"),
    (305, "act042", "Fears"),
    (308, "act109", "Fears"),
    (327, "act138", "Fears"),
    (259, "act036", "Glyphs"),
    (264, "act058", "Glyphs"),
    (273, "act127", "Glyphs"),
    (294, "act074", "Glyphs"),
    (306, "act063", "Glyphs"),
    (275, "act121", "Knives"),
    (279, "act090", "Knives"),
    (286, "act017", "Knives"),
    (297, "act050", "Knives"),
    (316, "act093", "Knives"),
    (262, "act152", "Manipulations"),
    (265, "act101", "Manipulations"),
    (310, "act117", "Manipulations"),
    (313, "act040", "Manipulations"),
    (323, "act059", "Manipulations"),
    (281, "act102", "Medicines"),
    (288, "act018", "Medicines"),
    (322, "act064", "Medicines"),
    (325, "act069", "Medicines"),
    (326, "act024", "Medicines"),
    (271, "act151", "Stones"),
    (278, "act034", "Stones"),
    (280, "act150", "Stones"),
    (291, "act073", "Stones"),
    (321, "act149", "Stones"),
    (276, "act128", "Storms"),
    (293, "act106", "Storms"),
    (295, "act047", "Storms"),
    (302, "act067", "Storms"),
    (319, "act056", "Storms"),
    (257, "act085", "Trinkets"),
    (269, "act130", "Trinkets"),
    (283, "act122", "Trinkets"),
    (296, "act046", "Trinkets"),
    (307, "act119", "Trinkets"),
];

fn catalog_file() -> ActionsFile {
    let lines: Vec<String> = CATALOG
        .iter()
        .map(|(id, label, school)| spell_line(*id, label, school))
        .collect();
    ActionsFile::parse_str(&lines.join("\n")).expect("parse spell catalog fixture")
}

#[test]
fn spell_school_and_element_helpers_match_retail_evidence() {
    assert_eq!(SpellSchool::ALL.len(), 13);
    for school in SpellSchool::ALL {
        assert_eq!(SpellSchool::from_label(school.label()), Some(school));
        assert_eq!(
            SpellSchool::from_label(&school.label().to_ascii_uppercase()),
            Some(school)
        );
        assert!(school.book_object_id().ends_with("_book"));
        assert!(school.rune_object_id().ends_with("_rune"));
        assert!(school.title_key().starts_with("e_txsp"));
        assert!(school.attuned_flag().starts_with("f_ATTUNED_"));
    }
    assert_eq!(SpellSchool::from_label("dReAmS"), Some(SpellSchool::Dreams));
    assert_eq!(SpellSchool::from_label("Poos"), None);
    assert_eq!(SpellSchool::from_label("#"), None);

    assert_eq!(SpellSchool::Dreams.book_object_id(), "dreams_book");
    assert_eq!(SpellSchool::Arrows.rune_object_id(), "arrows_rune");
    assert_eq!(SpellSchool::Fears.attuned_flag(), "f_ATTUNED_SHADOWS");
    assert_eq!(SpellSchool::Dreams.attuned_flag(), "f_ATTUNED_DREAMS");
    assert_eq!(SpellSchool::Trinkets.title_key(), "e_txsp01");
    assert_eq!(SpellSchool::Fears.title_key(), "e_txsp04");
    assert_eq!(SpellSchool::Dreams.title_key(), "e_txsp09");
    assert_eq!(SpellSchool::Arrows.title_key(), "e_txsp13");

    assert_eq!(SpellElement::ALL.len(), 5);
    assert_eq!(SpellElement::Fire.label(), "Fire");
    assert_eq!(SpellElement::Spirit.label_key(), "e_pan096");
    assert_eq!(SpellElement::Air.label_key(), "e_pan097");
    assert_eq!(SpellElement::Earth.label_key(), "e_pan098");
    assert_eq!(SpellElement::Water.label_key(), "e_pan099");
    assert_eq!(SpellElement::Fire.label_key(), "e_pan095");
}

#[test]
fn named_spell_detection_keys_and_catalog_queries_work() {
    let lines = [
        // Dreams Minor Heal (lowercase school exercises case-insensitive parsing).
        action_line(
            320, "#", "act077", "ad0029", 20, "MSP_PER2", 0, 11, "dreams",
        ),
        // Dreams Fire Bolt.
        action_line(
            290, "#", "act044", "ad0042", 15, "MSP_1LB1", 8, 12, "Dreams",
        ),
        // Poos record with cost 0, label ad0000, no capture.
        action_line(256, "#", "ad0000", "ad0000", 0, "#", 8, 3, "Poos"),
        // Item-use record carrying a school token is not a named spell.
        action_line(
            46,
            "mscroll_fireball",
            "act035",
            "ad0000",
            10,
            "MSP_LGT2",
            8,
            0,
            "Dreams",
        ),
        // Already-prefixed keys are preserved.
        action_line(
            999, "#", "e_act099", "e_ad0034", 10, "MSP_PER2", 0, 0, "Breaths",
        ),
        // Unrecognized school is not a spell; non-act label keeps its fallback.
        action_line(1000, "#", "custom", "ad0001", 10, "MSP_LGT2", 0, 0, "#"),
    ]
    .join("\n");
    let parsed = ActionsFile::parse_str(&lines).expect("parse actions");
    let heal = parsed.get(320).expect("record 320");
    assert_eq!(heal.spell_school(), Some(SpellSchool::Dreams));
    assert!(heal.is_named_spell());
    assert_eq!(heal.spell_name_key(), "e_act077");
    assert_eq!(heal.description_key().as_deref(), Some("e_ad0029"));

    let fire_bolt = parsed.get(290).expect("record 290");
    assert!(fire_bolt.is_named_spell());
    assert_eq!(fire_bolt.spell_name_key(), "e_act044");
    assert_eq!(fire_bolt.description_key().as_deref(), Some("e_ad0042"));

    let poos = parsed.get(256).expect("record 256");
    assert_eq!(poos.spell_school(), None);
    assert!(!poos.is_named_spell());
    assert_eq!(poos.spell_name_key(), "ad0000");
    assert_eq!(poos.description_key().as_deref(), Some("e_ad0000"));

    let item = parsed.get(46).expect("record 46");
    assert_eq!(item.spell_school(), Some(SpellSchool::Dreams));
    assert!(!item.is_named_spell());
    assert_eq!(item.spell_effect(), None);
    assert_eq!(item.spell_element(), None);

    let prefixed = parsed.get(999).expect("record 999");
    assert!(prefixed.is_named_spell());
    assert_eq!(prefixed.spell_name_key(), "e_act099");
    assert_eq!(prefixed.description_key().as_deref(), Some("e_ad0034"));

    let unknown = parsed.get(1000).expect("record 1000");
    assert!(!unknown.is_named_spell());
    assert_eq!(unknown.spell_name_key(), "custom");

    let dreams = parsed.spells_for_school(SpellSchool::Dreams);
    let ids: Vec<i32> = dreams.iter().map(|record| record.id).collect();
    assert_eq!(ids, vec![290, 320]);
    assert_eq!(
        parsed
            .named_spells()
            .iter()
            .map(|record| record.id)
            .collect::<Vec<_>>(),
        vec![290, 320, 999]
    );
    assert_eq!(parsed.spell_by_id(290).map(|record| record.id), Some(290));
    assert_eq!(parsed.spell_by_id(256), None);
    assert_eq!(parsed.spell_by_id(46), None);
    assert_eq!(parsed.spell_by_id(1000), None);
}

#[test]
fn spell_elements_follow_manual_exactly_and_keep_unknowns_explicit() {
    let file = catalog_file();
    let elements = [
        (290, Some(SpellElement::Fire)),   // Fire Bolt
        (274, Some(SpellElement::Earth)),  // Minor Shield
        (301, Some(SpellElement::Spirit)), // Death's Recollection
        (267, Some(SpellElement::Air)),    // Flare
        (320, Some(SpellElement::Water)),  // Minor Heal
        (316, None),                       // Poison Blade (manual: no element)
        (275, Some(SpellElement::Spirit)), // Spirit Knives
        (296, None),                       // Firefly (manual: no element)
        (307, Some(SpellElement::Spirit)), // Soul Seeker
        (305, Some(SpellElement::Spirit)), // Fear Bolt
        (282, None),                       // Fools Gold (manual: no element)
        (286, Some(SpellElement::Earth)),  // Boulder (approx.)
        (263, Some(SpellElement::Air)),    // Lightning (approx.)
        (291, None),                       // Magma (Earth + Fire, explicit None)
        (257, None),                       // Path Find (unknown)
    ];
    for (id, expected) in elements {
        let record = file.spell_by_id(id).expect("catalog spell");
        assert_eq!(record.spell_element(), expected, "spell id {id}");
    }
}

#[test]
fn spell_effects_cover_catalog_variants_and_are_deterministic() {
    let file = catalog_file();
    assert_eq!(file.named_spells().len(), 63);
    for school in SpellSchool::ALL {
        let spells = file.spells_for_school(school);
        let expected = if matches!(school, SpellSchool::Cloaks | SpellSchool::Corpses) {
            4
        } else {
            5
        };
        assert_eq!(spells.len(), expected, "{}", school.label());
        assert!(spells.windows(2).all(|pair| pair[0].id < pair[1].id));
        for record in spells {
            assert_eq!(record.spell_school(), Some(school));
            assert!(record.spell_effect().is_some(), "id {}", record.id);
            assert_eq!(record.spell_name_key(), format!("e_{}", record.label));
        }
    }

    let fire_bolt = file.spell_by_id(290).unwrap();
    assert_eq!(
        fire_bolt.spell_effect(),
        Some(SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            amount: 18,
            radius: 0.0,
            undead_only: false,
        })
    );
    assert_eq!(fire_bolt.spell_effect(), fire_bolt.spell_effect());
    assert_eq!(
        file.spell_by_id(320).unwrap().spell_effect(),
        Some(SpellEffect::Heal { amount: 25 })
    );
    assert_eq!(
        file.spell_by_id(267).unwrap().spell_effect(),
        Some(SpellEffect::Light)
    );
    assert_eq!(
        file.spell_by_id(301).unwrap().spell_effect(),
        Some(SpellEffect::Utility("speak_with_dead".to_owned()))
    );
    assert_eq!(
        file.spell_by_id(305).unwrap().spell_effect(),
        Some(SpellEffect::Status {
            name: "fear",
            strength: 0.6,
            duration_seconds: 30.0,
        })
    );
    assert_eq!(
        file.spell_by_id(326).unwrap().spell_effect(),
        Some(SpellEffect::Cure)
    );
    assert_eq!(
        file.spell_by_id(304).unwrap().spell_effect(),
        Some(SpellEffect::Detect)
    );
    assert_eq!(
        file.spell_by_id(324).unwrap().spell_effect(),
        Some(SpellEffect::Banish { undead_only: true })
    );
}

#[test]
fn item_spell_effect_covers_all_scroll_and_wand_labels() {
    let mut labels = BTreeSet::new();
    for action_id in 0..82u8 {
        let spec = item_use_spec(action_id).expect("item use spec");
        if let Some(spell) = spec.spell {
            labels.insert(spell);
        }
    }
    assert_eq!(labels.len(), 12);
    for label in &labels {
        assert!(
            !matches!(item_spell_effect(label), SpellEffect::Utility(_)),
            "unmapped item spell label {label}"
        );
    }

    assert!(matches!(
        item_spell_effect("fireball"),
        SpellEffect::Damage {
            element: Some(SpellElement::Fire),
            undead_only: false,
            ..
        }
    ));
    assert!(matches!(
        item_spell_effect("lightning"),
        SpellEffect::Damage {
            element: Some(SpellElement::Air),
            ..
        }
    ));
    assert_eq!(item_spell_effect("lgtning"), item_spell_effect("lightning"));
    assert_eq!(item_spell_effect("FIREBALL"), item_spell_effect("fireball"));

    for status in ["haste", "strength", "shield", "rage", "firefly"] {
        match item_spell_effect(status) {
            SpellEffect::Status {
                name,
                strength,
                duration_seconds,
            } => {
                assert_eq!(name, status);
                assert!(strength > 0.0);
                assert!(duration_seconds > 0.0);
            }
            other => panic!("expected status for {status}, got {other:?}"),
        }
    }

    assert_eq!(
        item_spell_effect("banish"),
        SpellEffect::Banish { undead_only: false }
    );
    assert_eq!(
        item_spell_effect("rundead"),
        SpellEffect::Banish { undead_only: true }
    );
    assert_eq!(
        item_spell_effect("rip"),
        SpellEffect::Banish { undead_only: true }
    );
    assert_eq!(item_spell_effect("passage"), SpellEffect::Teleport);
    assert_eq!(
        item_spell_effect("unknown_spell"),
        SpellEffect::Utility("unknown_spell".to_owned())
    );
}
