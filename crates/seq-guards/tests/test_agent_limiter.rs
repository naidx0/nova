//! #1091, #1146: a test that starts an agent CLI through `seq_providers::open` gives it a slot from its own limiter,
//! never the machine-wide cap. A test binary runs many tests in one process; on the shared cap, sessions held open by
//! one test make every later `open` wait forever (the harness test once hung 30 minutes, ticket 1054).
//!
//! Checked per call, not per file: every `seq_providers::open(..)` (also a bare `open(..)` imported from
//! `seq_providers`, or `X::open(..)` through `use seq_providers as X`) must take `isolated(..)`, or a plain variable
//! whose `.keepalive.push(` comes earlier in the same `fn`. Scans `crates/daemon/tests`, `crates/seq-providers/tests`
//! the `#[cfg(test)]` modules of `crates/seq-shell/src/live.rs` and its submodules, and the live engine's test files.
use std::path::{Path, PathBuf};

const DIRS: &[&str] = &[
    "crates/daemon/tests",
    "crates/seq-providers/tests",
    "crates/seq-mcp/tests",
];
/// Source files, or folders of them, whose `#[cfg(test)] mod .. { }` blocks are scanned (the rest is app code).
const TEST_MODS: &[&str] = &["crates/seq-shell/src/live.rs", "crates/seq-shell/src/live"];
/// The live engine's test files (`live/tests.rs` and its submodules), test code throughout: scanned whole.
const LIVE_TESTS: &[&str] = &[
    "crates/seq-shell/src/live/tests.rs",
    "crates/seq-shell/src/live/tests",
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// `source` with comments blanked and the contents of string and char literals blanked (quotes kept). Every
/// character becomes one ASCII byte and newlines stay, so offsets and line numbers line up with the original.
fn strip(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(c.len());
    let blank = |out: &mut String, ch: char| out.push(if ch == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while i < c.len() {
        let at = |k: usize| c.get(k).copied().unwrap_or('\0');
        let prev_ident = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        if c[i] == '/' && at(i + 1) == '/' {
            while i < c.len() && c[i] != '\n' {
                blank(&mut out, c[i]);
                i += 1;
            }
        } else if c[i] == '/' && at(i + 1) == '*' {
            let mut depth = 0;
            while i < c.len() {
                if c[i] == '/' && at(i + 1) == '*' {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if c[i] == '*' && at(i + 1) == '/' {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
        } else if !prev_ident
            && (c[i] == 'r' || (matches!(c[i], 'b' | 'c') && at(i + 1) == 'r'))
            && {
                let mut k = i + if c[i] == 'r' { 1 } else { 2 };
                while at(k) == '#' {
                    k += 1;
                }
                at(k) == '"'
            }
        {
            // Raw string: r"..", r#".."#, br"..", cr"..".
            let start = i;
            i += if c[i] == 'r' { 1 } else { 2 };
            let mut hashes = 0;
            while c[i] == '#' {
                hashes += 1;
                i += 1;
            }
            i += 1;
            out.extend(c[start..i].iter());
            loop {
                if i >= c.len() {
                    break;
                }
                if c[i] == '"' && (0..hashes).all(|h| at(i + 1 + h) == '#') {
                    out.extend(c[i..i + 1 + hashes].iter());
                    i += 1 + hashes;
                    break;
                }
                blank(&mut out, c[i]);
                i += 1;
            }
        } else if c[i] == '"' {
            out.push('"');
            i += 1;
            while i < c.len() && c[i] != '"' {
                if c[i] == '\\' {
                    blank(&mut out, c[i]);
                    i += 1;
                }
                if i < c.len() {
                    blank(&mut out, c[i]);
                    i += 1;
                }
            }
            if i < c.len() {
                out.push('"');
                i += 1;
            }
        } else if c[i] == '\'' && (at(i + 1) == '\\' || at(i + 2) == '\'') {
            // A char literal ('"', '\'', 'x'); a lifetime ('a) has no closing quote two along.
            out.push('\'');
            i += 1;
            if c[i] == '\\' {
                out.push_str("  ");
                i += 2;
            }
            while i < c.len() && c[i] != '\'' {
                blank(&mut out, c[i]);
                i += 1;
            }
            if i < c.len() {
                out.push('\'');
                i += 1;
            }
        } else {
            out.push(if c[i].is_ascii() { c[i] } else { ' ' });
            i += 1;
        }
    }
    out
}

fn is_ident(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// Start of the identifier ending at byte `end` of `code`.
fn ident_start(code: &str, end: usize) -> usize {
    code[..end]
        .rfind(|ch: char| !is_ident(ch))
        .map_or(0, |p| p + 1)
}

/// The names `open` is reachable by in `code` (stripped): bare names imported from `seq_providers`, path prefixes
/// whose `::open` is `seq_providers::open`, and the byte spans of those `use` items.
fn open_names(code: &str) -> (Vec<String>, Vec<String>, Vec<(usize, usize)>) {
    let mut bare = Vec::new();
    let mut prefixes = vec!["seq_providers".to_string()];
    let mut uses = Vec::new();
    for (i, _) in code.match_indices("use ") {
        if i > 0 && is_ident(code.as_bytes()[i - 1] as char) {
            continue;
        }
        let Some(end) = code[i..].find(';') else {
            continue;
        };
        let item = code[i + 4..i + end].trim().trim_start_matches("::");
        let Some(rest) = item
            .strip_prefix("seq_providers")
            .filter(|r| !r.starts_with(is_ident))
        else {
            continue;
        };
        uses.push((i, i + end));
        if let ["as", alias] = rest.split_whitespace().collect::<Vec<_>>().as_slice() {
            prefixes.push(alias.to_string());
            continue;
        }
        let Some(rest) = rest.trim_start().strip_prefix("::") else {
            continue;
        };
        let rest = rest.trim();
        let inner = rest
            .strip_prefix('{')
            .and_then(|r| r.strip_suffix('}'))
            .unwrap_or(rest);
        for part in inner.split(',') {
            match part.split_whitespace().collect::<Vec<_>>().as_slice() {
                ["open"] | ["*"] => bare.push("open".to_string()),
                ["open", "as", alias] => bare.push(alias.to_string()),
                ["self", "as", alias] => prefixes.push(alias.to_string()),
                _ => {}
            }
        }
    }
    (bare, prefixes, uses)
}

/// Byte ranges of the `#[cfg(test)] mod name { .. }` blocks in `code` (stripped).
fn test_mods(code: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, m) in code.match_indices("#[cfg(test)]") {
        let after = code[i + m.len()..].trim_start();
        let Some(rest) = after.strip_prefix("mod ") else {
            continue;
        };
        let Some(open) = rest.find('{') else {
            continue;
        };
        let start = code.len() - rest.len() + open;
        let mut depth = 0usize;
        for (k, ch) in code[start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push((start, start + k + 1));
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// A `fn` item with a body: its name and the byte span of its `{ .. }`.
struct FnItem {
    name: String,
    item: usize,
    body: (usize, usize),
}

/// Every `fn` with a body in `code` (stripped).
fn fn_items(code: &str) -> Vec<FnItem> {
    let mut out = Vec::new();
    for (i, _) in code.match_indices("fn ") {
        if i > 0 && is_ident(code.as_bytes()[i - 1] as char) {
            continue;
        }
        let name: String = code[i + 3..]
            .trim_start()
            .chars()
            .take_while(|&ch| is_ident(ch))
            .collect();
        let Some(k) = code[i..].find(['{', ';']) else {
            continue;
        };
        if name.is_empty() || code[i + k..].starts_with(';') {
            continue;
        }
        let start = i + k;
        let mut depth = 0usize;
        for (k, ch) in code[start..].char_indices() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        out.push(FnItem {
                            name,
                            item: i,
                            body: (start, start + k + 1),
                        });
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// `code[from..to]` without whitespace and without the `fn` items nested inside it.
fn compact(code: &str, fns: &[FnItem], from: usize, to: usize) -> String {
    let nested: Vec<(usize, usize)> = fns
        .iter()
        .filter(|f| from < f.item && f.body.1 <= to)
        .map(|f| (f.item, f.body.1))
        .collect();
    code[from..to]
        .char_indices()
        .filter(|&(k, ch)| {
            let at = from + k;
            !ch.is_whitespace() && !nested.iter().any(|&(s, e)| s <= at && at < e)
        })
        .map(|(_, ch)| ch)
        .collect()
}

/// Whether `body` (compact) pushes into `name.keepalive` a slot taken from a limiter of its own: the last such push
/// holds `.try_acquire(`/`.acquire(` on something other than `global()`, inline or through a `let` before it, and
/// `name` is not declared again after it. `name` = None takes any receiver.
fn pushes_own_slot(body: &str, name: Option<&str>) -> bool {
    let boundary = |k: usize| {
        k == 0 || !matches!(body.as_bytes()[k - 1] as char, c if is_ident(c) || c == '.')
    };
    let push = body
        .match_indices(".keepalive.push(")
        .filter(|&(k, _)| {
            let r = ident_start(body, k);
            boundary(r) && name.is_none_or(|n| &body[r..k] == n)
        })
        .last();
    let Some((k, m)) = push else {
        return false;
    };
    let receiver = &body[ident_start(body, k)..k];
    let after = &body[k + m.len()..];
    if ["let", "letmut"].iter().any(|l| {
        [format!("{l}{receiver}="), format!("{l}{receiver}:")]
            .iter()
            .any(|d| {
                after
                    .match_indices(d.as_str())
                    .any(|(j, _)| j == 0 || !is_ident(after.as_bytes()[j - 1] as char))
            })
    }) {
        return false;
    }
    let mut depth = 1;
    let len = after
        .char_indices()
        .find(|&(_, ch)| {
            depth += i32::from(ch == '(') - i32::from(ch == ')');
            depth == 0
        })
        .map_or(after.len(), |(j, _)| j);
    let mut value = &after[..len];
    for wrap in ["std::sync::Arc::new(", "sync::Arc::new(", "Arc::new("] {
        if let Some(v) = value.strip_prefix(wrap).and_then(|v| v.strip_suffix(')')) {
            value = v;
            break;
        }
    }
    let source = if !value.is_empty() && value.chars().all(is_ident) {
        let before = &body[..k];
        let Some(j) = [format!("let{value}="), format!("letmut{value}=")]
            .iter()
            .filter_map(|d| {
                before
                    .match_indices(d.as_str())
                    .filter(|&(j, _)| j == 0 || !is_ident(before.as_bytes()[j - 1] as char))
                    .last()
                    .map(|(j, m)| j + m.len())
            })
            .max()
        else {
            return false;
        };
        &before[j..before[j..].find(';').map_or(before.len(), |e| j + e)]
    } else {
        value
    };
    (source.contains(".try_acquire(") || source.contains(".acquire("))
        && !source.contains("global()")
}

/// Whether the call at byte `call` (argument list from `args`) gives the session its own slot. The argument is
/// `isolated(..)` and `scope` holds an `fn isolated` that builds `AgentSlots::new(..)` and pushes a slot from it;
/// or it is a plain variable that the enclosing `fn` pushes a slot of its own into before the call.
fn isolated_call(
    code: &str,
    fns: &[FnItem],
    scope: (usize, usize),
    call: usize,
    args: usize,
) -> bool {
    let arg = code[args..].trim_start();
    if arg.starts_with("isolated(") {
        let local: Vec<_> = fns
            .iter()
            .filter(|f| f.name == "isolated" && scope.0 <= f.item && f.body.1 <= scope.1)
            .collect();
        // No local helper means the shared `seq_providers::test_support::isolated`; one in scope must still build a
        // slot itself, so an identity or global-cap shadow cannot pass (local definitions are banned in the scan).
        return local.is_empty()
            || local.iter().any(|f| {
                let body = compact(code, fns, f.body.0, f.body.1);
                body.contains("AgentSlots::new(") && pushes_own_slot(&body, None)
            });
    }
    let name: String = arg.chars().take_while(|&ch| is_ident(ch)).collect();
    if name.is_empty() || !arg[name.len()..].trim_start().starts_with(')') {
        return false;
    }
    let Some(f) = fns
        .iter()
        .filter(|f| f.body.0 < call && call < f.body.1)
        .min_by_key(|f| f.body.1 - f.body.0)
    else {
        return false;
    };
    pushes_own_slot(&compact(code, fns, f.body.0, call), Some(&name))
}

/// Every call that opens a session through `seq_providers::open`, as (line, on its own limiter). With `only_test_mods`
/// only calls inside `#[cfg(test)] mod` blocks count. `seq_providers::open` taken as a value counts as unchecked.
fn open_calls(source: &str, only_test_mods: bool) -> Vec<(usize, bool)> {
    let code = strip(source);
    let (bare, prefixes, uses) = open_names(&code);
    let mods = test_mods(&code);
    let fns = fn_items(&code);
    let scope_of = |i: usize| {
        if only_test_mods {
            mods.iter().copied().find(|&(s, e)| s <= i && i < e)
        } else {
            Some((0, code.len()))
        }
    };
    let call_args = |end: usize| {
        code[end..]
            .find(|ch: char| !ch.is_whitespace())
            .filter(|&k| code[end + k..].starts_with('('))
            .map(|k| end + k + 1)
    };
    // A bare name may follow a keyword (`return open(..)`), never `fn`, `.` or `::`.
    let bare_at = |i: usize| {
        let before = code[..i].trim_end();
        !before.ends_with('.')
            && !before.ends_with("::")
            && !before.ends_with("as")
            && !(before.ends_with("fn") && ident_start(before, before.len()) == before.len() - 2)
    };
    let mut out = Vec::new();
    let mut names: Vec<&str> = vec!["open"];
    names.extend(bare.iter().map(String::as_str).filter(|b| *b != "open"));
    for name in names {
        for (i, _) in code.match_indices(name) {
            let end = i + name.len();
            if code[end..].starts_with(is_ident) || ident_start(&code, end) != i {
                continue;
            }
            let Some(scope) = scope_of(i) else {
                continue;
            };
            let line = code[..i].matches('\n').count() + 1;
            let before = code[..i].trim_end();
            let call = if name == "open" {
                if let Some(path) = before.strip_suffix("::") {
                    let path = path.trim_end();
                    let p = ident_start(path, path.len());
                    // `crate::seq_providers::open` or `foo::sp::open` is some other path; `::seq_providers::open` is not.
                    let nested = path[..p]
                        .trim_end()
                        .strip_suffix("::")
                        .is_some_and(|r| r.trim_end().ends_with(is_ident));
                    if !prefixes.iter().any(|x| x == &path[p..]) || nested {
                        continue;
                    }
                    if call_args(end).is_none() {
                        if !uses.iter().any(|&(s, e)| s <= i && i < e) {
                            out.push((line, false));
                        }
                        continue;
                    }
                    p
                } else if bare.iter().any(|b| b == "open") && bare_at(i) {
                    i
                } else {
                    continue;
                }
            } else if bare_at(i) {
                i
            } else {
                continue;
            };
            let Some(args) = call_args(end) else {
                continue;
            };
            out.push((line, isolated_call(&code, &fns, scope, call, args)));
        }
    }
    out.sort();
    out
}

/// Lines of calls in `source` that open a session on the global cap.
fn on_global_cap(source: &str) -> Vec<usize> {
    open_calls(source, false)
        .into_iter()
        .filter(|&(_, ok)| !ok)
        .map(|(l, _)| l)
        .collect()
}

/// The reviewer's plants for PR 1144 (`rev1144/plants`), each with the lines the scan must flag.
const PLANTS: &[(&str, &str, &[usize])] = &[
    (
        "p1 use braces",
        "use seq_providers::{open, SessionSpec};\n\
         async fn go(spec: SessionSpec) { open(spec).await.unwrap(); }",
        &[2],
    ),
    (
        "p2 alias",
        "use seq_providers as sp;\n\
         async fn go(spec: sp::SessionSpec) { sp::open(spec).await.unwrap(); }",
        &[2],
    ),
    (
        "p3 multiline",
        "async fn go(spec: SessionSpec) {\n    seq_providers::open(\n        spec,\n    )\n    .await\n    .unwrap();\n}",
        &[2],
    ),
    (
        "p4 mixed",
        "async fn isolated_one(mut spec: SessionSpec) {\n\
         \x20   let slot = AgentSlots::new(usize::MAX).try_acquire(0).unwrap();\n\
         \x20   spec.keepalive.push(Arc::new(slot));\n\
         \x20   seq_providers::open(spec).await.unwrap();\n\
         }\n\
         async fn global_one(spec: SessionSpec) {\n\
         \x20   seq_providers::open(spec).await.unwrap();\n\
         }",
        &[7],
    ),
    (
        "p5 uses common isolated",
        "mod common_rev;\nasync fn go(spec: SessionSpec) { common_rev::open_isolated(spec).await.unwrap(); }",
        &[],
    ),
    (
        "p5 common_rev/mod.rs",
        "pub async fn open_isolated(mut spec: SessionSpec) -> Box<dyn Session> {\n\
         \x20   let slot = AgentSlots::new(usize::MAX).try_acquire(0).unwrap();\n\
         \x20   spec.keepalive.push(Arc::new(slot));\n\
         \x20   seq_providers::open(spec).await.unwrap()\n\
         }\n\
         pub async fn open_global(spec: SessionSpec) -> Box<dyn Session> {\n\
         \x20   seq_providers::open(spec).await.unwrap()\n\
         }",
        &[7],
    ),
    (
        "p7 use plain",
        "use seq_providers::open;\nasync fn go(spec: SessionSpec) { open(spec).await.unwrap(); }",
        &[2],
    ),
    (
        "p8 url on the call line",
        "async fn go(spec: SessionSpec) { let _u = \"http://x\"; seq_providers::open(spec).await.unwrap(); }",
        &[1],
    ),
    (
        "p9 glob",
        "use seq_providers::*;\nasync fn go(spec: SessionSpec) { open(spec).await.unwrap(); }",
        &[2],
    ),
    (
        "p10 markers only in comments",
        "// AgentSlots::new(1) and spec.keepalive.push(x) are described in a /* block */ elsewhere\n\
         /* let s = AgentSlots::new(usize::MAX); spec.keepalive.push(Arc::new(s)); */\n\
         async fn go(spec: SessionSpec) { seq_providers::open(spec).await.unwrap(); }",
        &[3],
    ),
];

#[test]
fn the_reviewers_plants_get_their_verdicts() {
    for (name, source, want) in PLANTS {
        assert_eq!(on_global_cap(source), *want, "plant {name}");
    }
}

/// The helper every test file carries; the mutants below keep it, so a whole-file check would pass them.
const HELPER: &str = "fn isolated(mut spec: SessionSpec) -> SessionSpec {\n\
    let slot = AgentSlots::new(usize::MAX).try_acquire(0).unwrap();\n\
    spec.keepalive.push(Arc::new(slot));\n\
    spec\n}\n";

#[test]
fn the_scan_checks_each_call_not_each_file() {
    let wrapped = format!(
        "{HELPER}async fn a() {{ seq_providers::open(isolated(SessionSpec::new(bin(\"f\"), acc()))).await.unwrap(); }}\n\
         async fn b(spec: SessionSpec) {{ seq_providers::open(isolated(spec)).await.unwrap(); }}"
    );
    assert_eq!(on_global_cap(&wrapped), Vec::<usize>::new());
    // Mutant 1 (turn_outcome.rs:51): one call unwrapped, the helper kept.
    let unwrapped = wrapped.replace(
        "open(isolated(SessionSpec::new(bin(\"f\"), acc())))",
        "open(SessionSpec::new(bin(\"f\"), acc()))",
    );
    assert_eq!(on_global_cap(&unwrapped), vec![6]);
    // Mutant 2: the old condition's halves. `AgentSlots::new(` with no push, a push with no limiter, a push of
    // another variable, and a push in another `fn` each leave the call on the global cap.
    let no_push = "async fn f(spec: SessionSpec) {\n let _s = AgentSlots::new(usize::MAX);\n \
                   seq_providers::open(spec).await.unwrap();\n}";
    assert_eq!(on_global_cap(no_push), vec![3]);
    let other_var =
        "async fn f(spec: SessionSpec, mut x: SessionSpec) {\n x.keepalive.push(Arc::new(s));\n \
                     seq_providers::open(spec).await.unwrap();\n}";
    assert_eq!(on_global_cap(other_var), vec![3]);
    let other_fn = format!(
        "{HELPER}async fn f(spec: SessionSpec) {{ seq_providers::open(spec).await.unwrap(); }}"
    );
    assert_eq!(on_global_cap(&other_fn), vec![6]);
    // The local form passes only with its push: same fn, same variable, before the call.
    let local = "async fn f(slots: &AgentSlots) {\n let mut spec = SessionSpec::new(p, a);\n \
                 spec.keepalive.push(Arc::new(slots.try_acquire(0).unwrap()));\n \
                 seq_providers::open(spec).await.unwrap();\n}";
    assert_eq!(on_global_cap(local), Vec::<usize>::new());
    assert_eq!(
        on_global_cap(&local.replace("spec.keepalive", "spec.other")),
        vec![4]
    );
    // Other arguments are flagged however the spec was built.
    for arg in [
        "not_isolated(spec)",
        "isolated_x(spec)",
        "spec.clone()",
        "f(isolated(spec))",
    ] {
        let src = format!("{HELPER}fn g() {{ seq_providers::open({arg}); }}");
        assert_eq!(on_global_cap(&src), vec![6], "{arg}");
    }
    // `isolated(..)` counts only when an `fn isolated` in scope builds its own limiter and pushes a slot from it
    // (rev1154 mutant 2: live.rs's helper with its push removed).
    let call = "fn g() { seq_providers::open(isolated(spec)); }";
    assert_eq!(
        on_global_cap(&format!("{HELPER}{call}")),
        Vec::<usize>::new()
    );
    let helpers = [
        HELPER.replace("spec.keepalive.push(Arc::new(slot));", "let _ = slot;"),
        HELPER.replace("AgentSlots::new(usize::MAX)", "global()"),
        HELPER.replace(
            "spec.keepalive.push(Arc::new(slot));",
            "spec.keepalive.push(Arc::new(dir));",
        ),
        String::new(),
    ];
    for helper in helpers {
        let line = helper.matches('\n').count() + 1;
        let got = on_global_cap(&format!("{helper}{call}"));
        // With no shadowing local helper at all, `isolated` is the shared test-support helper and passes.
        let want = if helper.is_empty() {
            Vec::new()
        } else {
            vec![line]
        };
        assert_eq!(got, want, "{helper}");
    }
    // rev1154 mutant 1 (rev1097.rs:46): a pushed value that is not a slot, or a slot from `global()`.
    let slot_push = "async fn f(slots: &AgentSlots) {\n let mut spec = SessionSpec::new(p, a);\n \
                     let slot = slots.try_acquire(0).expect(\"a slot\");\n spec.keepalive.push(Arc::new(slot));\n \
                     seq_providers::open(spec).await.unwrap();\n}";
    assert_eq!(on_global_cap(slot_push), Vec::<usize>::new());
    let home = slot_push.replace("Arc::new(slot)", "Arc::new(home.clone())");
    assert_eq!(on_global_cap(&home), vec![5]);
    let global = slot_push.replace("slots.try_acquire(0)", "global().try_acquire(0)");
    assert_eq!(on_global_cap(&global), vec![5]);
}

#[test]
fn the_scan_reads_imports_strings_and_comments() {
    let multiline_ok =
        format!("{HELPER}fn f() {{\n    seq_providers::open(\n        isolated(spec),\n    )\n}}");
    assert_eq!(on_global_cap(&multiline_ok), Vec::<usize>::new());
    let aliased_bare = format!(
        "{HELPER}use seq_providers::{{open as start, AccountEnv}};\nfn f() {{ start(spec); start(isolated(s)); }}"
    );
    assert_eq!(on_global_cap(&aliased_bare), vec![7]);
    let after_keyword = "use seq_providers::*;\nfn g() -> X { return open(spec); }";
    assert_eq!(on_global_cap(after_keyword), vec![2]);
    let rooted =
        "use ::seq_providers as p;\nfn f() { p::open(spec); ::seq_providers::open(spec); }";
    assert_eq!(on_global_cap(rooted), vec![2, 2]);
    // Not calls: a comment, a doc line, a string, a block comment, a definition, a method, another path, a longer name.
    let quiet = "use seq_providers::*;\n\
                 // seq_providers::open(spec) is not called here\n\
                 /// `seq_providers::open(spec)` in a doc line\n\
                 const S: &str = \"seq_providers::open(spec)\";\n\
                 const R: &str = r#\"open(spec) \"quoted\"\"#;\n\
                 /* seq_providers::open(spec) /* nested */ open(spec) */\n\
                 fn open(x: u8) {}\n\
                 fn g() { let _ = std::fs::File::open(p); opts.open(p); seq_providers::open_with_retry(spec); \
                 reopen(spec); let q = '\"'; }";
    assert_eq!(on_global_cap(quiet), Vec::<usize>::new());
    // Quotes and slashes in literals do not hide a call after them on the same line.
    let after_literals =
        "fn g() { let a = '\"'; let b = \"a // b\"; let c = r\"//\"; seq_providers::open(spec); }";
    assert_eq!(on_global_cap(after_literals), vec![1]);
    // Only `#[cfg(test)] mod` blocks count when scanning app source.
    let app = "fn run(spec: SessionSpec) { seq_providers::open(spec); }\n\
               #[cfg(test)]\nmod tests {\n    fn t() { seq_providers::open(spec); }\n}\n\
               fn later(spec: SessionSpec) { seq_providers::open(spec); }";
    assert_eq!(open_calls(app, true), vec![(4, false)]);
}

#[test]
fn test_agents_start_on_their_own_limiter() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    for dir in DIRS {
        rust_files(&root.join(dir), &mut files);
    }
    assert!(
        files
            .iter()
            .any(|f| f.ends_with("daemon/tests/team_tools.rs")),
        "the scan must reach crates/daemon/tests"
    );
    let expand = |list: &[&str]| {
        let mut out = Vec::new();
        for f in list {
            let p = root.join(f);
            if p.is_dir() {
                rust_files(&p, &mut out);
            } else {
                out.push(p);
            }
        }
        out
    };
    let live_tests = expand(LIVE_TESTS);
    assert!(
        live_tests.len() > 10,
        "the scan must reach the live engine's test files: {live_tests:?}"
    );
    // (file, only its `#[cfg(test)]` modules, one of live's tests)
    let mut scanned: Vec<(PathBuf, bool, bool)> =
        files.into_iter().map(|f| (f, false, false)).collect();
    scanned.extend(
        expand(TEST_MODS)
            .into_iter()
            .filter(|f| !live_tests.contains(f))
            .map(|f| (f, true, true)),
    );
    scanned.extend(live_tests.into_iter().map(|f| (f, false, true)));
    let mut bad = Vec::new();
    let mut calls = 0;
    let mut in_test_mods = 0;
    for (f, only_test_mods, live_test) in &scanned {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(f).unwrap();
        let stripped = strip(&source);
        for fndef in fn_items(&stripped) {
            if matches!(fndef.name.as_str(), "isolated" | "open_isolated") {
                let line = stripped[..fndef.item].matches('\n').count() + 1;
                bad.push(format!("{rel}:{line} local fn {}", fndef.name));
            }
        }
        for (line, ok) in open_calls(&source, *only_test_mods) {
            calls += 1;
            in_test_mods += usize::from(*live_test);
            if !ok {
                bad.push(format!("{rel}:{line}"));
            }
        }
    }
    assert!(calls >= 20, "the scan found only {calls} open calls");
    assert!(
        in_test_mods >= 10,
        "the scan must reach the live engine's tests ({in_test_mods} calls)"
    );
    assert!(
        bad.is_empty(),
        "these tests open agents on the machine-wide cap; pass `seq_providers::test_support::isolated(spec)` to `seq_providers::open` (local isolated helpers are banned): {bad:#?}"
    );
}

/// The reviewer's plants for PR 1154 (`rev1154/plants.rs`), each with the lines the scan must flag.
const REV1154: &[(&str, &str, &[usize])] = &[
    // Q1: the loosened `x.keepalive.push(` form.
    ("q1a non-slot pushed into keepalive",
     "async fn go(dir: PathBuf) {\n let mut spec = SessionSpec::new(p, a);\n let config = Arc::new(McpConfig::write(&dir));\n spec.keepalive.push(config);\n seq_providers::open(spec).await.unwrap();\n}", &[5]),
    ("q1b global slot pushed",
     "async fn go() {\n let mut spec = SessionSpec::new(p, a);\n let slot = sequence_core::agent_slots::global().acquire(0, 9).await;\n spec.keepalive.push(Arc::new(slot));\n seq_providers::open(spec).await.unwrap();\n}", &[5]),
    ("q1c push into a field of another value",
     "async fn go(slots: &AgentSlots, mut holder: H, spec: SessionSpec) {\n holder.spec.keepalive.push(Arc::new(slots.try_acquire(0).unwrap()));\n seq_providers::open(spec).await.unwrap();\n}", &[3]),
    ("q1d shadowed after the push",
     "async fn go(slots: &AgentSlots) {\n let mut spec = SessionSpec::new(p, a);\n spec.keepalive.push(Arc::new(slots.try_acquire(0).unwrap()));\n let spec = SessionSpec::new(p, a);\n seq_providers::open(spec).await.unwrap();\n}", &[5]),
    ("q1e push only in a nested fn never called",
     "async fn go() {\n let spec = SessionSpec::new(p, a);\n fn arm(spec: &mut SessionSpec) { spec.keepalive.push(Arc::new(AgentSlots::new(9).try_acquire(0).unwrap())); }\n seq_providers::open(spec).await.unwrap();\n}", &[4]),
    ("q1f nested fn between push and call (ok code)",
     "async fn go(slots: &AgentSlots) {\n let mut spec = SessionSpec::new(p, a);\n spec.keepalive.push(Arc::new(slots.try_acquire(0).unwrap()));\n fn unrelated() {}\n seq_providers::open(spec).await.unwrap();\n}", &[]),
    ("q1g call in a closure after the push (ok code)",
     "async fn go(slots: &AgentSlots) {\n let mut spec = SessionSpec::new(p, a);\n spec.keepalive.push(Arc::new(slots.try_acquire(0).unwrap()));\n let f = async move { seq_providers::open(spec).await.unwrap() };\n f.await;\n}", &[]),
    ("q1h isolated() defined as identity",
     "fn isolated(spec: SessionSpec) -> SessionSpec { spec }\nasync fn go(spec: SessionSpec) { seq_providers::open(isolated(spec)).await.unwrap(); }", &[2]),
    // Q2: literals must not swallow a call.
    ("q2a r#\" with quotes and //", "fn g() { let r = r#\"a \"q\" // x\"#; seq_providers::open(spec); }", &[1]),
    ("q2b br## with \"# inside", "fn g() { let r = br##\"x\"#y\"##; seq_providers::open(spec); }", &[1]),
    ("q2c byte string escapes", "fn g() { let b = b\"\\\"\\\\\"; seq_providers::open(spec); }", &[1]),
    ("q2d lifetimes", "fn f<'a>(x: &'a str, y: &'a str) -> &'a str { seq_providers::open(spec); x }", &[1]),
    ("q2e lifetime then chars", "fn f<'a>(x: &'a u8) { let c = 'x'; let q = '\"'; seq_providers::open(spec); }", &[1]),
    ("q2f multi-line raw string", "const R: &str = r#\"\nline \"x\n\"#;\nfn g() { seq_providers::open(spec); }", &[4]),
    ("q2g string ending in an escaped backslash", "fn g() { let s = \"C:\\\\\"; seq_providers::open(spec); }", &[1]),
    ("q2h escaped char quotes", "fn g() { let a = '\\''; let b = '\\\\'; seq_providers::open(spec); }", &[1]),
    ("q2i raw string with a backslash before its quote", "fn g() { let r = r\"\\\"; seq_providers::open(spec); }", &[1]),
    ("q2j byte char quote", "fn g() { let q = b'\"'; seq_providers::open(spec); }", &[1]),
    ("q2k loop label", "fn g() { 'outer: loop { seq_providers::open(spec); break 'outer; } }", &[1]),
    ("q2l unicode char and string", "fn g() { let e = 'é'; let s = \"日本\"; seq_providers::open(spec); }", &[1]),
    ("q2m C raw string cr#", "fn g() { let c = cr#\"a\"b\"#; seq_providers::open(spec); }", &[1]),
    ("q2n raw ident r#type", "fn g() { let r#type = 1; seq_providers::open(spec); }", &[1]),
    // Imports.
    ("i1 self as alias", "use seq_providers::{self as sp, SessionSpec};\nasync fn go(spec: SessionSpec) { sp::open(spec).await.unwrap(); }", &[2]),
    ("i2 nested group with open", "use seq_providers::{failover::{self, Failover}, open};\nasync fn go(spec: SessionSpec) { open(spec).await.unwrap(); }", &[2]),
    ("i3 open as a fn value", "async fn go(spec: SessionSpec) { let f = seq_providers::open; f(spec).await.unwrap(); }", &[1]),
    ("i4 pub(crate) use", "pub(crate) use seq_providers::open;\nasync fn go(spec: SessionSpec) { open(spec).await.unwrap(); }", &[2]),
    ("i5 multi-line use", "use seq_providers::{\n    open,\n    SessionSpec,\n};\nasync fn go(spec: SessionSpec) { open(spec).await.unwrap(); }", &[5]),
];

#[test]
fn the_rev1154_plants_get_their_verdicts() {
    for (name, source, want) in REV1154 {
        assert_eq!(on_global_cap(source), *want, "plant {name}");
    }
}
