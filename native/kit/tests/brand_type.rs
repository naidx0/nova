//! BRAND 5 (owner, Nov 23 2026: "type and spacing don't follow the brand book"): every text size and line height in the
//! app's source is one the brand book's type table names. The table is read from BRAND.md, not copied here, so a
//! change to the book moves the guard with it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The type table's sizes and lines ("| 15 / 24 |"), from BRAND 5.
fn table() -> (Vec<f32>, Vec<f32>) {
    let book = std::fs::read_to_string(root().join("docs/brand/concepts/good-company/BRAND.md")).expect("BRAND.md");
    let from = book.find("### 5. Type").expect("BRAND 5");
    let to = from + book[from..].find("### 6.").expect("BRAND 6 follows");
    let (mut sizes, mut lines) = (vec![], vec![]);
    for cell in book[from..to].split('|') {
        let parts: Vec<&str> = cell.trim().split(" / ").collect();
        if let [a, b] = parts[..] {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<f32>(), b.trim().parse::<f32>()) {
                sizes.push(a);
                lines.push(b);
            }
        }
    }
    (sizes, lines)
}

/// Pictures that are not text: a page thumbnail drawn scaled down, a caption-button glyph font.
const NOT_TEXT: [(&str, &str); 2] = [
    ("scenes/src/pages/home/docs.rs", "a Docs card's page thumbnail is the page drawn small, not text to read"),
    ("shell/src/chrome.rs", "the window caption buttons draw a glyph font, an icon"),
];

/// Files another lane owns that still carry off-table type, with how many: the count may only fall, and an entry goes
/// when its file is clean.
const OWED: [(&str, &str, usize); 3] = [
    ("scenes/src/pages/settings/account.rs", "agents lane", 1),
    ("scenes/src/pages/settings/agent_page.rs", "agents lane", 1),
    ("scenes/src/pages/settings/system.rs", "agents lane", 2),
];

fn number_after(s: &str) -> Option<f32> {
    let n: String = s.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    n.trim_end_matches('.').parse().ok()
}

/// `src` without its `#[cfg(test)]` modules (a test module can sit in the middle of a file).
fn without_tests(src: &str) -> String {
    let mut out = String::new();
    let mut rest = src;
    while let Some(at) = rest.find("#[cfg(test)]") {
        out.push_str(&rest[..at]);
        let after = &rest[at..];
        let Some(open) = after.find('{') else { return out };
        // Only a module (or an item with a body) is skipped: its braces are matched to the close.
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

/// The off-table sizes and lines in one file's source (its tests left out), each as "what value: context".
fn offences(src: &str, sizes: &[f32], lines: &[f32]) -> Vec<String> {
    let src = without_tests(src);
    let consts: BTreeMap<String, f32> = src
        .lines()
        .filter_map(|l| {
            let l = l.trim().trim_start_matches("pub ").strip_prefix("const ")?;
            let (name, rest) = l.split_once(": f32 =")?;
            Some((name.trim().to_string(), number_after(rest)?))
        })
        .collect();
    let value = |rest: &str| -> Option<f32> {
        number_after(rest).or_else(|| {
            let name: String = rest.trim_start().chars().take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_').collect();
            consts.get(&name).copied()
        })
    };
    let size_ok = |v: f32, mono: bool| v >= 26.0 || sizes.iter().any(|s| *s == v && (mono || *s >= 12.0));
    let context = |i: usize| -> String { src[i..].chars().take(90).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ") };
    let mut out = vec![];
    for (key, what) in [("text_size(u(", "size"), ("line_height(u(", "line")] {
        for (i, _) in src.match_indices(key) {
            if let Some(v) = value(&src[i + key.len()..]) {
                let ok = if what == "line" { lines.contains(&v) } else { size_ok(v, false) };
                if !ok {
                    out.push(format!("{what} {v}: {}", context(i)));
                }
            }
        }
    }
    // A role written out: `Role { size: 11.0, .. }`, on one line or several; mono when it says so.
    for (i, _) in src.match_indices("Role {") {
        let body = src[i + 6..].trim_start();
        let Some(rest) = body.strip_prefix("size:") else { continue };
        let Some(v) = value(rest) else { continue };
        let lit: String = body.chars().take_while(|c| *c != '}').collect();
        let mono = lit.contains("mono: true") || lit.contains("Role::CODE") || lit.contains("Role::MONO");
        if !size_ok(v, mono) {
            out.push(format!("size {v}: {}", context(i)));
        }
    }
    // mono(text, size, colour): Geist Mono at a size of the table.
    for (i, _) in src.match_indices("mono(") {
        if i > 0 && src[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let args: String = src[i + 5..].chars().take(160).collect();
        let parts: Vec<&str> = args.splitn(3, ", ").collect();
        if parts.len() == 3 && !parts[0].contains(';') && !parts[1].contains(';') {
            if let Some(v) = number_after(parts[1]) {
                if !size_ok(v, true) {
                    out.push(format!("mono {v}: {}", context(i)));
                }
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
fn type_follows_the_brand_table() {
    let (sizes, lines) = table();
    // Contract change (walk-r2 lane R): the table's message row is Reason's 14 / 20 now (was 15 / 24), so the read is
    // proved on it.
    assert!(sizes.contains(&14.0) && lines.contains(&20.0) && sizes.contains(&12.0) && lines.contains(&16.0), "the table reads: {sizes:?} {lines:?}");
    // Controls: a planted off-table size, line, mono size and named constant are each caught; table values are not.
    for planted in [
        "div().text_size(u(14.5))",
        "x.line_height(u(23.))",
        "label(s, Role { size: 11.0, ..Role::META }, c)",
        "label(s, Role {\n    size: 10.0,\n    weight: W,\n    mono: false,\n}, c)",
        "mono(n, 12.5, t.text1)",
        "const B: f32 = 9.;\nd.text_size(u(B))",
        "#[cfg(test)]\nmod a {\n    fn f() {}\n}\nfn g() { d.text_size(u(9.)) }",
    ] {
        assert_eq!(offences(planted, &sizes, &lines).len(), 1, "control: {planted}");
    }
    for fine in [
        "div().text_size(u(14.)).line_height(u(20.))",
        "Role { size: 11.0, weight: W, mono: true }",
        "mono(n, 13., t.text1)",
        "Role { size: 26.0, ..Role::STAT }",
        "#[cfg(test)]\nmod a {\n    fn f() { d.text_size(u(9.)) }\n}",
    ] {
        assert!(offences(fine, &sizes, &lines).is_empty(), "control: {fine} is on the table");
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
        if NOT_TEXT.iter().any(|(p, _)| *p == rel) {
            continue;
        }
        let found = offences(&std::fs::read_to_string(f).unwrap(), &sizes, &lines);
        match OWED.iter().find(|(p, ..)| *p == rel) {
            Some((_, lane, n)) => {
                if found.is_empty() || found.len() > *n {
                    owed_now.push(format!("{rel} ({lane}): owed {n}, found {}: {found:#?}", found.len()));
                }
            }
            None => wrong.extend(found.into_iter().map(|o| format!("{rel}: {o}"))),
        }
    }
    assert!(owed_now.is_empty(), "an owed file is clean (drop it) or carries more than it owes:\n{}", owed_now.join("\n"));
    assert!(wrong.is_empty(), "type off the BRAND 5 table:\n{}", wrong.join("\n"));
}
