//! OpenSoulbringer launcher binary.
//!
//! Always builds as a small headless binary (`--print-command`,
//! `--validate-root`, `--help`, `--version`). Running without headless flags
//! opens the GUI when the optional `launcher` Cargo feature is enabled; without
//! the feature it prints a build hint and exits 2.

use std::env;

use opensoulbringer::config::{CliOverrides, ConfigEnv, ResolveRequest, validate_root};
use opensoulbringer::diagnostics::{DiagnosticContext, install_panic_hook, report_process_failure};
use opensoulbringer::launcher::args::{LauncherArgs, parse_args, usage};
use opensoulbringer::launcher::{EngineCommand, LauncherError, prepare_launch};

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let context = DiagnosticContext::from_args("launcher", &args);
    install_panic_hook(context.clone());
    let validation_mode = args
        .iter()
        .any(|arg| arg == "--validate-root" || arg.starts_with("--validate-root="));
    let code = run(args);
    if code != 0 && !(validation_mode && code == 1) {
        report_process_failure(&context, code);
    }
    std::process::exit(code);
}

fn run<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let parsed = match parse_args(args) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("error: {message}\n");
            eprint!("{}", usage());
            return 2;
        }
    };

    if parsed.help {
        print!("{}", usage());
        return 0;
    }
    if parsed.version {
        println!("opensoulbringer-launcher {}", opensoulbringer::VERSION);
        return 0;
    }

    if parsed.validate_root.is_some() && parsed.print_command {
        eprintln!("error: --validate-root and --print-command cannot be combined");
        return 2;
    }

    if let Some(root) = &parsed.validate_root {
        let report = validate_root(root);
        match serde_json::to_string_pretty(&report) {
            Ok(json) => println!("{json}"),
            Err(error) => {
                eprintln!("error: cannot serialize validation report: {error}");
                return 2;
            }
        }
        return if report.is_valid() { 0 } else { 1 };
    }

    if parsed.print_command {
        return print_command(&parsed);
    }

    run_gui(parsed)
}

fn print_command(args: &LauncherArgs) -> i32 {
    let env = ConfigEnv::from_process();
    let cli = args.cli_overrides();
    let request = ResolveRequest {
        cli: cli.clone(),
        env,
    };
    match prepare_launch(&request, args.engine.as_deref(), true) {
        Ok(mut plan) => {
            append_engine_overrides(&mut plan.command, &cli);
            match serde_json::to_string_pretty(&plan.command) {
                Ok(json) => {
                    println!("{json}");
                    0
                }
                Err(error) => {
                    eprintln!("error: cannot serialize engine command: {error}");
                    2
                }
            }
        }
        Err(error) => {
            print_launcher_error(&error);
            2
        }
    }
}

fn append_engine_overrides(command: &mut EngineCommand, cli: &CliOverrides) {
    for (key, value) in &cli.sets {
        command.args.push("--set".to_owned());
        command.args.push(format!("{key}={value}"));
    }
    if let Some(backend) = cli.backend {
        command.args.push("--backend".to_owned());
        command.args.push(backend.as_str().to_owned());
    }
    if cli.headless {
        command.args.push("--headless".to_owned());
    }
    if cli.windowed {
        command.args.push("--windowed".to_owned());
    }
    if let Some(width) = cli.width {
        command.args.push("--width".to_owned());
        command.args.push(width.to_string());
    }
    if let Some(height) = cli.height {
        command.args.push("--height".to_owned());
        command.args.push(height.to_string());
    }
    if let Some(save_dir) = &cli.save_dir {
        command.args.push("--save-dir".to_owned());
        command.args.push(save_dir.to_string_lossy().into_owned());
    }
    if let Some(language) = cli.language {
        command.args.push("--language".to_owned());
        command.args.push(language.as_str().to_owned());
    }
    if cli.parity {
        command.args.push("--parity".to_owned());
    }
}

fn print_launcher_error(error: &LauncherError) {
    eprintln!("error: {error}");
    if let LauncherError::InvalidRoot { report } = error {
        let lines = report.blocking_lines();
        if !lines.is_empty() {
            eprintln!("blocking checks:");
            for line in lines {
                eprintln!("  {line}");
            }
        }
    }
}

#[cfg(feature = "launcher")]
fn run_gui(args: LauncherArgs) -> i32 {
    opensoulbringer::launcher::ui::run(args)
}

#[cfg(not(feature = "launcher"))]
fn run_gui(_args: LauncherArgs) -> i32 {
    eprintln!(
        "error: this binary was built without the launcher GUI.\n\
         Rebuild with: cargo run --bin opensoulbringer-launcher --features launcher\n\
         Headless modes: --print-command, --validate-root <DIR>, --help"
    );
    2
}
