//! OpenSoulbringer engine library.
//!
//! Phase 0 establishes the package layout and the command-line smoke test.
//! Later phases fill the domain modules described in `docs/ARCHITECTURE.md`.

pub mod ai;
pub mod audio;
pub mod combat;
pub mod config;
pub mod d3d7;
pub mod data;
pub mod dialogue;
pub mod entity;
mod inspect;
pub mod inventory;
pub mod launcher;
pub mod renderer;
pub mod save;
pub mod script;
pub mod session;
pub mod text;
pub mod world;

/// Package version reported by `--version`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Return the command-line usage text.
pub fn usage() -> String {
    format!(
        "OpenSoulbringer {VERSION}\n\nUsage:\n  opensoulbringer --help\n  opensoulbringer --version\n  opensoulbringer inspect [OPTIONS]\n\nGame launch options arrive in Phase 5.\n"
    )
}

/// Run the command-line entry point and return the process exit code.
pub fn run<I, S>(args: I) -> i32
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let args: Vec<String> = args
        .into_iter()
        .map(|arg| arg.as_ref().to_owned())
        .collect();

    if args.first().map(String::as_str) == Some("inspect") {
        return inspect::run(&args[1..]);
    }

    match args.as_slice() {
        [] => {
            print!("{}", usage());
            0
        }
        [arg] if arg == "-h" || arg == "--help" => {
            print!("{}", usage());
            0
        }
        [arg] if arg == "-V" || arg == "--version" => {
            println!("opensoulbringer {VERSION}");
            0
        }
        [arg] => {
            eprintln!("error: unknown argument: {arg}\n");
            eprint!("{}", usage());
            2
        }
        _ => {
            eprintln!("error: too many arguments\n");
            eprint!("{}", usage());
            2
        }
    }
}
