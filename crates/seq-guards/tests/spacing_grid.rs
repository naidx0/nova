//! Spacing literals stay on the grid (docs/design/ui-motion-and-spacing.md 5, ticket 337). In `native/kit/src`
//! and `native/scenes/src`, a `.p`/`.m`/`.gap` call may take a `u()`/`px()` numeric literal only when its
//! magnitude is 0 or on the scale {2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 28, 32}. Every other inset is a
//! named constant (a comment says what the reference forces), never an inline literal (spec 5.2). Literals
//! inside a `u(...)` expression count too: `u(if on { 12. } else { 13. })` carries an off-grid 13; a literal
//! inside a nested call (`u(hair(0.5))`) belongs to that call, not to spacing.
use std::path::{Path, PathBuf};

const CALLS: [&str; 17] = [
    ".p(", ".px(", ".py(", ".pt(", ".pb(", ".pl(", ".pr(", ".m(", ".mx(", ".my(", ".mt(", ".mb(",
    ".ml(", ".mr(", ".gap(", ".gap_x(", ".gap_y(",
];
const SCALE: [f32; 14] = [
    2., 4., 6., 8., 10., 12., 14., 16., 18., 20., 22., 24., 28., 32.,
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The index just past the paren opened at `open` (its match), or the string's end.
fn arg_end(s: &str, open: usize) -> usize {
    let mut depth = 0;
    for (i, c) in s[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return open + i;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// Off-grid numeric literals inside `u(...)`/`px(...)` calls in `arg` (a spacing call's argument span).
/// An identifier followed by `(` owns its arguments: what is inside `u(hair(0.5))` is the hairline's, not
/// spacing's. Numbers inside identifiers (`sp_4`, `2. * PAGE_SIDE`) are not literals.
fn off_grid(arg: &str) -> Vec<String> {
    let mut bad = vec![];
    for f in ["u(", "px("] {
        let mut at = 0;
        while let Some(i) = arg[at..].find(f) {
            let open = at + i + f.len() - 1;
            // A `u(` that is the tail of a longer name (`my_u(`, `push_u(`) is not the unit helper.
            if open >= f.len() && is_ident(arg.as_bytes()[open - f.len()] as char) {
                at = open;
                continue;
            }
            let inner = &arg[open + 1..arg_end(arg, open)];
            let b = inner.as_bytes();
            let mut k = 0;
            while k < b.len() {
                let c = b[k] as char;
                if c.is_ascii_alphabetic() || c == '_' {
                    let word_end = k + inner[k..]
                        .find(|x: char| !is_ident(x))
                        .unwrap_or(inner.len() - k);
                    k = if word_end < b.len() && b[word_end] == b'(' {
                        arg_end(inner, word_end)
                    } else {
                        word_end
                    };
                    continue;
                }
                if c.is_ascii_digit()
                    || (c == '-' && k + 1 < b.len() && (b[k + 1] as char).is_ascii_digit())
                {
                    if k > 0 && is_ident(b[k - 1] as char) {
                        k += 1;
                        continue;
                    }
                    let end = k
                        + 1
                        + inner[k + 1..]
                            .find(|x: char| !(x.is_ascii_digit() || x == '.'))
                            .unwrap_or(inner.len() - k - 1);
                    let tok = &inner[k..end];
                    if tok
                        .parse::<f32>()
                        .is_ok_and(|v| v.abs() != 0. && !SCALE.contains(&v.abs()))
                    {
                        bad.push(tok.to_string());
                    }
                    k = end;
                } else {
                    k += 1;
                }
            }
            at = arg_end(arg, open);
        }
    }
    bad
}

fn scan_dir(dir: &Path, hits: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            scan_dir(&p, hits);
        } else if p.extension().is_some_and(|x| x == "rs") {
            let src = std::fs::read_to_string(&p).unwrap();
            for (n, line) in src.lines().enumerate() {
                for call in CALLS {
                    let mut at = 0;
                    while let Some(i) = line[at..].find(call) {
                        let open = at + i + call.len() - 1;
                        let arg = &line[open + 1..arg_end(line, open)];
                        for tok in off_grid(arg) {
                            hits.push(format!("{}:{} {call}.. literal {tok}", p.display(), n + 1));
                        }
                        at = arg_end(line, open);
                    }
                }
            }
        }
    }
}

/// The controls: an off-grid literal is found (positive), scale values and named constants pass (negative).
#[test]
fn flags_off_grid_spacing_literals() {
    assert_eq!(off_grid("u(9.)"), ["9."], "odd integer");
    assert_eq!(off_grid("u(9.75)"), ["9.75"], "fraction");
    assert_eq!(
        off_grid("u(if on { 12. } else { 13. })"),
        ["13."],
        "literal inside a u() expression"
    );
    assert_eq!(off_grid("u(-11.)"), ["-11."], "odd negative overlap");
    assert!(off_grid("u(8.)").is_empty(), "scale value");
    assert!(off_grid("u(-8.)").is_empty(), "negative of a scale value");
    assert!(off_grid("u(0.)").is_empty(), "zero");
    assert!(
        off_grid("u(sp_4)").is_empty(),
        "a scale constant, and sp_4's 4 is not a literal"
    );
    assert!(off_grid("u(nav::ICON_GAP)").is_empty(), "a named exception");
    assert!(
        off_grid("u(HANDOFF_INDENT - 2.)").is_empty(),
        "an expression on named constants"
    );
    assert!(
        off_grid("u(if wide { 0. } else { 32. })").is_empty(),
        "scale literals in a branch"
    );
    assert!(
        off_grid("u(hair(0.5))").is_empty(),
        "a nested call owns its literal"
    );
    assert!(
        off_grid("u(max(9., 8.))").is_empty(),
        "a nested call owns its literal"
    );
}

#[test]
fn spacing_calls_stay_on_the_grid() {
    let mut hits = vec![];
    for d in ["native/kit/src", "native/scenes/src"] {
        scan_dir(&root().join(d), &mut hits);
    }
    assert!(
        hits.is_empty(),
        "off-grid spacing literals (use a scale step like u(sp_4), or a named constant with a comment):\n{}",
        hits.join("\n")
    );
}
