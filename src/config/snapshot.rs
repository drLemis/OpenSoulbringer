//! Resolved settings snapshot and derived parity metadata.

use serde::{Deserialize, Serialize};

use super::registry::{ParityImpact, option_registry};
use super::{CURRENT_SCHEMA_VERSION, EffectiveSettings};

/// JSON snapshot written with launch metadata and parity capture metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsSnapshot {
    /// Snapshot schema version (matches the config schema version).
    pub schema_version: u32,
    /// Active profile name.
    pub profile: String,
    /// Absolute config path shown by the launcher.
    pub config_path: String,
    /// Lowercase hex SHA-256 of the config file bytes (empty-string hash when
    /// the file is absent).
    pub config_sha256: String,
    /// Full resolved settings including `[qol]` and profile/CLI overrides.
    pub effective: EffectiveSettings,
    /// Non-default parity-affecting entries as `key=value`, sorted by registry
    /// order. Empty means parity-safe.
    pub parity_affecting: Vec<String>,
}

impl SettingsSnapshot {
    /// Build a snapshot from resolved settings and config identity.
    pub fn new(effective: EffectiveSettings, config_path: &str, config_sha256: String) -> Self {
        let parity_affecting = active_parity_affecting(&effective);
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            profile: effective.profile.clone(),
            config_path: config_path.to_owned(),
            config_sha256,
            effective,
            parity_affecting,
        }
    }

    /// True when no parity-affecting option differs from its default.
    pub fn parity_ok(&self) -> bool {
        self.parity_affecting.is_empty()
    }
}

/// Return all non-default parity-affecting entries for the effective settings.
pub fn active_parity_affecting(effective: &EffectiveSettings) -> Vec<String> {
    let mut active = Vec::new();
    for meta in option_registry() {
        if !meta.parity_affecting {
            continue;
        }
        let value = effective_option_value(effective, meta.key).unwrap_or_default();
        if value != meta.default_value {
            active.push(format!("{}={value}", meta.key));
        }
    }
    active
}

/// Render one registered option's effective value as a stable string.
pub fn effective_option_value(effective: &EffectiveSettings, key: &str) -> Option<String> {
    Some(match key {
        "render.backend" => effective.render.backend.as_str().to_owned(),
        "render.output" => effective.render.output.as_str().to_owned(),
        "render.width" => effective.render.width.to_string(),
        "render.height" => effective.render.height.to_string(),
        "display.mode" => effective.display.mode.as_str().to_owned(),
        "display.width" => effective.display.width.to_string(),
        "display.height" => effective.display.height.to_string(),
        "display.keep_aspect" => effective.display.keep_aspect.to_string(),
        "display.integer_scale" => effective.display.integer_scale.to_string(),
        "display.sharp_bilinear" => effective.display.sharp_bilinear.to_string(),
        "display.vsync" => effective.display.vsync.to_string(),
        "display.frame_limit" => effective.display.frame_limit.to_string(),
        "display.window_persist" => effective.display.window_persist.to_string(),
        "qol.key_rebinding" => effective.qol.key_rebinding.to_string(),
        "qol.mouse_sensitivity" => effective.qol.mouse_sensitivity.to_string(),
        "qol.invert_x" => effective.qol.invert_x.to_string(),
        "qol.invert_y" => effective.qol.invert_y.to_string(),
        "qol.pointer_capture" => effective.qol.pointer_capture.to_string(),
        "qol.dialogue_log" => effective.qol.dialogue_log.to_string(),
        "qol.number_choices" => effective.qol.number_choices.to_string(),
        "qol.subtitle_contrast" => effective.qol.subtitle_contrast.as_str().to_owned(),
        "qol.inventory_sort" => effective.qol.inventory_sort.as_str().to_owned(),
        "qol.inventory_filter" => effective.qol.inventory_filter.to_string(),
        "qol.item_tooltips" => effective.qol.item_tooltips.to_string(),
        "qol.ui_text_scale" => effective.qol.ui_text_scale.to_string(),
        "qol.ui_text_contrast" => effective.qol.ui_text_contrast.to_string(),
        "audio.mute_on_focus_loss" => effective.audio.mute_on_focus_loss.to_string(),
        "audio.music" => effective.audio.music.to_string(),
        "audio.sfx" => effective.audio.sfx.to_string(),
        "audio.voice" => effective.audio.voice.to_string(),
        "options.blood" => effective.options.blood.as_str().to_owned(),
        "options.effects" => effective.options.effects.as_str().to_owned(),
        "options.tooltips" => effective.options.tooltips.to_string(),
        "options.text_display" => effective.options.text_display.as_str().to_owned(),
        "options.always_run" => effective.options.always_run.to_string(),
        "save.atomic" => effective.save.atomic.to_string(),
        "save.backups" => effective.save.backups.to_string(),
        "save.quicksave" => effective.save.quicksave.to_string(),
        "language.current" => effective.language.current.as_str().to_owned(),
        _ => return None,
    })
}

/// True when the option's effective value equals its registry default.
pub fn option_is_default(effective: &EffectiveSettings, key: &str) -> bool {
    let Some(meta) = option_registry().iter().find(|meta| meta.key == key) else {
        return true;
    };
    effective_option_value(effective, key).as_deref() == Some(meta.default_value)
}

/// True when the option is both non-default and parity-affecting.
pub fn option_blocks_parity(effective: &EffectiveSettings, key: &str) -> bool {
    let Some(meta) = option_registry().iter().find(|meta| meta.key == key) else {
        return false;
    };
    meta.parity_affecting && !option_is_default(effective, key)
}

/// Short badge text for an option's parity impact, for example `"Low parity"`.
pub fn parity_badge(effective: &EffectiveSettings, key: &str) -> String {
    let Some(meta) = option_registry().iter().find(|meta| meta.key == key) else {
        return String::new();
    };
    let active = meta.parity_affecting && !option_is_default(effective, key);
    if active {
        format!("Blocks parity ({})", meta.parity_impact.as_str())
    } else if meta.parity_impact == ParityImpact::None {
        "No parity impact".to_owned()
    } else {
        format!("{} parity", meta.parity_impact.as_str())
    }
}
