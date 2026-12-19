//! Command-line parsing shared by the headless launcher and optional GUI.

use std::path::PathBuf;

use crate::config::{BackendSetting, CliOverrides, LanguageSetting, parse_set_argument};

/// Launcher GUI pages/tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    /// Play page (default).
    #[default]
    Play,
    /// Data Files page.
    Data,
    /// Graphics page.
    Graphics,
    /// Audio page.
    Audio,
    /// QoL page.
    Qol,
    /// Advanced page.
    Advanced,
    /// About page.
    About,
}

impl Tab {
    /// All tabs in display order.
    pub const ALL: [Self; 7] = [
        Self::Play,
        Self::Data,
        Self::Graphics,
        Self::Audio,
        Self::Qol,
        Self::Advanced,
        Self::About,
    ];

    /// CLI / screenshot filename slug.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Data => "data",
            Self::Graphics => "graphics",
            Self::Audio => "audio",
            Self::Qol => "qol",
            Self::Advanced => "advanced",
            Self::About => "about",
        }
    }

    /// Human-facing tab title.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Play => "Play",
            Self::Data => "Data Files",
            Self::Graphics => "Graphics",
            Self::Audio => "Audio",
            Self::Qol => "QoL",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }

    /// Parse a tab slug case-insensitively. Accepts `data` or `datafiles`.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "play" => Some(Self::Play),
            "data" | "datafiles" | "data-files" | "files" => Some(Self::Data),
            "graphics" => Some(Self::Graphics),
            "audio" => Some(Self::Audio),
            "qol" => Some(Self::Qol),
            "advanced" => Some(Self::Advanced),
            "about" => Some(Self::About),
            _ => None,
        }
    }
}

/// Parsed launcher command-line arguments.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LauncherArgs {
    /// Print help and exit.
    pub help: bool,
    /// Print version and exit.
    pub version: bool,
    /// Print the engine command JSON and exit.
    pub print_command: bool,
    /// Validate one root, print the report JSON, and exit 0/1.
    pub validate_root: Option<PathBuf>,
    /// `--config <PATH>`.
    pub config: Option<PathBuf>,
    /// `--portable`.
    pub portable: bool,
    /// `--profile <NAME>`.
    pub profile: Option<String>,
    /// `--data-root <DIR>`.
    pub data_root: Option<PathBuf>,
    /// `--engine <PATH>`.
    pub engine: Option<PathBuf>,
    /// Initial GUI tab (`--tab`).
    pub tab: Option<Tab>,
    /// Directory for automatic GUI tab screenshots.
    pub screenshot_dir: Option<PathBuf>,
    /// Exit after automatic screenshot capture.
    pub screenshot_exit: bool,
    /// Headless engine override flags forwarded to `--print-command`.
    pub overrides: CliOverrides,
}

impl LauncherArgs {
    /// Build the resolve request CLI portion (all overrides plus config path).
    pub fn cli_overrides(&self) -> CliOverrides {
        let mut cli = self.overrides.clone();
        cli.config = self.config.clone();
        cli.portable = self.portable;
        cli.profile = self.profile.clone();
        cli.data_root = self.data_root.clone();
        cli
    }
}

/// Parse launcher arguments. Returns a user-facing error string on failure.
pub fn parse_args<I, S>(args: I) -> Result<LauncherArgs, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let raw: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_owned())
        .collect();
    let mut parsed = LauncherArgs::default();
    let mut index = 0usize;

    while index < raw.len() {
        let item = raw[index].clone();
        let (flag, inline_value) = match item.split_once('=') {
            Some((name, value)) if name.starts_with("--") => {
                (name.to_owned(), Some(value.to_owned()))
            }
            _ => (item.clone(), None),
        };
        let value_for = |name: &str,
                         index: &mut usize,
                         inline: &Option<String>,
                         raw: &[String]|
         -> Result<String, String> {
            let _ = name;
            if let Some(value) = inline {
                return Ok(value.clone());
            }
            *index += 1;
            raw.get(*index)
                .cloned()
                .ok_or_else(|| format!("missing value after {item}"))
        };

        match flag.as_str() {
            "-h" | "--help" => parsed.help = true,
            "-V" | "--version" => parsed.version = true,
            "--print-command" => parsed.print_command = true,
            "--portable" => parsed.portable = true,
            "--screenshot-exit" => parsed.screenshot_exit = true,
            "--headless" => parsed.overrides.headless = true,
            "--windowed" => parsed.overrides.windowed = true,
            "--parity" => parsed.overrides.parity = true,
            "--validate-root" => {
                let value = value_for("--validate-root", &mut index, &inline_value, &raw)?;
                parsed.validate_root = Some(PathBuf::from(value));
            }
            "--config" => {
                let value = value_for("--config", &mut index, &inline_value, &raw)?;
                parsed.config = Some(PathBuf::from(value));
            }
            "--profile" => {
                let value = value_for("--profile", &mut index, &inline_value, &raw)?;
                parsed.profile = Some(value);
            }
            "--data-root" => {
                let value = value_for("--data-root", &mut index, &inline_value, &raw)?;
                parsed.data_root = Some(PathBuf::from(value));
            }
            "--engine" => {
                let value = value_for("--engine", &mut index, &inline_value, &raw)?;
                parsed.engine = Some(PathBuf::from(value));
            }
            "--tab" => {
                let value = value_for("--tab", &mut index, &inline_value, &raw)?;
                let tab = Tab::parse(&value).ok_or_else(|| {
                    format!(
                        "unknown tab '{value}' (expected one of: play, data, graphics, audio, qol, advanced, about)"
                    )
                })?;
                parsed.tab = Some(tab);
            }
            "--screenshot-dir" => {
                let value = value_for("--screenshot-dir", &mut index, &inline_value, &raw)?;
                parsed.screenshot_dir = Some(PathBuf::from(value));
            }
            "--set" => {
                let value = value_for("--set", &mut index, &inline_value, &raw)?;
                let (key, val) = parse_set_argument(&value).map_err(|error| error.to_string())?;
                parsed.overrides.sets.push((key, val));
            }
            "--backend" => {
                let value = value_for("--backend", &mut index, &inline_value, &raw)?;
                let backend = BackendSetting::parse_name(&value).ok_or_else(|| {
                    format!("unknown backend '{value}' (expected auto, d3d12, vulkan, or metal)")
                })?;
                parsed.overrides.backend = Some(backend);
            }
            "--width" => {
                let value = value_for("--width", &mut index, &inline_value, &raw)?;
                let width = value
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --width value '{value}'"))?;
                parsed.overrides.width = Some(width);
            }
            "--height" => {
                let value = value_for("--height", &mut index, &inline_value, &raw)?;
                let height = value
                    .parse::<u32>()
                    .map_err(|_| format!("invalid --height value '{value}'"))?;
                parsed.overrides.height = Some(height);
            }
            "--save-dir" => {
                let value = value_for("--save-dir", &mut index, &inline_value, &raw)?;
                parsed.overrides.save_dir = Some(PathBuf::from(value));
            }
            "--language" => {
                let value = value_for("--language", &mut index, &inline_value, &raw)?;
                let language = LanguageSetting::parse_name(&value).ok_or_else(|| {
                    format!(
                        "unknown language '{value}' (expected auto, english, dutch, french, german, italian, or spanish)"
                    )
                })?;
                parsed.overrides.language = Some(language);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        index += 1;
    }

    Ok(parsed)
}

/// Usage text for the launcher binary.
pub fn usage() -> String {
    format!(
        "OpenSoulbringer launcher {}\n\n\
Usage:\n  opensoulbringer-launcher [OPTIONS]\n\n\
Headless modes:\n  --print-command            Print the engine command as JSON and exit.\n  --validate-root <DIR>      Validate a game or data folder, print JSON, exit 0/1.\n\n\
Settings:\n  --config <PATH>            Use this config file (must exist).\n  --portable                 Use <exe_dir>\\config.toml.\n  --profile <NAME>           Select the active profile.\n  --data-root <DIR>          Override [data] root (game or data folder).\n  --engine <PATH>            Engine executable for --print-command / GUI launch.\n  --set <key>=<value>        Repeatable override for --print-command.\n  --backend <auto|d3d12|vulkan|metal>, --headless, --windowed,\n  --width <N>, --height <N>, --save-dir <DIR>, --language <LANG>,\n  --parity                   Typed override flags for --print-command.\n\n\
GUI (requires the launcher Cargo feature):\n  --tab <play|data|graphics|audio|qol|advanced|about>\n  --screenshot-dir <DIR>     Capture each selected tab to PNG and save to DIR.\n  --screenshot-exit          Exit after captures (with --screenshot-dir).\n\n\
Other:\n  -h, --help                 Print this help.\n  -V, --version              Print the launcher version.\n\n\
Build the GUI with: cargo run --bin opensoulbringer-launcher --features launcher\n",
        crate::VERSION
    )
}
