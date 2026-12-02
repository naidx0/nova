//! What paints over what is a name of `units::layer` (`gpui::deferred(card).with_priority(layer::CARD)`): five
//! layers, each with what it is for (`docs/design/TOKENS.md`, section 10). In every crate under `native/`,
//! `.with_priority(2)` with the number written out is a layer nobody named: two screens that pick the same number
//! for different things paint in whichever order they were written.
//!
//! Each file's count is in `raw-layers-allow.txt`, which may only go down: a file over its count fails, and a file
//! under it fails too and asks for the lower count. Test files, `#[cfg(test)]` items and comment lines are not
//! screens.

use super::raw_colours::{is_test_file, parse_allow, sources, without_test_items};
use seq_guards::repo_root;
use std::collections::BTreeMap;

const ALLOW: &str = "crates/seq-guards/raw-layers-allow.txt";

/// Where the layers are named, from `native/`.
const HOME: &str = "kit/src/units.rs";

const CALL: &str = "with_priority(";

/// The layers one file's source sets as a bare number.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    code.match_indices(CALL)
        .filter(|(i, _)| {
            code[i + CALL.len()..]
                .trim_start()
                .starts_with(|c: char| c.is_ascii_digit())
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
                "{path}: {n} layers set as a bare number, {a} allowed (use a name of `nova_kit::units::layer`, or add one there; docs/design/TOKENS.md lists them)"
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

/// Positive controls: a bare number is found however the call is spelled, and a file over its allowance fails.
/// Negative controls: a named layer, a constant, a comment and a test pass, and a file at its allowance passes.
#[test]
fn the_layer_lint_finds_a_bare_number_and_passes_a_name() {
    assert_eq!(
        count("gpui::deferred(card).with_priority(2)"),
        1,
        "a bare number"
    );
    assert_eq!(
        count("deferred(a).with_priority(1); deferred(b).with_priority( 3 )"),
        2,
        "two on a line, one with room in it"
    );
    assert_eq!(
        count("gpui::deferred(card).with_priority(nova_kit::units::layer::PICKER)"),
        0,
        "a named layer"
    );
    assert_eq!(
        count("gpui::deferred(root).with_priority(super::PRIORITY)"),
        0,
        "a constant"
    );
    assert_eq!(count("// was .with_priority(2)\n"), 0, "a comment line");
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n    fn g() { deferred(c).with_priority(9) }\n}"),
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
fn no_screen_sets_a_layer_as_a_bare_number() {
    let native = repo_root().join("native");
    let home = std::fs::read_to_string(native.join(HOME)).unwrap_or_default();
    assert!(
        home.contains("pub mod layer {"),
        "{HOME} names the layers in `pub mod layer`"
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
