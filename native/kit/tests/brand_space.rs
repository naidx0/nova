//! BRAND 6 (owner, Nov 23 2026: "type and spacing don't follow the brand book"): every gap, padding and margin written
//! in the app's source is on the brand book's space scale, one of its named gaps, or a padding, inset or gap its
//! component table names. The set is read from BRAND.md, not copied here, so a change to the book moves the guard.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The spacing tokens in `kit/src/units.rs` (`sp_4` is 8), read from the file.
fn tokens() -> Vec<(String, f32)> {
    let src = std::fs::read_to_string(root().join("native/kit/src/units.rs")).expect("units.rs");
    src.lines()
        .filter_map(|l| {
            let l = l.trim().strip_prefix("pub const sp_")?;
            let (n, rest) = l.split_once(": f32 =")?;
            Some((format!("sp_{n}"), number_after(rest)?))
        })
        .collect()
}

fn number_after(s: &str) -> Option<f32> {
    let n: String = s.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.trim_end_matches('.').parse().ok()
}

/// Every whole number in `text`.
fn numbers(text: &str) -> Vec<f32> {
    text.split(|c: char| !c.is_ascii_digit()).filter(|w| !w.is_empty()).filter_map(|w| w.parse().ok()).collect()
}

/// The spacing BRAND allows: §6's scale and named gaps, and the paddings, insets and gaps §16 gives its components
/// ("Padding 6", "Pad 10", "14 in", "6 between").
fn allowed() -> BTreeSet<u32> {
    let book = std::fs::read_to_string(root().join("docs/brand/concepts/good-company/BRAND.md")).expect("BRAND.md");
    let six = &book[book.find("### 6. Space").expect("BRAND 6")..];
    // From the rules under the heading (its "6." is the section number) to the corners, which are not spacing.
    let six = &six[six.find('\n').expect("BRAND 6's rules")..six.find("- MUST use corners").expect("BRAND 6's corners follow its gaps")];
    let mut set: BTreeSet<u32> = numbers(six).into_iter().map(|n| n as u32).collect();
    set.insert(0);
    let table = &book[book.find("### 16. Components").expect("BRAND 16")..];
    let table = &table[..table.find("\n### ").unwrap_or(table.len())];
    let words: Vec<&str> = table.split(|c: char| c.is_whitespace() || c == ',' || c == '.' || c == ';').filter(|w| !w.is_empty()).collect();
    for (i, w) in words.iter().enumerate() {
        let lead = i > 0 && matches!(words[i - 1].to_lowercase().as_str(), "padding" | "pad");
        let tail = words.get(i + 1).is_some_and(|n| *n == "in" || *n == "between");
        if lead || tail {
            if let Ok(n) = w.parse::<u32>() {
                set.insert(n);
            }
        }
    }
    set
}

/// Strokes and alignments that are not gaps: a ring of surface around a face, a hairline nudge.
const NOT_SPACE: [(&str, &str, &str); 1] = [
    ("shell/src/sidebar.rs", ".p(u(1.5))", "a face's 1.5 ring of the sidebar's surface around it, a stroke between stacked faces, not a gap"),
];

/// Files another lane owns that still space off the scale, with how many: the count may only fall, and an entry goes
/// when its file is clean.
const OWED: [(&str, &str, usize); 9] = [
    ("scenes/src/chat/items.rs", "chat lane", 10),
    ("scenes/src/chat/mod.rs", "chat lane", 3),
    ("scenes/src/chat/refs.rs", "chat lane", 1),
    ("scenes/src/chat/search.rs", "chat lane", 1),
    ("scenes/src/chat/tray.rs", "chat lane", 2),
    ("scenes/src/pages/settings/pilots.rs", "agents lane", 8),
    ("kit/src/controls/text_atoms.rs", "kit", 2),
    ("scenes/src/pages/factory/ticket.rs", "ui lane", 1),
    ("scenes/src/pages/foundations/stages.rs", "ui lane", 2),
];

/// `src` without its `#[cfg(test)]` items (a test module can sit in the middle of a file).
fn without_tests(src: &str) -> String {
    let mut out = String::new();
    let mut rest = src;
    while let Some(at) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(open) = after.find('{') else { return out };
        let mut depth = 0usize;
        let mut close = after.len();
        for (i, c) in after[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        close = open + i + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        rest = &after[close..];
    }
    out.push_str(rest);
    out
}

const CALLS: [&str; 17] = ["gap", "gap_x", "gap_y", "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr"];

/// A constant's name says it is space (a gap, a padding, an inset or a margin), not a position or a width: `LIST_GAP`,
/// `CARD_PAD`, `PAGE_INSET` are space; `TEXT_X`, `LEFT_INSET_X` and `CHIP_W` are not.
fn is_space_name(name: &str) -> bool {
    let parts: Vec<&str> = name.split('_').collect();
    let space = ["GAP", "PAD", "INSET", "MARGIN"].iter().any(|w| name.contains(w));
    let place = parts.iter().any(|p| matches!(*p, "LEFT" | "TOP" | "W" | "WIDTH" | "H" | "HEIGHT"));
    // `CARD_PAD_X` is a padding along x; `LEFT_INSET_X` is where something sits.
    let axis = parts.len() >= 2 && matches!(parts[parts.len() - 1], "X" | "Y") && !matches!(parts[parts.len() - 2], "PAD" | "GAP" | "MARGIN");
    space && !place && !axis
}

/// The file's own `const NAME: f32 = <number>;` that [`is_space_name`] calls space (owner, Nov 23 2026: a named 20
/// hid off the scale as `PAD`).
fn space_consts(src: &str) -> Vec<(String, f32)> {
    src.lines()
        .filter_map(|l| {
            let l = l.trim();
            let at = l.find("const ")?;
            let (name, rest) = l[at + 6..].split_once(": f32 =")?;
            let name = name.trim();
            is_space_name(name).then(|| Some((name.to_string(), number_after(rest)?))).flatten()
        })
        .collect()
}

/// The off-scale spacing in one file's source (its tests left out): `.gap(u(20.))`, `.pt(u(sp_9))`, `.p(u(CARD_PAD))`
/// with `CARD_PAD` a 20 in the same file, as "value: context".
fn offences(src: &str, allowed: &BTreeSet<u32>, tokens: &[(String, f32)], skip: &[&str]) -> Vec<String> {
    let src = without_tests(src);
    let named = space_consts(&src);
    let mut out = vec![];
    for call in CALLS {
        let key = format!(".{call}(u(");
        for (i, _) in src.match_indices(&key) {
            let rest = src[i + key.len()..].trim_start();
            let v = number_after(rest).or_else(|| {
                let name: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                tokens.iter().chain(named.iter()).find(|(t, _)| *t == name).map(|(_, v)| *v)
            });
            let Some(v) = v else { continue };
            let on = v.fract() == 0.0 && allowed.contains(&(v as u32));
            let line: String = src[i..].chars().take(70).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            if !on && !skip.iter().any(|s| line.starts_with(s)) {
                out.push(format!("{v}: {line}"));
            }
        }
    }
    out
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn space_follows_the_brand_scale() {
    let allowed = allowed();
    let tokens = tokens();
    // The book reads: the §6 scale and named gaps, and §16's menu padding 6, ticket padding 14, knob inset 2.
    for n in [0, 4, 8, 10, 12, 16, 24, 32, 48, 64, 96, 6, 14, 2] {
        assert!(allowed.contains(&n), "{n} reads from BRAND: {allowed:?}");
    }
    // Contract change (review 14, Max Nov 24 2026): a button's side padding is 20, so the book reads 20 now.
    for n in [18, 22, 28] {
        assert!(!allowed.contains(&n), "{n} is off the scale: {allowed:?}");
    }
    assert!(tokens.iter().any(|(t, v)| t == "sp_4" && *v == 8.0), "the tokens read: {tokens:?}");
    // Controls: a planted off-scale literal, token and mid-file one are each caught; scale values are not.
    for planted in [
        "div().gap(u(22.))",
        "div().pt(u(sp_9))",
        "div().ml(u(11.))",
        "div().px(u(1.5))",
        "#[cfg(test)]\nmod a {\n    fn f() {}\n}\nfn g() { d.mb(u(18.0)) }",
        "const LIST_GAP: f32 = 18.0;\nfn f() { d.gap(u(LIST_GAP)) }",
        "const LINK_PAD_Y: f32 = 2.5;\nfn f() { d.py(u(LINK_PAD_Y)) }",
    ] {
        assert_eq!(offences(planted, &allowed, &tokens, &[]).len(), 1, "control: {planted}");
    }
    for fine in [
        "div().gap(u(24.)).p(u(sp_4)).mt(u(12.))",
        "div().py(u(6.)).px(u(14.))",
        "#[cfg(test)]\nmod a {\n    fn f() { d.gap(u(20.)) }\n}",
        "const CARD_PAD: f32 = 24.0;\nfn f() { d.p(u(CARD_PAD)) }",
        "const TEXT_X: f32 = 42.0;\nfn f() { d.ml(u(TEXT_X)) }",
        "const LEFT_INSET_X: f32 = 42.0;\nfn f() { d.ml(u(LEFT_INSET_X)) }",
    ] {
        assert!(offences(fine, &allowed, &tokens, &[]).is_empty(), "control: {fine} is on the scale");
    }
    let native = root().join("native");
    let mut files = vec![];
    for krate in std::fs::read_dir(&native).expect("native").flatten() {
        sources(&krate.path().join("src"), &mut files);
    }
    assert!(files.len() > 100, "control: the scan reads the app's source ({} files)", files.len());
    let mut wrong = vec![];
    let mut owed_now = vec![];
    for f in &files {
        let rel = f.strip_prefix(&native).unwrap().to_string_lossy().replace('\\', "/");
        let skip: Vec<&str> = NOT_SPACE.iter().filter(|(p, ..)| *p == rel).map(|(_, s, _)| *s).collect();
        let found = offences(&std::fs::read_to_string(f).unwrap(), &allowed, &tokens, &skip);
        match OWED.iter().find(|(p, ..)| *p == rel) {
            Some((_, lane, n)) => {
                if found.is_empty() || found.len() > *n {
                    owed_now.push(format!("{rel} ({lane}): owed {n}, found {}: {found:#?}", found.len()));
                }
            }
            None => wrong.extend(found.into_iter().map(|o| format!("{rel}: {o}"))),
        }
    }
    assert!(
        owed_now.is_empty() && wrong.is_empty(),
        "an owed file is clean (drop it) or carries more than it owes:\n{}\n\nspacing off the BRAND 6 scale:\n{}",
        owed_now.join("\n"),
        wrong.join("\n")
    );
}
