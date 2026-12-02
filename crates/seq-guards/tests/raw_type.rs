//! Text is a role of `typeface.rs` (`label("Ready", Role::NAME, t.text1)`): a role holds a size, a weight and a face,
//! and its line follows from them (`docs/design/TOKENS.md`, section 2). In every crate under `native/`, outside
//! `kit/src/typeface.rs`, each of these is text set by hand:
//!
//! - `.text_size(..)`, `.line_height(..)` or `.font_weight(..)` on an element;
//! - a role built in place, `Role { .. }`, whatever it starts from, or `role(13.5, ..)`;
//! - `mono(text, 13., ..)`: machine text at a size written out. `label(text, Role::MONO, ..)` is the same line.
//!
//! `native/kit/tests/brand_type.rs` holds every size to the brand book's table; this guard holds the way it is set.
//! Each file's count is in `raw-type-allow.txt`, which may only go down: a file over its count fails, and a file
//! under it fails too and asks for the lower count. Test files, `#[cfg(test)]` items and comment lines are not
//! screens.

use super::raw_colours::{is_test_file, parse_allow, sources, without_test_items};
use seq_guards::repo_root;
use std::collections::BTreeMap;

const ALLOW: &str = "crates/seq-guards/raw-type-allow.txt";

/// Where roles are written, from `native/`.
const HOME: &str = "kit/src/typeface.rs";

const CALLS: [&str; 3] = [".text_size(", ".line_height(", ".font_weight("];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `s` opens with a number written out and nothing more: `13.`, `12.5`, `11.0f32`, then a comma or the
/// call's end.
fn number(s: &str) -> bool {
    let s = s.trim_start();
    let s = s.strip_prefix('-').unwrap_or(s);
    let digits = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '_'))
        .unwrap_or(s.len());
    if !s[..digits].contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let rest = &s[digits..];
    let rest = rest.strip_prefix("f32").unwrap_or(rest);
    rest.trim_start().starts_with([',', ')'])
}

/// Whether the call whose arguments open `args` has a number written out as argument `nth`, counted from 0.
fn literal_arg(args: &str, nth: usize) -> bool {
    if nth == 0 {
        return number(args);
    }
    let (mut depth, mut at, mut quote, mut escaped) = (0, 0, false, false);
    for (i, c) in args.char_indices() {
        if quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                quote = false;
            }
            continue;
        }
        match c {
            '"' => quote = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                if depth == 0 {
                    return false;
                }
                depth -= 1;
            }
            ',' if depth == 0 => {
                at += 1;
                if at == nth {
                    return number(&args[i + 1..]);
                }
            }
            _ => {}
        }
    }
    false
}

/// What follows the opening bracket of each call of the free function `name`: not a method, not its definition.
fn calls<'a>(code: &'a str, name: &str) -> Vec<&'a str> {
    let open = format!("{name}(");
    code.match_indices(&open)
        .filter(|(i, _)| {
            let before = &code[..*i];
            !before.ends_with(|c: char| is_ident(c) || c == '.')
                && !before.trim_end().ends_with("fn")
        })
        .map(|(i, _)| &code[i + open.len()..])
        .collect()
}

/// The places one file's source sets text by hand.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    let mut n: usize = CALLS.iter().map(|c| code.matches(c).count()).sum();
    for (i, _) in code.match_indices("Role") {
        let (before, rest) = (&code[..i], &code[i + 4..]);
        // `Role {` opens a role built in place, unless it is the type's own item or a function's return type.
        let head = before.trim_end();
        let item = ["->", "impl", "struct", " for"]
            .iter()
            .any(|k| head.ends_with(k));
        if !before.ends_with(is_ident) && rest.trim_start().starts_with('{') && !item {
            n += 1;
        }
    }
    n += calls(&code, "mono")
        .iter()
        .filter(|a| literal_arg(a, 1))
        .count();
    n += calls(&code, "role")
        .iter()
        .filter(|a| literal_arg(a, 0))
        .count();
    n
}

/// Every file whose count differs from its allowance, in words.
fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!(
                "{path}: text set by hand {n} times, {a} allowed (draw it with a role, `label(text, Role::NAME, colour)` or `styled(Role::MONO, colour)`; docs/design/TOKENS.md lists the roles)"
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

/// Positive controls: each way of setting text by hand is found, and a file over its allowance fails. Negative
/// controls: a role by name, a size read from a role, the type's own items, another function, a comment and a test
/// pass, and a file at its allowance passes.
#[test]
fn the_type_lint_finds_text_set_by_hand_and_passes_a_role() {
    assert_eq!(count("div().text_size(px(13.))"), 1, "a size");
    assert_eq!(count("d.line_height(px(18.))"), 1, "a line");
    assert_eq!(count("d.font_weight(FontWeight::MEDIUM)"), 1, "a weight");
    assert_eq!(
        count("div().text_size(px(13.)).line_height(px(18.)).font_weight(FontWeight::MEDIUM)"),
        3,
        "all three on one element"
    );
    assert_eq!(
        count("label(s, Role { size: 11.0, weight: FontWeight::SEMIBOLD, mono: false }, t.text1)"),
        1,
        "a role written out"
    );
    assert_eq!(
        count("label(s, Role { weight: FontWeight::MEDIUM, ..Role::ROW }, t.text1)"),
        1,
        "a role changed in place"
    );
    assert_eq!(
        count("label(s, nova_kit::typeface::Role { mono: true, ..Role::BODY }, c)"),
        1,
        "by its path too"
    );
    assert_eq!(
        count("mono(\"cmd\", 13.0, t.text2)"),
        1,
        "mono at a size written out"
    );
    assert_eq!(
        count("mono(format!(\"{a}, {b}\"), 12., t.text3)"),
        1,
        "the size is the second argument, past a comma in a string"
    );
    assert_eq!(
        count("label(s, role(13.5, FontWeight::SEMIBOLD, false), c)"),
        1,
        "a role from a helper, at a size written out"
    );

    assert_eq!(count("label(\"Ready\", Role::NAME, t.text1)"), 0, "a role");
    assert_eq!(
        count("styled(Role::MONO, t.text2).child(s)"),
        0,
        "a mono role"
    );
    assert_eq!(
        count("mono(s, Role::MONO.size, t.text2); mono(s, size, t.text2)"),
        0,
        "mono at a size read from somewhere"
    );
    assert_eq!(
        count("pub fn title(unread: bool) -> Role {\n    if unread { Role::NAME } else { Role::ROW }\n}"),
        0,
        "a function that returns a role"
    );
    assert_eq!(
        count("impl Role {\n}\npub struct Role {\n    pub size: f32,\n}"),
        0,
        "the type's own items"
    );
    assert_eq!(
        count("let r = role_of(13.0); x.monospace(1.0); self.role(2.0)"),
        0,
        "other functions, and a method"
    );
    assert_eq!(
        count("pub const fn role(size: f32, weight: FontWeight) -> Role {\n    todo!()\n}"),
        0,
        "the helper's own definition"
    );
    assert_eq!(count("// d.text_size(px(13.))\n"), 0, "a comment line");
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n    fn g() { d.text_size(px(13.)) }\n}"),
        0,
        "a #[cfg(test)] module"
    );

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
        "one more in a listed file and one in a new file: {p:?}"
    );
    let mut shrunk = found.clone();
    shrunk.remove("scenes/src/b.rs");
    assert_eq!(
        problems(&shrunk, &allow).len(),
        1,
        "a file that sets none must drop its line"
    );
}

#[test]
fn no_file_outside_the_typeface_sets_text_by_hand() {
    let native = repo_root().join("native");
    assert!(
        native.join(HOME).exists(),
        "{HOME} is gone: name the roles' new home"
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
        if rel == HOME || is_test_file(&rel, &text) {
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
