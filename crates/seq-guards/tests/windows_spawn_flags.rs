//! Every process this repository starts, in production code and in tests, asks Windows for no console window, so no
//! console flashes open and shut while the app or an agent works (docs/VERIFICATION.md, "Why windows flash").
//!
//! The scan is per spawn site: each `Command::new`, `CommandWrap::with_new` or `CommandWrap::from` must be followed,
//! before the line that starts the child (`.spawn()`, `.output()`, `.status()`) or within `WINDOW` lines for a builder
//! that returns the command, by a hiding call: `hide_console`, `hide_console_tokio`, `CREATE_NO_WINDOW`, the flag's value,
//! or `spawn_tree` (seq-clis, which sets the flag on its Job Object wrapper and is itself checked here).
use std::path::{Path, PathBuf};

const BUILDERS: &[&str] = &[
    "Command::new(",
    "CommandWrap::with_new(",
    "CommandWrap::from(",
];
const HIDES: &[&str] = &[
    "hide_console(",
    "hide_console_tokio(",
    "CREATE_NO_WINDOW",
    "0x0800_0000",
    "spawn_tree(",
];
const STARTS: &[&str] = &[".spawn()", ".output()", ".status()", "spawn_tree("];
const WINDOW: usize = 40;

fn rust_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            if !matches!(
                name.to_str(),
                Some("node_modules" | "target" | "dist" | "gen" | ".git")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Spawn sites in `source` that start a child without hiding its console: (line number, the builder line).
fn unhidden_sites(source: &str) -> Vec<(usize, String)> {
    // Whole-line comments are not code; a builder named in a doc comment is not a spawn.
    let lines: Vec<&str> = source
        .lines()
        .map(|l| {
            if l.trim_start().starts_with("//") {
                ""
            } else {
                l
            }
        })
        .collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !BUILDERS.iter().any(|b| line.contains(b)) {
            continue;
        }
        let last = (i + WINDOW).min(lines.len()) - 1;
        let end = (i..=last)
            .find(|&j| STARTS.iter().any(|s| lines[j].contains(s)))
            .unwrap_or(last);
        if !lines[i..=end]
            .iter()
            .any(|l| HIDES.iter().any(|h| l.contains(h)))
        {
            out.push((i + 1, line.trim().to_string()));
        }
    }
    out
}

fn sites(source: &str) -> usize {
    source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .filter(|l| BUILDERS.iter().any(|b| l.contains(b)))
        .count()
}

#[test]
fn the_scanner_finds_a_planted_omission_and_passes_a_hidden_spawn() {
    let unhidden = "let mut c = Command::new(\"x\");\nc.arg(\"y\");\nlet _ = c.spawn();\n";
    assert_eq!(unhidden_sites(unhidden).len(), 1, "positive control");
    let chained = "let s = std::process::Command::new(\"x\").args([\"a\"]).status();\n";
    assert_eq!(unhidden_sites(chained).len(), 1, "a chained spawn");
    // The omission is found even when another spawn in the same file hides its console.
    let mixed = format!(
        "{unhidden}let mut d = Command::new(\"z\");\nhide_console(&mut d);\nlet _ = d.output();\n"
    );
    assert_eq!(
        unhidden_sites(&mixed),
        vec![(1, "let mut c = Command::new(\"x\");".to_string())]
    );
    let hidden = "let mut c = Command::new(\"x\");\nhide_console(&mut c);\nlet _ = c.spawn();\n";
    assert!(unhidden_sites(hidden).is_empty(), "negative control");
    let wrapped = "let mut w = CommandWrap::with_new(p, |c| {});\nw.wrap(CreationFlags(PROCESS_CREATION_FLAGS(CREATE_NO_WINDOW)));\nw.spawn()\n";
    assert!(
        unhidden_sites(wrapped).is_empty(),
        "process-wrap with the flag"
    );
    let helper = "let mut c = Command::new(p);\nc.args(a);\nlet child = spawn_tree(c)?;\n";
    assert!(unhidden_sites(helper).is_empty(), "the seq-clis helper");
    assert!(
        unhidden_sites("// Command::new(\"x\").spawn()\n").is_empty(),
        "a comment"
    );
    assert_eq!(sites("let c = command_helper(\"negative-control\");"), 0);
}

#[test]
fn every_spawn_site_asks_for_no_console_window() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&repo.join("crates"), &mut files);
    rust_files(&repo.join("app"), &mut files);
    let mut checked = Vec::new();
    let mut missing = Vec::new();
    for path in files {
        let relative = path
            .strip_prefix(&repo)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file holds the planted controls above, not spawn sites.
        if relative == "crates/seq-guards/tests/windows_spawn_flags.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let n = sites(&source);
        if n == 0 {
            continue;
        }
        for (line, text) in unhidden_sites(&source) {
            missing.push(format!("{relative}:{line}: {text}"));
        }
        checked.push((relative, n));
    }
    assert!(
        missing.is_empty(),
        "spawn sites without a no-console flag (use sequence_core::process::hide_console):\n{}",
        missing.join("\n")
    );
    // The set is derived from the tree, so it must at least hold the sites we know of.
    for known in [
        "crates/core/src/runner.rs",
        "crates/seq-providers/src/proc.rs",
        "crates/seq-clis/src/lib.rs",
    ] {
        assert!(
            checked.iter().any(|(f, _)| f == known),
            "scanner missed {known}"
        );
    }
    let total: usize = checked.iter().map(|(_, n)| n).sum();
    assert!(total >= 20, "only {total} spawn sites found");
}
