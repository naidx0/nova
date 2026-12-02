//! A corner is a name of `units::radius` (`.rounded(u(radius::CARD))`), or a full pill (`.rounded_full()`)
//! (`docs/design/TOKENS.md`, section 4). In every crate under `native/`, `.rounded(u(6.))` with the number written
//! out is a corner nobody named, and so is any side of it (`.rounded_t(u(3.))`).
//!
//! `native/kit/tests/brand_corners.rs` holds a card and a group of rows to the brand book; this guard holds every
//! other box. Each file's count is in `raw-corners-allow.txt`, which may only go down: a file over its count fails,
//! and a file under it fails too and asks for the lower count. Test files, `#[cfg(test)]` items and comment lines
//! are not screens.

use super::raw_colours::{is_test_file, parse_allow, sources, without_test_items};
use seq_guards::repo_root;
use std::collections::BTreeMap;

const ALLOW: &str = "crates/seq-guards/raw-corners-allow.txt";

/// Where the corners are named, from `native/`.
const HOME: &str = "kit/src/units.rs";

const CALL: &str = ".rounded";

/// Whether a call's arguments open with a length written out: `u(6.)`, `px(2.5)`, `nova_kit::u(8.)`.
fn written_out(args: &str) -> bool {
    let args = args.trim_start();
    let end = args
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .unwrap_or(args.len());
    let (callee, rest) = args.split_at(end);
    let name = callee.rsplit("::").next().unwrap_or(callee);
    (name == "u" || name == "px")
        && rest.strip_prefix('(').is_some_and(|inner| {
            inner
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit() || c == '.')
        })
}

/// The corners one file's source sets as a number.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    code.match_indices(CALL)
        .filter(|(i, _)| {
            // `.rounded(`, or one side of it: `.rounded_t(`, `.rounded_tl(`.
            let side = code[i + CALL.len()..]
                .trim_start_matches(|c: char| c == '_' || c.is_ascii_lowercase());
            side.strip_prefix('(').is_some_and(written_out)
        })
        .count()
}

/// Every file whose count differs from its allowance, in words.
fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!(
                "{path}: {n} corners set as a number, {a} allowed (use a name of `nova_kit::units::radius`, or `.rounded_full()` for a pill; docs/design/TOKENS.md lists them)"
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

/// Positive controls: a corner written out is found on a box and on one side, and a file over its allowance fails.
/// Negative controls: a named corner, a pill, a constant, a corner worked out from a size, a comment and a test
/// pass, and a file at its allowance passes.
#[test]
fn the_corner_lint_finds_a_number_and_passes_a_name() {
    assert_eq!(count("div().rounded(u(6.))"), 1, "a corner written out");
    assert_eq!(
        count("div().rounded(px(2.5)).rounded_t(u(3.))"),
        2,
        "in px, and one side"
    );
    assert_eq!(
        count("div().rounded(nova_kit::u(8.)).rounded_tl( u( 4. ) )"),
        2,
        "by its path, and with room in it"
    );
    assert_eq!(count("div().rounded(u(radius::CARD))"), 0, "a named corner");
    assert_eq!(
        count("div().rounded(u(nova_kit::units::radius::ROW)).rounded_full()"),
        0,
        "by its path, and a pill"
    );
    assert_eq!(
        count("div().rounded(u(CARD_R)).rounded(u(BAR_H / 2.)).rounded_t(r)"),
        0,
        "a constant, half a height, a value passed in"
    );
    assert_eq!(count("// was .rounded(u(6.))\n"), 0, "a comment line");
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n    fn g() { div().rounded(u(6.)) }\n}"),
        0,
        "a #[cfg(test)] module"
    );

    let allow = parse_allow("# comment\nscenes/src/a.rs 2\n");
    let found: BTreeMap<_, _> = [("scenes/src/a.rs".to_string(), 2)].into();
    assert!(problems(&found, &allow).is_empty(), "at the allowance");
    let mut planted = found.clone();
    planted.insert("scenes/src/a.rs".into(), 3);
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
        "a file that sets none must drop its line"
    );
}

#[test]
fn no_box_outside_the_allow_list_sets_a_corner_as_a_number() {
    let native = repo_root().join("native");
    let home = std::fs::read_to_string(native.join(HOME)).unwrap_or_default();
    assert!(
        home.contains("pub mod radius {"),
        "{HOME} names the corners in `pub mod radius`"
    );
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
        if is_test_file(&rel, &text) {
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
