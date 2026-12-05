use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn agents_md_is_small_and_its_file_references_exist() {
    let root = root();
    let path = root.join("AGENTS.md");
    let bytes = std::fs::read(&path).unwrap();
    let size = bytes.len();
    assert!(
        size <= 9000,
        "RULE agents-md-size: AGENTS.md is {size} bytes, max 9000. FIX: move what a check enforces out of it, and leave only what no check catches."
    );

    let text = String::from_utf8(bytes).unwrap();
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '`' | '(' | ')' | '[' | ']'))
    {
        let Some(relative) = token
            .strip_prefix("docs/")
            .or_else(|| token.strip_prefix("scripts/"))
        else {
            continue;
        };
        let looks_like_file = relative
            .rsplit('/')
            .next()
            .is_some_and(|name| name.contains('.'));
        // A path with a placeholder (`scripts/<name>.test.mjs`) is a pattern, not a file.
        if looks_like_file && !relative.contains('<') {
            assert!(
                root.join(token).is_file(),
                "AGENTS.md references missing file: {token}"
            );
        }
    }
}

/// `native/` is formatted by hand and source-reading tests read its exact text, so a `cargo fmt` there must be a no-op
/// rather than a rule an agent has to remember.
#[test]
fn cargo_fmt_never_formats_native() {
    let config = root().join("native/rustfmt.toml");
    let text = std::fs::read_to_string(&config).unwrap_or_default();
    assert!(
        text.lines()
            .any(|l| l.replace(' ', "") == "disable_all_formatting=true"),
        "RULE native-hand-formatted: {} must say `disable_all_formatting = true`",
        config.display()
    );
}

/// Where a text cites the agent rules file by a rule's number: numbers move when the file changes, so a citation names
/// the rule instead.
fn numbered_citations(text: &str) -> Vec<String> {
    let mut out = vec![];
    for (i, _) in text.match_indices("AGENTS.md") {
        let after = &text[i + "AGENTS.md".len()..];
        let after = after.trim_start_matches(',').trim_start();
        let after = after.strip_prefix("hard ").unwrap_or(after);
        let Some(after) = after.strip_prefix("rule") else {
            continue;
        };
        let after = after.strip_prefix('s').unwrap_or(after).trim_start();
        if after.starts_with(|c: char| c.is_ascii_digit()) {
            out.push(text[i..].chars().take(30).collect());
        }
    }
    out
}

fn text_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            // Build output, vendored code, fixture repos with an AGENTS.md of their own, and the archive.
            if !matches!(
                name.as_str(),
                "target" | "node_modules" | "vendor" | "archive" | ".git"
            ) && !name.starts_with("bench-tasks")
            {
                text_files(&p, out);
            }
        } else if ["rs", "md", "mjs", "py", "toml", "yml"]
            .iter()
            .any(|x| p.extension().is_some_and(|e| e == *x))
        {
            out.push(p);
        }
    }
}

/// No code, test or doc cites an AGENTS.md rule by its number. Control: each planted shape is caught.
#[test]
fn agents_md_rules_are_cited_by_name() {
    // Built here so this file does not cite one itself.
    let planted = [
        "(F rule 6)",
        "(F, hard rule 9)",
        "F rules 4",
        "(F \"Fail closed\")",
    ]
    .join(" ")
    .replace('F', "AGENTS.md");
    assert_eq!(numbered_citations(&planted).len(), 3, "{planted}");
    let mut files = vec![];
    for d in ["crates", "native", "docs", "scripts", "tests", ".github"] {
        text_files(&root().join(d), &mut files);
    }
    let mut bad = vec![];
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        for c in numbered_citations(&text) {
            bad.push(format!("{}: {c}", f.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "RULE cite-by-name: cite an AGENTS.md rule by its name, as in AGENTS.md \"Fail closed\":\n{}",
        bad.join("\n")
    );
}

/// AGENTS.md's layout names every crate under crates/: the block went stale by six crates before this check.
#[test]
fn agents_md_layout_names_every_crate() {
    let text = std::fs::read_to_string(root().join("AGENTS.md")).unwrap();
    let mut missing = vec![];
    for e in std::fs::read_dir(root().join("crates")).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if e.path().join("Cargo.toml").is_file() && !text.contains(&format!("crates/{name} ")) {
            missing.push(name);
        }
    }
    missing.sort();
    assert!(
        missing.is_empty(),
        "RULE agents-md-layout: add a line to AGENTS.md's layout for {missing:?}"
    );
}
