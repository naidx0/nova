//! #1029: a height or padding in `native/scenes/src` comes from the kit (a button role, a `sp_*` step, a named
//! constant), never a hand-set literal. A `.h`/`.min_h`/`.max_h` or padding call whose `u(...)`/`px(...)` argument
//! holds a non-zero numeric literal is one offender. Today's offenders are counted per file in
//! `scene-sizes-allow.txt`; a file may only go down. A file over its count fails (a new literal); a file under it
//! fails too, asking for the lower count, so the list only shrinks. A `#[cfg(test)]` item and `*_tests.rs`
//! files are test renders, not scenes.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const CALLS: [&str; 10] = [
    ".h", ".min_h", ".max_h", ".p", ".px", ".py", ".pt", ".pb", ".pl", ".pr",
];
const ALLOW: &str = "crates/seq-guards/scene-sizes-allow.txt";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

/// The index of the paren that closes the one opened at `open`, or the string's end.
fn close(s: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (i, &c) in s.iter().enumerate().skip(open) {
        match c {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Whether a size call's argument holds a hand-set literal: a non-zero number inside `u(...)` or `px(...)`. Any
/// other call owns its arguments (`u(hair(0.5))`, `u(PillSize::Small.height())`), and a digit inside a name
/// (`sp_4`) is not a literal.
fn hand_set(arg: &[u8]) -> bool {
    let mut k = 0;
    while k < arg.len() {
        let c = arg[k];
        if c.is_ascii_alphabetic() || c == b'_' {
            let start = k;
            while k < arg.len() && is_ident(arg[k]) {
                k += 1;
            }
            if k < arg.len() && arg[k] == b'(' {
                let name = &arg[start..k];
                if name != b"u" && name != b"px" {
                    k = close(arg, k) + 1;
                }
            }
            continue;
        }
        if c.is_ascii_digit() {
            let start = k;
            while k < arg.len() && (arg[k].is_ascii_digit() || arg[k] == b'.') {
                k += 1;
            }
            let tok = std::str::from_utf8(&arg[start..k]).unwrap();
            if tok.parse::<f32>().is_ok_and(|v| v != 0.) {
                return true;
            }
            continue;
        }
        k += 1;
    }
    false
}

/// The source without its `#[cfg(test)]` items.
fn without_test_items(src: &str) -> String {
    let mut out = String::new();
    // `Some(depth)` while inside a `#[cfg(test)]` item: its braces are counted until they close.
    let mut test_item: Option<(bool, i32)> = None;
    for line in src.lines() {
        if line.trim_start().starts_with("#[cfg(test)]") {
            test_item = Some((false, 0));
            continue;
        }
        if let Some((opened, depth)) = test_item.as_mut() {
            for c in line.bytes() {
                match c {
                    b'{' => {
                        *opened = true;
                        *depth += 1;
                    }
                    b'}' => *depth -= 1,
                    _ => {}
                }
            }
            if *opened && *depth <= 0 || !*opened && line.trim_end().ends_with(';') {
                test_item = None;
            }
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// A constant that only spells its value (`const H_33: f32 = 33.;`): the name ends in `_<digits>` and the digits
/// are the literal. It would carry the number past the `.h(u(..))` check above, so it counts as one offender.
/// A role name (`DOC_CHIP_H`) or a name whose number is not its value passes.
fn count_value_named_consts(code: &str) -> usize {
    let mut n = 0;
    for line in code.lines() {
        let t = line.trim_start();
        let t = t
            .strip_prefix("pub(crate) ")
            .or_else(|| t.strip_prefix("pub "))
            .unwrap_or(t);
        let Some(rest) = t.strip_prefix("const ") else {
            continue;
        };
        let Some((name, rest)) = rest.split_once(':') else {
            continue;
        };
        let Some((ty, rest)) = rest.split_once('=') else {
            continue;
        };
        if ty.trim() != "f32" {
            continue;
        }
        let lit = rest.trim().trim_end_matches(';').trim();
        let Some(tail) = name.trim().rsplit_once('_').map(|(_, d)| d) else {
            continue;
        };
        if let (Ok(a), Ok(b)) = (tail.parse::<f32>(), lit.parse::<f32>()) {
            if a == b && b != 0. {
                n += 1;
            }
        }
    }
    n
}

/// The hand-set height and padding literals in one file's source. The whole text is scanned, so a call split
/// across lines (`.h(\n u(33.),\n)`) or written with a space before the paren (`.h (u(33.))`) is still found.
fn count(src: &str) -> usize {
    let code = without_test_items(src);
    let b = code.as_bytes();
    let mut n = count_value_named_consts(&code);
    for call in CALLS {
        let mut at = 0;
        while let Some(i) = code[at..].find(call) {
            let mut open = at + i + call.len();
            at = open;
            while open < b.len() && b[open].is_ascii_whitespace() {
                open += 1;
            }
            if open >= b.len() || b[open] != b'(' {
                continue;
            }
            let end = close(b, open);
            if hand_set(&b[open + 1..end.min(b.len())]) {
                n += 1;
            }
        }
    }
    n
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

/// Every file whose count differs from its allowance, in words.
fn problems(found: &BTreeMap<String, usize>, allow: &BTreeMap<String, usize>) -> Vec<String> {
    let mut out = vec![];
    for (path, &n) in found {
        let a = allow.get(path).copied().unwrap_or(0);
        if n > a {
            out.push(format!("{path}: {n} hand-set heights or paddings, {a} allowed (use a button role, a sp_* step or a named constant)"));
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

/// Positive controls: a planted literal is found, and a file over its allowance fails. Negative controls: kit
/// sizes, scale steps, named constants, zero and nested calls pass, and a file at its allowance passes.
#[test]
fn the_size_lint_finds_a_planted_literal_and_passes_the_kit() {
    assert_eq!(count("div().h(u(32.))"), 1, "a hand-set height");
    assert_eq!(
        count("div().px(px(10.)).py(u(if on { 4. } else { 0. }))"),
        2,
        "hand-set paddings"
    );
    assert_eq!(
        count("div().min_h(u(40.)).p(u(7.5))"),
        2,
        "a least height and an inset"
    );
    assert_eq!(count("div().h(u(sp_4)).px(u(sp_6))"), 0, "scale steps");
    assert_eq!(
        count("div().h(u(ROW_H)).p(u(0.)).py(u(hair(0.5)))"),
        0,
        "a named constant, zero, a nested call"
    );
    assert_eq!(
        count("div().h(u(PillSize::Small.height()))"),
        0,
        "a kit size"
    );
    assert_eq!(
        count("div().w(u(32.)).gap(u(8.)).size(u(16.))"),
        0,
        "widths, gaps and sizes are not this lint's"
    );
    assert_eq!(count("div().h_full().px_2()"), 0, "no argument");
    assert_eq!(
        count("const H_33: f32 = 33.;\nfn f() { div().h(u(H_33)) }"),
        1,
        "a constant named for its own value carries a literal past the call check"
    );
    assert_eq!(count("pub const LINE_30: f32 = 30.0;"), 1, "a pub one too");
    assert_eq!(
        count("const DOC_CHIP_H: f32 = 33.;\nconst STEP_2: f32 = 5.;\nconst W_33: f32 = 33.;\nconst N_3: u32 = 3;"),
        1,
        "role names, a number that is not the value and a non-f32 pass; only the width-named W_33 is the value's name"
    );
    assert_eq!(
        count("div()\n#[cfg(test)]\nmod t {\n    fn f() { div().h(u(32.)) }\n}"),
        0,
        "a #[cfg(test)] module"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod t;\ndiv().h(u(33.))"),
        1,
        "code after a test module declaration"
    );
    assert_eq!(
        count("#[cfg(test)]\nmod t {\n}\nfn f() { div().h(u(33.)) }"),
        1,
        "code after a test module counts"
    );

    let allow = parse_allow("# comment\nscenes/a.rs 2\nscenes/b.rs 1\n");
    let found: BTreeMap<_, _> = [
        ("scenes/a.rs".to_string(), 2),
        ("scenes/b.rs".to_string(), 1),
    ]
    .into();
    assert!(problems(&found, &allow).is_empty(), "at the allowance");
    let mut planted = found.clone();
    planted.insert("scenes/a.rs".into(), 3);
    planted.insert("scenes/new.rs".into(), 1);
    let p = problems(&planted, &allow);
    assert_eq!(
        p.len(),
        2,
        "one more literal in a listed file and one in a new file: {p:?}"
    );
    let mut shrunk = found.clone();
    shrunk.remove("scenes/b.rs");
    assert_eq!(
        problems(&shrunk, &allow).len(),
        1,
        "a file that lost its literals must drop its line"
    );
}

#[test]
fn rev_multiline_call_is_found() {
    let src = "div()\n    .h(\n        u(33.),\n    )\n";
    assert_eq!(
        count(src),
        1,
        "a .h( call whose argument sits on the next line"
    );
}

#[test]
fn rev_multiline_conditional_is_found() {
    let src = "div().h(u(if big {\n    40.\n} else {\n    28.\n}))\n";
    assert_eq!(
        count(src),
        1,
        "a .h(u(if ..)) whose numbers sit on later lines"
    );
}

#[test]
fn rev_space_before_paren_is_found() {
    assert_eq!(count("div().h (u(33.))"), 1, ".h (");
}

#[test]
fn scenes_add_no_hand_set_height_or_padding() {
    let base = root().join("native/scenes/src");
    let mut found = BTreeMap::new();
    scan(&base, &base, &mut found);
    assert!(
        found.len() > 10,
        "the scan reads the scenes: {} files",
        found.len()
    );
    let allow = parse_allow(&std::fs::read_to_string(root().join(ALLOW)).unwrap_or_default());
    let p = problems(&found, &allow);
    let now: Vec<String> = found.iter().map(|(f, n)| format!("{f} {n}")).collect();
    assert!(
        p.is_empty(),
        "{}\n\ncounts now:\n{}",
        p.join("\n"),
        now.join("\n")
    );
}
