//! `actions.dat` item-use action mapping and verified item effects.
//!
//! Runtime action IDs `0..=81` map to the object definitions listed in
//! `ghidra/notes/gameplay-gaps.md` section 2.2.2. Callbacks consume one item
//! through `0x4817e4` (or one wand charge through `0x481604`), apply immediate
//! HP/mana changes, and create timed effect slots through `0x466bbc`.
//!
//! This module models the verified mapping and immediate/consumption effects.
//! Timed-effect slot ticking, bomb/spell world callbacks, key/door script
//! hooks, and message-queue posts are represented in [`ItemUseSpec`] and applied
//! as far as the current inventory/session seams support.

use crate::inventory::error::InventoryError;
use crate::inventory::inventory::CharacterInventory;
use crate::inventory::item::ItemPool;
use crate::inventory::obj::ItemDatabase;

/// Number of contiguous item-use action IDs (`0..=81`) in `actions.dat`.
pub const ITEM_USE_ACTION_COUNT: usize = 82;

/// Object definition IDs indexed by action ID `0..=81` (from `actions.dat`).
pub const ITEM_USE_OBJECT_IDS: [&str; ITEM_USE_ACTION_COUNT] = [
    "apple",
    "bread",
    "fish",
    "chicken",
    "ham",
    "ale",
    "ptn_heal_l",
    "ptn_heal_m",
    "ptn_heal_g",
    "ptn_heal_f",
    "ptn_mana_l",
    "ptn_mana_m",
    "ptn_mana_g",
    "ptn_mana_f",
    "ptn_haste",
    "ptn_strength",
    "ptn_curing",
    "ptn_nomana",
    "ptn_poison",
    "ptn_water",
    "ptn_trippy",
    "ptn_booze",
    "hurt_bomb",
    "poison_bomb",
    "explode_bomb",
    "skeleton_bomb",
    "mshrm_sick",
    "mshrm_mana",
    "mshrm_poison",
    "herb_nothing",
    "herb_heal",
    "herb_cure",
    "tower_key",
    "voc_key",
    "fay_key",
    "asm_key",
    "alvaris_key",
    "ashs_key",
    "jakes_key",
    "shadows_key",
    "mines_key",
    "allis_key",
    "ravcar_key",
    "dummyflute",
    "crux_key",
    "mscroll_banish",
    "mscroll_fireball",
    "mscroll_firefly",
    "mscroll_haste",
    "mscroll_lgtning",
    "mscroll_passage",
    "mscroll_rage",
    "mscroll_rundead",
    "mscroll_shield",
    "mscroll_strength",
    "wand_fireball",
    "wand_shards",
    "wand_banish",
    "wand_lightning",
    "wand_RIP",
    "flute",
    "flute",
    "flute",
    "flute",
    "flute",
    "talendrah",
    "mortan_scroll",
    "bart_scroll",
    "herb_bheal",
    "herb_hex",
    "herb_poison",
    "herb_nothing3",
    "herb_nothing2",
    "herb_str",
    "herb_magic",
    "mshrm_mad",
    "mshrm_acid",
    "mshrm_bigmana",
    "mshrm_dpoison",
    "mshrm_trippy",
    "mshrm_boom",
    "mshrm_nothing",
];

/// One item-use action description.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemUseSpec {
    /// Action ID `0..=81`.
    pub action_id: u8,
    /// Object definition ID consumed/matched by the action.
    pub object_id: &'static str,
    /// Immediate HP restore (`FUN_004585a8`), clamped to max HP.
    pub hp_restore: i16,
    /// Immediate mana restore (`FUN_00458038`).
    pub mana_restore: i16,
    /// Immediate mana drain (`ptn_nomana`, passed as `-15`).
    pub mana_drain: i16,
    /// Number of timed heal effect slots created (`0x466bbc`).
    pub timed_heal_effects: u8,
    /// Number of timed mana effect slots created.
    pub timed_mana_effects: u8,
    /// Number of other timed status/effect slots created.
    pub timed_status_effects: u8,
    /// Stored strength float for timed slots (often `0.5`).
    pub timed_strength: f32,
    /// Common timed slot duration in seconds (`100.0` for most callbacks).
    pub timed_duration_seconds: f32,
    /// Status name for `ptn_haste`/`ptn_strength`/status helpers.
    pub status_name: Option<&'static str>,
    /// Status duration in seconds (`1000.0` for `ptn_haste`/`ptn_strength`).
    pub status_duration_seconds: f32,
    /// Removes one matching active affliction (`ptn_curing`/`herb_cure`).
    pub cures_affliction: bool,
    /// Drunk/booze state (`ale`, `ptn_booze`).
    pub drunk: bool,
    /// Sickness effect (`mshrm_sick`, `mshrm_bigmana`).
    pub sickens: bool,
    /// Poison strength applied by poison items.
    pub poison_strength: Option<f32>,
    /// Immediate acid/water damage core strength (`mshrm_acid` edx=50).
    pub acid_damage: i16,
    /// Bomb helper kind (`hurt_bomb`, `poison_bomb`, ...).
    pub bomb: Option<&'static str>,
    /// Scroll/wand spell routine label.
    pub spell: Option<&'static str>,
    /// Message string posted to the dialogue/message queue.
    pub message: Option<&'static str>,
    /// Key/door helper marker (`nf_tdoor` logging path).
    pub key_door: Option<&'static str>,
    /// External script/flag hook label (`talendrah`).
    pub script_hook: Option<&'static str>,
    /// Units removed from the backpack stack on use (`0`, `1`, or `2`).
    pub consume_units: u8,
    /// True when a wand charge is consumed instead of a stack unit.
    pub consume_wand_charge: bool,
}

impl ItemUseSpec {
    const fn base(action_id: u8, object_id: &'static str) -> Self {
        Self {
            action_id,
            object_id,
            hp_restore: 0,
            mana_restore: 0,
            mana_drain: 0,
            timed_heal_effects: 0,
            timed_mana_effects: 0,
            timed_status_effects: 0,
            timed_strength: 0.0,
            timed_duration_seconds: 100.0,
            status_name: None,
            status_duration_seconds: 100.0,
            cures_affliction: false,
            drunk: false,
            sickens: false,
            poison_strength: None,
            acid_damage: 0,
            bomb: None,
            spell: None,
            message: None,
            key_door: None,
            script_hook: None,
            consume_units: 0,
            consume_wand_charge: false,
        }
    }
}

/// Map an action ID `0..=81` to its verified item-use description.
pub fn item_use_spec(action_id: u8) -> Option<ItemUseSpec> {
    let object_id = *ITEM_USE_OBJECT_IDS.get(usize::from(action_id))?;
    let mut spec = ItemUseSpec::base(action_id, object_id);
    match action_id {
        0..=4 => {
            spec.hp_restore = [20, 35, 50, 75, 100][usize::from(action_id)];
            spec.consume_units = 1;
        }
        5 => {
            spec.hp_restore = 2;
            spec.drunk = true;
            spec.consume_units = 1;
        }
        6..=9 => {
            let tier = usize::from(action_id - 6);
            spec.timed_heal_effects = (tier + 1) as u8;
            spec.timed_strength = 0.5;
            spec.hp_restore = [65, 125, 225, 2250][tier];
            spec.consume_units = 1;
        }
        10..=13 => {
            let tier = usize::from(action_id - 10);
            spec.timed_mana_effects = (tier + 1) as u8;
            spec.timed_strength = 0.5;
            spec.mana_restore = [75, 150, 250, 2500][tier];
            spec.consume_units = 1;
        }
        14 => {
            spec.status_name = Some("haste");
            spec.status_duration_seconds = 1000.0;
            spec.timed_status_effects = 1;
            spec.timed_strength = 0.5;
            spec.consume_units = 1;
        }
        15 => {
            spec.status_name = Some("strength");
            spec.status_duration_seconds = 1000.0;
            spec.timed_status_effects = 1;
            spec.timed_strength = 0.5;
            spec.consume_units = 1;
        }
        16 => {
            spec.cures_affliction = true;
            spec.timed_status_effects = 1;
            spec.consume_units = 1;
        }
        17 => {
            spec.mana_drain = 15;
            spec.timed_status_effects = 1;
            spec.consume_units = 1;
        }
        18 => {
            spec.timed_status_effects = 2;
            spec.timed_strength = 0.5;
            spec.poison_strength = Some(50.0);
            spec.consume_units = 1;
        }
        19 => {
            spec.hp_restore = 1;
            spec.consume_units = 1;
        }
        20 => {
            spec.timed_status_effects = 3;
            spec.timed_strength = 0.5;
            spec.consume_units = 1;
        }
        21 => {
            spec.drunk = true;
            spec.consume_units = 1;
        }
        22..=25 => {
            spec.bomb = Some(match action_id {
                22 => "hurt_bomb",
                23 => "poison_bomb",
                24 => "explode_bomb",
                _ => "skeleton_bomb",
            });
            spec.consume_units = 1;
        }
        26 => {
            spec.sickens = true;
            spec.consume_units = 1;
        }
        27 => {
            spec.timed_mana_effects = 1;
            spec.timed_strength = 0.5;
            spec.mana_restore = 20;
            spec.consume_units = 1;
        }
        28 => {
            spec.timed_status_effects = 2;
            spec.timed_strength = 0.5;
            spec.poison_strength = Some(10.0);
            spec.consume_units = 1;
        }
        29 => {
            spec.consume_units = 1;
        }
        30 => {
            spec.hp_restore = 20;
            spec.timed_heal_effects = 1;
            spec.timed_strength = 0.5;
            spec.consume_units = 1;
        }
        31 => {
            spec.cures_affliction = true;
            spec.timed_status_effects = 1;
            spec.consume_units = 1;
        }
        32..=44 => {
            // IDs 36 and 43 are empty `ret` callbacks. Other keys invoke the
            // door/key helper; they are reusable and do not consume a stack.
            if action_id != 36 && action_id != 43 {
                spec.key_door = Some("nf_tdoor");
            }
        }
        45..=54 => {
            spec.spell = Some(match action_id {
                45 => "banish",
                46 => "fireball",
                47 => "firefly",
                48 => "haste",
                49 => "lightning",
                50 => "passage",
                51 => "rage",
                52 => "rundead",
                53 => "shield",
                _ => "strength",
            });
            spec.timed_status_effects = 1;
            spec.timed_strength = 0.5;
            spec.consume_units = 1;
        }
        55..=59 => {
            spec.spell = Some(match action_id {
                55 => "fireball",
                56 => "shards",
                57 => "banish",
                58 => "lightning",
                _ => "rip",
            });
            spec.timed_status_effects = 1;
            spec.timed_strength = 0.5;
            spec.consume_wand_charge = true;
        }
        60..=64 => {
            spec.message = Some(match action_id {
                60 => "BFLUTE1",
                61 => "BFLUTE2",
                62 => "BFLUTE3",
                63 => "BFLUTE4",
                _ => "BFLUTE5",
            });
        }
        65 => {
            spec.timed_status_effects = 1;
            spec.script_hook = Some("talendrah");
            spec.consume_units = 1;
        }
        66 => {
            spec.timed_status_effects = 1;
            spec.message = Some("BMORTAN_TEL_SCROLL");
        }
        67 => {
            spec.timed_status_effects = 1;
            spec.message = Some("BBART_SCROLL_ON_FAITHSTONE");
        }
        68 => {
            spec.hp_restore = 200;
            spec.timed_heal_effects = 3;
            spec.timed_strength = 0.5;
            spec.consume_units = 2;
        }
        69 => {
            spec.timed_status_effects = 2;
            spec.timed_strength = 0.5;
            spec.hp_restore = 15;
            spec.mana_restore = 15;
            spec.consume_units = 1;
        }
        70 => {
            spec.timed_status_effects = 2;
            spec.timed_strength = 0.5;
            spec.poison_strength = Some(3960.0);
            spec.consume_units = 1;
        }
        71 | 72 | 73 => {
            if action_id == 73 {
                spec.status_name = Some("herb_str");
                spec.timed_status_effects = 1;
            }
            spec.consume_units = 1;
        }
        74 => {
            spec.timed_status_effects = 1;
            spec.mana_restore = 40;
            spec.consume_units = 1;
        }
        75 => {
            spec.status_name = Some("mad");
            spec.timed_status_effects = 1;
            spec.consume_units = 1;
        }
        76 => {
            spec.acid_damage = 50;
            spec.consume_units = 1;
        }
        77 => {
            spec.timed_status_effects = 1;
            spec.mana_restore = 40;
            spec.sickens = true;
            spec.consume_units = 1;
        }
        78..=81 => {
            // No callback registered in the parsed `0x0068f430` table; keep the
            // mapping with no verified effect and no consumption.
        }
        _ => return None,
    }
    Some(spec)
}

/// Map an object definition ID to its first matching action ID.
///
/// The five `flute` records share the same object ID; the first action ID
/// (`60`, `BFLUTE1`) is returned.
pub fn action_id_for_object_id(object_id: &str) -> Option<u8> {
    ITEM_USE_OBJECT_IDS
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(object_id))
        .map(|index| index as u8)
}

/// Map an object definition ID directly to its item-use description.
pub fn item_use_spec_for_object_id(object_id: &str) -> Option<ItemUseSpec> {
    item_use_spec(action_id_for_object_id(object_id)?)
}

/// Result of using one item from a character backpack.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemUseOutcome {
    /// Resolved action description.
    pub spec: ItemUseSpec,
    /// True when the effect path executed (false for an empty wand).
    pub applied: bool,
    /// Units removed from the item stack (`0` for wand/flute/key uses).
    pub consumed_units: u8,
    /// True when a wand charge was decremented.
    pub charge_consumed: bool,
}

impl CharacterInventory {
    /// Use one item from this character's backpack/nested containers.
    ///
    /// The item is consumed according to the action spec: one stack unit (or
    /// two for `herb_bheal`) through the same decrement/delete rule as
    /// `0x4817e4`, or one wand charge for IDs `55..=59`. Returns `Ok(None)`
    /// when the object ID has no item-use action or the item is not present.
    pub fn use_backpack_item(
        &mut self,
        pool: &mut ItemPool,
        db: &ItemDatabase,
        object_id: &str,
    ) -> Result<Option<ItemUseOutcome>, InventoryError> {
        let Some(spec) = item_use_spec_for_object_id(object_id) else {
            return Ok(None);
        };
        let Some(item_id) = self.find_backpack_item(pool, db, object_id)? else {
            return Ok(None);
        };
        if spec.consume_wand_charge {
            let consumed = pool.get_mut(item_id)?.consume_charge();
            return Ok(Some(ItemUseOutcome {
                spec,
                applied: consumed,
                consumed_units: 0,
                charge_consumed: consumed,
            }));
        }
        let mut consumed_units = 0u8;
        if spec.consume_units > 0 {
            let outcome = self.backpack.delete_with_id(
                pool,
                db,
                object_id,
                Some(u32::from(spec.consume_units)),
            )?;
            consumed_units = outcome.units.min(u32::from(u8::MAX)) as u8;
            if consumed_units == 0 {
                return Ok(Some(ItemUseOutcome {
                    spec,
                    applied: false,
                    consumed_units: 0,
                    charge_consumed: false,
                }));
            }
        }
        Ok(Some(ItemUseOutcome {
            spec,
            applied: true,
            consumed_units,
            charge_consumed: false,
        }))
    }
}
