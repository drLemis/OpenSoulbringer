//! Option metadata registry for descriptions and derived parity flags.
//!
//! The parity flag is metadata, not a user-editable TOML field. A config
//! cannot claim to be parity-safe. The resolver compares effective values
//! against the defaults in this registry and derives the active list.

use serde::{Deserialize, Serialize};

/// Impact of a non-default option value on frame parity or gameplay behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParityImpact {
    /// No change to pixels, simulation, script state, or save bytes.
    None,
    /// Window, input, or presentation only, or additive hidden UI.
    Low,
    /// UI layout, font metrics, optional persistent state, or save behavior.
    Medium,
    /// World projection, timing, gameplay rules, or original save bytes.
    High,
}

impl ParityImpact {
    /// Stable lowercase label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Metadata for one typed option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OptionMeta {
    /// Dotted schema key (for example `qol.dialogue_log`).
    pub key: &'static str,
    /// Top-level section name.
    pub section: &'static str,
    /// Short user-facing label.
    pub label: &'static str,
    /// Help text shown in the launcher.
    pub help: &'static str,
    /// Intended engine/launcher hook that consumes this option.
    pub implementation_hook: &'static str,
    /// Parity impact classification.
    pub parity_impact: ParityImpact,
    /// When true, a non-default value blocks parity captures and `--parity`.
    pub parity_affecting: bool,
    /// Default value rendered as a stable string.
    pub default_value: &'static str,
}

const OPTIONS: &[OptionMeta] = &[
    OptionMeta {
        key: "render.backend",
        section: "render",
        label: "Renderer backend",
        help: "Auto uses the platform default: Direct3D 12 then Vulkan on Windows, Metal on macOS, and Vulkan on Linux. Explicit backends require that backend.",
        implementation_hook: "RenderConfig.backend",
        parity_impact: ParityImpact::None,
        parity_affecting: false,
        default_value: "auto",
    },
    OptionMeta {
        key: "render.output",
        section: "render",
        label: "Output mode",
        help: "Windowed for normal play; headless for offscreen runs and tests.",
        implementation_hook: "RenderConfig.output",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "windowed",
    },
    OptionMeta {
        key: "render.width",
        section: "render",
        label: "Output width",
        help: "Offscreen output width in pixels (1..=8192). Default matches the 640x480 canvas.",
        implementation_hook: "RenderConfig.width",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "640",
    },
    OptionMeta {
        key: "render.height",
        section: "render",
        label: "Output height",
        help: "Offscreen output height in pixels (1..=8192). Default matches the 640x480 canvas.",
        implementation_hook: "RenderConfig.height",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "480",
    },
    OptionMeta {
        key: "display.mode",
        section: "display",
        label: "Window mode",
        help: "Windowed, borderless desktop, or fullscreen. Default is windowed.",
        implementation_hook: "winit window mode in renderer::windowed",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "windowed",
    },
    OptionMeta {
        key: "display.width",
        section: "display",
        label: "Window width",
        help: "Client width used for the window in windowed mode (1..=8192).",
        implementation_hook: "winit window size",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "640",
    },
    OptionMeta {
        key: "display.height",
        section: "display",
        label: "Window height",
        help: "Client height used for the window in windowed mode (1..=8192).",
        implementation_hook: "winit window size",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "480",
    },
    OptionMeta {
        key: "display.keep_aspect",
        section: "display",
        label: "Preserve 4:3 aspect",
        help: "Letterbox the 640x480 canvas instead of stretching it to the window.",
        implementation_hook: "WindowPresenter present pass",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "display.integer_scale",
        section: "display",
        label: "Integer scaling",
        help: "Use pixel-perfect integer scaling for the presented canvas.",
        implementation_hook: "WindowPresenter present pass",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "display.sharp_bilinear",
        section: "display",
        label: "Sharp bilinear filter",
        help: "Use a sharp-bilinear present shader instead of the default linear blit.",
        implementation_hook: "WindowPresenter present pass",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "display.vsync",
        section: "display",
        label: "VSync",
        help: "Request FIFO presentation (default). Turning it off changes frame pacing.",
        implementation_hook: "main loop present mode (PresentMode::Fifo)",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "true",
    },
    OptionMeta {
        key: "display.frame_limit",
        section: "display",
        label: "Frame limit",
        help: "Maximum presented frames per second; 0 keeps the original uncapped behavior.",
        implementation_hook: "main loop frame pacing",
        parity_impact: ParityImpact::High,
        parity_affecting: true,
        default_value: "0",
    },
    OptionMeta {
        key: "display.window_persist",
        section: "display",
        label: "Remember window position",
        help: "Restore the last validated window position and size in user config.",
        implementation_hook: "winit window position persistence",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.key_rebinding",
        section: "qol",
        label: "Key rebinding",
        help: "Enable custom keyboard bindings; original bindings remain the defaults.",
        implementation_hook: "input action layer",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.mouse_sensitivity",
        section: "qol",
        label: "Mouse sensitivity",
        help: "Scale relative mouse motion (0.1..=10.0). Default 1.0 is the original speed.",
        implementation_hook: "input layer pointer delta scaling",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "1",
    },
    OptionMeta {
        key: "qol.invert_x",
        section: "qol",
        label: "Invert mouse X",
        help: "Invert horizontal relative mouse motion.",
        implementation_hook: "input layer pointer delta scaling",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.invert_y",
        section: "qol",
        label: "Invert mouse Y",
        help: "Invert vertical relative mouse motion.",
        implementation_hook: "input layer pointer delta scaling",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.pointer_capture",
        section: "qol",
        label: "Modern pointer capture",
        help: "Confine the OS cursor to the window only while focused and dragging the camera.",
        implementation_hook: "winit cursor grab and focus events",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.dialogue_log",
        section: "qol",
        label: "Dialogue history log",
        help: "Show a toggleable in-memory backlog of recent dialogue lines. Never changes script state.",
        implementation_hook: "DialogueView overlay",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.number_choices",
        section: "qol",
        label: "Numbered choices and keyboard select",
        help: "Draw row numbers on dialogue choices and allow number-key selection.",
        implementation_hook: "Dialogue choice rendering",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.subtitle_contrast",
        section: "qol",
        label: "Dialogue text contrast",
        help: "Original, outline, or dark backing box behind dialogue text.",
        implementation_hook: "text/renderer dialogue text draw path",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "original",
    },
    OptionMeta {
        key: "qol.inventory_sort",
        section: "qol",
        label: "Inventory sorting",
        help: "View-only sorting by name or category. Authoritative inventory slots and saves never change.",
        implementation_hook: "inventory view over InventorySnapshot",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "original",
    },
    OptionMeta {
        key: "qol.inventory_filter",
        section: "qol",
        label: "Inventory filtering",
        help: "Filter the inventory view without reordering authoritative slots.",
        implementation_hook: "inventory view over InventorySnapshot",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.item_tooltips",
        section: "qol",
        label: "Item comparison tooltips",
        help: "Show verified item fields and compare against equipped items in the view layer.",
        implementation_hook: "inventory view tooltip",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "qol.ui_text_scale",
        section: "qol",
        label: "UI text scale",
        help: "Opt-in global UI text scale in 1.0..=2.0 (recommended 1.25, 1.5, 2.0). Default 1.0 keeps original pixels.",
        implementation_hook: "TextUiAssets text render options and scale-aware layout reflow",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "1",
    },
    OptionMeta {
        key: "qol.ui_text_contrast",
        section: "qol",
        label: "UI text contrast",
        help: "Opt-in dark outline/shadow and contrast tint treatment for journal, HUD, choices, and UI text.",
        implementation_hook: "TextUiAssets text render options contrast draw path",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "audio.mute_on_focus_loss",
        section: "audio",
        label: "Mute when unfocused",
        help: "Silence all audio buses while the game window is not focused.",
        implementation_hook: "winit focus events + audio bus mute",
        parity_impact: ParityImpact::None,
        parity_affecting: false,
        default_value: "false",
    },
    OptionMeta {
        key: "audio.music",
        section: "audio",
        label: "Music volume",
        help: "Music gain 0.0..=1.0 (original default 0.75, 75%).",
        implementation_hook: "Options screen Music slider + audio engine music bus",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "0.75",
    },
    OptionMeta {
        key: "audio.sfx",
        section: "audio",
        label: "Sfx volume",
        help: "Sound-effect gain 0.0..=1.0 (original default 1.0, 100%).",
        implementation_hook: "Options screen Sfx slider + audio engine sfx bus",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "1",
    },
    OptionMeta {
        key: "audio.voice",
        section: "audio",
        label: "Speech volume",
        help: "Voice-over gain 0.0..=1.0 (original default 0.75, 75%).",
        implementation_hook: "Options screen Speech slider + audio engine voice bus",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "0.75",
    },
    OptionMeta {
        key: "options.blood",
        section: "options",
        label: "Blood",
        help: "Original Options control: gore, normal (default), or off.",
        implementation_hook: "Options screen Blood control + effective gameplay options",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "normal",
    },
    OptionMeta {
        key: "options.effects",
        section: "options",
        label: "Effects",
        help: "Original Options control: high, normal (default), or low effect density.",
        implementation_hook: "Options screen Effects control + effective gameplay options",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "normal",
    },
    OptionMeta {
        key: "options.tooltips",
        section: "options",
        label: "Tooltips",
        help: "Original Options control: interface tooltips on (default) or off.",
        implementation_hook: "Options screen Tooltips control + inventory tooltip gate",
        parity_impact: ParityImpact::Low,
        parity_affecting: true,
        default_value: "true",
    },
    OptionMeta {
        key: "options.text_display",
        section: "options",
        label: "Text Display",
        help: "Original Options control: fast, medium (default), slow, or click timing.",
        implementation_hook: "Options screen Text Display control + dialogue timing model",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "medium",
    },
    OptionMeta {
        key: "options.always_run",
        section: "options",
        label: "Always Run",
        help: "Original Options control: run whenever possible instead of Shift/run input.",
        implementation_hook: "Options screen Always Run control + run state hook",
        parity_impact: ParityImpact::High,
        parity_affecting: true,
        default_value: "false",
    },
    OptionMeta {
        key: "save.atomic",
        section: "save",
        label: "Atomic save writes",
        help: "Write temp files and rename over the target; native bytes are unchanged.",
        implementation_hook: "save file helpers",
        parity_impact: ParityImpact::None,
        parity_affecting: false,
        default_value: "true",
    },
    OptionMeta {
        key: "save.backups",
        section: "save",
        label: "Rolling save backups",
        help: "Keep a .bak copy of replaced save files.",
        implementation_hook: "save file helpers",
        parity_impact: ParityImpact::None,
        parity_affecting: false,
        default_value: "true",
    },
    OptionMeta {
        key: "save.quicksave",
        section: "save",
        label: "Quicksave slot",
        help: "Enable a dedicated QoL quicksave slot separate from the original auto/temp slots.",
        implementation_hook: "input action + session save adapter",
        parity_impact: ParityImpact::Low,
        parity_affecting: false,
        default_value: "false",
    },
    OptionMeta {
        key: "language.current",
        section: "language",
        label: "Language",
        help: "Auto follows data\\lang.dat without writing it; explicit languages select text/voice folders.",
        implementation_hook: "data::lang selector + Localizer + voice_language",
        parity_impact: ParityImpact::Medium,
        parity_affecting: true,
        default_value: "auto",
    },
];

/// All registered typed options in stable order.
pub fn option_registry() -> &'static [OptionMeta] {
    OPTIONS
}

/// Look up metadata for a dotted key.
pub fn option_meta(key: &str) -> Option<&'static OptionMeta> {
    OPTIONS.iter().find(|meta| meta.key == key)
}

/// Return metadata for options in one section.
pub fn options_in_section(section: &str) -> Vec<&'static OptionMeta> {
    OPTIONS
        .iter()
        .filter(|meta| meta.section == section)
        .collect()
}
