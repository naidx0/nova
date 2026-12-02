//! A shadow is one the theme names (`.shadow(t.shadow_popover())`): there is one for what floats over the page, and
//! nothing else has a shadow (`docs/design/TOKENS.md`, section 8). In every crate under `native/`, each of these is a
//! shadow a file made for itself:
//!
//! - `BoxShadow { .. }` written out;
//! - one of gpui's ready-made shadows, `.shadow_sm()` to `.shadow_2xl()`.
//!
//! [`HOMES`] lists where a shadow may be written. Every other file's count is in `raw-shadows-allow.txt`, which may
//! only go down: a file over its count fails, and a file under it fails too and asks for the lower count. Test
//! files, `#[cfg(test)]` items and comment lines are not screens.

use super::raw_colours::{is_test_file, parse_allow, sources, without_test_items};
use seq_guards::repo_root;
use std::collections::BTreeMap;

const ALLOW: &str = "crates/seq-guards/raw-shadows-allow.txt";

/// Where a shadow is written, from `native/`.
const HOMES: [(&str, &str); 2] = [
    ("kit/src/theme.rs", "the theme's shadows"),
    (
        "kit/src/glass.rs",
        "the glass of the first run, which stands over the sky",
    ),
];

/// gpui's ready-made shadows.
const READY: [&str; 7] = [
    ".shadow_2xs()",
    ".shadow_xs()",
    ".shadow_sm()",
    ".shadow_md()",
    ".shadow_lg()",
    ".shadow_xl()",
    ".shadow_2xl()",
];

/// The shadows one file's source makes for itself.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    let ready: usize = READY.iter().map(|r| code.matches(r).count()).sum();
    let written = code
        .match_indices("BoxShadow")
        .filter(|(i, _)| {
            let (before, rest) = (&code[..*i], &code[i + 9..]);
            // `BoxShadow {` builds one, unless it closes a function's return type.
            !before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                && rest.trim_start().starts_with('{')
                && !before.trim_end().ends_with("->")
        })
        .count();
    ready + written
}

/// Every file whose count differs from its allowance, in words.
fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!(
                "{path}: {n} shadows of its own, {a} allowed (what floats over the page takes `t.shadow_popover()`; nothing else has a shadow; docs/design/TOKENS.md lists them)"
            ));
        } else if n < a {
            out.push(format!(
                "{path}: down to {n}, lower its line in {ALLOW} from {a} to {n}"
            ));
        }
    }
    for (path, &a) in allow {
        if !found.contains_key(path) {
            out.push(format!(
                "{path}: down to 0, remove its line from {ALLOW} (was {a})"
            ));
        }
    }
    out
}

/// Positive controls: a shadow written out and a ready-made one are found, and a file over its allowance fails.
/// Negative controls: the theme's shadows, no shadow, a function that returns one, a comment and a test pass, and a
/// file at its allowance passes.
#[test]
fn the_shadow_lint_finds_a_shadow_of_its_own_and_passes_the_themes() {
    assert_eq!(
        count("d.shadow(vec![BoxShadow { color: c, offset: o, blur_radius: b, spread_radius: s, inset: false }])"),
        1,
        "a shadow written out"
    );
    assert_eq!(
        count("d.shadow(vec![gpui::BoxShadow {\n    color: c,\n}])"),
        1,
        "by its path, over lines"
    );
    assert_eq!(count("card(cx).shadow_md()"), 1, "a ready-made shadow");
    assert_eq!(
        count("a.shadow_sm(); b.shadow_2xl()"),
        2,
        "two ready-made ones"
    );
    assert_eq!(
        count("d.shadow(t.shadow_popover())"),
        0,
        "the theme's shadow"
    );
    assert_eq!(
        count("d.shadow(t.shadow_toast()).shadow(Vec::new())"),
        0,
        "the theme's, and none at all"
    );
    assert_eq!(
        count(
            "fn drop(y: f32) -> BoxShadow {\n    theme_shadow(y)\n}\nuse gpui::{BoxShadow, Hsla};"
        ),
        0,
        "a function that returns one, and an import"
    );
    assert_eq!(
        count("// d.shadow_md() was the old card\n"),
        0,
        "a comment line"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n    fn g() { d.shadow_md() }\n}"),
        0,
        "a #[cfg(test)] module"
    );

    let allow = parse_allow("# comment\nscenes/src/a.rs 1\n");
    let found: BTreeMap<_, _> = [("scenes/src/a.rs".to_string(), 1)].into();
    assert!(problems(&found, &allow).is_empty(), "at the allowance");
    let mut planted = found.clone();
    planted.insert("scenes/src/a.rs".into(), 2);
    planted.insert("scenes/src/new.rs".into(), 1);
    let p = problems(&planted, &allow);
    assert_eq!(
        p.len(),
        2,
        "one more in a listed file and one in a new file: {p:?}"
    );
    assert_eq!(
        problems(&BTreeMap::new(), &allow).len(),
        1,
        "a file that has none must drop its line"
    );
}

#[test]
fn no_file_outside_the_theme_makes_a_shadow_of_its_own() {
    let native = repo_root().join("native");
    for (home, holds) in HOMES {
        assert!(
            native.join(home).exists(),
            "{home} ({holds}) is gone: drop it from HOMES"
        );
    }
    let mut files = vec![];
    for krate in std::fs::read_dir(&native).expect("native/").flatten() {
        if krate.file_name() != "vendor" && krate.file_name() != "target" {
            sources(&krate.path().join("src"), &mut files);
        }
    }
    let mut found = BTreeMap::new();
    let mut read = 0;
    for f in &files {
        let rel = f
            .strip_prefix(&native)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(f).unwrap();
        if HOMES.iter().any(|(home, _)| rel == *home) || is_test_file(&rel, &text) {
            continue;
        }
        read += 1;
        let n = count(&text);
        if n > 0 {
            found.insert(rel, n);
        }
    }
    assert!(
        read > 200,
        "control: the scan reads the app's source ({read} files)"
    );
    let allow = parse_allow(&std::fs::read_to_string(repo_root().join(ALLOW)).unwrap_or_default());
    let p = problems(&found, &allow);
    let now: Vec<String> = found.iter().map(|(f, n)| format!("{f} {n}")).collect();
    assert!(
        p.is_empty(),
        "{}\n\ncounts now:\n{}",
        p.join("\n"),
        now.join("\n")
    );
}
