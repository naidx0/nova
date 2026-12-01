//! Inline type sizes stay in `typeface.rs` (docs/design/ux-taste-audit.md 4.8, ticket 533): the role
//! table owns every size, so a `Role { size: <literal> }` under `native/kit/src` or `native/scenes/src`
//! fails - except the per-file counts in RATCHET, which may only go down. A file whose real count
//! dropped below its entry fails too: lower the entry (delete it at 0), never raise it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// `(file, allowed count)` of `Role { size: <literal>` still in the tree. Nov 10 2026 numbers minus
/// the ticket's folds; entries leave the list only downward.
const RATCHET: &[(&str, usize)] = &[
    ("native/kit/src/controls/tags.rs", 1),
    ("native/scenes/src/chat/items.rs", 1),
    ("native/scenes/src/pages/settings/account.rs", 1),
    ("native/scenes/src/pages/settings/system.rs", 2),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_whitespace() {
        i += 1;
    }
    i
}

/// The index just past the brace opened at `open` (its match), or the string's end.
fn brace_end(b: &[u8], open: usize) -> usize {
    let mut depth = 0;
    for (i, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    b.len()
}

/// The length of a numeric literal at `s`'s start (`13.`, `-9.5`, `.5`), else `None`.
fn literal_at(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let start = usize::from(b.first() == Some(&b'-'));
    let mut i = start;
    while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
        i += 1;
    }
    (i > start && s[..i].parse::<f32>().is_ok()).then_some(i)
}

/// `Role { size: <numeric literal>` occurrences in `src`. `size: CHIP_TEXT`, `size: self.n` and the
/// shorthand `Role { size, .. }` are values or names, not literals; `Role::NAME` is no literal either.
fn count_inline_sizes(src: &str) -> usize {
    let b = src.as_bytes();
    let mut n = 0;
    let mut i = 0;
    while i + 4 <= b.len() {
        if &b[i..i + 4] == b"Role" && (i == 0 || !is_ident(b[i - 1] as char)) {
            let open = skip_ws(b, i + 4);
            if b.get(open) == Some(&b'{') {
                let end = brace_end(b, open);
                let mut k = open + 1;
                while k + 4 <= end {
                    if &b[k..k + 4] == b"size"
                        && !is_ident(b[k + 4] as char)
                        && (k == open + 1 || !is_ident(b[k - 1] as char))
                    {
                        let colon = skip_ws(b, k + 4);
                        if b.get(colon) == Some(&b':')
                            && literal_at(&src[skip_ws(b, colon + 1)..end]).is_some()
                        {
                            n += 1;
                        }
                    }
                    k += 1;
                }
                i = end;
                continue;
            }
            i = open.max(i + 4);
            continue;
        }
        i += 1;
    }
    n
}

fn collect(dir: &Path, base: &Path, hits: &mut BTreeMap<String, usize>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, base, hits);
        } else if p.extension().is_some_and(|x| x == "rs")
            && p != base.join("native/kit/src/typeface.rs")
        {
            let src = std::fs::read_to_string(&p).unwrap();
            let n = count_inline_sizes(&src);
            if n > 0 {
                hits.insert(
                    p.strip_prefix(base)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                    n,
                );
            }
        }
    }
}

/// The controls: a planted `Role { size: 13.7, .. }` is caught; names, fields and constants are not.
#[test]
fn flags_inline_size_literals() {
    assert_eq!(
        count_inline_sizes("label(t, Role { size: 13.7, ..Role::BODY }, c)"),
        1,
        "planted literal"
    );
    assert_eq!(
        count_inline_sizes("Role {size: 9.5, weight: FontWeight::SEMIBOLD, mono: false}"),
        1,
        "no space"
    );
    assert_eq!(
        count_inline_sizes("Role {\n    weight: FontWeight::MEDIUM,\n    size: 27.0,\n}"),
        1,
        "multiline, size not first"
    );
    assert_eq!(
        count_inline_sizes("Role { size: -11., ..Role::CAPTION }"),
        1,
        "negative literal"
    );
    assert_eq!(count_inline_sizes("Role::NAME"), 0, "a named role");
    assert_eq!(count_inline_sizes("..Role::SECONDARY"), 0, "an update base");
    assert_eq!(
        count_inline_sizes("Role { size: CHIP_TEXT, ..Role::BODY }"),
        0,
        "a named constant"
    );
    assert_eq!(
        count_inline_sizes("Role { size: self.label_size, ..Role::SECONDARY }"),
        0,
        "a field value"
    );
    assert_eq!(
        count_inline_sizes("Role { size, weight, mono }"),
        0,
        "field shorthand"
    );
    assert_eq!(
        count_inline_sizes("title_role: ROW_LABEL"),
        0,
        "a *_role field is not a Role literal"
    );
    assert_eq!(
        count_inline_sizes("fn role(size: f32) -> Role"),
        0,
        "a fn signature"
    );
}

#[test]
fn inline_type_sizes_stay_in_typeface() {
    let base = root();
    let mut actual: BTreeMap<String, usize> = BTreeMap::new();
    for d in ["native/kit/src", "native/scenes/src"] {
        collect(&base.join(d), &base, &mut actual);
    }
    let mut allowed: BTreeMap<&str, usize> = RATCHET.iter().copied().collect();
    assert_eq!(allowed.len(), RATCHET.len(), "duplicate file in RATCHET");
    let mut problems = vec![];
    for (file, n) in &actual {
        match allowed.remove(file.as_str()) {
            Some(limit) if *n == limit => {}
            Some(limit) if *n > limit => problems.push(format!(
                "{file}: {n} inline `Role {{ size:` literals, ratchet allows {limit} - fold them into a named Role"
            )),
            Some(limit) => problems.push(format!(
                "{file}: ratchet is stale ({limit} listed, {n} found) - lower the entry{}",
                if *n == 0 { " (delete it)" } else { "" }
            )),
            None => problems.push(format!(
                "{file}: {n} inline `Role {{ size:` literals with no ratchet entry - fold them into a named Role"
            )),
        }
    }
    for file in allowed.keys() {
        problems.push(format!(
            "{file}: ratchet entry with no inline sizes left - delete it"
        ));
    }
    assert!(
        problems.is_empty(),
        "inline type sizes outside typeface.rs (the role table owns every size; docs/design/ux-taste-audit.md 4.8):\n{}",
        problems.join("\n")
    );
}
