//! Guard for docs/design/missing-in-agent-workspaces.md 5.4 (issue 593): every host Nova's own
//! shipped code can contact is in `outbound-hosts.txt`, one host per line with the file that names
//! it, and the list only shrinks. A `http(s)://host` literal in product source that is not listed
//! fails with "new outbound host: <host> in <file>"; a listed host no longer in the source fails
//! too. Local and reserved names (localhost, loopback and private IPs, `.test`, `.example`,
//! `.invalid`) are set aside, never listed. `#[cfg(test)]` items, `tests/` dirs, `#![cfg(test)]`
//! files and `vendor/` are not product code.
//! Limits: this is a scan of literals. A host the person types (an endpoint account, an MCP server
//! URL) or a vendor CLI contacts is out of its reach by design.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const CFG: &str = "#[cfg(test)]";
const SKIP_DIRS: [&str; 6] = ["tests", "target", "node_modules", ".git", "vendor", "tools"];
const LIST: &str = "crates/seq-guards/outbound-hosts.txt";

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
            if !SKIP_DIRS.contains(&e.file_name().to_str().unwrap_or("")) {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// `code` with comments and literal insides blanked to spaces (length kept), plus every string
/// literal as (open quote, one past the close, text). Offsets line up with `code`.
fn scan(code: &str) -> (String, Vec<(usize, usize, String)>) {
    let b = code.as_bytes();
    let mut out = Vec::with_capacity(code.len());
    let mut lits = vec![];
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            while i < b.len() {
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    out.extend(*b"  ");
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    out.extend(*b"  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    out.push(if b[i] == b'\n' { b'\n' } else { b' ' });
                    i += 1;
                }
            }
        } else if c == b'"' || raw_at(b, i) {
            let (ts, te, end) = literal(code, i);
            lits.push((i, end, code[ts..te].to_string()));
            out.resize(out.len() + end - i, b' ');
            i = end;
        } else if c == b'\'' {
            if let Some(end) = char_lit(code, i) {
                out.resize(out.len() + end - i, b' ');
                i = end;
            } else {
                out.push(c);
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    (String::from_utf8(out).unwrap(), lits)
}
/// `i` opens a raw string `r#"..."#` (any number of `#`, `br"..."` included via the `r`).
fn raw_at(b: &[u8], i: usize) -> bool {
    if b[i] != b'r' {
        return false;
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    b.get(j) == Some(&b'"')
}
/// (text start, text end, end after the close) of the string literal opening at `i`.
fn literal(code: &str, i: usize) -> (usize, usize, usize) {
    let b = code.as_bytes();
    if b[i] == b'"' {
        let mut j = i + 1;
        while j < b.len() {
            if b[j] == b'\\' {
                j += 1;
            } else if b[j] == b'"' {
                return (i + 1, j, j + 1);
            }
            j += 1;
        }
        return (i + 1, b.len(), b.len());
    }
    let mut h = 0;
    while b.get(i + 1 + h) == Some(&b'#') {
        h += 1;
    }
    let open = i + 1 + h;
    let mut j = open + 1;
    while j < b.len() {
        if b[j] == b'"' && (0..h).all(|k| b.get(j + 1 + k) == Some(&b'#')) {
            return (open + 1, j, j + 1 + h);
        }
        j += 1;
    }
    (open + 1, b.len(), b.len())
}
/// End of the char literal opening at `i`; None when `'` is a lifetime.
fn char_lit(code: &str, i: usize) -> Option<usize> {
    let b = code.as_bytes();
    let mut j = i + 1;
    while j < b.len() && j <= i + 16 {
        if b[j] == b'\\' {
            j += 1;
        } else if b[j] == b'\'' {
            let inner = &code[i + 1..j];
            return (inner.chars().count() == 1 || inner.starts_with('\\')).then_some(j + 1);
        }
        j += 1;
    }
    None
}
/// `s` after whitespace and any `#[...]` attributes.
fn after_attrs(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if let Some(rest) = s.strip_prefix("#[") {
            match rest.find(']') {
                Some(close) => s = &rest[close + 1..],
                None => return s,
            }
        } else {
            return s;
        }
    }
}
/// End of the `{}`/`()`/`[]` group opening at `open`.
fn end_of(s: &str, open: usize) -> usize {
    let b = s.as_bytes();
    let (o, c) = match b[open] {
        b'{' => (b'{', b'}'),
        b'(' => (b'(', b')'),
        _ => (b'[', b']'),
    };
    let mut depth = 0;
    for (k, &ch) in b[open..].iter().enumerate() {
        if ch == o {
            depth += 1;
        } else if ch == c {
            depth -= 1;
            if depth == 0 {
                return open + k + 1;
            }
        }
    }
    b.len()
}
/// End of the `#[cfg(test)]` item whose code starts at `start`. A `,` only ends a simple
/// field or variant; anything with `(`, `[` or `=` runs to `;`, `{...}` or the closing `}`.
fn item_end(s: &str, start: usize) -> usize {
    let b = s.as_bytes();
    let (mut i, mut depth, mut complex) = (start, 0, false);
    while i < b.len() {
        match b[i] {
            b'(' => {
                depth += 1;
                complex = true;
            }
            b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth == 0 => return end_of(s, i),
            b'}' if depth <= 0 => return i,
            b';' if depth == 0 => return i + 1,
            b'=' if depth == 0 => complex = true,
            b',' if depth == 0 && !complex => return i + 1,
            _ => {}
        }
        i += 1;
    }
    b.len()
}
/// Byte spans of every `#[cfg(test)]` item in `s`, plus names of `#[cfg(test)] mod name;`
/// file declarations (their sibling files are test code too).
fn test_items(s: &str) -> (Vec<(usize, usize)>, Vec<String>) {
    let mut spans = vec![];
    let mut decls = vec![];
    let mut at = 0;
    while let Some(i) = s[at..].find(CFG).map(|j| at + j) {
        let item = after_attrs(&s[i + CFG.len()..]);
        let start = s.len() - item.len();
        let bare = item
            .strip_prefix("pub(crate) ")
            .or_else(|| item.strip_prefix("pub "))
            .unwrap_or(item);
        if let Some(rest) = bare.strip_prefix("mod ") {
            let n = rest.find(|c: char| !is_ident(c)).unwrap_or(rest.len());
            if rest[n..].trim_start().starts_with(';') {
                decls.push(rest[..n].to_string());
            }
        }
        let end = item_end(s, start);
        spans.push((i, end));
        at = end;
    }
    (spans, decls)
}
/// Files a `mod name;` declaration inside `file` can pull in.
fn test_files(file: &Path, name: &str) -> Vec<PathBuf> {
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let base = if matches!(stem, "mod" | "lib" | "main") {
        file.parent().unwrap_or(file).to_path_buf()
    } else {
        file.with_extension("")
    };
    vec![
        base.join(format!("{name}.rs")),
        base.join(name).join("mod.rs"),
    ]
}
fn blank_spans(s: &str, spans: &[(usize, usize)]) -> String {
    let mut out = s.as_bytes().to_vec();
    for &(a, b) in spans {
        for i in a..b.min(out.len()) {
            out[i] = b' ';
        }
    }
    String::from_utf8(out).unwrap()
}

struct View {
    skel: String,
    lits: Vec<(usize, usize, String)>,
}

/// One file's product code plus its `#[cfg(test)] mod name;` declarations: whole-file
/// `#![cfg(test)]` modules, `tests/` and `vendor` dirs aside, every `#[cfg(test)]` item is blanked.
fn analyze(code: &str) -> (View, Vec<String>) {
    let (skel, lits) = scan(code);
    if skel.trim_start().starts_with("#![cfg(test)]") {
        return (
            View {
                skel: String::new(),
                lits: vec![],
            },
            vec![],
        );
    }
    let (spans, decls) = test_items(&skel);
    (
        View {
            skel: blank_spans(&skel, &spans),
            lits: lits
                .into_iter()
                .filter(|(a, _, _)| !spans.iter().any(|(s, e)| *s <= *a && *a < *e))
                .collect(),
        },
        decls,
    )
}
fn view(code: &str) -> View {
    analyze(code).0
}

/// Product-code views of every `.rs` file under `dir`, as (repo-relative path, view).
fn views(dir: &Path) -> Vec<(String, View)> {
    let mut files = vec![];
    sources(dir, &mut files);
    files.sort();
    let mut skip = BTreeSet::new();
    let mut scanned = vec![];
    for f in files {
        let Ok(code) = std::fs::read_to_string(&f) else {
            continue;
        };
        let (v, decls) = analyze(&code);
        for name in decls {
            for cand in test_files(&f, &name) {
                if cand.exists() {
                    skip.insert(cand);
                }
            }
        }
        scanned.push((f, v));
    }
    let base = root();
    scanned
        .into_iter()
        .filter(|(f, _)| !skip.contains(f))
        .map(|(f, v)| {
            let rel = f
                .strip_prefix(&base)
                .unwrap_or(&f)
                .to_string_lossy()
                .replace('\\', "/");
            (rel, v)
        })
        .collect()
}

fn is_host_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'_')
}
/// Bytes that end a URL authority (path, query, fragment, quote, space, escape).
fn auth_end(c: u8) -> bool {
    matches!(
        c,
        b'/' | b'?' | b'#' | b'\\' | b' ' | b'\t' | b'\r' | b'\n' | b'"' | b'\'' | b'<' | b'>'
    )
}

/// Every host of an `http(s)://` inside one string literal's text: lowercased, no port,
/// userinfo or brackets, trailing dot dropped. A `{template}` host and an empty one yield none.
fn hosts(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while let Some(rel) = text[i..].find("://") {
        let j = i + rel;
        i = j + 3;
        let scheme = [5usize, 4].iter().any(|&len| {
            j >= len
                && text[j - len..j].eq_ignore_ascii_case(if len == 5 { "https" } else { "http" })
                && (j == len || !is_ident(b[j - len - 1] as char))
        });
        if !scheme {
            continue;
        }
        let mut k = j + 3;
        let mut auth = vec![];
        while k < b.len() && !auth_end(b[k]) {
            auth.push(b[k]);
            k += 1;
        }
        if let Some(at) = auth.iter().rposition(|&c| c == b'@') {
            auth.drain(..=at);
        }
        let host: &[u8] = if auth.first() == Some(&b'[') {
            let end = auth.iter().position(|&c| c == b']').unwrap_or(auth.len());
            &auth[1..end]
        } else {
            let e = auth
                .iter()
                .position(|&c| !is_host_char(c))
                .unwrap_or(auth.len());
            if auth.get(e) == Some(&b'{') {
                continue;
            }
            &auth[..e]
        };
        let host = String::from_utf8_lossy(host)
            .to_ascii_lowercase()
            .trim_end_matches('.')
            .to_string();
        if !host.is_empty() {
            out.push(host);
        }
    }
    out
}

/// Local and reserved names that need no listing: localhost names, loopback, private,
/// link-local and unspecified IPs, and the `.test`, `.example`, `.invalid` TLDs.
fn reserved(h: &str) -> bool {
    if h == "localhost" || h.ends_with(".localhost") {
        return true;
    }
    if h == "test" || h == "example" || h == "invalid" {
        return true;
    }
    if h.ends_with(".test") || h.ends_with(".example") || h.ends_with(".invalid") {
        return true;
    }
    if h.contains(':') {
        return h == "::"
            || h == "::1"
            || h.starts_with("fe80:")
            || h.starts_with("fc")
            || h.starts_with("fd");
    }
    let p: Vec<&str> = h.split('.').collect();
    if p.len() == 4 && p.iter().all(|x| x.parse::<u8>().is_ok()) {
        let (a, b) = (p[0].parse::<u8>().unwrap(), p[1].parse::<u8>().unwrap());
        return a == 0
            || a == 10
            || a == 127
            || (a == 172 && (16..=31).contains(&b))
            || (a == 192 && b == 168)
            || (a == 169 && b == 254);
    }
    false
}

/// host -> the repo-relative files whose product literals name it.
fn outbound_hosts() -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for d in ["crates", "native"] {
        for (rel, v) in views(&root().join(d)) {
            if v.skel.is_empty() {
                continue;
            }
            for (_, _, text) in &v.lits {
                for h in hosts(text) {
                    if !reserved(&h) {
                        found.entry(h).or_default().insert(rel.clone());
                    }
                }
            }
        }
    }
    found
}

#[test]
fn planted_cases() {
    // The host scan sees http and https, any case, with port, userinfo, path and prose around it.
    assert_eq!(
        hosts("see https://planted.invalid-host.dev/x and HTTP://EXAMPLE.com:8080/a(b)"),
        ["planted.invalid-host.dev", "example.com"]
    );
    assert_eq!(
        hosts("git@github.com:x https://ana:tok@github.com/acme/e.git [::1]:9 http://{}/mcp https://api.{tld}/v1"),
        ["github.com"]
    );
    let reserved_only: Vec<_> = hosts(
        "https://LOCALHOST:3000 http://127.0.0.1:1 https://a.test/x https://b.example https://c.invalid",
    )
    .into_iter()
    .filter(|h| !reserved(h))
    .collect();
    assert!(reserved_only.is_empty(), "reserved names are set aside");
    // `#[cfg(test)]` code is not product code, whatever its shape.
    let v = view(
        "#[cfg(test)]\nmod t {\n    const U: &str = \"https://planted.invalid-host.dev\";\n}\nconst V: &str = \"https://other.example.org\";",
    );
    let got: Vec<_> = v.lits.iter().flat_map(|(_, _, t)| hosts(t)).collect();
    assert_eq!(got, ["other.example.org"]);
}

#[test]
fn outbound_hosts_are_listed_and_only_shrink() {
    let found = outbound_hosts();
    assert!(!found.is_empty());
    let list = std::fs::read_to_string(root().join(LIST)).expect(LIST);
    let listed: BTreeSet<String> = list
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next())
        .map(str::to_string)
        .collect();
    let mut problems = vec![];
    for (h, files) in &found {
        if !listed.contains(h) {
            problems.push(format!(
                "new outbound host: {h} in {}",
                files.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let found_hosts: BTreeSet<String> = found.keys().cloned().collect();
    for h in listed.difference(&found_hosts) {
        problems.push(format!(
            "listed host no longer in the source: {h} - remove its line (the list only shrinks)"
        ));
    }
    assert!(
        problems.is_empty(),
        "outbound hosts vs {LIST}:\n{}\n\nderived list (host<TAB>files):\n{}",
        problems.join("\n"),
        found
            .iter()
            .map(|(h, fs)| format!("{h}\t{}", fs.iter().cloned().collect::<Vec<_>>().join(",")))
            .collect::<Vec<_>>()
            .join("\n")
    );
}
