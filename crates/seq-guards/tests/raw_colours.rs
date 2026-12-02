//! A colour on a screen is a role of the theme (`cx.theme().text2`), never one a file writes for itself: a role has a
//! light and a dark value and a name that says what it is for, and a raw colour has neither (`docs/design/TOKENS.md`,
//! section 1). In every crate under `native/`, each of these is one raw colour:
//!
//! - a hex of six or eight digits (`rgb(0x141414)`, `const FILL: u32 = 0x2a2a2e`);
//! - `hsla(..)` or `Hsla { h: .. }` written with numbers;
//! - one of gpui's named colours (`gpui::black()`, `gpui::white()`).
//!
//! "No colour" is `gpui::transparent_black()`, which is none of these. A role at an alpha (`t.text1.opacity(0.5)`,
//! `Hsla { a: 0.5, ..t.text1 }`) still reads the theme, so it is not one either.
//!
//! A palette file is where colours are written down: [`HOMES`] lists them, each with what it holds. Every other
//! file's raw colours are counted in `raw-colours-allow.txt`, which may only go down: a file over its count fails (a
//! new raw colour), and a file under it fails too and asks for the lower count. Test files, `#[cfg(test)]` items and
//! comment lines are not screens.

use seq_guards::repo_root;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const ALLOW: &str = "crates/seq-guards/raw-colours-allow.txt";

/// The palette files, from `native/`: where colours are written. A folder ends in `/`.
const HOMES: [(&str, &str); 6] = [
    ("kit/src/theme.rs", "the colour roles"),
    (
        "kit/src/marks/",
        "Pilot faces: the colours one can wear and how one is drawn",
    ),
    ("kit/src/logos.rs", "the logo gradient"),
    (
        "kit/src/glass.rs",
        "the glass of the first run, over the sky",
    ),
    (
        "scenes/src/pages/surfaces/tokens.rs",
        "the coding panes: diffs, the file tree and previews",
    ),
    ("surfaces/src/terminal.rs", "the terminal's own palette"),
];

/// gpui's named colours.
const NAMED: [&str; 6] = [
    "black()", "white()", "red()", "green()", "blue()", "yellow()",
];

/// The source without its `#[cfg(test)]` items and its comment lines. An item ends at the line that closes it at its
/// own indentation. Braces are not counted: the app's tests quote code, and a lone brace in a string ends a count
/// early.
pub(super) fn without_test_items(src: &str) -> String {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut out = String::new();
    // `Some` inside a `#[cfg(test)]` item: the attribute's indentation, and whether the item's first line is past.
    let mut test_item: Option<(usize, bool)> = None;
    for line in src.lines() {
        let mut text = line.trim();
        if test_item.is_none() {
            match text.strip_prefix("#[cfg(test)]") {
                Some(rest) => {
                    test_item = Some((indent(line), false));
                    text = rest.trim();
                }
                None => {
                    if !text.starts_with("//") {
                        out.push_str(line);
                        out.push('\n');
                    }
                    continue;
                }
            }
        }
        let Some((at, started)) = test_item.as_mut() else {
            continue;
        };
        if text.is_empty() || text.starts_with("#[") || text.starts_with("//") {
            continue;
        }
        // A line of a string that a test quotes can stand at the item's indentation too, so the closing line opens
        // with a closing bracket as well.
        let closes = text.ends_with(['}', ';', ',']);
        let own = indent(line) == *at && text.starts_with(['}', ']', ')']);
        if closes && (!*started || own) {
            test_item = None;
        } else {
            *started = true;
        }
    }
    out
}

/// Whether what follows is a number: a colour written out, not one read from somewhere.
fn literal(s: &str) -> bool {
    s.trim_start()
        .starts_with(|c: char| c.is_ascii_digit() || c == '.' || c == '-')
}

/// The raw colours in one file's source.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    let mut n = 0;
    let mut skip = 0;
    for (i, _) in code.char_indices() {
        if i < skip {
            continue;
        }
        let (before, rest) = code.split_at(i);
        if before.ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        if let Some(digits) = rest.strip_prefix("0x") {
            let len = digits.bytes().take_while(|c| c.is_ascii_hexdigit()).count();
            if len == 6 || len == 8 {
                n += 1;
            }
            skip = i + 2 + len;
        } else if let Some(args) = rest.strip_prefix("hsla(") {
            if literal(args) {
                n += 1;
            }
        } else if let Some(body) = rest
            .strip_prefix("Hsla")
            .and_then(|r| r.trim_start().strip_prefix('{'))
        {
            if body.trim_start().strip_prefix("h:").is_some_and(literal) {
                n += 1;
            }
        } else if NAMED.iter().any(|name| rest.starts_with(name))
            && (before.ends_with("gpui::") || !before.ends_with(['.', ':']))
        {
            n += 1;
        }
    }
    n
}

pub(super) fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// A file of tests: its name says so, or it is a test module all through.
pub(super) fn is_test_file(rel: &str, text: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    name.ends_with("_tests.rs")
        || name == "tests.rs"
        || name.starts_with("tests_")
        || text.contains("#![cfg(test)]")
}

pub(super) fn parse_allow(text: &str) -> BTreeMap<String, usize> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (path, n) = l.rsplit_once(' ').expect("`path count` per line");
            (path.trim().to_string(), n.parse().expect("a count"))
        })
        .collect()
}

/// Every file whose count differs from its allowance, in words.
fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!(
                "{path}: {n} raw colours, {a} allowed (read a role of the theme, `cx.theme().text2`; no colour is `gpui::transparent_black()`; docs/design/TOKENS.md lists the roles)"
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

/// Positive controls: each way of writing a colour is found, and a file over its allowance fails. Negative controls:
/// a role, a role at an alpha, no colour, a number that is not a colour, a comment and a test pass, and a file at its
/// allowance passes.
#[test]
fn the_colour_lint_finds_a_planted_colour_and_passes_the_theme() {
    assert_eq!(count("div().bg(rgb(0xff0000))"), 1, "a hex");
    assert_eq!(
        count("const FILL: u32 = 0x2a2a2e;"),
        1,
        "a hex kept as a number"
    );
    assert_eq!(count("glass(0xffffffb8)"), 1, "a hex with its alpha");
    assert_eq!(
        count("div().bg(hsla(0., 0., 0., 0.4))"),
        1,
        "an hsla written out"
    );
    assert_eq!(
        count("div().bg(gpui::hsla(0.58, 1., 0.74, 1.))"),
        1,
        "by its path too"
    );
    assert_eq!(
        count("let c = Hsla { h: 0.5, s: 1., l: 0.5, a: 1. };"),
        1,
        "the struct written out"
    );
    assert_eq!(
        count("label(s, Role::META, gpui::white())"),
        1,
        "a named colour"
    );
    assert_eq!(
        count("use gpui::black;\nfn f() { g(black()) }"),
        1,
        "a named colour, imported"
    );
    assert_eq!(
        count("mix(rgb(0x141414).into(), gpui::white(), h)"),
        2,
        "two on a line"
    );

    assert_eq!(count("div().bg(t.fill).text_color(t.text2)"), 0, "roles");
    assert_eq!(
        count("div().bg(t.text1.opacity(0.5)).border_color(Hsla { a: 0.5, ..t.text1 })"),
        0,
        "a role at an alpha"
    );
    assert_eq!(
        count("mix(gpui::transparent_black(), t.hover, h)"),
        0,
        "no colour"
    );
    assert_eq!(
        count("let c = hsla(h, s, l, a); let d = c.to_hsla(0.5);"),
        0,
        "an hsla built from values, and a method that ends in the word"
    );
    assert_eq!(
        count("seed ^ 0x9e3779b97f4a7c15; mask & 0xff; id == 0x1f"),
        0,
        "hex numbers that are not colours"
    );
    assert_eq!(
        count("palette.white(); Tone::black()"),
        0,
        "another type's method"
    );
    assert_eq!(
        count("// rgb(0xff0000) was the old fill\n    /// `gpui::white()`"),
        0,
        "comment lines"
    );
    assert_eq!(
        count("fn f() {}\n#[cfg(test)]\nmod t {\n    fn g() { rgb(0xff0000) }\n}"),
        0,
        "a #[cfg(test)] module"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n}\nfn f() { rgb(0xff0000) }"),
        1,
        "code after a test module counts"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n    const S: &str = \"a {\nb;\n\";\n    fn g() { rgb(0xff0000) }\n}\nfn f() { rgb(0x00ff00) }"),
        1,
        "a test that quotes a lone brace, with a line of its string at the margin, ends where it closes"
    );
    assert_eq!(
        count("impl A {\n    #[cfg(test)]\n    fn g() -> Hsla {\n        rgb(0xff0000).into()\n    }\n    fn f() { rgb(0x00ff00) }\n}"),
        1,
        "a #[cfg(test)] item inside another ends at its own indentation"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod tests;\nfn f() { rgb(0x00ff00) }"),
        1,
        "a one-line #[cfg(test)] item"
    );

    assert!(is_test_file("scenes/src/chat/dm_tests.rs", ""));
    assert!(is_test_file("scenes/src/pages/home/tests.rs", ""));
    assert!(is_test_file("kit/src/marks/x.rs", "#![cfg(test)]\n"));
    assert!(!is_test_file("scenes/src/chat/items.rs", "fn f() {}"));

    let allow = parse_allow("# comment\nscenes/src/a.rs 2\nscenes/src/b.rs 1\n");
    let found: BTreeMap<_, _> = [
        ("scenes/src/a.rs".to_string(), 2),
        ("scenes/src/b.rs".to_string(), 1),
    ]
    .into();
    assert!(problems(&found, &allow).is_empty(), "at the allowance");
    let mut planted = found.clone();
    planted.insert("scenes/src/a.rs".into(), 3);
    planted.insert("scenes/src/new.rs".into(), 1);
    let p = problems(&planted, &allow);
    assert_eq!(
        p.len(),
        2,
        "one more colour in a listed file and one in a new file: {p:?}"
    );
    let mut shrunk = found.clone();
    shrunk.remove("scenes/src/b.rs");
    assert_eq!(
        problems(&shrunk, &allow).len(),
        1,
        "a file that lost its colours must drop its line"
    );
}

#[test]
fn no_file_outside_the_palettes_writes_a_colour_of_its_own() {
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
        if HOMES.iter().any(|(home, _)| rel.starts_with(home)) || is_test_file(&rel, &text) {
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
