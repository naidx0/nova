//! A fake agent or fake binary spawned by its extensionless path is a deterministic Windows red (os error 193):
//! only the `.cmd` shim beside it is a program Windows can start. The last Mac-authored test to ship one was
//! 4bdf11b22, fixed by 4ae884302; the gate ran on this machine before the file did. Every fake-bin path in the tree
//! must carry the wrapper idiom — `.with_extension(if cfg!(windows) { "cmd" } else { "" })`, a `cfg` arm or
//! `#[cfg(windows)]` const that names the `.cmd`, a format that appends it — or not be spawned at all: a path folded
//! into a generated script (`python "..."`, a written `.cmd` wrapper), a symlink, or code that only compiles off
//! Windows (`#![cfg(unix)]` files, `#[cfg(unix)]` arms).
//!
//! The subjects are derived from the tree, not listed: every `*.cmd` under `tests/fixtures` makes its basename a
//! binary with a Windows wrapper. A `fixtures/<dir>/<base>` or `fake-bins/<base>` reference in a `.rs` file is
//! flagged when no wrapper mark is within AROUND lines. A bare name (`bin("fake-claude")`, `bins().join(name)`)
//! resolves inside a helper whose own construction is checked here, so it is not a reference.
use std::path::{Path, PathBuf};

/// Lines before a reference that count as its attribute (`#[cfg(not(windows))]` above a const), and lines after
/// its statement that count as its hand-off (a generated script or a cfg arm that consumes it).
const BACK: usize = 4;
const FWD: usize = 8;
/// Marks inside the construction's own statement (the path literal through its `;`) that attach or select the
/// wrapper: the `with_extension` chain, a `.cmd` literal, a `cfg!(windows)` arm, an `os::unix` or symlink call, or
/// the path being fed to `python`.
const STMT_OK: &[&str] = &[
    "with_extension",
    ".cmd",
    "windows)",
    "not(windows)",
    "unix",
    "symlink",
    "python",
];
/// Marks in neighboring statements that mean the path is never spawned on Windows: `#[cfg(not(windows))]` or
/// `#[cfg(unix)]` code, a written shim, a symlink, or a generated script that hands the path to `python`. A
/// `windows)` or `with_extension` in a *different* statement does not wrap this path — it belongs to another
/// construction, so it stays out of this set (the `#[cfg(windows)]` arm itself is exactly where a bare path is
/// the bug).
const NEAR_OK: &[&str] = &["not(windows)", "unix", "symlink", "python"];
/// Sanity floors: below them the scan is broken (moved fixtures, a broken match), not the tree clean.
const MIN_BINS: usize = 8;
const MIN_SITES: usize = 20;

fn rust_files(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some("node_modules" | "target" | "dist" | "gen" | ".git" | "__pycache__")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// `tests/fixtures/**/X.cmd` means `X` has a Windows wrapper: the strings a bare reference to `X` would contain
/// (`fixtures/<dir>/X`, and `fake-bins/X` for the bins dir, which also matches a `tests/fixtures/` prefix).
fn wrapped_subjects(fixtures: &Path) -> Vec<String> {
    fn collect(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(root, &p, out);
            } else if p.extension().and_then(|x| x.to_str()) == Some("cmd") {
                let Some(stem) = p.file_stem().and_then(|x| x.to_str()) else {
                    continue;
                };
                let rel = p
                    .parent()
                    .unwrap()
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.push(format!("fixtures/{rel}/{stem}").replace("//", "/"));
                if rel == "fake-bins" {
                    out.push(format!("fake-bins/{stem}"));
                }
            }
        }
    }
    let mut out = Vec::new();
    collect(fixtures, fixtures, &mut out);
    out
}

/// `line` names a wrapped binary's bare path (the next char ends the name: `fake-claude` in `fake-claude-x` is not it).
fn hits(line: &str, subjects: &[String]) -> bool {
    subjects.iter().any(|s| {
        let Some(pos) = line.find(s.as_str()) else {
            return false;
        };
        let next = line.as_bytes().get(pos + s.len()).copied().unwrap_or(b' ');
        !next.is_ascii_alphanumeric() && next != b'_' && next != b'-'
    })
}

/// Subject references in `source` with no wrapper mark nearby: (line number, the line).
fn unwrapped_sites(source: &str, subjects: &[String]) -> Vec<(usize, String)> {
    // A file compiled off Windows alone never runs the Windows path.
    if source
        .lines()
        .take(10)
        .any(|l| l.contains("#![cfg(unix)]") || l.contains("#![cfg(not(windows))]"))
    {
        return Vec::new();
    }
    // Whole-line comments are not code; a path named in one is not a construction.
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
        if !hits(line, subjects) {
            continue;
        }
        // The construction's own statement ends at the next `;`; marks inside it attach the wrapper.
        let stmt_end = (i..lines.len())
            .find(|&j| lines[j].contains(';'))
            .unwrap_or(lines.len() - 1);
        let tight = lines[i..=stmt_end]
            .iter()
            .any(|l| STMT_OK.iter().any(|w| l.contains(w)));
        let lo = i.saturating_sub(BACK);
        let hi = (stmt_end + 1 + FWD).min(lines.len());
        let near = lines[lo..i]
            .iter()
            .chain(lines[stmt_end + 1..hi].iter())
            .any(|l| NEAR_OK.iter().any(|w| l.contains(w)));
        if !(tight || near) {
            out.push((i + 1, line.trim().to_string()));
        }
    }
    out
}

const SUBJECTS: &[&str] = &[
    "fixtures/fake-bins/fake-claude",
    "fake-bins/fake-acp",
    "fake-bins/fake-seqd-flows",
    "fixtures/fake-agent",
];

fn scan(source: &str) -> Vec<(usize, String)> {
    let owned: Vec<String> = SUBJECTS.iter().map(|s| s.to_string()).collect();
    unwrapped_sites(source, &owned)
}

#[test]
fn the_scanner_finds_a_planted_bare_path_and_passes_each_wrapper_idiom() {
    // Positive control: the shape 4bdf11b22 shipped.
    let bare = "let p = PathBuf::from(env!(\"CARGO_MANIFEST_DIR\"))\n    .join(\"../../tests/fixtures/fake-bins/fake-acp\");\n";
    assert_eq!(scan(bare).len(), 1, "positive control");
    // The fix idiom.
    let wrapped = "let p = PathBuf::from(env!(\"CARGO_MANIFEST_DIR\"))\n    .join(\"../../tests/fixtures/fake-bins/fake-acp\")\n    .with_extension(if cfg!(windows) { \"cmd\" } else { \"\" });\n";
    assert!(scan(wrapped).is_empty(), "with_extension");
    // A format that appends the extension.
    let fmt = "let p = root().join(format!(\n    \"tests/fixtures/fake-bins/fake-claude{}\",\n    if cfg!(windows) { \".cmd\" } else { \"\" }));\n";
    assert!(scan(fmt).is_empty(), "format with the cfg arm");
    // The #[cfg] const pair.
    let pair = "#[cfg(windows)]\nconst F: &str = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../tests/fixtures/fake-bins/fake-seqd-flows.cmd\");\n#[cfg(not(windows))]\nconst G: &str = concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../tests/fixtures/fake-bins/fake-claude\");\n";
    assert!(scan(pair).is_empty(), "cfg const pair");
    // The path folded into a generated wrapper script is never spawned itself.
    let script = "let fake = root().join(\"tests/fixtures/fake-bins/fake-claude\");\nstd::fs::write(\n    bin.join(\"claude.cmd\"),\n    format!(\"@echo off\\r\\npython \\\"{}\\\" %*\\r\\n\", fake.display()),\n)\n.unwrap();\n";
    assert!(scan(script).is_empty(), "embedded in a .cmd shim");
    // A file gated to unix never runs the Windows path.
    let gated = "#![cfg(unix)]\nlet p = root().join(\"tests/fixtures/fake-bins/fake-claude\");\n";
    assert!(scan(gated).is_empty(), "unix-gated file");
    // A unix-gated arm that embeds the path is fine; a windows-gated one is exactly the bug to catch.
    let unix_arm = "#[cfg(unix)]\nfn f() -> PathBuf {\n    root().join(\"tests/fixtures/fake-bins/fake-claude\")\n}\n";
    assert!(scan(unix_arm).is_empty(), "unix-gated arm");
    let win_arm = "#[cfg(windows)]\nfn f() -> PathBuf {\n    root().join(\"tests/fixtures/fake-bins/fake-claude\")\n}\n";
    assert_eq!(scan(win_arm).len(), 1, "windows-gated bare path is the bug");
    // A dir join, a helper call and a name without a shim are not the bare path of a wrapped binary.
    for ok in [
        "let d = PathBuf::from(env!(\"CARGO_MANIFEST_DIR\")).join(\"../../tests/fixtures/fake-bins\");",
        "let p = bins().join(\"fake-claude\");",
        "let p = bin(\"fake-claude\");",
        "let p = root().join(\"tests/fixtures/fake-bins/fake-gh\");",
        "// .join(\"../../tests/fixtures/fake-bins/fake-acp\")",
    ] {
        assert!(scan(ok).is_empty(), "not a bare wrapped path: {ok}");
    }
    // The omission is found even when another construction in the same file wraps: marks in a different
    // statement belong to that construction, not to the bare one.
    let mixed = format!(
        "{bare}let q = root().join(\"tests/fixtures/fake-bins/fake-claude\")\n    .with_extension(if cfg!(windows) {{ \"cmd\" }} else {{ \"\" }});\n"
    );
    assert_eq!(scan(&mixed).len(), 1, "only the bare line flags");
    assert_eq!(scan(&mixed)[0].0, 2);
}

#[test]
fn every_fake_bin_path_carries_the_cmd_wrapper() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let subjects = wrapped_subjects(&repo.join("tests/fixtures"));
    assert!(
        subjects.len() >= MIN_BINS,
        "only {} wrappers found under tests/fixtures: the scan reads them",
        subjects.len()
    );
    for known in ["fake-claude", "fake-codex", "fake-acp", "fake-agent"] {
        assert!(
            subjects.iter().any(|s| s.ends_with(known)),
            "subjects missed {known}: {subjects:?}"
        );
    }
    let mut files = Vec::new();
    for dir in ["crates", "native", "tests"] {
        rust_files(&repo.join(dir), &mut files);
    }
    let mut checked = Vec::new();
    let mut missing = Vec::new();
    for path in files {
        let relative = path
            .strip_prefix(&repo)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        // This file holds the planted controls above, not spawn sites.
        if relative == "crates/seq-guards/tests/fake_bin_wrappers.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let n = source
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .filter(|l| hits(l, &subjects))
            .count();
        if n == 0 {
            continue;
        }
        for (line, text) in unwrapped_sites(&source, &subjects) {
            missing.push(format!("{relative}:{line}: {text}"));
        }
        checked.push((relative, n));
    }
    assert!(
        missing.is_empty(),
        "fake-bin paths without the .cmd wrapper idiom (spawn the shim or wrap the path):\n{}",
        missing.join("\n")
    );
    // The set is derived from the tree, so it must at least hold the references we know of.
    for known in [
        "crates/seq-shell/src/accounts.rs",
        "crates/core/src/groupchat.rs",
        "crates/daemon/tests/login_detected.rs",
        "crates/core/tests/fake_agent.rs",
    ] {
        assert!(
            checked.iter().any(|(f, _)| f == known),
            "scanner missed {known}"
        );
    }
    let total: usize = checked.iter().map(|(_, n)| n).sum();
    assert!(total >= MIN_SITES, "only {total} fake-bin references found");
}
