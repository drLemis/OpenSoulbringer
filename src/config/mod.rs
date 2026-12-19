//! Shared, UI-free settings layer for the launcher and the engine.
//!
//! The config file is versioned TOML at `%APPDATA%\OpenSoulbringer\config.toml`
//! (or `--config <PATH>`, `OPENSOULBRINGER_CONFIG`, or `<exe_dir>\config.toml`
//! with `--portable`). Unknown keys and sections are preserved through flattened
//! tables so a config written by a newer build is not silently destroyed.
//!
//! Value precedence, lowest to highest:
//! 1. Built-in defaults.
//! 2. Base config file sections.
//! 3. `[profiles.<active>]` partial overrides.
//! 4. Environment (`SOULBRINGER_GAME_DIR` -> `data.root`; config path selection
//!    uses `OPENSOULBRINGER_CONFIG`).
//! 5. CLI flags and `--set <dotted.key>=<value>` overrides.
//!
//! This module has no UI or GPU dependencies. Both `opensoulbringer` and
//! `opensoulbringer-launcher` use it. See `docs/notes/launcher-design.md` and
//! `docs/notes/launcher-implementation.md`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod error;
pub mod paths;
pub mod registry;
pub mod root;
pub mod snapshot;

pub use error::ConfigError;
pub use paths::{
    ConfigEnv, ConfigPathSource, ResolvedConfigPath, default_config_root, default_log_root,
    launch_metadata_path, lexical_absolute, resolve_config_path, sha256_file_or_empty, sha256_hex,
    write_atomic_bytes,
};
pub use registry::{OptionMeta, ParityImpact, option_meta, option_registry, options_in_section};
pub use root::{
    Check, CheckState, FlagsReference, InstallFlavor, ResolvedRoot, RootError, SoulOptReference,
    ValidationReport, normalize_root, read_flags_reference, read_soul_opt_reference, validate_root,
};
pub use snapshot::{
    SettingsSnapshot, active_parity_affecting, effective_option_value, option_blocks_parity,
    option_is_default, parity_badge,
};

pub use crate::renderer::MAX_DIMENSION;

/// Current config schema version.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;
/// Name of the always-present profile.
pub const DEFAULT_PROFILE: &str = "default";

fn default_profile_name() -> String {
    DEFAULT_PROFILE.to_owned()
}
/// Maximum number of remembered recent game roots.
pub const MAX_RECENT_ROOTS: usize = 8;
/// Maximum profile name length in ASCII characters.
pub const MAX_PROFILE_NAME_LEN: usize = 32;

/// Renderer backend preference in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BackendSetting {
    /// Try the platform default backend: Direct3D 12 then Vulkan on Windows,
    /// Metal on macOS, and Vulkan on Linux.
    #[default]
    Auto,
    /// Require Direct3D 12.
    #[serde(rename = "d3d12")]
    D3D12,
    /// Require Vulkan.
    Vulkan,
    /// Require Metal.
    Metal,
}

impl BackendSetting {
    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::D3D12 => "d3d12",
            Self::Vulkan => "vulkan",
            Self::Metal => "metal",
        }
    }

    /// Parse a case-insensitive name used by CLI/set overrides.
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "d3d12" => Some(Self::D3D12),
            "vulkan" => Some(Self::Vulkan),
            "metal" => Some(Self::Metal),
            _ => None,
        }
    }

    /// Map to the renderer backend preference.
    pub const fn to_renderer(self) -> crate::renderer::BackendPreference {
        match self {
            Self::Auto => crate::renderer::BackendPreference::Auto,
            Self::D3D12 => crate::renderer::BackendPreference::D3D12,
            Self::Vulkan => crate::renderer::BackendPreference::Vulkan,
            Self::Metal => crate::renderer::BackendPreference::Metal,
        }
    }
}

/// Renderer output mode in TOML. Config default is `windowed` for normal play;
/// `RenderConfig::default()` remains `Headless` for tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OutputSetting {
    /// Offscreen rendering with CPU readback only.
    Headless,
    /// Windowed game presentation.
    #[default]
    Windowed,
}

impl OutputSetting {
    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Headless => "headless",
            Self::Windowed => "windowed",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "headless" => Some(Self::Headless),
            "windowed" => Some(Self::Windowed),
            _ => None,
        }
    }

    /// Map to the renderer output mode.
    pub const fn to_renderer(self) -> crate::renderer::OutputMode {
        match self {
            Self::Headless => crate::renderer::OutputMode::Headless,
            Self::Windowed => crate::renderer::OutputMode::Windowed,
        }
    }
}

/// Window mode in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    /// Normal resizable window.
    #[default]
    Windowed,
    /// Borderless desktop-sized window.
    Borderless,
    /// Fullscreen (never exclusive by default in adapters).
    Fullscreen,
}

impl DisplayMode {
    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Windowed => "windowed",
            Self::Borderless => "borderless",
            Self::Fullscreen => "fullscreen",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "windowed" => Some(Self::Windowed),
            "borderless" => Some(Self::Borderless),
            "fullscreen" => Some(Self::Fullscreen),
            _ => None,
        }
    }
}

/// Language selector in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum LanguageSetting {
    /// Follow `data\lang.dat` without writing it.
    #[default]
    Auto,
    /// English.
    English,
    /// Dutch.
    Dutch,
    /// French.
    French,
    /// German.
    German,
    /// Italian.
    Italian,
    /// Spanish.
    Spanish,
}

impl LanguageSetting {
    /// All values in stable order.
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::English,
        Self::Dutch,
        Self::French,
        Self::German,
        Self::Italian,
        Self::Spanish,
    ];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::English => "english",
            Self::Dutch => "dutch",
            Self::French => "french",
            Self::German => "german",
            Self::Italian => "italian",
            Self::Spanish => "spanish",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

/// Dialogue subtitle contrast QoL setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleContrast {
    /// Original text draw path.
    #[default]
    Original,
    /// Add an outline/shadow.
    Outline,
    /// Add a dark backing box.
    Backing,
}

impl SubtitleContrast {
    /// All values in stable order.
    pub const ALL: [Self; 3] = [Self::Original, Self::Outline, Self::Backing];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Outline => "outline",
            Self::Backing => "backing",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

/// Inventory view-only sorting QoL setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum InventorySort {
    /// Original slot order.
    #[default]
    Original,
    /// Sort by item name in the view only.
    Name,
    /// Sort by item category in the view only.
    Category,
}

impl InventorySort {
    /// All values in stable order.
    pub const ALL: [Self; 3] = [Self::Original, Self::Name, Self::Category];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Name => "name",
            Self::Category => "category",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

/// Blood effect setting from the original in-game Options screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BloodSetting {
    /// Full blood and limb effects.
    Gore,
    /// Reduced blood and no limb removal (original default).
    #[default]
    Normal,
    /// No blood; hit effects remain.
    Off,
}

impl BloodSetting {
    /// All values in manual order.
    pub const ALL: [Self; 3] = [Self::Gore, Self::Normal, Self::Off];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Gore => "gore",
            Self::Normal => "normal",
            Self::Off => "off",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

/// Visual effect density setting from the original in-game Options screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EffectsSetting {
    /// Highest effect density.
    High,
    /// Default effect density (original default).
    #[default]
    Normal,
    /// Reduced effect density.
    Low,
}

impl EffectsSetting {
    /// All values in manual order.
    pub const ALL: [Self; 3] = [Self::High, Self::Normal, Self::Low];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Normal => "normal",
            Self::Low => "low",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

/// Dialogue text timing setting from the original in-game Options screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TextDisplaySetting {
    /// Fast text advance.
    Fast,
    /// Text follows the default speech duration (original default).
    #[default]
    Medium,
    /// Longer text display.
    Slow,
    /// Text remains until a click.
    Click,
}

impl TextDisplaySetting {
    /// All values in manual order.
    pub const ALL: [Self; 4] = [Self::Fast, Self::Medium, Self::Slow, Self::Click];

    /// Stable lowercase name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Medium => "medium",
            Self::Slow => "slow",
            Self::Click => "click",
        }
    }

    /// Parse a case-insensitive name.
    pub fn parse_name(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|item| item.as_str() == value.trim().to_ascii_lowercase())
    }
}

fn is_empty_map(map: &BTreeMap<String, toml::Value>) -> bool {
    map.is_empty()
}

/// `[data]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DataSection {
    /// Configured game root, or empty when unset.
    pub root: PathBuf,
    /// Recent game roots, most recent first, maximum 8.
    pub recent: Vec<PathBuf>,
    /// Unknown keys preserved for forward compatibility.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for DataSection {
    fn default() -> Self {
        Self {
            root: PathBuf::new(),
            recent: Vec::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// `[render]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderSection {
    /// Backend preference.
    pub backend: BackendSetting,
    /// Output mode.
    pub output: OutputSetting,
    /// Output frame width in pixels.
    pub width: u32,
    /// Output frame height in pixels.
    pub height: u32,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for RenderSection {
    fn default() -> Self {
        Self {
            backend: BackendSetting::Auto,
            output: OutputSetting::Windowed,
            width: crate::renderer::UI_CANVAS_WIDTH,
            height: crate::renderer::UI_CANVAS_HEIGHT,
            extra: BTreeMap::new(),
        }
    }
}

/// `[display]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySection {
    /// Window mode.
    pub mode: DisplayMode,
    /// Window client width in windowed mode.
    pub width: u32,
    /// Window client height in windowed mode.
    pub height: u32,
    /// Letterbox the 640x480 canvas instead of stretching (present pass QoL).
    pub keep_aspect: bool,
    /// Pixel-perfect integer scaling (present pass QoL).
    pub integer_scale: bool,
    /// Sharp-bilinear present filter (present pass QoL).
    pub sharp_bilinear: bool,
    /// Request FIFO presentation (default true).
    pub vsync: bool,
    /// Present frame limit; 0 keeps original uncapped pacing.
    pub frame_limit: u32,
    /// Restore last valid window position/size.
    pub window_persist: bool,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for DisplaySection {
    fn default() -> Self {
        Self {
            mode: DisplayMode::Windowed,
            width: crate::renderer::UI_CANVAS_WIDTH,
            height: crate::renderer::UI_CANVAS_HEIGHT,
            keep_aspect: false,
            integer_scale: false,
            sharp_bilinear: false,
            vsync: true,
            frame_limit: 0,
            window_persist: false,
            extra: BTreeMap::new(),
        }
    }
}

/// `[audio]` section.
///
/// Defaults are master 1.0, music 0.75, SFX 1.0, voice 0.75. The 75/100/75
/// values match the shipped `data\soul.opt` reference sliders without reading
/// or writing the original file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSection {
    /// Master gain `0.0..=1.0`.
    pub master: f32,
    /// Music gain `0.0..=1.0` (soul.opt default 75%).
    pub music: f32,
    /// Sound effects gain `0.0..=1.0` (soul.opt default 100%).
    pub sfx: f32,
    /// Speech gain `0.0..=1.0` (soul.opt default 75%).
    pub voice: f32,
    /// Mute audio while the game window is unfocused.
    pub mute_on_focus_loss: bool,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for AudioSection {
    fn default() -> Self {
        Self {
            master: 1.0,
            music: 0.75,
            sfx: 1.0,
            voice: 0.75,
            mute_on_focus_loss: false,
            extra: BTreeMap::new(),
        }
    }
}

/// `[save]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveSection {
    /// Save folder override; empty keeps original `<game>\data\save` layout.
    pub dir: PathBuf,
    /// Use temp-file + rename save writes (bytes unchanged).
    pub atomic: bool,
    /// Keep rolling `.bak` copies of replaced save files.
    pub backups: bool,
    /// Enable a dedicated QoL quicksave slot.
    pub quicksave: bool,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for SaveSection {
    fn default() -> Self {
        Self {
            dir: PathBuf::new(),
            atomic: true,
            backups: true,
            quicksave: false,
            extra: BTreeMap::new(),
        }
    }
}

/// `[language]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LanguageSection {
    /// Current language selector.
    pub current: LanguageSetting,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for LanguageSection {
    fn default() -> Self {
        Self {
            current: LanguageSetting::Auto,
            extra: BTreeMap::new(),
        }
    }
}

/// `[qol]` section. Every option defaults to original behavior.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QolSection {
    /// Allow rebinding actions away from original keys.
    pub key_rebinding: bool,
    /// Relative mouse sensitivity multiplier.
    pub mouse_sensitivity: f32,
    /// Invert horizontal relative mouse motion.
    pub invert_x: bool,
    /// Invert vertical relative mouse motion.
    pub invert_y: bool,
    /// Confine/hide cursor only while focused and dragging camera.
    pub pointer_capture: bool,
    /// In-memory dialogue history overlay.
    pub dialogue_log: bool,
    /// Numbered dialogue choices with keyboard selection.
    pub number_choices: bool,
    /// Dialogue text contrast treatment.
    pub subtitle_contrast: SubtitleContrast,
    /// View-only inventory sorting.
    pub inventory_sort: InventorySort,
    /// View-only inventory filtering.
    pub inventory_filter: bool,
    /// Verified-field item comparison tooltips.
    pub item_tooltips: bool,
    /// Global opt-in UI text scale (`1.0..=2.0`, default `1.0`).
    pub ui_text_scale: f32,
    /// Opt-in global UI text contrast treatment (outline/shadow/tint).
    pub ui_text_contrast: bool,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for QolSection {
    fn default() -> Self {
        Self {
            key_rebinding: false,
            mouse_sensitivity: 1.0,
            invert_x: false,
            invert_y: false,
            pointer_capture: false,
            dialogue_log: false,
            number_choices: false,
            subtitle_contrast: SubtitleContrast::Original,
            inventory_sort: InventorySort::Original,
            inventory_filter: false,
            item_tooltips: false,
            ui_text_scale: 1.0,
            ui_text_contrast: false,
            extra: BTreeMap::new(),
        }
    }
}

/// Partial `[profiles.<name>.data]` override. `recent` is not overridable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DataOverride {
    /// Root override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<PathBuf>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.render]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RenderOverride {
    /// Backend override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<BackendSetting>,
    /// Output mode override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputSetting>,
    /// Width override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.display]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DisplayOverride {
    /// Window mode override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<DisplayMode>,
    /// Window width override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Window height override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// Aspect-preserve override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_aspect: Option<bool>,
    /// Integer-scale override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integer_scale: Option<bool>,
    /// Sharp-bilinear override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharp_bilinear: Option<bool>,
    /// VSync override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vsync: Option<bool>,
    /// Frame-limit override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_limit: Option<u32>,
    /// Window-persist override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_persist: Option<bool>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.audio]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioOverride {
    /// Master override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub master: Option<f32>,
    /// Music override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music: Option<f32>,
    /// SFX override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sfx: Option<f32>,
    /// Voice override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<f32>,
    /// Focus-loss mute override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mute_on_focus_loss: Option<bool>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// `[options]` section for the original in-game Options controls.
///
/// Audio gains for the Music, Sfx, and Speech sliders live in `[audio]`
/// (`music`, `sfx`, `voice`). Defaults preserve original behavior.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OptionsSection {
    /// Blood effect setting (default `normal`).
    pub blood: BloodSetting,
    /// Visual effect density (default `normal`).
    pub effects: EffectsSetting,
    /// Interface tooltips enabled (default `true`).
    pub tooltips: bool,
    /// Dialogue text timing (default `medium`).
    pub text_display: TextDisplaySetting,
    /// Run whenever possible without holding Shift or double-clicking (default `false`).
    pub always_run: bool,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for OptionsSection {
    fn default() -> Self {
        Self {
            blood: BloodSetting::Normal,
            effects: EffectsSetting::Normal,
            tooltips: true,
            text_display: TextDisplaySetting::Medium,
            always_run: false,
            extra: BTreeMap::new(),
        }
    }
}

/// Partial `[profiles.<name>.options]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionsOverride {
    /// Blood setting override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blood: Option<BloodSetting>,
    /// Effects setting override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<EffectsSetting>,
    /// Tooltips override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltips: Option<bool>,
    /// Text display override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_display: Option<TextDisplaySetting>,
    /// Always-run override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_run: Option<bool>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.save]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SaveOverride {
    /// Save directory override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<PathBuf>,
    /// Atomic-write override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atomic: Option<bool>,
    /// Backup override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backups: Option<bool>,
    /// Quicksave override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quicksave: Option<bool>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.language]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LanguageOverride {
    /// Language selector override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<LanguageSetting>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial `[profiles.<name>.qol]` override.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct QolOverride {
    /// Key rebinding override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_rebinding: Option<bool>,
    /// Mouse sensitivity override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mouse_sensitivity: Option<f32>,
    /// Invert-X override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invert_x: Option<bool>,
    /// Invert-Y override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invert_y: Option<bool>,
    /// Pointer capture override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pointer_capture: Option<bool>,
    /// Dialogue log override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialogue_log: Option<bool>,
    /// Numbered choices override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_choices: Option<bool>,
    /// Subtitle contrast override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_contrast: Option<SubtitleContrast>,
    /// Inventory sort override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_sort: Option<InventorySort>,
    /// Inventory filter override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inventory_filter: Option<bool>,
    /// Item tooltips override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_tooltips: Option<bool>,
    /// Global UI text scale override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_text_scale: Option<f32>,
    /// Global UI text contrast override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_text_contrast: Option<bool>,
    /// Unknown keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Partial override table for `[profiles.<name>]`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Partial data section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<DataOverride>,
    /// Partial render section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub render: Option<RenderOverride>,
    /// Partial display section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<DisplayOverride>,
    /// Partial audio section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioOverride>,
    /// Partial save section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveOverride>,
    /// Partial language section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<LanguageOverride>,
    /// Partial qol section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qol: Option<QolOverride>,
    /// Partial options section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<OptionsOverride>,
    /// Unknown profile keys preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

/// Root config document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// Schema version (currently 1).
    pub schema_version: u32,
    /// Active profile name.
    #[serde(default = "default_profile_name")]
    pub profile: String,
    /// `[data]` section.
    #[serde(default)]
    pub data: DataSection,
    /// `[render]` section.
    #[serde(default)]
    pub render: RenderSection,
    /// `[display]` section.
    #[serde(default)]
    pub display: DisplaySection,
    /// `[audio]` section.
    #[serde(default)]
    pub audio: AudioSection,
    /// `[save]` section.
    #[serde(default)]
    pub save: SaveSection,
    /// `[language]` section.
    #[serde(default)]
    pub language: LanguageSection,
    /// `[qol]` section.
    #[serde(default)]
    pub qol: QolSection,
    /// `[options]` section (original in-game Options controls).
    #[serde(default)]
    pub options: OptionsSection,
    /// Optional partial profile overrides.
    #[serde(default)]
    pub profiles: BTreeMap<String, Profile>,
    /// Unknown top-level keys/sections preserved.
    #[serde(flatten, skip_serializing_if = "is_empty_map")]
    pub extra: BTreeMap<String, toml::Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            profile: DEFAULT_PROFILE.to_owned(),
            data: DataSection::default(),
            render: RenderSection::default(),
            display: DisplaySection::default(),
            audio: AudioSection::default(),
            save: SaveSection::default(),
            language: LanguageSection::default(),
            qol: QolSection::default(),
            options: OptionsSection::default(),
            profiles: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// Flattened settings after profiles, environment, and CLI are applied.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectiveSettings {
    /// Schema version.
    pub schema_version: u32,
    /// Active profile name.
    pub profile: String,
    /// Effective data section.
    pub data: DataSection,
    /// Effective render section.
    pub render: RenderSection,
    /// Effective display section.
    pub display: DisplaySection,
    /// Effective audio section.
    pub audio: AudioSection,
    /// Effective save section.
    pub save: SaveSection,
    /// Effective language section.
    pub language: LanguageSection,
    /// Effective qol section.
    pub qol: QolSection,
    /// Effective options section.
    pub options: OptionsSection,
}

impl EffectiveSettings {
    /// Validate scalar ranges with a source label.
    pub fn validate_with_source(&self, source: &str) -> Result<(), ConfigError> {
        validate_dimension(source, "render.width", self.render.width)?;
        validate_dimension(source, "render.height", self.render.height)?;
        validate_dimension(source, "display.width", self.display.width)?;
        validate_dimension(source, "display.height", self.display.height)?;
        if self.display.frame_limit > 1000 {
            return Err(ConfigError::validation(
                source,
                "display.frame_limit",
                format!("expected 0..=1000, found {}", self.display.frame_limit),
            ));
        }
        validate_volume(source, "audio.master", self.audio.master)?;
        validate_volume(source, "audio.music", self.audio.music)?;
        validate_volume(source, "audio.sfx", self.audio.sfx)?;
        validate_volume(source, "audio.voice", self.audio.voice)?;
        if !self.qol.mouse_sensitivity.is_finite()
            || !(0.1..=10.0).contains(&self.qol.mouse_sensitivity)
        {
            return Err(ConfigError::validation(
                source,
                "qol.mouse_sensitivity",
                format!(
                    "expected a finite value in 0.1..=10.0, found {}",
                    self.qol.mouse_sensitivity
                ),
            ));
        }
        if !self.qol.ui_text_scale.is_finite() || !(1.0..=2.0).contains(&self.qol.ui_text_scale) {
            return Err(ConfigError::validation(
                source,
                "qol.ui_text_scale",
                format!(
                    "expected a finite value in 1.0..=2.0, found {}",
                    self.qol.ui_text_scale
                ),
            ));
        }
        Ok(())
    }

    /// Active non-default parity-affecting entries as `key=value`.
    pub fn parity_affecting(&self) -> Vec<String> {
        active_parity_affecting(self)
    }

    /// True when no parity-affecting option differs from default.
    pub fn parity_ok(&self) -> bool {
        self.parity_affecting().is_empty()
    }

    /// Convert to the renderer's configuration type.
    pub fn to_render_config(&self) -> Result<crate::renderer::RenderConfig, ConfigError> {
        let config = crate::renderer::RenderConfig {
            backend: self.render.backend.to_renderer(),
            output: self.render.output.to_renderer(),
            width: self.render.width,
            height: self.render.height,
        };
        config
            .validate()
            .map_err(|error| ConfigError::validation("render", "render", error.to_string()))?;
        Ok(config)
    }

    /// Convert the audio section to `AudioVolumes`, sanitized to `0.0..=1.0`.
    pub fn to_audio_volumes(&self) -> crate::audio::AudioVolumes {
        crate::audio::AudioVolumes {
            master: self.audio.master,
            music: self.audio.music,
            sfx: self.audio.sfx,
            voice: self.audio.voice,
        }
        .sanitized()
    }

    /// Config document with effective values and no profile tables.
    pub fn to_config(&self) -> Config {
        Config {
            schema_version: CURRENT_SCHEMA_VERSION,
            profile: self.profile.clone(),
            data: self.data.clone(),
            render: self.render.clone(),
            display: self.display.clone(),
            audio: self.audio.clone(),
            save: self.save.clone(),
            language: self.language.clone(),
            qol: self.qol.clone(),
            options: self.options.clone(),
            profiles: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

/// Loaded config parse result with migration/rewrite metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedConfig {
    /// Parsed config document (with schema_version filled in when missing).
    pub config: Config,
    /// True when the config file existed on disk.
    pub exists: bool,
    /// Version found before migration, or `None` when schema_version was missing.
    pub found_schema_version: Option<u32>,
    /// True when `schema_version` was absent and treated as version 1.
    pub missing_schema_version: bool,
    /// Source version when an older schema was migrated.
    pub migrated_from: Option<u32>,
    /// True when the launcher should rewrite the file (missing version or
    /// migration).
    pub needs_rewrite: bool,
    /// Non-fatal warnings for display/launch metadata.
    pub warnings: Vec<String>,
}

impl LoadedConfig {
    /// Defaults for an absent config file.
    pub fn missing() -> Self {
        Self {
            config: Config::default(),
            exists: false,
            found_schema_version: Some(CURRENT_SCHEMA_VERSION),
            missing_schema_version: false,
            migrated_from: None,
            needs_rewrite: false,
            warnings: Vec::new(),
        }
    }

    /// Save with migration backups (`config.toml.v<N>.bak`) before rewriting.
    pub fn save_migrated(&self, path: &Path) -> Result<SaveReport, ConfigError> {
        if self.needs_rewrite || self.migrated_from.is_some() {
            if let Ok(bytes) = fs::read(path) {
                let version = self
                    .migrated_from
                    .or(self.found_schema_version)
                    .unwrap_or(1)
                    .max(1);
                let backup = with_file_name_suffix(path, &format!(".v{version}.bak"));
                write_atomic_bytes(&backup, &bytes)?;
            }
        }
        self.config.save_file(path, &SaveOptions::default())
    }
}

/// Options for [`Config::save_file`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveOptions {
    /// Copy the previous valid file to `config.toml.bak` before replacing it.
    pub backup: bool,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self { backup: true }
    }
}

/// Result of a config save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveReport {
    /// Written config path.
    pub path: PathBuf,
    /// Backup path when a previous valid config was copied aside.
    pub backup: Option<PathBuf>,
    /// Number of bytes written.
    pub bytes_written: usize,
}

fn with_file_name_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(name),
        _ => PathBuf::from(name),
    }
}

/// Validate a profile name (1-32 ASCII letters, digits, `_`, or `-`).
pub fn validate_profile_name(name: &str) -> Result<(), ConfigError> {
    let length = name.len();
    if length == 0 || length > MAX_PROFILE_NAME_LEN {
        return Err(ConfigError::InvalidProfileName {
            name: name.to_owned(),
            message: format!("expected 1..={MAX_PROFILE_NAME_LEN} characters"),
        });
    }
    if !name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    {
        return Err(ConfigError::InvalidProfileName {
            name: name.to_owned(),
            message: "only ASCII letters, digits, '_', and '-' are allowed".to_owned(),
        });
    }
    Ok(())
}

fn validate_dimension(source: &str, key: &str, value: u32) -> Result<(), ConfigError> {
    if value == 0 || value > MAX_DIMENSION {
        return Err(ConfigError::validation(
            source,
            key,
            format!("expected 1..={MAX_DIMENSION}, found {value}"),
        ));
    }
    Ok(())
}

fn validate_volume(source: &str, key: &str, value: f32) -> Result<(), ConfigError> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(ConfigError::validation(
            source,
            key,
            format!("expected a finite value in 0.0..=1.0, found {value}"),
        ));
    }
    Ok(())
}

impl Config {
    /// Source label used in validation errors for this document.
    fn source_label(path: Option<&Path>) -> String {
        match path {
            Some(path) => format!("config '{}'", path.display()),
            None => "config".to_owned(),
        }
    }

    /// Parse a TOML config string.
    pub fn parse_toml(text: &str) -> Result<LoadedConfig, ConfigError> {
        parse_toml_at(text, None)
    }

    /// Load a config file; a missing file returns [`LoadedConfig::missing`].
    pub fn load_file(path: &Path) -> Result<LoadedConfig, ConfigError> {
        match fs::read(path) {
            Ok(bytes) => {
                let text = String::from_utf8(bytes).map_err(|error| ConfigError::Parse {
                    path: Some(path.to_path_buf()),
                    message: format!("config is not valid UTF-8: {error}"),
                })?;
                let mut loaded = parse_toml_at(&text, Some(path))?;
                loaded.exists = true;
                Ok(loaded)
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(LoadedConfig::missing())
            }
            Err(error) => Err(ConfigError::io(path, error.to_string())),
        }
    }

    /// Serialize to pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, ConfigError> {
        toml::to_string_pretty(self).map_err(|error| ConfigError::Parse {
            path: None,
            message: format!("cannot serialize config: {error}"),
        })
    }

    /// Validate schema version, profile names, active profile existence, and
    /// scalar ranges for the base config and every profile.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.validate_with_source("config")
    }

    /// Validate with an error source label.
    pub fn validate_with_source(&self, source: &str) -> Result<(), ConfigError> {
        if self.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ConfigError::validation(
                source,
                "schema_version",
                format!(
                    "expected {CURRENT_SCHEMA_VERSION}, found {}",
                    self.schema_version
                ),
            ));
        }
        validate_profile_name(&self.profile)?;
        let base = self.base_effective();
        base.validate_with_source(source)?;
        for name in self.profiles.keys() {
            validate_profile_name(name)?;
            let effective = self.effective_for_profile(name)?;
            effective.validate_with_source(&format!("profile '{name}'"))?;
        }
        if self.profile != DEFAULT_PROFILE && !self.profiles.contains_key(&self.profile) {
            return Err(ConfigError::UnknownProfile {
                profile: self.profile.clone(),
                available: self.available_profiles(),
            });
        }
        Ok(())
    }

    fn base_effective(&self) -> EffectiveSettings {
        EffectiveSettings {
            schema_version: self.schema_version,
            profile: self.profile.clone(),
            data: self.data.clone(),
            render: self.render.clone(),
            display: self.display.clone(),
            audio: self.audio.clone(),
            save: self.save.clone(),
            language: self.language.clone(),
            qol: self.qol.clone(),
            options: self.options.clone(),
        }
    }

    /// Available profile names, `default` first, then remaining names sorted.
    pub fn available_profiles(&self) -> Vec<String> {
        let mut names = vec![DEFAULT_PROFILE.to_owned()];
        for name in self.profiles.keys() {
            if name != DEFAULT_PROFILE {
                names.push(name.clone());
            }
        }
        names
    }

    /// Resolve the effective settings for one profile without env/CLI inputs.
    pub fn effective_for_profile(&self, profile: &str) -> Result<EffectiveSettings, ConfigError> {
        validate_profile_name(profile)?;
        if profile != DEFAULT_PROFILE && !self.profiles.contains_key(profile) {
            return Err(ConfigError::UnknownProfile {
                profile: profile.to_owned(),
                available: self.available_profiles(),
            });
        }
        let mut effective = self.base_effective();
        effective.profile = profile.to_owned();
        effective.schema_version = CURRENT_SCHEMA_VERSION;
        if let Some(overrides) = self.profiles.get(profile) {
            apply_profile(&mut effective, overrides);
        }
        Ok(effective)
    }

    /// Save the config atomically, optionally preserving a `.bak` copy of the
    /// previous valid file.
    pub fn save_file(&self, path: &Path, options: &SaveOptions) -> Result<SaveReport, ConfigError> {
        let mut backup_path = None;
        if options.backup {
            if let Ok(existing) = fs::read(path) {
                if let Ok(text) = std::str::from_utf8(&existing) {
                    if parse_toml_at(text, Some(path)).is_ok() {
                        let backup = with_file_name_suffix(path, ".bak");
                        write_atomic_bytes(&backup, &existing)?;
                        backup_path = Some(backup);
                    }
                }
            }
        }
        let text = self.to_toml_string()?;
        let bytes = text.into_bytes();
        self.validate()?;
        write_atomic_bytes(path, &bytes)?;
        Ok(SaveReport {
            path: path.to_path_buf(),
            backup: backup_path,
            bytes_written: bytes.len(),
        })
    }

    /// Resolve effective settings from config path selection, file, profile,
    /// environment, and CLI overrides.
    pub fn resolve(request: &ResolveRequest) -> Result<ResolvedConfig, ConfigError> {
        let resolved_path = resolve_config_path(
            request.cli.config.as_deref(),
            request.cli.portable,
            &request.env,
        )?;
        let loaded = Self::load_file(&resolved_path.path)?;
        if !loaded.exists && resolved_path.source.is_explicit() {
            return Err(ConfigError::MissingExplicitConfig {
                path: resolved_path.path.clone(),
            });
        }

        let active_profile = match request.cli.profile.as_deref() {
            Some(name) => {
                validate_profile_name(name)?;
                name.to_owned()
            }
            None => loaded.config.profile.clone(),
        };
        validate_profile_name(&active_profile)?;
        if active_profile != DEFAULT_PROFILE
            && !loaded.config.profiles.contains_key(&active_profile)
        {
            return Err(ConfigError::UnknownProfile {
                profile: active_profile,
                available: loaded.config.available_profiles(),
            });
        }

        let mut effective = loaded.config.effective_for_profile(&active_profile)?;

        if let Some(game_dir) = request
            .env
            .game_dir
            .as_deref()
            .filter(|path| !path.as_os_str().is_empty())
        {
            effective.data.root = game_dir.to_path_buf();
        }

        for (key, value) in &request.cli.sets {
            apply_set(&mut effective, key, value)?;
        }
        apply_cli_overrides(&mut effective, &request.cli)?;
        effective.validate_with_source("resolved settings")?;

        if request.cli.parity {
            let active = active_parity_affecting(&effective);
            if !active.is_empty() {
                return Err(ConfigError::ParityBlocked { active });
            }
        }

        let parity_affecting = active_parity_affecting(&effective);
        let config_sha256 = if loaded.exists {
            sha256_file_or_empty(&resolved_path.path)
        } else {
            sha256_hex(&[])
        };
        Ok(ResolvedConfig {
            effective,
            base_config: loaded.config,
            config_path: resolved_path,
            config_exists: loaded.exists,
            config_sha256,
            found_schema_version: loaded.found_schema_version,
            missing_schema_version: loaded.missing_schema_version,
            needs_rewrite: loaded.needs_rewrite,
            warnings: loaded.warnings,
            parity_affecting,
        })
    }

    /// Alias for [`Config::resolve`] usable by launcher and engine.
    pub fn load_effective(request: &ResolveRequest) -> Result<ResolvedConfig, ConfigError> {
        Self::resolve(request)
    }

    /// Commit differences between two effective snapshots into the base config
    /// (for `default` without a profile table) or the selected profile's
    /// partial overrides.
    pub fn commit_effective_changes(
        &mut self,
        profile: &str,
        previous: &EffectiveSettings,
        edited: &EffectiveSettings,
    ) -> Result<(), ConfigError> {
        validate_profile_name(profile)?;
        if profile != DEFAULT_PROFILE && !self.profiles.contains_key(profile) {
            return Err(ConfigError::UnknownProfile {
                profile: profile.to_owned(),
                available: self.available_profiles(),
            });
        }
        edited.validate_with_source("edited settings")?;

        let to_base = profile == DEFAULT_PROFILE && !self.profiles.contains_key(DEFAULT_PROFILE);
        if to_base {
            commit_sections_base(self, previous, edited);
        } else {
            let entry = self
                .profiles
                .entry(profile.to_owned())
                .or_insert_with(Profile::default);
            commit_sections_profile(entry, previous, edited);
        }
        Ok(())
    }
}

/// Resolve wrapper with the same behavior as [`Config::resolve`].
pub fn resolve(request: &ResolveRequest) -> Result<ResolvedConfig, ConfigError> {
    Config::resolve(request)
}

fn apply_profile(effective: &mut EffectiveSettings, profile: &Profile) {
    if let Some(data) = &profile.data {
        if let Some(root) = &data.root {
            effective.data.root = root.clone();
        }
    }
    if let Some(render) = &profile.render {
        if let Some(value) = render.backend {
            effective.render.backend = value;
        }
        if let Some(value) = render.output {
            effective.render.output = value;
        }
        if let Some(value) = render.width {
            effective.render.width = value;
        }
        if let Some(value) = render.height {
            effective.render.height = value;
        }
    }
    if let Some(display) = &profile.display {
        if let Some(value) = display.mode {
            effective.display.mode = value;
        }
        if let Some(value) = display.width {
            effective.display.width = value;
        }
        if let Some(value) = display.height {
            effective.display.height = value;
        }
        if let Some(value) = display.keep_aspect {
            effective.display.keep_aspect = value;
        }
        if let Some(value) = display.integer_scale {
            effective.display.integer_scale = value;
        }
        if let Some(value) = display.sharp_bilinear {
            effective.display.sharp_bilinear = value;
        }
        if let Some(value) = display.vsync {
            effective.display.vsync = value;
        }
        if let Some(value) = display.frame_limit {
            effective.display.frame_limit = value;
        }
        if let Some(value) = display.window_persist {
            effective.display.window_persist = value;
        }
    }
    if let Some(audio) = &profile.audio {
        if let Some(value) = audio.master {
            effective.audio.master = value;
        }
        if let Some(value) = audio.music {
            effective.audio.music = value;
        }
        if let Some(value) = audio.sfx {
            effective.audio.sfx = value;
        }
        if let Some(value) = audio.voice {
            effective.audio.voice = value;
        }
        if let Some(value) = audio.mute_on_focus_loss {
            effective.audio.mute_on_focus_loss = value;
        }
    }
    if let Some(save) = &profile.save {
        if let Some(value) = &save.dir {
            effective.save.dir = value.clone();
        }
        if let Some(value) = save.atomic {
            effective.save.atomic = value;
        }
        if let Some(value) = save.backups {
            effective.save.backups = value;
        }
        if let Some(value) = save.quicksave {
            effective.save.quicksave = value;
        }
    }
    if let Some(language) = &profile.language {
        if let Some(value) = language.current {
            effective.language.current = value;
        }
    }
    if let Some(qol) = &profile.qol {
        if let Some(value) = qol.key_rebinding {
            effective.qol.key_rebinding = value;
        }
        if let Some(value) = qol.mouse_sensitivity {
            effective.qol.mouse_sensitivity = value;
        }
        if let Some(value) = qol.invert_x {
            effective.qol.invert_x = value;
        }
        if let Some(value) = qol.invert_y {
            effective.qol.invert_y = value;
        }
        if let Some(value) = qol.pointer_capture {
            effective.qol.pointer_capture = value;
        }
        if let Some(value) = qol.dialogue_log {
            effective.qol.dialogue_log = value;
        }
        if let Some(value) = qol.number_choices {
            effective.qol.number_choices = value;
        }
        if let Some(value) = qol.subtitle_contrast {
            effective.qol.subtitle_contrast = value;
        }
        if let Some(value) = qol.inventory_sort {
            effective.qol.inventory_sort = value;
        }
        if let Some(value) = qol.inventory_filter {
            effective.qol.inventory_filter = value;
        }
        if let Some(value) = qol.item_tooltips {
            effective.qol.item_tooltips = value;
        }
        if let Some(value) = qol.ui_text_scale {
            effective.qol.ui_text_scale = value;
        }
        if let Some(value) = qol.ui_text_contrast {
            effective.qol.ui_text_contrast = value;
        }
    }
    if let Some(options) = &profile.options {
        if let Some(value) = options.blood {
            effective.options.blood = value;
        }
        if let Some(value) = options.effects {
            effective.options.effects = value;
        }
        if let Some(value) = options.tooltips {
            effective.options.tooltips = value;
        }
        if let Some(value) = options.text_display {
            effective.options.text_display = value;
        }
        if let Some(value) = options.always_run {
            effective.options.always_run = value;
        }
    }
}

fn parse_toml_at(text: &str, path: Option<&Path>) -> Result<LoadedConfig, ConfigError> {
    let mut value: toml::Value = toml::from_str(text).map_err(|error| ConfigError::Parse {
        path: path.map(Path::to_path_buf),
        message: error.to_string(),
    })?;
    let table = value.as_table_mut().ok_or_else(|| ConfigError::Parse {
        path: path.map(Path::to_path_buf),
        message: "top-level TOML value must be a table".to_owned(),
    })?;

    let mut warnings = Vec::new();
    let mut found_schema_version = None;
    let mut missing_schema_version = false;
    let mut migrated_from = None;
    let mut needs_rewrite = false;

    match table.get("schema_version") {
        None => {
            table.insert(
                "schema_version".to_owned(),
                toml::Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)),
            );
            missing_schema_version = true;
            needs_rewrite = true;
            warnings.push(
                "config schema_version is missing; treated as version 1 and marked for rewrite"
                    .to_owned(),
            );
        }
        Some(toml::Value::Integer(version)) => {
            let version = *version;
            if version > i64::from(CURRENT_SCHEMA_VERSION) {
                return Err(ConfigError::UnsupportedSchemaVersion {
                    path: path.map(Path::to_path_buf),
                    found: version,
                    supported: CURRENT_SCHEMA_VERSION,
                });
            }
            if version < 1 {
                return Err(ConfigError::validation(
                    Config::source_label(path),
                    "schema_version",
                    format!(
                        "unsupported schema_version {version}; expected {CURRENT_SCHEMA_VERSION}"
                    ),
                ));
            }
            found_schema_version = Some(version as u32);
            if version < i64::from(CURRENT_SCHEMA_VERSION) {
                let source = version as u32;
                let mut current = source;
                while current < CURRENT_SCHEMA_VERSION {
                    migrate_table(table, current, &mut warnings);
                    current += 1;
                }
                migrated_from = Some(source);
                needs_rewrite = true;
                table.insert(
                    "schema_version".to_owned(),
                    toml::Value::Integer(i64::from(CURRENT_SCHEMA_VERSION)),
                );
            }
        }
        Some(_) => {
            return Err(ConfigError::Parse {
                path: path.map(Path::to_path_buf),
                message: "schema_version must be an integer".to_owned(),
            });
        }
    }

    let config = Config::deserialize(value).map_err(|error| ConfigError::Parse {
        path: path.map(Path::to_path_buf),
        message: error.to_string(),
    })?;
    config.validate_with_source(&Config::source_label(path))?;
    Ok(LoadedConfig {
        config,
        exists: false,
        found_schema_version,
        missing_schema_version,
        migrated_from,
        needs_rewrite,
        warnings,
    })
}

fn migrate_table(table: &mut toml::Table, from_version: u32, warnings: &mut Vec<String>) {
    // Migration chain skeleton. Current version is 1, so no v0->v1 migration
    // is defined; future versions add `match from_version { ... }` arms here.
    warnings.push(format!(
        "config migrated from schema_version {from_version} to {}",
        CURRENT_SCHEMA_VERSION
    ));
    let _ = table;
}

/// Request inputs for [`Config::resolve`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ResolveRequest {
    /// CLI flags and `--set` overrides.
    pub cli: CliOverrides,
    /// Environment inputs (process env or test-supplied).
    pub env: ConfigEnv,
}

/// Typed CLI flags and `--set` overrides.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CliOverrides {
    /// `--config <PATH>`.
    pub config: Option<PathBuf>,
    /// `--portable`.
    pub portable: bool,
    /// `--profile <NAME>`.
    pub profile: Option<String>,
    /// `--data-root <DIR>`.
    pub data_root: Option<PathBuf>,
    /// `--backend <auto|d3d12|vulkan>`.
    pub backend: Option<BackendSetting>,
    /// `--headless`.
    pub headless: bool,
    /// `--windowed`.
    pub windowed: bool,
    /// `--width <N>`.
    pub width: Option<u32>,
    /// `--height <N>`.
    pub height: Option<u32>,
    /// `--save-dir <DIR>`.
    pub save_dir: Option<PathBuf>,
    /// `--language <auto|english|...>`.
    pub language: Option<LanguageSetting>,
    /// Repeatable `--set <key>=<value>` pairs applied before typed flags.
    pub sets: Vec<(String, String)>,
    /// `--parity` requires no active parity-affecting options.
    pub parity: bool,
}

fn apply_cli_overrides(
    effective: &mut EffectiveSettings,
    cli: &CliOverrides,
) -> Result<(), ConfigError> {
    if cli.headless && cli.windowed {
        return Err(ConfigError::validation(
            "cli",
            "render.output",
            "--headless and --windowed are mutually exclusive",
        ));
    }
    if let Some(root) = &cli.data_root {
        effective.data.root = root.clone();
    }
    if let Some(backend) = cli.backend {
        effective.render.backend = backend;
    }
    if cli.headless {
        effective.render.output = OutputSetting::Headless;
    }
    if cli.windowed {
        effective.render.output = OutputSetting::Windowed;
    }
    if let Some(width) = cli.width {
        validate_dimension("cli", "render.width", width)?;
        effective.render.width = width;
    }
    if let Some(height) = cli.height {
        validate_dimension("cli", "render.height", height)?;
        effective.render.height = height;
    }
    if let Some(save_dir) = &cli.save_dir {
        effective.save.dir = save_dir.clone();
    }
    if let Some(language) = cli.language {
        effective.language.current = language;
    }
    Ok(())
}

fn unquote(value: &str) -> &str {
    let trimmed = value.trim();
    if trimmed.len() >= 2 {
        let bytes = trimmed.as_bytes();
        if (bytes[0] == b'"' && bytes[trimmed.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[trimmed.len() - 1] == b'\'')
        {
            return &trimmed[1..trimmed.len() - 1];
        }
    }
    trimmed
}

fn set_error(key: &str, value: &str, message: impl Into<String>) -> ConfigError {
    ConfigError::InvalidSet {
        key: key.to_owned(),
        value: value.to_owned(),
        message: message.into(),
    }
}

fn parse_set_bool(key: &str, value: &str) -> Result<bool, ConfigError> {
    match unquote(value).to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(set_error(
            key,
            value,
            format!("expected true or false, found '{other}'"),
        )),
    }
}

fn parse_set_u32(key: &str, value: &str) -> Result<u32, ConfigError> {
    unquote(value)
        .parse::<u32>()
        .map_err(|_| set_error(key, value, "expected an unsigned integer"))
}

fn parse_set_f32(key: &str, value: &str) -> Result<f32, ConfigError> {
    let parsed = unquote(value)
        .parse::<f32>()
        .map_err(|_| set_error(key, value, "expected a number"))?;
    if !parsed.is_finite() {
        return Err(set_error(key, value, "expected a finite number"));
    }
    Ok(parsed)
}

fn parse_set_enum<T>(
    key: &str,
    value: &str,
    expected: &str,
    parser: fn(&str) -> Option<T>,
) -> Result<T, ConfigError> {
    parser(unquote(value))
        .ok_or_else(|| set_error(key, value, format!("expected one of: {expected}")))
}

/// Apply one `--set key=value` override to effective settings.
pub fn apply_set(
    effective: &mut EffectiveSettings,
    key: &str,
    value: &str,
) -> Result<(), ConfigError> {
    let key = key.trim();
    match key {
        "data.root" => {
            effective.data.root = PathBuf::from(unquote(value));
        }
        "render.backend" => {
            effective.render.backend = parse_set_enum(
                key,
                value,
                "auto, d3d12, vulkan, metal",
                BackendSetting::parse_name,
            )?;
        }
        "render.output" => {
            effective.render.output =
                parse_set_enum(key, value, "headless, windowed", OutputSetting::parse_name)?;
        }
        "render.width" => {
            let parsed = parse_set_u32(key, value)?;
            validate_dimension("cli --set", key, parsed)?;
            effective.render.width = parsed;
        }
        "render.height" => {
            let parsed = parse_set_u32(key, value)?;
            validate_dimension("cli --set", key, parsed)?;
            effective.render.height = parsed;
        }
        "display.mode" => {
            effective.display.mode = parse_set_enum(
                key,
                value,
                "windowed, borderless, fullscreen",
                DisplayMode::parse_name,
            )?;
        }
        "display.width" => {
            let parsed = parse_set_u32(key, value)?;
            validate_dimension("cli --set", key, parsed)?;
            effective.display.width = parsed;
        }
        "display.height" => {
            let parsed = parse_set_u32(key, value)?;
            validate_dimension("cli --set", key, parsed)?;
            effective.display.height = parsed;
        }
        "display.keep_aspect" => {
            effective.display.keep_aspect = parse_set_bool(key, value)?;
        }
        "display.integer_scale" => {
            effective.display.integer_scale = parse_set_bool(key, value)?;
        }
        "display.sharp_bilinear" => {
            effective.display.sharp_bilinear = parse_set_bool(key, value)?;
        }
        "display.vsync" => {
            effective.display.vsync = parse_set_bool(key, value)?;
        }
        "display.frame_limit" => {
            let parsed = parse_set_u32(key, value)?;
            if parsed > 1000 {
                return Err(set_error(key, value, "expected 0..=1000"));
            }
            effective.display.frame_limit = parsed;
        }
        "display.window_persist" => {
            effective.display.window_persist = parse_set_bool(key, value)?;
        }
        "audio.master" => {
            let parsed = parse_set_f32(key, value)?;
            validate_volume("cli --set", key, parsed)
                .map_err(|_| set_error(key, value, "expected 0.0..=1.0"))?;
            effective.audio.master = parsed;
        }
        "audio.music" => {
            let parsed = parse_set_f32(key, value)?;
            validate_volume("cli --set", key, parsed)
                .map_err(|_| set_error(key, value, "expected 0.0..=1.0"))?;
            effective.audio.music = parsed;
        }
        "audio.sfx" => {
            let parsed = parse_set_f32(key, value)?;
            validate_volume("cli --set", key, parsed)
                .map_err(|_| set_error(key, value, "expected 0.0..=1.0"))?;
            effective.audio.sfx = parsed;
        }
        "audio.voice" => {
            let parsed = parse_set_f32(key, value)?;
            validate_volume("cli --set", key, parsed)
                .map_err(|_| set_error(key, value, "expected 0.0..=1.0"))?;
            effective.audio.voice = parsed;
        }
        "audio.mute_on_focus_loss" => {
            effective.audio.mute_on_focus_loss = parse_set_bool(key, value)?;
        }
        "save.dir" => {
            effective.save.dir = PathBuf::from(unquote(value));
        }
        "save.atomic" => {
            effective.save.atomic = parse_set_bool(key, value)?;
        }
        "save.backups" => {
            effective.save.backups = parse_set_bool(key, value)?;
        }
        "save.quicksave" => {
            effective.save.quicksave = parse_set_bool(key, value)?;
        }
        "language.current" => {
            effective.language.current = parse_set_enum(
                key,
                value,
                "auto, english, dutch, french, german, italian, spanish",
                LanguageSetting::parse_name,
            )?;
        }
        "qol.key_rebinding" => {
            effective.qol.key_rebinding = parse_set_bool(key, value)?;
        }
        "qol.mouse_sensitivity" => {
            let parsed = parse_set_f32(key, value)?;
            if !(0.1..=10.0).contains(&parsed) {
                return Err(set_error(key, value, "expected 0.1..=10.0"));
            }
            effective.qol.mouse_sensitivity = parsed;
        }
        "qol.invert_x" => {
            effective.qol.invert_x = parse_set_bool(key, value)?;
        }
        "qol.invert_y" => {
            effective.qol.invert_y = parse_set_bool(key, value)?;
        }
        "qol.pointer_capture" => {
            effective.qol.pointer_capture = parse_set_bool(key, value)?;
        }
        "qol.dialogue_log" => {
            effective.qol.dialogue_log = parse_set_bool(key, value)?;
        }
        "qol.number_choices" => {
            effective.qol.number_choices = parse_set_bool(key, value)?;
        }
        "qol.subtitle_contrast" => {
            effective.qol.subtitle_contrast = parse_set_enum(
                key,
                value,
                "original, outline, backing",
                SubtitleContrast::parse_name,
            )?;
        }
        "qol.inventory_sort" => {
            effective.qol.inventory_sort = parse_set_enum(
                key,
                value,
                "original, name, category",
                InventorySort::parse_name,
            )?;
        }
        "qol.inventory_filter" => {
            effective.qol.inventory_filter = parse_set_bool(key, value)?;
        }
        "qol.item_tooltips" => {
            effective.qol.item_tooltips = parse_set_bool(key, value)?;
        }
        "qol.ui_text_scale" => {
            let parsed = parse_set_f32(key, value)?;
            if !(1.0..=2.0).contains(&parsed) {
                return Err(set_error(key, value, "expected 1.0..=2.0"));
            }
            effective.qol.ui_text_scale = parsed;
        }
        "qol.ui_text_contrast" => {
            effective.qol.ui_text_contrast = parse_set_bool(key, value)?;
        }
        "options.blood" => {
            effective.options.blood =
                parse_set_enum(key, value, "gore, normal, off", BloodSetting::parse_name)?;
        }
        "options.effects" => {
            effective.options.effects =
                parse_set_enum(key, value, "high, normal, low", EffectsSetting::parse_name)?;
        }
        "options.tooltips" => {
            effective.options.tooltips = parse_set_bool(key, value)?;
        }
        "options.text_display" => {
            effective.options.text_display = parse_set_enum(
                key,
                value,
                "fast, medium, slow, click",
                TextDisplaySetting::parse_name,
            )?;
        }
        "options.always_run" => {
            effective.options.always_run = parse_set_bool(key, value)?;
        }
        "data.recent" => {
            return Err(set_error(
                key,
                value,
                "data.recent is an array stored in the base config and is not supported via --set",
            ));
        }
        other => {
            return Err(set_error(other, value, "unknown setting key"));
        }
    }
    Ok(())
}

fn commit_sections_base(
    config: &mut Config,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.data.root != edited.data.root {
        config.data.root = edited.data.root.clone();
    }
    commit_render_base(&mut config.render, previous, edited);
    commit_display_base(&mut config.display, previous, edited);
    commit_audio_base(&mut config.audio, previous, edited);
    commit_save_base(&mut config.save, previous, edited);
    commit_language_base(&mut config.language, previous, edited);
    commit_qol_base(&mut config.qol, previous, edited);
    commit_options_base(&mut config.options, previous, edited);
}

fn commit_render_base(
    target: &mut RenderSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.render.backend != edited.render.backend {
        target.backend = edited.render.backend;
    }
    if previous.render.output != edited.render.output {
        target.output = edited.render.output;
    }
    if previous.render.width != edited.render.width {
        target.width = edited.render.width;
    }
    if previous.render.height != edited.render.height {
        target.height = edited.render.height;
    }
}

fn commit_display_base(
    target: &mut DisplaySection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.display.mode != edited.display.mode {
        target.mode = edited.display.mode;
    }
    if previous.display.width != edited.display.width {
        target.width = edited.display.width;
    }
    if previous.display.height != edited.display.height {
        target.height = edited.display.height;
    }
    if previous.display.keep_aspect != edited.display.keep_aspect {
        target.keep_aspect = edited.display.keep_aspect;
    }
    if previous.display.integer_scale != edited.display.integer_scale {
        target.integer_scale = edited.display.integer_scale;
    }
    if previous.display.sharp_bilinear != edited.display.sharp_bilinear {
        target.sharp_bilinear = edited.display.sharp_bilinear;
    }
    if previous.display.vsync != edited.display.vsync {
        target.vsync = edited.display.vsync;
    }
    if previous.display.frame_limit != edited.display.frame_limit {
        target.frame_limit = edited.display.frame_limit;
    }
    if previous.display.window_persist != edited.display.window_persist {
        target.window_persist = edited.display.window_persist;
    }
}

fn commit_audio_base(
    target: &mut AudioSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.audio.master != edited.audio.master {
        target.master = edited.audio.master;
    }
    if previous.audio.music != edited.audio.music {
        target.music = edited.audio.music;
    }
    if previous.audio.sfx != edited.audio.sfx {
        target.sfx = edited.audio.sfx;
    }
    if previous.audio.voice != edited.audio.voice {
        target.voice = edited.audio.voice;
    }
    if previous.audio.mute_on_focus_loss != edited.audio.mute_on_focus_loss {
        target.mute_on_focus_loss = edited.audio.mute_on_focus_loss;
    }
}

fn commit_save_base(
    target: &mut SaveSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.save.dir != edited.save.dir {
        target.dir = edited.save.dir.clone();
    }
    if previous.save.atomic != edited.save.atomic {
        target.atomic = edited.save.atomic;
    }
    if previous.save.backups != edited.save.backups {
        target.backups = edited.save.backups;
    }
    if previous.save.quicksave != edited.save.quicksave {
        target.quicksave = edited.save.quicksave;
    }
}

fn commit_language_base(
    target: &mut LanguageSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.language.current != edited.language.current {
        target.current = edited.language.current;
    }
}

fn commit_qol_base(
    target: &mut QolSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.qol.key_rebinding != edited.qol.key_rebinding {
        target.key_rebinding = edited.qol.key_rebinding;
    }
    if previous.qol.mouse_sensitivity != edited.qol.mouse_sensitivity {
        target.mouse_sensitivity = edited.qol.mouse_sensitivity;
    }
    if previous.qol.invert_x != edited.qol.invert_x {
        target.invert_x = edited.qol.invert_x;
    }
    if previous.qol.invert_y != edited.qol.invert_y {
        target.invert_y = edited.qol.invert_y;
    }
    if previous.qol.pointer_capture != edited.qol.pointer_capture {
        target.pointer_capture = edited.qol.pointer_capture;
    }
    if previous.qol.dialogue_log != edited.qol.dialogue_log {
        target.dialogue_log = edited.qol.dialogue_log;
    }
    if previous.qol.number_choices != edited.qol.number_choices {
        target.number_choices = edited.qol.number_choices;
    }
    if previous.qol.subtitle_contrast != edited.qol.subtitle_contrast {
        target.subtitle_contrast = edited.qol.subtitle_contrast;
    }
    if previous.qol.inventory_sort != edited.qol.inventory_sort {
        target.inventory_sort = edited.qol.inventory_sort;
    }
    if previous.qol.inventory_filter != edited.qol.inventory_filter {
        target.inventory_filter = edited.qol.inventory_filter;
    }
    if previous.qol.item_tooltips != edited.qol.item_tooltips {
        target.item_tooltips = edited.qol.item_tooltips;
    }
    if previous.qol.ui_text_scale != edited.qol.ui_text_scale {
        target.ui_text_scale = edited.qol.ui_text_scale;
    }
    if previous.qol.ui_text_contrast != edited.qol.ui_text_contrast {
        target.ui_text_contrast = edited.qol.ui_text_contrast;
    }
}

fn commit_options_base(
    target: &mut OptionsSection,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.options.blood != edited.options.blood {
        target.blood = edited.options.blood;
    }
    if previous.options.effects != edited.options.effects {
        target.effects = edited.options.effects;
    }
    if previous.options.tooltips != edited.options.tooltips {
        target.tooltips = edited.options.tooltips;
    }
    if previous.options.text_display != edited.options.text_display {
        target.text_display = edited.options.text_display;
    }
    if previous.options.always_run != edited.options.always_run {
        target.always_run = edited.options.always_run;
    }
}

fn commit_sections_profile(
    profile: &mut Profile,
    previous: &EffectiveSettings,
    edited: &EffectiveSettings,
) {
    if previous.data.root != edited.data.root {
        profile.data.get_or_insert_with(DataOverride::default).root =
            Some(edited.data.root.clone());
    }
    if previous.render.backend != edited.render.backend
        || previous.render.output != edited.render.output
        || previous.render.width != edited.render.width
        || previous.render.height != edited.render.height
    {
        let target = profile.render.get_or_insert_with(RenderOverride::default);
        if previous.render.backend != edited.render.backend {
            target.backend = Some(edited.render.backend);
        }
        if previous.render.output != edited.render.output {
            target.output = Some(edited.render.output);
        }
        if previous.render.width != edited.render.width {
            target.width = Some(edited.render.width);
        }
        if previous.render.height != edited.render.height {
            target.height = Some(edited.render.height);
        }
    }
    if previous.display != edited.display {
        let target = profile.display.get_or_insert_with(DisplayOverride::default);
        if previous.display.mode != edited.display.mode {
            target.mode = Some(edited.display.mode);
        }
        if previous.display.width != edited.display.width {
            target.width = Some(edited.display.width);
        }
        if previous.display.height != edited.display.height {
            target.height = Some(edited.display.height);
        }
        if previous.display.keep_aspect != edited.display.keep_aspect {
            target.keep_aspect = Some(edited.display.keep_aspect);
        }
        if previous.display.integer_scale != edited.display.integer_scale {
            target.integer_scale = Some(edited.display.integer_scale);
        }
        if previous.display.sharp_bilinear != edited.display.sharp_bilinear {
            target.sharp_bilinear = Some(edited.display.sharp_bilinear);
        }
        if previous.display.vsync != edited.display.vsync {
            target.vsync = Some(edited.display.vsync);
        }
        if previous.display.frame_limit != edited.display.frame_limit {
            target.frame_limit = Some(edited.display.frame_limit);
        }
        if previous.display.window_persist != edited.display.window_persist {
            target.window_persist = Some(edited.display.window_persist);
        }
    }
    if previous.audio != edited.audio {
        let target = profile.audio.get_or_insert_with(AudioOverride::default);
        if previous.audio.master != edited.audio.master {
            target.master = Some(edited.audio.master);
        }
        if previous.audio.music != edited.audio.music {
            target.music = Some(edited.audio.music);
        }
        if previous.audio.sfx != edited.audio.sfx {
            target.sfx = Some(edited.audio.sfx);
        }
        if previous.audio.voice != edited.audio.voice {
            target.voice = Some(edited.audio.voice);
        }
        if previous.audio.mute_on_focus_loss != edited.audio.mute_on_focus_loss {
            target.mute_on_focus_loss = Some(edited.audio.mute_on_focus_loss);
        }
    }
    if previous.save != edited.save {
        let target = profile.save.get_or_insert_with(SaveOverride::default);
        if previous.save.dir != edited.save.dir {
            target.dir = Some(edited.save.dir.clone());
        }
        if previous.save.atomic != edited.save.atomic {
            target.atomic = Some(edited.save.atomic);
        }
        if previous.save.backups != edited.save.backups {
            target.backups = Some(edited.save.backups);
        }
        if previous.save.quicksave != edited.save.quicksave {
            target.quicksave = Some(edited.save.quicksave);
        }
    }
    if previous.language.current != edited.language.current {
        profile
            .language
            .get_or_insert_with(LanguageOverride::default)
            .current = Some(edited.language.current);
    }
    if previous.qol != edited.qol {
        let target = profile.qol.get_or_insert_with(QolOverride::default);
        if previous.qol.key_rebinding != edited.qol.key_rebinding {
            target.key_rebinding = Some(edited.qol.key_rebinding);
        }
        if previous.qol.mouse_sensitivity != edited.qol.mouse_sensitivity {
            target.mouse_sensitivity = Some(edited.qol.mouse_sensitivity);
        }
        if previous.qol.invert_x != edited.qol.invert_x {
            target.invert_x = Some(edited.qol.invert_x);
        }
        if previous.qol.invert_y != edited.qol.invert_y {
            target.invert_y = Some(edited.qol.invert_y);
        }
        if previous.qol.pointer_capture != edited.qol.pointer_capture {
            target.pointer_capture = Some(edited.qol.pointer_capture);
        }
        if previous.qol.dialogue_log != edited.qol.dialogue_log {
            target.dialogue_log = Some(edited.qol.dialogue_log);
        }
        if previous.qol.number_choices != edited.qol.number_choices {
            target.number_choices = Some(edited.qol.number_choices);
        }
        if previous.qol.subtitle_contrast != edited.qol.subtitle_contrast {
            target.subtitle_contrast = Some(edited.qol.subtitle_contrast);
        }
        if previous.qol.inventory_sort != edited.qol.inventory_sort {
            target.inventory_sort = Some(edited.qol.inventory_sort);
        }
        if previous.qol.inventory_filter != edited.qol.inventory_filter {
            target.inventory_filter = Some(edited.qol.inventory_filter);
        }
        if previous.qol.item_tooltips != edited.qol.item_tooltips {
            target.item_tooltips = Some(edited.qol.item_tooltips);
        }
        if previous.qol.ui_text_scale != edited.qol.ui_text_scale {
            target.ui_text_scale = Some(edited.qol.ui_text_scale);
        }
        if previous.qol.ui_text_contrast != edited.qol.ui_text_contrast {
            target.ui_text_contrast = Some(edited.qol.ui_text_contrast);
        }
    }
    if previous.options != edited.options {
        let target = profile.options.get_or_insert_with(OptionsOverride::default);
        if previous.options.blood != edited.options.blood {
            target.blood = Some(edited.options.blood);
        }
        if previous.options.effects != edited.options.effects {
            target.effects = Some(edited.options.effects);
        }
        if previous.options.tooltips != edited.options.tooltips {
            target.tooltips = Some(edited.options.tooltips);
        }
        if previous.options.text_display != edited.options.text_display {
            target.text_display = Some(edited.options.text_display);
        }
        if previous.options.always_run != edited.options.always_run {
            target.always_run = Some(edited.options.always_run);
        }
    }
}

/// Resolved effective settings plus config identity and parity metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedConfig {
    /// Effective settings after base, profile, environment, and CLI tiers.
    pub effective: EffectiveSettings,
    /// Base config document as loaded (before profile/env/CLI tiers).
    pub base_config: Config,
    /// Selected config path and source.
    pub config_path: ResolvedConfigPath,
    /// True when the config file existed on disk.
    pub config_exists: bool,
    /// Config file SHA-256 at resolution time.
    pub config_sha256: String,
    /// Schema version found in the file.
    pub found_schema_version: Option<u32>,
    /// True when `schema_version` was missing in the file.
    pub missing_schema_version: bool,
    /// True when the launcher should rewrite/migrate the file.
    pub needs_rewrite: bool,
    /// Non-fatal warnings.
    pub warnings: Vec<String>,
    /// Active non-default parity-affecting options (`key=value`).
    pub parity_affecting: Vec<String>,
}

impl ResolvedConfig {
    /// True when no parity-affecting option is non-default.
    pub fn parity_ok(&self) -> bool {
        self.parity_affecting.is_empty()
    }

    /// Build the settings snapshot with a freshly computed config hash.
    pub fn snapshot(&self) -> SettingsSnapshot {
        SettingsSnapshot::new(
            self.effective.clone(),
            &self.config_path.path.to_string_lossy(),
            sha256_file_or_empty(&self.config_path.path),
        )
    }

    /// Convert effective settings to `RenderConfig`.
    pub fn to_render_config(&self) -> Result<crate::renderer::RenderConfig, ConfigError> {
        self.effective.to_render_config()
    }

    /// Convert effective settings to `AudioVolumes`.
    pub fn to_audio_volumes(&self) -> crate::audio::AudioVolumes {
        self.effective.to_audio_volumes()
    }

    /// Error message used when the engine has no data root.
    pub fn missing_data_root_message(&self) -> String {
        format!(
            "no data root: pass --data-root, set SOULBRINGER_GAME_DIR, or set [data] root in {}",
            self.config_path.path.display()
        )
    }
}

/// Parse a dotted `key=value` argument for `--set`.
pub fn parse_set_argument(argument: &str) -> Result<(String, String), ConfigError> {
    let Some((key, value)) = argument.split_once('=') else {
        return Err(ConfigError::InvalidSet {
            key: argument.to_owned(),
            value: String::new(),
            message: "expected key=value".to_owned(),
        });
    };
    if key.trim().is_empty() {
        return Err(ConfigError::InvalidSet {
            key: key.to_owned(),
            value: value.to_owned(),
            message: "empty setting key".to_owned(),
        });
    }
    Ok((key.trim().to_owned(), value.trim().to_owned()))
}
