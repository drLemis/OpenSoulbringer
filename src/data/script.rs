//! `.s` script summary reader. Phase 1.1 and P1.7 own this module.
//!
//! This is a lightweight first-token scanner for the inspection command, not
//! the Phase 2 parser. It counts files, logical lines, and case-folded first
//! tokens using the rules in `docs/SCRIPT_LANG.md`.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::{DataError, DataResult, FileSummary};

/// Control keywords counted as first tokens but excluded from action commands.
pub const CONTROL_KEYWORDS: [&str; 12] = [
    "setup",
    "vig",
    "end",
    "if",
    "else",
    "endif",
    "while",
    "endwhile",
    "switch",
    "case",
    "default",
    "endswitch",
];

/// Legacy comment-like directives counted as first tokens.
pub const LEGACY_DIRECTIVES: [&str; 2] = ["<<", "rem"];

/// Case-folded scan result for one or more script files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptScan {
    pub lines: usize,
    pub first_tokens: BTreeSet<String>,
    pub commands: BTreeSet<String>,
}

impl ScriptScan {
    /// Merge another scan into this one.
    pub fn merge(&mut self, other: &ScriptScan) {
        self.lines += other.lines;
        self.first_tokens.extend(other.first_tokens.iter().cloned());
        self.commands.extend(other.commands.iter().cloned());
    }
}

/// Scan script text for first-token statistics.
pub fn scan_text(text: &str) -> ScriptScan {
    let mut scan = ScriptScan::default();

    for raw_line in text.lines() {
        scan.lines += 1;
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let Some(first) = line.split_whitespace().next() else {
            continue;
        };
        let name = first.to_ascii_lowercase();
        scan.first_tokens.insert(name.clone());

        let is_control = CONTROL_KEYWORDS.contains(&name.as_str());
        let is_legacy = LEGACY_DIRECTIVES.contains(&name.as_str());
        if !is_control && !is_legacy {
            scan.commands.insert(name);
        }
    }

    scan
}

/// Read and scan one `.s` file.
pub fn scan_file(path: &Path) -> DataResult<ScriptScan> {
    let bytes =
        fs::read(path).map_err(|err| DataError::new(path, format!("read failed: {err}")))?;
    let text = String::from_utf8(bytes)
        .map_err(|_| DataError::new(path, "script is not valid UTF-8 text"))?;
    Ok(scan_text(&text))
}

/// Build stable summary lines for a script scan.
pub fn summary_lines(scan: &ScriptScan) -> FileSummary {
    vec![
        format!("lines: {}", scan.lines),
        format!("distinct_first_tokens: {}", scan.first_tokens.len()),
        format!("distinct_commands: {}", scan.commands.len()),
    ]
}

/// Inspect one script file for the `inspect` command.
pub fn inspect_file(path: &Path) -> DataResult<FileSummary> {
    let scan = scan_file(path)?;
    Ok(summary_lines(&scan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_counts_tokens_and_skips_comments() {
        let text = "SETUP\nPlaceC Bob\nplacec Ann\nRunS Foo\nEND\n// comment\nREM note\n<< old >>\n\nVIG Foo FALSE\nIF a=1\nMessage \"hi\"\nENDIF\nEND\n";
        let scan = scan_text(text);
        let expected_lines = text.lines().count();

        assert_eq!(scan.lines, expected_lines);
        for token in [
            "setup", "placec", "runs", "end", "rem", "<<", "vig", "if", "message", "endif",
        ] {
            assert!(scan.first_tokens.contains(token), "missing {token}");
        }
        assert_eq!(scan.first_tokens.len(), 10);
        assert_eq!(
            scan.commands.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["message", "placec", "runs"]
        );
    }

    #[test]
    fn empty_script_has_zero_counts() {
        let scan = scan_text("");
        assert_eq!(scan, ScriptScan::default());
    }

    #[test]
    fn merge_unions_tokens_and_sums_lines() {
        let mut a = scan_text("SETUP\nPlaceC Bob\nEND\n");
        let b = scan_text("SETUP\nMessage \"x\"\nEND\n");
        a.merge(&b);

        assert_eq!(a.lines, 6);
        assert_eq!(a.first_tokens.len(), 4);
        assert_eq!(
            a.commands.iter().map(String::as_str).collect::<Vec<_>>(),
            vec!["message", "placec"]
        );
    }

    #[test]
    fn missing_file_returns_error() {
        let path = Path::new("definitely-not-a-real-script-file.s");
        let err = inspect_file(path).expect_err("missing file must fail");
        assert!(err.message.contains("read failed"));
    }
}
