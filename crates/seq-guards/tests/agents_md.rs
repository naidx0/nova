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
        "RULE agents-md-size: AGENTS.md is {size} bytes, max 9000. FIX: move measurements to docs/footprint.md."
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
        if looks_like_file {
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
