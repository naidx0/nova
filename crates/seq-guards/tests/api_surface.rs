//! Guard for docs/design/architect-review.md section 2D (issue 550): every public `Api` method
//! has a caller and every emitted event topic has a native reader; the exceptions are the two
//! committed lists below and they only shrink. A method is a `pub fn`/`pub async fn` in an
//! `impl Api` or `impl crate::Api` block of seq-shell's src. A caller is `.name(` or `::name(`
//! in product code of native/ (vendor and tests excluded), seq-shell, daemon or seq-mcp. A
//! topic is a `scheme://path` literal in the first argument of `emit`/`send` (a leading `self`
//! shifts it to the second) or inside a `const`/`static` in seq-shell or core product code. A
//! reader names it in native product code, exactly or through a `starts_with` prefix.
//! `#[cfg(test)]` items, `tests/` dirs and `#![cfg(test)]` files are not product code.
//! Counts at filing: 275 Api methods, 96 uncalled; 79 emitted topics, 26 unread.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

const CFG: &str = "#[cfg(test)]";
const SKIP_DIRS: [&str; 5] = ["tests", "target", "node_modules", ".git", "vendor"];
const SUFFIX: [&str; 5] = [".into()", ".to_string()", ".to_owned()", ".as_str()", "&"];

const UNCALLED: &[&str] = &[
    "agent_settings_get",
    "asks",
    "auto_route",
    "chat_add_member",
    "chat_create",
    "chat_invite_answer",
    "chat_invite_cancel",
    "chat_invite_person",
    "chat_invite_resend",
    "chat_set_role",
    "chat_set_topic",
    "cli_versions",
    "connectors_strict_set",
    "control_run_mate",
    "custom_presets",
    "device_route",
    "doc_comment",
    "doc_comment_resolve",
    "doc_comments",
    "doc_create",
    "doc_edit",
    "team_invite",
    "team_remove",
    "team_set_role",
    "sheet_create",
    "sheet_delete",
    "sheet_insert",
    "sheet_read",
    "sheet_set",
    "slides_comment",
    "slides_create",
    "slides_read",
    "team_start",
    "file_preview",
    "group_add_teammate",
    "handoff_messages",
    "history_sources",
    "list_artifacts",
    "members_list",
    "memory_forget",
    "memory_restore",
    "project_add",
    "project_failover_get",
    "project_failover_order_get",
    "project_failover_order_set",
    "project_failover_set",
    "project_remove",
    "proof_for_doc",
    "proof_output",
    "recall_memory",
    "routine_approval_page",
    "routine_approvals",
    "rule_scope",
    "rules_files",
    "rules_save",
    "session_start",
    "skill_set_enabled",
    "skills_list",
    "slash_parse",
    "subscription_connect",
    "subscription_connectors",
    "subscription_import_status",
    "teammate_memory_clear",
    "teammate_memory_remove",
    "teammates_agents_list",
    "thread_settle_summary",
    "tickets_file",
    "update_download",
    "workspace_link_repo",
    "worktree_list",
    "usage_by_person",
];
const UNREAD: &[&str] = &[
    "accounts://status",
    "automation://run",
    "blobs://changed",
    "blobs://failed",
    "cli://update",
    "clis://update_available",
    "clis://update_failed",
    "clis://update_progress",
    "clis://update_skipped",
    "clis://updated",
    "oauth://done",
    "routines://approval",
    "routines://run",
    "routines://status",
    "teammates://memory",
    "thread://agent_slot",
    "thread://handoff",
    "thread://pr_watch",
    "thread://resumed",
    "update://progress",
    "usage://limit_hit",
    "usage://threshold",
];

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

/// Product code under `dir`: `.rs` files minus `tests/`, `vendor`, `.git`, whole-file
/// `#![cfg(test)]` modules, `#[cfg(test)] mod name;` files, and every `#[cfg(test)]` item.
fn views(dir: &Path) -> Vec<View> {
    let mut files = vec![];
    sources(dir, &mut files);
    files.sort();
    let mut skip = BTreeSet::new();
    let mut scanned = vec![];
    for f in files {
        let Ok(code) = std::fs::read_to_string(&f) else {
            continue;
        };
        let (skel, lits) = scan(&code);
        if skel.trim_start().starts_with("#![cfg(test)]") {
            continue;
        }
        let (spans, decls) = test_items(&skel);
        for name in decls {
            for cand in test_files(&f, &name) {
                if cand.exists() {
                    skip.insert(cand);
                }
            }
        }
        scanned.push((f, skel, lits, spans));
    }
    scanned
        .into_iter()
        .filter(|(f, ..)| !skip.contains(f))
        .map(|(_, skel, lits, spans)| View {
            skel: blank_spans(&skel, &spans),
            lits: lits
                .into_iter()
                .filter(|(a, _, _)| !spans.iter().any(|(s, e)| *s <= *a && *a < *e))
                .collect(),
        })
        .collect()
}

/// Names of `pub fn`/`pub async fn` in `impl Api`/`impl crate::Api` blocks of one file.
fn api_methods(s: &str) -> Vec<String> {
    let mut out = vec![];
    for (i, _) in s.match_indices("impl ") {
        let mut rest = s[i + 5..].trim_start();
        if let Some(r) = rest.strip_prefix("crate::") {
            rest = r.trim_start();
        }
        if !(rest.starts_with("Api") && !rest[3..].chars().next().is_some_and(is_ident)) {
            continue;
        }
        let base = s.len() - rest.len();
        let Some(rel) = rest.find('{') else { continue };
        let open = base + rel;
        let body = &s[open + 1..end_of(s, open) - 1];
        let mut j = 0;
        while let Some(k) = body[j..].find("pub ").map(|x| j + x) {
            let after = body[k + 4..].trim_start();
            let sig = after
                .strip_prefix("async fn ")
                .or_else(|| after.strip_prefix("fn "));
            if let Some(name) = sig {
                let n = name.find(|c: char| !is_ident(c)).unwrap_or(name.len());
                if n > 0 {
                    out.push(name[..n].to_string());
                }
            }
            j = k + 4;
        }
    }
    out
}
fn has_call(text: &str, name: &str) -> bool {
    text.contains(&format!(".{name}(")) || text.contains(&format!("::{name}("))
}
/// `scheme://path`: lowercase scheme, lowercase path of word chars and `/` (event topics).
fn topic(s: &str) -> bool {
    let Some((scheme, path)) = s.split_once("://") else {
        return false;
    };
    scheme
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && scheme
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !path.is_empty()
        && path
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '/')
}
/// Byte ranges of the "plain" topic argument of every `emit(`/`send(` call: exactly one string
/// literal and nothing but a suffix like `.into()`.
fn emit_args(s: &str, lits: &[(usize, usize, String)]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for name in ["emit", "send"] {
        for (i, _) in s.match_indices(name) {
            let boundary = i == 0 || !is_ident(s.as_bytes()[i - 1] as char);
            let rest = &s[i + name.len()..];
            let open_rel = rest.len() - rest.trim_start().len();
            if !boundary || !rest[open_rel..].starts_with('(') {
                continue;
            }
            let open = i + name.len() + open_rel;
            let close = end_of(s, open) - 1;
            let mut regions = args(s, open, close);
            let first = regions.first().map(|(a, b)| s[*a..*b].trim());
            if matches!(first, Some("self") | Some("Self")) {
                regions.remove(0);
            }
            if let Some(&(a, b)) = regions.first() {
                let inside: Vec<_> = lits.iter().filter(|(x, _, _)| a <= *x && *x < b).collect();
                if inside.len() == 1 {
                    let &(x, y, _) = inside[0];
                    let tail = format!("{}{}", &s[a..x], &s[y..b]);
                    let tail = tail.trim();
                    if tail.is_empty() || SUFFIX.contains(&tail) {
                        out.push((x, y));
                    }
                }
            }
        }
    }
    out
}
/// Top-level comma-separated argument ranges inside `open + 1..close`.
fn args(s: &str, open: usize, close: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let (mut start, mut depth) = (open + 1, 0);
    for i in open + 1..close {
        match s.as_bytes()[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b',' if depth == 0 => {
                out.push((start, i));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push((start, close));
    out
}
/// Byte ranges of `const`/`static` items (`const fn` excluded).
fn const_spans(s: &str) -> Vec<(usize, usize)> {
    let mut out = vec![];
    for kw in ["const ", "static "] {
        for (i, _) in s.match_indices(kw) {
            let boundary = i == 0 || !is_ident(s.as_bytes()[i - 1] as char);
            if !boundary {
                continue;
            }
            let mut j = i + kw.len();
            while s.as_bytes().get(j).is_some_and(|c| c.is_ascii_whitespace()) {
                j += 1;
            }
            if kw == "const " && s[j..].starts_with("fn ") {
                continue;
            }
            out.push((i, item_end(s, i + kw.len())));
        }
    }
    out
}
/// `scheme://path` literals the file emits: a plain `emit`/`send` topic argument or a literal
/// inside a `const`/`static` item.
fn emits(v: &View) -> BTreeSet<String> {
    let ranges = emit_args(&v.skel, &v.lits);
    let consts = const_spans(&v.skel);
    v.lits
        .iter()
        .filter(|(a, b, t)| {
            topic(t)
                && (ranges.contains(&(*a, *b)) || consts.iter().any(|(x, y)| *x <= *a && *a < *y))
        })
        .map(|(_, _, t)| t.clone())
        .collect()
}
/// (every string literal, `starts_with` prefixes worth trusting) in one file.
fn readers(v: &View) -> (BTreeSet<String>, Vec<String>) {
    let mut exact = BTreeSet::new();
    let mut prefixes = vec![];
    for (a, _, t) in &v.lits {
        exact.insert(t.clone());
        let head = v.skel[..*a].trim_end();
        let Some(head) = head.strip_suffix('(').map(str::trim_end) else {
            continue;
        };
        let Some(recv) = head.strip_suffix("starts_with") else {
            continue;
        };
        if recv.chars().last().is_some_and(is_ident) {
            continue;
        }
        let recv = recv.trim_end();
        let recv = recv.strip_suffix('.').unwrap_or(recv);
        let last = recv
            .char_indices()
            .rev()
            .find(|(_, c)| !is_ident(*c))
            .map(|(i, c)| &recv[i + c.len_utf8()..])
            .unwrap_or(recv);
        if last == "topic" || t.contains("://") {
            prefixes.push(t.clone());
        }
    }
    (exact, prefixes)
}
fn is_read(name: &str, exact: &BTreeSet<String>, prefixes: &[String]) -> bool {
    exact.contains(name)
        || prefixes
            .iter()
            .any(|p| !p.is_empty() && name.starts_with(p.as_str()))
}

#[test]
fn planted_cases() {
    // The method scan sees pub fns of `impl Api` and `impl crate::Api`, nothing else.
    let code = "impl Api {\n    pub fn used(&self) {}\n    pub async fn dead(&self) {}\n    fn hidden(&self) {}\n}\nimpl crate::Api {\n    pub fn also_dead() {}\n}\nimpl Other {\n    pub fn not_api() {}\n}\n";
    assert_eq!(api_methods(&scan(code).0), ["used", "dead", "also_dead"]);
    // `.name(` and `::name(` are callers; spacing and other names are not.
    assert!(has_call("a.used(); Api::dead()", "used") && has_call("Api::dead()", "dead"));
    assert!(!has_call("a.used ()", "used") && !has_call("a.unused(", "used"));
    // `#[cfg(test)]` items are not product code, whatever their shape.
    let (skel, _) = scan(
        "#[cfg(test)]\nfn t() { a.dead(); }\n#[cfg(test)]\nmod helper {\n    pub fn f() { a.hidden(); }\n}\nfn real() { a.used(); }",
    );
    let (spans, _) = test_items(&skel);
    let prod = blank_spans(&skel, &spans);
    assert!(has_call(&prod, "used") && !has_call(&prod, "dead") && !has_call(&prod, "hidden"));
    // The topic scan sees plain emit/send arguments and const/static literals only.
    let code = "fn f(e: &Events) {\n    e.emit(\"a://one\", v);\n    e.send(\"b://two\".into(), v);\n    Events::emit(self, \"c://three\", v);\n    let t = \"d://four\";\n    e.send(topic, v);\n    e.emit(format!(\"e://five\"), v);\n}\nconst NAMED: &str = \"f://six\";\nstatic OTHER: &str = \"g://seven\";\n";
    let (skel, lits) = scan(code);
    let v = View { skel, lits };
    let got: Vec<_> = emits(&v).into_iter().collect();
    assert_eq!(
        got,
        ["a://one", "b://two", "c://three", "f://six", "g://seven"]
    );
    // A reader is an exact literal or a starts_with prefix on `topic` or holding `://`.
    let code = "fn h(ev: Ev) {\n    if ev.topic == \"a://one\" {}\n    if ev.topic.starts_with(\"b://\") {}\n    if name.starts_with(\"zzz\") {}\n    if topic.starts_with(\"peer\") {}\n}";
    let (skel, lits) = scan(code);
    let v = View { skel, lits };
    let (exact, prefixes) = readers(&v);
    assert!(is_read("a://one", &exact, &prefixes));
    assert!(is_read("b://two", &exact, &prefixes));
    assert!(is_read("peer://x", &exact, &prefixes));
    assert!(!is_read("other://x", &exact, &prefixes));
    assert!(!is_read("zzz://x", &exact, &prefixes));
}

#[test]
fn api_methods_have_a_caller_or_are_listed() {
    let mut methods = BTreeSet::new();
    for v in views(&root().join("crates/seq-shell/src")) {
        methods.extend(api_methods(&v.skel));
    }
    assert!(!methods.is_empty());
    let mut callers = String::new();
    for d in [
        "native",
        "crates/seq-shell/src",
        "crates/daemon/src",
        "crates/seq-mcp/src",
    ] {
        for v in views(&root().join(d)) {
            callers.push_str(&v.skel);
        }
    }
    let uncalled: BTreeSet<String> = methods
        .into_iter()
        .filter(|m| !has_call(&callers, m))
        .collect();
    let listed: BTreeSet<String> = UNCALLED.iter().map(|s| s.to_string()).collect();
    let gained: Vec<_> = listed.difference(&uncalled).collect();
    let added: Vec<_> = uncalled.difference(&listed).collect();
    assert!(
        gained.is_empty() && added.is_empty(),
        "uncalled Api methods not in UNCALLED: {added:?}; listed but now called: {gained:?}"
    );
}

#[test]
fn emitted_topics_have_a_reader_or_are_listed() {
    let mut emitted = BTreeSet::new();
    for d in ["crates/seq-shell/src", "crates/core/src"] {
        for v in views(&root().join(d)) {
            emitted.extend(emits(&v));
        }
    }
    assert!(!emitted.is_empty());
    let mut exact = BTreeSet::new();
    let mut prefixes = vec![];
    for v in views(&root().join("native")) {
        let (e, p) = readers(&v);
        exact.extend(e);
        prefixes.extend(p);
    }
    let unread: BTreeSet<String> = emitted
        .iter()
        .filter(|t| !is_read(t.as_str(), &exact, &prefixes))
        .cloned()
        .collect();
    let listed: BTreeSet<String> = UNREAD.iter().map(|s| s.to_string()).collect();
    let gained: Vec<_> = listed.difference(&unread).collect();
    let added: Vec<_> = unread.difference(&listed).collect();
    assert!(
        gained.is_empty() && added.is_empty(),
        "unread topics not in UNREAD: {added:?}; listed but now read: {gained:?}"
    );
}
