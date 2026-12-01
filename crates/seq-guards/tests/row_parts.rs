//! A list row's parts come from the kit's item row (`nova_kit::controls::item`), never from a screen's own: its lead is
//! the kit's (`logo_lead`, `glyph_lead`: one icon size in one column) or a face, its done state the kit's status mark (a
//! check and a word), and a button at its end the row size. So in `native/scenes/src` each of these is one offender:
//!
//! - `logos::logo(`: a logo sized and placed by the screen, outside the kit's lead column;
//! - a `check` icon in the done colour (`icon("check"` with `t.ok` on one line): a bare check with no word;
//! - an outline `Button::setting(` made `.large()` on one line: a row's button at the dialog size.
//!
//! Today's offenders are counted per file in `row-parts-allow.txt`, which may only go down: a file over its count fails
//! (a new one), a file under it fails too and asks for the lower count. `*_tests.rs` files and `#[cfg(test)]` items are
//! test renders, not screens.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ALLOW: &str = "crates/seq-guards/row-parts-allow.txt";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The source with every `#[cfg(test)]` item cut, from its attribute to the end of the item's braces.
fn without_tests(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut rest = src;
    while let Some(i) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..i]);
        let after = &rest[i..];
        let Some(open) = after.find('{') else {
            return out;
        };
        let mut depth = 0usize;
        let mut end = after.len();
        for (k, c) in after[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + k + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// The offenders in one file's source.
fn count(src: &str) -> usize {
    without_tests(src)
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| {
            let bare_logo = l.matches("logos::logo(").count();
            let bare_check = usize::from(l.contains("icon(\"check\"") && l.contains("t.ok"));
            let big_row_button = usize::from(
                l.contains("Button::setting(")
                    && l.contains("ButtonKind::Secondary")
                    && l.contains(".large()"),
            );
            bare_logo + bare_check + big_row_button
        })
        .sum()
}

fn scan(dir: &Path, base: &Path, out: &mut BTreeMap<String, usize>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan(&p, base, out);
        } else if p.extension().is_some_and(|x| x == "rs")
            && !p.to_string_lossy().ends_with("_tests.rs")
        {
            let n = count(&std::fs::read_to_string(&p).unwrap());
            if n > 0 {
                let rel = p
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, n);
            }
        }
    }
}

fn parse_allow(text: &str) -> BTreeMap<String, usize> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (path, n) = l.rsplit_once(' ').expect("`path count` per line");
            (path.trim().to_string(), n.parse().expect("a count"))
        })
        .collect()
}

fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!("{path}: {n} hand-made row parts, {a} allowed (use the kit's ItemRow: logo_lead, End::Status, End::Buttons)"));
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

/// Positive controls: each kind of hand-made part is found, and a file over its allowance fails. Negative controls: the
/// kit's own parts, comments and test items pass, and a file at its allowance passes.
#[test]
fn the_row_parts_scan_finds_each_planted_part() {
    assert_eq!(
        count("let lead = nova_kit::logos::logo(&p.name, 20., &t);"),
        1,
        "a bare logo"
    );
    assert_eq!(
        count("div().child(icon(\"check\", 16., t.ok))"),
        1,
        "a bare check in the done colour"
    );
    assert_eq!(
        count("Button::setting(id, \"Sign in\", ButtonKind::Secondary).large()"),
        1,
        "a dialog-size row button"
    );
    assert_eq!(
        count("let lead = logo_lead(&p.name, \"terminal\", &t);"),
        0,
        "the kit's lead"
    );
    assert_eq!(
        count("row.end(End::Status(StatusMark::ok(\"x\", \"Signed in\")))"),
        0,
        "the kit's status mark"
    );
    assert_eq!(
        count("Button::setting(id, \"Sign in\", ButtonKind::Secondary)"),
        0,
        "a row-size button"
    );
    assert_eq!(
        count("Button::primary(id, \"Continue\").large()"),
        0,
        "a dialog's own action"
    );
    assert_eq!(
        count("Button::setting(id, \"Back\", ButtonKind::Text).large()"),
        0,
        "a top bar's word button"
    );
    assert_eq!(count("// logos::logo( in a comment"), 0, "a comment");
    assert_eq!(
        count(
            "#[cfg(test)]\nmod tests {\n    fn f() { logos::logo(\"x\", 1., &t); }\n}\nfn g() {}"
        ),
        0,
        "a test item"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod tests {}\nfn g() { logos::logo(\"x\", 1., &t); }"),
        1,
        "code after a test item is read"
    );
    let found: BTreeMap<String, usize> = [("scenes/a.rs".to_string(), 2)].into();
    assert_eq!(
        problems(&found, &[("scenes/a.rs".to_string(), 2)].into()).len(),
        0,
        "at its allowance"
    );
    assert_eq!(
        problems(&found, &[("scenes/a.rs".to_string(), 1)].into()).len(),
        1,
        "over it"
    );
    assert_eq!(problems(&found, &BTreeMap::new()).len(), 1, "a new file");
    assert_eq!(
        problems(&found, &[("scenes/a.rs".to_string(), 3)].into()).len(),
        1,
        "under it: lower the line"
    );
}

#[test]
fn scenes_add_no_hand_made_row_parts() {
    let base = root().join("native/scenes/src");
    let mut found = BTreeMap::new();
    scan(&base, &base, &mut found);
    let allow = parse_allow(&std::fs::read_to_string(root().join(ALLOW)).unwrap_or_default());
    assert!(
        found.len() > 3,
        "control: the scan reads the scenes ({} files with parts)",
        found.len()
    );
    let p = problems(&found, &allow);
    let now: Vec<String> = found.iter().map(|(f, n)| format!("{f} {n}")).collect();
    assert!(
        p.is_empty(),
        "{}\n\ncounts now:\n{}",
        p.join("\n"),
        now.join("\n")
    );
}
