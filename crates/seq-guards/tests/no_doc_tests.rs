//! The gate runs Rust tests under cargo-nextest, which does not run doc tests. So a doc comment must not hold a code
//! fence that rustdoc would compile and run: it would pass the gate without ever running. Fence a non-Rust example as
//! `text`, `console`, `json` and so on, or mark a Rust one `ignore` (and put the check in a real test).
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Whether a fence info string makes rustdoc run the block: empty, `rust`, or a rust-only modifier list.
fn runs_as_doctest(info: &str) -> bool {
    info.split(',').map(str::trim).all(|t| {
        matches!(
            t,
            "" | "rust"
                | "no_run"
                | "should_panic"
                | "compile_fail"
                | "edition2018"
                | "edition2021"
                | "edition2024"
        )
    })
}

/// `file:line` of every doc-comment fence in `src` that would run as a doc test.
fn doctests(file: &str, src: &str) -> Vec<String> {
    let mut out = vec![];
    let mut open = false;
    for (i, line) in src.lines().enumerate() {
        let t = line.trim_start();
        let Some(body) = t.strip_prefix("///").or_else(|| t.strip_prefix("//!")) else {
            open = false;
            continue;
        };
        let Some(info) = body.trim_start().strip_prefix("```") else {
            continue;
        };
        if open {
            open = false;
        } else {
            open = true;
            if runs_as_doctest(info.trim()) {
                out.push(format!("{file}:{}", i + 1));
            }
        }
    }
    out
}

#[test]
fn the_detector_finds_a_planted_doctest_and_ignores_the_rest() {
    // Positive control: each of these runs under rustdoc.
    assert_eq!(
        doctests("a.rs", "/// ```\n/// let a = 1;\n/// ```\n").len(),
        1
    );
    assert_eq!(
        doctests("a.rs", "//! ```rust\n//! let a = 1;\n//! ```\n").len(),
        1
    );
    assert_eq!(
        doctests("a.rs", "/// ```no_run\n/// x();\n/// ```\n").len(),
        1
    );
    // Negative controls: these never run.
    assert!(doctests("a.rs", "/// ```text\n/// x\n/// ```\n").is_empty());
    assert!(doctests("a.rs", "/// ```ignore\n/// x\n/// ```\n").is_empty());
    assert!(doctests("a.rs", "/// ```json\n/// {}\n/// ```\n").is_empty());
    assert!(doctests("a.rs", "// ```\n").is_empty());
}

#[test]
fn no_doc_comment_holds_a_fence_that_only_rustdoc_would_run() {
    let mut cmd = Command::new("git");
    cmd.args(["ls-files", "*.rs"]).current_dir(root());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: a test never flashes a console
    }
    let out = cmd.output().expect("git ls-files");
    assert!(out.status.success(), "git ls-files failed");
    let mut found = vec![];
    for rel in String::from_utf8_lossy(&out.stdout).lines() {
        if rel.contains("/vendor/") {
            continue;
        }
        if let Ok(src) = std::fs::read_to_string(root().join(rel)) {
            found.extend(doctests(rel, &src));
        }
    }
    assert!(
        found.is_empty(),
        "doc tests the nextest gate would not run (fence them `text` or `ignore`): {found:?}"
    );
}
