//! Engine CLI parsing and dispatch (`play`, `replay`, `inspect`, help/version).

use std::path::PathBuf;

use crate::config::{BackendSetting, LanguageSetting, parse_set_argument};

use super::replay;
use super::replay_input::ScreenName;
use super::terrain::CameraPreference;
use super::window;

/// Arguments for normal windowed play (`opensoulbringer [play] ...`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayArgs {
    pub config: Option<PathBuf>,
    pub portable: bool,
    pub profile: Option<String>,
    pub data_root: Option<PathBuf>,
    pub sets: Vec<(String, String)>,
    pub backend: Option<BackendSetting>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub headless: bool,
    pub windowed: bool,
    pub save_dir: Option<PathBuf>,
    pub language: Option<LanguageSetting>,
    pub parity: bool,
    pub map: Option<String>,
    pub load: Option<String>,
    pub seed: Option<u64>,
    pub auto_quit_after_ticks: Option<u64>,
    pub skip_intro: bool,
    pub camera: CameraPreference,
}

impl Default for PlayArgs {
    fn default() -> Self {
        Self {
            config: None,
            portable: false,
            profile: None,
            data_root: None,
            sets: Vec::new(),
            backend: None,
            width: None,
            height: None,
            headless: false,
            windowed: false,
            save_dir: None,
            language: None,
            parity: false,
            map: None,
            load: None,
            seed: None,
            auto_quit_after_ticks: None,
            skip_intro: false,
            // Windowed play defaults to a follow camera; replay keeps Auto.
            camera: CameraPreference::Follow,
        }
    }
}

/// Arguments for deterministic headless replay (`opensoulbringer replay ...`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReplayArgs {
    pub config: Option<PathBuf>,
    pub portable: bool,
    pub profile: Option<String>,
    pub data_root: Option<PathBuf>,
    pub sets: Vec<(String, String)>,
    pub backend: Option<BackendSetting>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub save_dir: Option<PathBuf>,
    pub parity: bool,
    pub map: Option<String>,
    pub load: Option<String>,
    pub seed: Option<u64>,
    pub ticks: Option<u64>,
    pub checkpoint_ticks: Vec<u64>,
    pub checkpoint_dir: Option<PathBuf>,
    pub frames_dir: Option<PathBuf>,
    pub render: bool,
    pub inputs: Option<PathBuf>,
    pub save_on_exit: Option<PathBuf>,
    pub save: Option<PathBuf>,
    pub quiet: bool,
    pub camera: CameraPreference,
    pub menu: bool,
    pub menu_screen: Option<ScreenName>,
}

enum Command {
    Help,
    Version,
    Inspect(Vec<String>),
    Play(PlayArgs),
    Replay(ReplayArgs),
}

struct ParseError {
    message: String,
    show_usage: bool,
}

impl ParseError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            show_usage: true,
        }
    }
}

/// Full engine command-line usage text.
pub fn usage() -> String {
    format!(
        r#"OpenSoulbringer {}

Usage:
  opensoulbringer --help
  opensoulbringer --version
  opensoulbringer inspect [OPTIONS]
  opensoulbringer [play] [OPTIONS]
  opensoulbringer replay [OPTIONS]

Play options:
  --config <PATH>        Config file path (TOML; missing default/portable uses defaults)
  --portable             Use <exe_dir>\config.toml as config
  --profile <NAME>       Active config profile
  --data-root <DIR>      Game root or data folder (overrides config/env)
  --set <key=value>      Repeatable dotted setting override
  --backend <auto|d3d12|vulkan|metal>  Renderer backend preference
  --width <N> --height <N>       Initial window/render size
  --windowed | --headless        Output mode override
  --save-dir <DIR>       Save directory override ([save] dir layout)
  --language <auto|english|dutch|french|german|italian|spanish>
  --map <ID>             Map for New Game (starts directly on that map)
  --load <SLOT|DIR>      Save slot/name/directory for Load Game (starts directly)
  --seed <N>             Deterministic simulation/AI/combat seed (default 0)
  --auto-quit-after-ticks <N>  Exit after N in-game simulation ticks (smoke tests)
  --skip-intro           Do not play data\intro.bik before the main menu
  --camera <save|default|capture|follow>  Scene camera (play default: follow)
  --parity               Reject non-default parity-affecting options

Replay options:
  --config <PATH> --portable --profile <NAME> --data-root <DIR> --set <key=value>
  --backend <auto|d3d12|vulkan|metal>
  --map <ID>             Map id (default eriv unless loading a save)
  --load <SLOT|DIR>      Load save slot/name/directory before replay
  --seed <N>             Simulation/AI/combat seed (default 0)
  --ticks <N>            Number of simulation ticks to advance
  --checkpoint-ticks <t1,t2,...>  Capture checkpoint JSON at completed ticks
  --checkpoint-dir <DIR> Checkpoint JSON / meta.json directory
  --frames-dir <DIR>     Capture frame PNGs at checkpoint ticks
  --render               Enable frame capture (default output replay_frames)
  --inputs <FILE>        Line-based replay input script
  --save-on-exit <DIR> | --save <DIR>  Write save bundle on exit
  --width <N> --height <N>  Captured frame dimensions (default 640x480)
  --camera <save|default|capture|follow>  Scene camera (default: save CAM when loaded, else default)
  --menu                 Start replay at the main menu with frozen simulation
  --menu-screen <main|load|save|options|inventory|journal|pause|credits>
                         Start menu replay with that screen open
  --save-dir <DIR>       Save directory override
  --parity               Reject non-default parity-affecting options
  --quiet                Suppress progress and warnings

Run `opensoulbringer inspect --help` for inspect options.
Replay input format and output layout: docs/notes/replay-events.md
"#,
        crate::VERSION
    )
}

/// Run the engine command line and return the process exit code.
pub fn run(args: &[String]) -> i32 {
    let command = match parse(args) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("error: {}\n", error.message);
            if error.show_usage {
                eprint!("{}", usage());
            }
            return 2;
        }
    };
    match command {
        Command::Help => {
            print!("{}", usage());
            0
        }
        Command::Version => {
            println!("opensoulbringer {}", crate::VERSION);
            0
        }
        Command::Inspect(rest) => crate::inspect::run(&rest),
        Command::Play(play) => match window::run(&play) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("error: {}", error.message);
                error.exit_code
            }
        },
        Command::Replay(replay_args) => match replay::run(&replay_args) {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("error: {}", error.message);
                error.exit_code
            }
        },
    }
}

fn parse(args: &[String]) -> Result<Command, ParseError> {
    if args.is_empty() {
        return Ok(Command::Help);
    }
    let first = args[0].as_str();
    match first {
        "inspect" => Ok(Command::Inspect(args[1..].to_vec())),
        "play" => parse_play(&args[1..]),
        "replay" => parse_replay(&args[1..]),
        "--replay" => parse_replay(&args[1..]),
        "-h" | "--help" => {
            if args.len() == 1 {
                Ok(Command::Help)
            } else {
                Err(ParseError::usage("too many arguments"))
            }
        }
        "-V" | "--version" => {
            if args.len() == 1 {
                Ok(Command::Version)
            } else {
                Err(ParseError::usage("too many arguments"))
            }
        }
        _ => parse_play(args),
    }
}

fn split_arg(arg: &str) -> (&str, Option<&str>) {
    match arg.split_once('=') {
        Some((name, value)) => (name, Some(value)),
        None => (arg, None),
    }
}

fn take_value(
    args: &[String],
    index: &mut usize,
    inline: Option<&str>,
    flag: &str,
) -> Result<String, ParseError> {
    match inline {
        Some(value) => Ok(value.to_owned()),
        None => {
            *index += 1;
            args.get(*index)
                .cloned()
                .ok_or_else(|| ParseError::usage(format!("missing value after {flag}")))
        }
    }
}

fn no_inline_value(inline: Option<&str>, flag: &str) -> Result<(), ParseError> {
    if inline.is_some() {
        return Err(ParseError::usage(format!(
            "option {flag} does not take a value"
        )));
    }
    Ok(())
}

fn parse_u32(value: &str, flag: &str) -> Result<u32, ParseError> {
    value.parse::<u32>().map_err(|_| {
        ParseError::usage(format!(
            "invalid value '{value}' for {flag}: expected a non-negative integer"
        ))
    })
}

fn parse_u64(value: &str, flag: &str) -> Result<u64, ParseError> {
    value.parse::<u64>().map_err(|_| {
        ParseError::usage(format!(
            "invalid value '{value}' for {flag}: expected a non-negative integer"
        ))
    })
}

fn parse_backend(value: &str) -> Result<BackendSetting, ParseError> {
    BackendSetting::parse_name(value).ok_or_else(|| {
        ParseError::usage(format!(
            "invalid backend '{value}' (expected auto, d3d12, vulkan, or metal)"
        ))
    })
}

fn parse_language(value: &str) -> Result<LanguageSetting, ParseError> {
    LanguageSetting::parse_name(value).ok_or_else(|| {
        ParseError::usage(format!(
            "invalid language '{value}' (expected auto, english, dutch, french, german, italian, or spanish)"
        ))
    })
}

fn parse_camera_preference(value: &str) -> Result<CameraPreference, ParseError> {
    CameraPreference::parse_name(value).ok_or_else(|| {
        ParseError::usage(format!(
            "invalid camera mode '{value}' (expected save, default, capture, or follow)"
        ))
    })
}

fn parse_menu_screen(value: &str) -> Result<ScreenName, ParseError> {
    ScreenName::parse_name(value).ok_or_else(|| {
        ParseError::usage(format!(
            "invalid menu screen '{value}' (expected {})",
            ScreenName::list()
        ))
    })
}

fn parse_set(value: &str) -> Result<(String, String), ParseError> {
    parse_set_argument(value).map_err(|error| ParseError::usage(error.to_string()))
}

fn parse_play(args: &[String]) -> Result<Command, ParseError> {
    let mut parsed = PlayArgs::default();
    let mut index = 0usize;
    while index < args.len() {
        let (flag, inline) = split_arg(&args[index]);
        match flag {
            "-h" | "--help" => return Ok(Command::Help),
            "--portable" => {
                no_inline_value(inline, flag)?;
                parsed.portable = true;
            }
            "--headless" => {
                no_inline_value(inline, flag)?;
                parsed.headless = true;
            }
            "--windowed" => {
                no_inline_value(inline, flag)?;
                parsed.windowed = true;
            }
            "--parity" => {
                no_inline_value(inline, flag)?;
                parsed.parity = true;
            }
            "--skip-intro" => {
                no_inline_value(inline, flag)?;
                parsed.skip_intro = true;
            }
            "--config" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.config = Some(PathBuf::from(value));
            }
            "--data-root" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.data_root = Some(PathBuf::from(value));
            }
            "--profile" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.profile = Some(value);
            }
            "--save-dir" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.save_dir = Some(PathBuf::from(value));
            }
            "--set" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.sets.push(parse_set(&value)?);
            }
            "--backend" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.backend = Some(parse_backend(&value)?);
            }
            "--width" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.width = Some(parse_u32(&value, flag)?);
            }
            "--height" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.height = Some(parse_u32(&value, flag)?);
            }
            "--language" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.language = Some(parse_language(&value)?);
            }
            "--map" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.map = Some(value);
            }
            "--load" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.load = Some(value);
            }
            "--seed" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.seed = Some(parse_u64(&value, flag)?);
            }
            "--auto-quit-after-ticks" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.auto_quit_after_ticks = Some(parse_u64(&value, flag)?);
            }
            "--camera" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.camera = parse_camera_preference(&value)?;
            }
            "--replay" => {
                return parse_replay(&args[index + 1..]);
            }
            other => {
                return Err(ParseError::usage(format!("unknown argument: {other}")));
            }
        }
        index += 1;
    }
    Ok(Command::Play(parsed))
}

fn parse_replay(args: &[String]) -> Result<Command, ParseError> {
    let mut parsed = ReplayArgs::default();
    let mut index = 0usize;
    while index < args.len() {
        let (flag, inline) = split_arg(&args[index]);
        match flag {
            "-h" | "--help" => return Ok(Command::Help),
            "--portable" => {
                no_inline_value(inline, flag)?;
                parsed.portable = true;
            }
            "--parity" => {
                no_inline_value(inline, flag)?;
                parsed.parity = true;
            }
            "--render" => {
                no_inline_value(inline, flag)?;
                parsed.render = true;
            }
            "--quiet" => {
                no_inline_value(inline, flag)?;
                parsed.quiet = true;
            }
            "--menu" => {
                no_inline_value(inline, flag)?;
                parsed.menu = true;
            }
            "--menu-screen" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.menu_screen = Some(parse_menu_screen(&value)?);
            }
            "--config" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.config = Some(PathBuf::from(value));
            }
            "--data-root" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.data_root = Some(PathBuf::from(value));
            }
            "--profile" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.profile = Some(value);
            }
            "--save-dir" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.save_dir = Some(PathBuf::from(value));
            }
            "--set" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.sets.push(parse_set(&value)?);
            }
            "--backend" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.backend = Some(parse_backend(&value)?);
            }
            "--width" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.width = Some(parse_u32(&value, flag)?);
            }
            "--height" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.height = Some(parse_u32(&value, flag)?);
            }
            "--map" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.map = Some(value);
            }
            "--load" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.load = Some(value);
            }
            "--seed" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.seed = Some(parse_u64(&value, flag)?);
            }
            "--ticks" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.ticks = Some(parse_u64(&value, flag)?);
            }
            "--checkpoint-ticks" => {
                let value = take_value(args, &mut index, inline, flag)?;
                if value.trim().is_empty() {
                    return Err(ParseError::usage(
                        "--checkpoint-ticks expects a comma-separated tick list",
                    ));
                }
                for part in value.split(',') {
                    let token = part.trim();
                    if token.is_empty() {
                        return Err(ParseError::usage(format!(
                            "invalid --checkpoint-ticks list '{value}': empty entry"
                        )));
                    }
                    parsed
                        .checkpoint_ticks
                        .push(parse_u64(token, "--checkpoint-ticks")?);
                }
            }
            "--checkpoint-dir" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.checkpoint_dir = Some(PathBuf::from(value));
            }
            "--frames-dir" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.frames_dir = Some(PathBuf::from(value));
            }
            "--inputs" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.inputs = Some(PathBuf::from(value));
            }
            "--save-on-exit" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.save_on_exit = Some(PathBuf::from(value));
            }
            "--save" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.save = Some(PathBuf::from(value));
            }
            "--camera" => {
                let value = take_value(args, &mut index, inline, flag)?;
                parsed.camera = parse_camera_preference(&value)?;
            }
            other => {
                return Err(ParseError::usage(format!("unknown argument: {other}")));
            }
        }
        index += 1;
    }
    if (parsed.menu || parsed.menu_screen.is_some()) && parsed.load.is_some() {
        return Err(ParseError::usage(
            "--menu/--menu-screen cannot be combined with --load (open Load Game with an event or use --save-dir)",
        ));
    }
    Ok(Command::Replay(parsed))
}
