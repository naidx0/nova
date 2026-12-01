//! Raw `Duration::from_*` literals in the kit stay named (docs/design/ui-motion-and-spacing.md:
//! motion timings come from tokens, never inline numbers — ticket 437). In `native/kit/src` a
//! `Duration::from_secs(2)`-style literal may appear only inside a `const`/`static` item (the
//! named-constant form); `motion.rs` is the token table itself and `#[cfg(test)]` code is
//! fake-clock plumbing, so both are out of scope.

use std::path::{Path, PathBuf};

const CFG_TEST: &str = "#[cfg(test)]";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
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

/// `s` past any `#[...]` attributes and whitespace (used after `#[cfg(test)]`).
fn after_attrs(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        match s.strip_prefix("#[") {
            Some(r) => match r.find(']') {
                Some(close) => s = &r[close + 1..],
                None => return s,
            },
            None => return s,
        }
    }
}

/// Byte offset of `sub` inside `whole` (both slices of one string).
fn offset_of(whole: &str, sub: &str) -> usize {
    sub.as_ptr() as usize - whole.as_ptr() as usize
}

/// `(attr offset, end offset)` of every `#[cfg(test)] mod name { ... }` inline module in `code`.
fn inline_test_mods(code: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = code[at..].find(CFG_TEST) {
        let attr = at + i;
        let rest = after_attrs(&code[attr + CFG_TEST.len()..]);
        if let Some(body) = rest.strip_prefix("mod ") {
            let name_len = body.find(|c: char| !is_ident(c)).unwrap_or(body.len());
            let after_name = body[name_len..].trim_start();
            if after_name.starts_with('{') {
                let open = offset_of(code, after_name);
                out.push((attr, brace_end(code, open)));
            }
        }
        at = attr + CFG_TEST.len();
    }
    out
}

/// `code` with every inline `#[cfg(test)] mod { ... }` body blanked to spaces (newlines kept).
fn strip_inline_tests(code: &str) -> String {
    let spans = inline_test_mods(code);
    if spans.is_empty() {
        return code.to_string();
    }
    let mut out = String::with_capacity(code.len());
    let mut last = 0;
    for (s, e) in spans {
        if s < last {
            continue;
        }
        out.push_str(&code[last..s]);
        out.extend(
            code[s..e]
                .chars()
                .map(|c| if c == '\n' { '\n' } else { ' ' }),
        );
        last = e;
    }
    out.push_str(&code[last..]);
    out
}

/// Every `mod name;` declared under `#[cfg(test)]` in `code`.
fn test_mod_decls(code: &str) -> Vec<String> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = code[at..].find(CFG_TEST) {
        let attr = at + i;
        let rest = after_attrs(&code[attr + CFG_TEST.len()..]);
        if let Some(body) = rest.strip_prefix("mod ") {
            let name_len = body.find(|c: char| !is_ident(c)).unwrap_or(body.len());
            if body[name_len..].trim_start().starts_with(';') {
                out.push(body[..name_len].to_string());
            }
        }
        at = attr + CFG_TEST.len();
    }
    out
}

/// File-module candidates a `#[cfg(test)] mod name;` in `file` pulls out of the build.
fn test_mod_files(file: &Path, name: &str) -> Vec<PathBuf> {
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let base = file.parent().unwrap_or(file);
    let dir = if matches!(stem, "mod" | "lib" | "main") {
        base.to_path_buf()
    } else {
        base.join(stem)
    };
    vec![
        dir.join(format!("{name}.rs")),
        dir.join(name).join("mod.rs"),
    ]
}

/// Index just past the `)` matching the `(` at `open`, skipping strings, chars and comments.
fn paren_end(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b'"' => i = skip_string(s, i),
            b'\'' => i = skip_char(s, i),
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => i = skip_block(s, i),
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// Index just past the `}` matching the `{` at `open`, skipping strings, chars and comments.
fn brace_end(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            b'"' => i = skip_string(s, i),
            b'\'' => i = skip_char(s, i),
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => i = skip_block(s, i),
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// Index just past a `"..."` string opened at `open` (handles `\"` escapes).
fn skip_string(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let mut i = open + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'"' => return i + 1,
            _ => {}
        }
        i += 1;
    }
    s.len()
}

/// Index just past a `'x'`/`'\n'` char literal opened at `open`; a `'a` lifetime has no closing
/// quote within a few bytes, so only a near close counts.
fn skip_char(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let mut i = open + 1;
    while i < (open + 6).min(b.len()) {
        match b[i] {
            b'\\' => {
                i += 1;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
                return (i + 1).min(s.len());
            }
            b'\'' => return i + 1,
            _ => i += 1,
        }
    }
    open + 1
}

/// Index just past a (possibly nested) `/* ... */` comment opened at `open`.
fn skip_block(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let mut depth = 0;
    let mut i = open;
    while i + 1 < b.len() {
        if b[i] == b'/' && b[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if b[i] == b'*' && b[i + 1] == b'/' {
            depth -= 1;
            i += 2;
            if depth == 0 {
                return i;
            }
        } else {
            i += 1;
        }
    }
    s.len()
}

/// Byte offsets of `Duration::from_*(<digit>...)` literals in `code` that are not inside a
/// `const`/`static` item. `code` must already have inline test modules stripped.
fn raw_literals(code: &str) -> Vec<usize> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = code[at..].find("Duration::from_") {
        let start = at + i;
        let rest = &code[start + "Duration::from_".len()..];
        let name_len = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
        let call = rest[name_len..].trim_start();
        if call.starts_with('(') {
            let open =
                start + "Duration::from_".len() + name_len + (rest[name_len..].len() - call.len());
            let inner = &code[open + 1..paren_end(code, open)];
            if inner
                .trim_start()
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
                && !in_named_item(code, start)
            {
                out.push(start);
            }
        }
        at = start + "Duration::from_".len();
    }
    out
}

/// Whether the item owning `pos` is a `const`/`static`: the segment since the last item boundary
/// names one, with `//` comments ignored so prose cannot hide a call-site literal.
fn in_named_item(code: &str, pos: usize) -> bool {
    let before = &code[..pos];
    let seg_start = before.rfind([';', '{', '}']).map_or(0, |i| i + 1);
    before[seg_start..]
        .lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .flat_map(|l| l.split(|c: char| !is_ident(c)))
        .any(|w| w == "const" || w == "static")
}

#[test]
fn the_scanner_flags_only_call_site_literals() {
    let bad = "fn f() { let x = Duration::from_secs(2); let y = Duration::from_millis(d); }";
    assert_eq!(raw_literals(bad), vec![bad.find("Duration").unwrap()]);
    let good = "pub const A: Duration = Duration::from_secs(2);\nstatic B: Duration = Duration::from_millis(16);";
    assert!(raw_literals(good).is_empty());
    let commented = "/// a static note\nfn f() { foo(Duration::from_secs(2)); }";
    assert_eq!(
        raw_literals(commented).len(),
        1,
        "a comment's 'static' must not hide a literal"
    );
}

#[test]
fn inline_test_mods_are_stripped() {
    let code = "fn f() {}\n#[cfg(test)]\nmod tests {\n    fn t() { let x = Duration::from_secs(2); }\n}\nfn g() {}";
    let stripped = strip_inline_tests(code);
    assert!(raw_literals(&stripped).is_empty());
    assert_eq!(stripped.len(), code.len(), "stripping keeps positions");
}

#[test]
fn kit_sources_have_no_raw_duration_literals() {
    let dir = root().join("native/kit/src");
    let mut files = vec![];
    sources(&dir, &mut files);
    files.sort();
    // `#[cfg(test)] mod name;` pulls a sibling file out of the build: it is test code too.
    let mut skip = std::collections::HashSet::new();
    for f in &files {
        let Ok(code) = std::fs::read_to_string(f) else {
            continue;
        };
        for name in test_mod_decls(&code) {
            for cand in test_mod_files(f, &name) {
                if cand.exists() {
                    skip.insert(cand);
                }
            }
        }
    }
    let mut bad = vec![];
    for f in &files {
        if f.file_name().is_some_and(|n| n == "motion.rs") || skip.contains(f) {
            continue;
        }
        let Ok(code) = std::fs::read_to_string(f) else {
            continue;
        };
        let stripped = strip_inline_tests(&code);
        for pos in raw_literals(&stripped) {
            let line = stripped[..pos].matches('\n').count() + 1;
            bad.push(format!("{}:{line}", f.display()));
        }
    }
    assert!(
        bad.is_empty(),
        "raw Duration literals in kit sources (name them in motion.rs or a const):\n{}",
        bad.join("\n")
    );
}
