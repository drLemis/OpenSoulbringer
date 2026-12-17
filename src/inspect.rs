//! `opensoulbringer inspect` command implementation.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::data::{self, script};

const FORMAT_ORDER: [&str; 6] = ["script", "b16", "nwobj", "save", "lang", "bink"];

#[derive(Debug, Default)]
struct Options {
    data_root: Option<PathBuf>,
    format: Option<String>,
    files: Vec<PathBuf>,
    help: bool,
}

/// Run `opensoulbringer inspect [OPTIONS]` and return the process exit code.
pub fn run(args: &[String]) -> i32 {
    let opts = match parse_options(args) {
        Ok(opts) => opts,
        Err(message) => {
            eprintln!("error: {message}\n");
            eprint!("{}", inspect_usage());
            return 2;
        }
    };

    if opts.help {
        print!("{}", inspect_usage());
        return 0;
    }

    match execute(opts) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {message}");
            2
        }
    }
}

fn parse_options(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "-h" | "--help" => opts.help = true,
            "--data-root" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --data-root".to_owned())?;
                opts.data_root = Some(PathBuf::from(value));
            }
            "--format" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --format".to_owned())?;
                let format = value.to_ascii_lowercase();
                if !FORMAT_ORDER.contains(&format.as_str()) {
                    return Err(format!(
                        "unknown format '{value}' (expected one of: {})",
                        FORMAT_ORDER.join(", ")
                    ));
                }
                opts.format = Some(format);
            }
            "--file" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "missing value after --file".to_owned())?;
                opts.files.push(PathBuf::from(value));
            }
            other => return Err(format!("unknown inspect argument: {other}")),
        }
        index += 1;
    }

    Ok(opts)
}

fn execute(opts: Options) -> Result<i32, String> {
    let root = opts
        .data_root
        .clone()
        .or_else(|| env::var_os("SOULBRINGER_GAME_DIR").map(PathBuf::from));

    let files = if opts.files.is_empty() {
        let root = root.as_ref().ok_or_else(|| {
            "no data root: pass --data-root or set SOULBRINGER_GAME_DIR".to_owned()
        })?;
        if !root.exists() {
            return Err(format!("data root does not exist: {}", root.display()));
        }
        collect_supported_files(root, opts.format.as_deref())?
    } else {
        resolve_explicit_files(&opts.files, root.as_deref(), opts.format.as_deref())?
    };

    if files.is_empty() {
        return Err(match opts.format.as_deref() {
            Some(format) => format!("no matching files found for format '{format}'"),
            None => "no supported files found".to_owned(),
        });
    }

    let mut grouped: BTreeMap<&'static str, Vec<PathBuf>> = BTreeMap::new();
    for path in files {
        let kind = data::format_kind(&path)
            .ok_or_else(|| format!("unsupported file type: {}", path.display()))?;
        grouped.entry(kind).or_default().push(path);
    }

    let mut total_files = 0usize;
    let mut total_parsed = 0usize;
    let mut total_failed = 0usize;
    let mut first_section = true;

    for kind in FORMAT_ORDER {
        let Some(mut paths) = grouped.remove(kind) else {
            continue;
        };
        paths.sort_by(|a, b| {
            display_path(a, root.as_deref())
                .to_ascii_lowercase()
                .cmp(&display_path(b, root.as_deref()).to_ascii_lowercase())
                .then_with(|| {
                    display_path(a, root.as_deref()).cmp(&display_path(b, root.as_deref()))
                })
        });

        if !first_section {
            println!();
        }
        first_section = false;

        struct Row {
            display: String,
            result: Result<Vec<String>, String>,
        }

        let mut rows = Vec::with_capacity(paths.len());
        let mut parsed = 0usize;
        let mut failed = 0usize;
        let mut script_total = script::ScriptScan::default();

        for path in &paths {
            let display = display_path(path, root.as_deref());
            match data::inspect_file(path) {
                Ok(lines) => {
                    parsed += 1;
                    if kind == "script" {
                        if let Ok(scan) = script::scan_file(path) {
                            script_total.merge(&scan);
                        }
                    }
                    rows.push(Row {
                        display,
                        result: Ok(lines),
                    });
                }
                Err(err) => {
                    failed += 1;
                    rows.push(Row {
                        display,
                        result: Err(err.message),
                    });
                }
            }
        }

        println!("== {kind} ==");
        println!(
            "files: {}, parsed: {}, failed: {}",
            paths.len(),
            parsed,
            failed
        );
        if kind == "script" && parsed > 0 {
            println!(
                "summary: lines={}, distinct_first_tokens={}, distinct_commands={}",
                script_total.lines,
                script_total.first_tokens.len(),
                script_total.commands.len()
            );
        }
        for row in rows {
            match row.result {
                Ok(lines) => {
                    println!("[ok] {}", row.display);
                    for line in lines {
                        println!("  {line}");
                    }
                }
                Err(message) => {
                    println!("[fail] {}", row.display);
                    println!("  error: {message}");
                }
            }
        }

        total_files += paths.len();
        total_parsed += parsed;
        total_failed += failed;
    }

    println!();
    println!(
        "result: {} files, {} parsed, {} failed",
        total_files, total_parsed, total_failed
    );

    if total_failed == 0 { Ok(0) } else { Ok(1) }
}

fn collect_supported_files(
    root: &Path,
    format_filter: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let mut stack = vec![root.to_path_buf()];
    let mut files = Vec::new();

    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir)
            .map_err(|err| format!("cannot read directory {}: {err}", dir.display()))?;
        for entry in entries {
            let entry = entry.map_err(|err| {
                format!("cannot read directory entry in {}: {err}", dir.display())
            })?;
            let file_type = entry.file_type().map_err(|err| {
                format!(
                    "cannot read file type for {}: {err}",
                    entry.path().display()
                )
            })?;
            let path = entry.path();
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                if let Some(kind) = data::format_kind(&path) {
                    if format_filter.is_none_or(|wanted| wanted == kind) {
                        files.push(path);
                    }
                }
            }
        }
    }

    Ok(files)
}

fn resolve_explicit_files(
    files: &[PathBuf],
    root: Option<&Path>,
    format_filter: Option<&str>,
) -> Result<Vec<PathBuf>, String> {
    let mut resolved = Vec::with_capacity(files.len());

    for file in files {
        let path = if file.is_absolute() {
            file.clone()
        } else if let Some(root) = root {
            root.join(file)
        } else {
            file.clone()
        };

        let metadata = fs::metadata(&path)
            .map_err(|err| format!("cannot read file {}: {err}", path.display()))?;
        if !metadata.is_file() {
            return Err(format!("not a regular file: {}", path.display()));
        }

        let kind = data::format_kind(&path)
            .ok_or_else(|| format!("unsupported file type: {}", path.display()))?;
        if let Some(wanted) = format_filter {
            if wanted != kind {
                return Err(format!(
                    "file {} is format '{kind}', not '{wanted}'",
                    path.display()
                ));
            }
        }
        resolved.push(path);
    }

    Ok(resolved)
}

fn display_path(path: &Path, root: Option<&Path>) -> String {
    let relative = root
        .and_then(|root| path.strip_prefix(root).ok())
        .unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

fn inspect_usage() -> String {
    "Usage:\n  opensoulbringer inspect [OPTIONS]\n\nOptions:\n  --data-root <DIR>   Game or data root. Defaults to SOULBRINGER_GAME_DIR.\n  --format <FORMAT>   Limit scanning to script, b16, nwobj, save, lang, or bink.\n  --file <PATH>       Inspect one file. Repeat for more files.\n  -h, --help          Print this help.\n\nWith no --file, the command scans the data root recursively for supported files.\n".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_rejects_unknown_format() {
        let args = vec!["--format".to_owned(), "png".to_owned()];
        let err = parse_options(&args).expect_err("bad format must fail");
        assert!(err.contains("unknown format"));
    }

    #[test]
    fn parse_rejects_missing_values() {
        let args = vec!["--data-root".to_owned()];
        let err = parse_options(&args).expect_err("missing value must fail");
        assert!(err.contains("missing value"));
    }
}
