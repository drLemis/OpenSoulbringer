//! Character profile registry and portrait resolution.
//!
//! The engine profile list maps a profile ID to a short two-character code and
//! a portrait filename under `data/ports/`. Dialogue resolves a line prefix
//! (the first two characters of the line ID) or an explicit character ID to a
//! profile portrait through this table.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::error::DialogueError;

/// One cinfo ability slot (`profile+0x9c` linked-list node, 9 slots).
///
/// Node layout (confirmed from `FUN_00534280`):
/// `+0x00 i32 action_id`, `+0x04 char* type` (`Defensive`/`Offensive`),
/// `+0x08 f32 min_range`, `+0x0c f32 max_range`, `+0x10 f32 cooldown_seconds`,
/// `+0x14 char* trailing_condition`, `+0x18 next`.
///
/// The AI ability controller (`FUN_1002bfb0`) filters by type string
/// (`offensive`/`defensive`/`healing`), checks
/// `min_range <= distance <= max_range`, and gates retriggering with
/// `cooldown_seconds + last_timestamp <= context_time`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileAbility {
    pub action_id: i32,
    pub kind: String,
    pub min_range: f32,
    pub max_range: f32,
    pub cooldown_seconds: f32,
    pub trailing: Option<String>,
}

impl Eq for ProfileAbility {}

impl ProfileAbility {
    pub fn is_offensive(&self) -> bool {
        self.kind.eq_ignore_ascii_case("offensive")
    }

    pub fn is_defensive(&self) -> bool {
        self.kind.eq_ignore_ascii_case("defensive")
    }

    pub fn range_contains(&self, distance: f32) -> bool {
        distance.is_finite() && distance >= self.min_range && distance <= self.max_range
    }
}

/// One profile entry with its short code and portrait filename.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// Profile identifier, for example `Scitizen_Ash`.
    pub id: String,
    /// Two-character profile code, for example `AS`. May be empty.
    pub short_code: String,
    /// Portrait filename under `data/ports/`, or None when the profile has none.
    pub portrait: Option<String>,
    /// Optional display/speaker name from the profile record.
    pub speaker: Option<String>,
    /// Profile identified state updated by `ChangeProfileToIdentified`.
    pub identified: bool,
    /// Profile destiny state updated by `ChangeProfileToNotDestiny`.
    pub destiny: bool,
    /// Damage/team relation integer from cinfo token 8 (`+0x20`). `3` blocks
    /// all damage; missing profiles return `-1` from `damage_relation` and
    /// normalize to `0`.
    pub relation: i32,
    /// Profile flag read by `FUN_00689b20` from cinfo token 14 (`+0x34`).
    pub special_death_flag: i32,
    /// 4-byte field written by `ChangeXP` from cinfo token 19 (`+0x4c`).
    pub change_xp_value: i32,
    /// Decoded cinfo ability slots (non-empty action IDs only).
    pub abilities: Vec<ProfileAbility>,
}

impl Eq for Profile {}

impl Profile {
    /// Construct a profile entry.
    pub fn new(
        id: impl Into<String>,
        short_code: impl Into<String>,
        portrait: Option<impl Into<String>>,
        speaker: Option<impl Into<String>>,
    ) -> Self {
        Self {
            id: id.into(),
            short_code: short_code.into(),
            portrait: portrait.map(Into::into),
            speaker: speaker.map(Into::into),
            identified: false,
            destiny: true,
            relation: 0,
            special_death_flag: 0,
            change_xp_value: 0,
            abilities: Vec::new(),
        }
    }

    /// First cinfo ability slot matching an action ID.
    pub fn ability_for_action(&self, action_id: i32) -> Option<&ProfileAbility> {
        self.abilities
            .iter()
            .find(|ability| ability.action_id == action_id)
    }

    /// First offensive cinfo ability whose action ID exists in the action
    /// table, used as the AI default attack action when no explicit action is
    /// selected.
    pub fn offensive_ability(&self) -> Option<&ProfileAbility> {
        self.abilities.iter().find(|ability| ability.is_offensive())
    }

    /// Set the identified flag and return the previous value.
    pub fn set_identified(&mut self, value: bool) -> bool {
        let previous = self.identified;
        self.identified = value;
        previous
    }

    /// Set the destiny flag and return the previous value.
    pub fn set_destiny(&mut self, value: bool) -> bool {
        let previous = self.destiny;
        self.destiny = value;
        previous
    }
}

pub(crate) fn validate_character_id(command: &str, value: &str) -> Result<(), DialogueError> {
    let valid = !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'.'
        });
    if valid {
        Ok(())
    } else {
        Err(DialogueError::InvalidCharacterId {
            command: command.to_owned(),
            value: value.to_owned(),
        })
    }
}

/// Injectable profile table used for line prefixes, speaker names, and portraits.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileRegistry {
    /// Profiles keyed by lowercase profile ID.
    profiles: BTreeMap<String, Profile>,
    /// Short code keyed to lowercase profile ID.
    by_code: BTreeMap<String, String>,
    /// Character ID keyed to lowercase profile ID.
    characters: BTreeMap<String, String>,
    /// Direct portrait overrides keyed by lowercase character ID.
    character_portraits: BTreeMap<String, String>,
}

impl ProfileRegistry {
    /// Create an empty profile registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace a profile.
    pub fn register_profile(&mut self, profile: Profile) {
        let id_key = profile.id.to_ascii_lowercase();
        if let Some(old) = self.profiles.remove(&id_key) {
            let old_code = old.short_code.to_ascii_lowercase();
            if !old_code.is_empty()
                && old_code != "#"
                && self.by_code.get(&old_code).map(String::as_str) == Some(id_key.as_str())
            {
                self.by_code.remove(&old_code);
            }
        }
        let code_key = profile.short_code.trim().to_ascii_lowercase();
        if !code_key.is_empty() && code_key != "#" {
            self.by_code.insert(code_key, id_key.clone());
        }
        self.profiles.insert(id_key, profile);
    }

    /// Map a character ID to a profile ID. IDs match case-insensitively.
    pub fn register_character(
        &mut self,
        char_id: &str,
        profile_id: &str,
    ) -> Result<(), DialogueError> {
        validate_character_id("register_character", char_id)?;
        if profile_id.trim().is_empty() {
            return Err(DialogueError::InvalidArgument {
                command: "register_character".to_owned(),
                message: "profile id must not be empty".to_owned(),
            });
        }
        self.characters.insert(
            char_id.to_ascii_lowercase(),
            profile_id.to_ascii_lowercase(),
        );
        Ok(())
    }

    /// Set a direct portrait filename override for a character ID.
    pub fn set_character_portrait(&mut self, char_id: &str, portrait: &str) {
        self.character_portraits
            .insert(char_id.to_ascii_lowercase(), portrait.to_owned());
    }

    /// Look up a profile by ID.
    pub fn profile(&self, profile_id: &str) -> Option<&Profile> {
        self.profiles.get(&profile_id.to_ascii_lowercase())
    }

    /// Look up a profile mutably by ID.
    pub fn profile_mut(&mut self, profile_id: &str) -> Option<&mut Profile> {
        self.profiles.get_mut(&profile_id.to_ascii_lowercase())
    }

    /// Iterate profiles in case-folded ID order.
    pub fn profiles(&self) -> impl Iterator<Item = &Profile> {
        self.profiles.values()
    }

    /// Write `ChangeXP` value to the matched cinfo profile `+0x4c`.
    ///
    /// Matching is by profile ID only (case-insensitive), mirroring the
    /// original scan of `*0x035565c8`. Returns true when a profile matched.
    pub fn write_change_xp(&mut self, profile_id: &str, value: i32) -> bool {
        let Some(profile) = self.profiles.get_mut(&profile_id.to_ascii_lowercase()) else {
            return false;
        };
        profile.change_xp_value = value;
        true
    }

    /// Map of `ChangeXP` profile field values (`+0x4c`) keyed by lowercase
    /// profile ID for snapshots/tests.
    pub fn change_xp_values(&self) -> BTreeMap<String, i32> {
        self.profiles
            .iter()
            .map(|(id, profile)| (id.clone(), profile.change_xp_value))
            .collect()
    }

    /// Look up a profile by its two-character short code.
    pub fn profile_for_code(&self, code: &str) -> Option<&Profile> {
        let id = self.by_code.get(&code.to_ascii_lowercase())?;
        self.profiles.get(id)
    }

    /// Look up a character's profile through the character map, or through a
    /// profile whose ID equals the character ID.
    pub fn profile_for_character(&self, char_id: &str) -> Option<&Profile> {
        let key = char_id.to_ascii_lowercase();
        if let Some(profile_id) = self.characters.get(&key) {
            if let Some(profile) = self.profiles.get(profile_id) {
                return Some(profile);
            }
        }
        self.profiles.get(&key)
    }

    /// Portrait filename for a profile short code.
    pub fn portrait_for_code(&self, code: &str) -> Option<&str> {
        self.profile_for_code(code)?.portrait.as_deref()
    }

    /// Portrait filename for a character ID, honoring direct overrides.
    pub fn portrait_for_character(&self, char_id: &str) -> Option<&str> {
        let key = char_id.to_ascii_lowercase();
        if let Some(portrait) = self.character_portraits.get(&key) {
            return Some(portrait.as_str());
        }
        self.profile_for_character(char_id)?.portrait.as_deref()
    }

    /// Speaker name for a profile short code.
    pub fn speaker_for_code(&self, code: &str) -> Option<&str> {
        let profile = self.profile_for_code(code)?;
        Some(profile.speaker.as_deref().unwrap_or(profile.id.as_str()))
    }

    /// Speaker name for a character ID.
    pub fn speaker_for_character(&self, char_id: &str) -> Option<&str> {
        let profile = self.profile_for_character(char_id)?;
        Some(profile.speaker.as_deref().unwrap_or(profile.id.as_str()))
    }

    /// Return true when `char_id` is known as a character or profile ID.
    pub fn is_known_character(&self, char_id: &str) -> bool {
        let key = char_id.to_ascii_lowercase();
        self.characters.contains_key(&key)
            || self.profiles.contains_key(&key)
            || self.by_code.contains_key(&key)
    }

    fn resolve_or_create_profile(&mut self, target: &str) -> String {
        let key = target.to_ascii_lowercase();
        if self.profiles.contains_key(&key) {
            return key;
        }
        if let Some(profile_id) = self.by_code.get(&key).cloned() {
            return profile_id;
        }
        if let Some(profile_id) = self.characters.get(&key).cloned() {
            if self.profiles.contains_key(&profile_id) {
                return profile_id;
            }
        }
        let profile = Profile::new(target, "", Option::<String>::None, Option::<String>::None);
        self.profiles.insert(key.clone(), profile);
        key
    }

    /// Update the identified flag for a profile ID, short code, or character ID.
    ///
    /// Unknown targets receive a placeholder profile so the flag remains
    /// observable and later profile updates can fill in the entry.
    pub fn set_profile_identified(&mut self, target: &str, identified: bool) -> bool {
        let profile_id = self.resolve_or_create_profile(target);
        self.profiles
            .get_mut(&profile_id)
            .map(|profile| profile.set_identified(identified))
            .unwrap_or(false)
    }

    /// Update the destiny flag for a profile ID, short code, or character ID.
    pub fn set_profile_destiny(&mut self, target: &str, destiny: bool) -> bool {
        let profile_id = self.resolve_or_create_profile(target);
        self.profiles
            .get_mut(&profile_id)
            .map(|profile| profile.set_destiny(destiny))
            .unwrap_or(false)
    }

    /// Identified flag lookup by profile ID, short code, or character ID.
    pub fn profile_identified(&self, target: &str) -> Option<bool> {
        self.profile_for_character(target)
            .or_else(|| self.profile(target))
            .or_else(|| self.profile_for_code(target))
            .map(|profile| profile.identified)
    }

    /// Destiny flag lookup by profile ID, short code, or character ID.
    pub fn profile_destiny(&self, target: &str) -> Option<bool> {
        self.profile_for_character(target)
            .or_else(|| self.profile(target))
            .or_else(|| self.profile_for_code(target))
            .map(|profile| profile.destiny)
    }

    /// Replace a profile portrait by profile ID, short code, or character ID.
    ///
    /// An unknown target is stored as a direct character portrait override so a
    /// later lookup still resolves it. Returns true when an existing profile or
    /// character mapping was updated.
    pub fn change_profile_portrait(&mut self, target: &str, portrait: &str) -> bool {
        let key = target.to_ascii_lowercase();
        let profile_id = self.characters.get(&key).cloned().or_else(|| {
            if self.profiles.contains_key(&key) {
                Some(key.clone())
            } else {
                self.by_code.get(&key).cloned()
            }
        });

        if let Some(profile_id) = profile_id {
            if let Some(profile) = self.profiles.get_mut(&profile_id) {
                profile.portrait = Some(portrait.to_owned());
            }
            if let Some(character_id) = self
                .characters
                .iter()
                .find_map(|(char_id, mapped)| (mapped == &profile_id).then(|| char_id.clone()))
            {
                self.character_portraits
                    .insert(character_id, portrait.to_owned());
            }
            // Update direct character overrides for this character key too.
            if self.characters.contains_key(&key) {
                self.character_portraits.insert(key, portrait.to_owned());
            }
            true
        } else {
            self.character_portraits.insert(key, portrait.to_owned());
            false
        }
    }

    /// Parse profile records from `cinfo.dat` text.
    ///
    /// Each `START` record has at least eight whitespace-separated fields:
    /// `START <profile-id> <a> <b> <flag> <speaker> <short-code> <portrait> ...`.
    /// A `#` short code or portrait means none.
    pub fn parse_cinfo(text: &str) -> Self {
        let mut registry = Self::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 8 || !fields[0].eq_ignore_ascii_case("START") {
                continue;
            }
            let id = fields[1];
            let speaker = clean_cinfo_field(fields[5]);
            let short_code = clean_cinfo_field(fields[6]).unwrap_or_default();
            let portrait = clean_cinfo_field(fields[7]);
            let parse_i32 = |index: usize| -> i32 {
                fields
                    .get(index)
                    .and_then(|token| token.parse::<i32>().ok())
                    .unwrap_or(0)
            };
            let mut abilities = Vec::new();
            let mut index = 1;
            while index + 5 < fields.len() {
                let Some(action_id) = fields[index].parse::<i32>().ok() else {
                    index += 1;
                    continue;
                };
                if !fields[index + 1].eq_ignore_ascii_case("Offensive")
                    && !fields[index + 1].eq_ignore_ascii_case("Defensive")
                {
                    index += 1;
                    continue;
                }
                let min_range = fields[index + 2].parse::<f32>().unwrap_or(0.0);
                let max_range = fields[index + 3].parse::<f32>().unwrap_or(0.0);
                let cooldown_seconds = fields[index + 4].parse::<f32>().unwrap_or(0.0);
                let trailing = clean_cinfo_field(fields[index + 5]);
                if action_id >= 0 {
                    abilities.push(ProfileAbility {
                        action_id,
                        kind: fields[index + 1].to_owned(),
                        min_range,
                        max_range,
                        cooldown_seconds,
                        trailing,
                    });
                }
                index += 6;
            }
            registry.register_profile(Profile {
                id: id.to_owned(),
                short_code,
                portrait,
                speaker,
                identified: false,
                destiny: true,
                relation: parse_i32(8),
                special_death_flag: parse_i32(14),
                change_xp_value: parse_i32(19),
                abilities,
            });
        }
        registry
    }

    /// Read and parse profile records from a `cinfo.dat` file.
    pub fn load_cinfo(path: &Path) -> Result<Self, DialogueError> {
        let text = fs::read_to_string(path).map_err(|err| DialogueError::Data {
            path: path.to_path_buf(),
            message: format!("read failed: {err}"),
        })?;
        Ok(Self::parse_cinfo(&text))
    }
}

fn clean_cinfo_field(field: &str) -> Option<String> {
    if field.is_empty() || field == "#" {
        None
    } else {
        Some(field.to_owned())
    }
}
