//! Test data dirs (ticket 328): a test that builds `<temp>/<prefix><unique>` must guard it —
//! `tempfile::TempDir`, `nova_data::testing::TestDir`, or an explicit `remove_dir_all` in the same
//! test — or %TEMP% fills with seq-*/nova-* leftovers (246k dirs, ~128 GB on the owner's machine).
//! Test code is: any file under a `tests/` folder or named `tests.rs`/`*_tests.rs`, and everything
//! after the first `#[cfg(test)]` of a file. Pairs in ALLOWED are sites that predate the guard;
//! the list may only shrink — an entry that no longer matches a live site fails too.
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// (repo-relative file, dir-name prefix) sites that still lack a guard. Never add a pair: guard the
/// new dir instead. Remove a pair when its site is fixed.
const ALLOWED: &[(&str, &str)] = &[
    ("crates/core/src/diffstat.rs", "seq-diffstat-{tag}-{}-{}"),
    ("crates/core/src/homeapi.rs", "homeapi-merge-{}-{}"),
    ("crates/core/src/ipc.rs", "seq-ipc-{}"),
    ("crates/core/src/sandboxes.rs", "sandboxes-{tag}-{}"),
    ("crates/core/src/setup_import.rs", "seq-setup-{tag}-{}-{}"),
    ("crates/core/src/store.rs", "sequence-{tag}-{}-{}"),
    ("crates/core/src/teammates.rs", "seq-held-{}-{}"),
    ("crates/core/src/matememory/tests.rs", "seq-matemove-{}-{}"),
    ("crates/core/src/memlayers/tests.rs", "seq-mem-{tag}-{}-{}"),
    (
        "crates/core/src/setup_import/apply_tests.rs",
        "seq-setup-apply-{tag}-{}-{}",
    ),
    ("crates/core/tests/control_gates.rs", "seqd-missing-{}"),
    ("crates/core/tests/fake_agent.rs", "seqdetect{}"),
    (
        "crates/core/tests/memory_structured.rs",
        "seq-structured-{tag}-{}-{}",
    ),
    ("crates/core/tests/process_tree.rs", "seq-stdout-closed-{}"),
    ("crates/core/tests/process_tree.rs", "seq-stdout-drop-{}"),
    ("crates/daemon/tests/core_cli.rs", "seqd-cli-home-{}"),
    (
        "crates/daemon/tests/harness_tools.rs",
        "seqd-tools-{tag}-{}",
    ),
    ("crates/daemon/tests/team_tools.rs", "seqd-team-{tag}-{}"),
    ("crates/seq-providers/tests/brief.rs", "seqp-brief-{tag}-{}"),
    (
        "crates/seq-providers/tests/failover.rs",
        "seqp-failover-{agent}-{}-{}",
    ),
    ("crates/seq-providers/tests/sessions.rs", "seqp-{tag}-{}-{}"),
    (
        "crates/seq-providers/tests/skip_literal.rs",
        "seqp-skip-literal-{}",
    ),
    ("crates/seq-shell/src/agents.rs", "seq-agent-page-{tag}-{}"),
    ("crates/seq-shell/src/agents.rs", "seq-cli-update-{tag}-{}"),
    ("crates/seq-shell/src/dm.rs", "seq-dm-world-{}-{}"),
    ("crates/seq-shell/src/gitwatch.rs", "seq-gitwatch-{}"),
    ("crates/seq-shell/src/live.rs", "seq-live-cu-list-{}"),
    ("crates/seq-shell/src/live.rs", "seq-live-cu-{}"),
    ("crates/seq-shell/src/naming.rs", "seq-title-{}"),
    ("crates/seq-shell/src/routines.rs", "seq-wake-{}"),
    ("crates/seq-shell/src/teammates.rs", "seq-w43-direct-{}"),
    ("crates/seq-shell/src/turn.rs", "seq-w16-peer-run-{}"),
    ("crates/seq-shell/src/peers/git.rs", "seq-git-hang-{}"),
    ("crates/seq-shell/src/peers/ops.rs", "seq-w16-codes-{}-{}"),
    (
        "crates/seq-shell/src/peers/store.rs",
        "seq-peerdb-{tag}-{}-{}",
    ),
    (
        "crates/seq-shell/tests/peers_two_machines.rs",
        "seq-peers-e2e-{tag}-{}-{}",
    ),
    ("native/scenes/src/real.rs", "sidebar-site-{}"),
    (
        "native/scenes/src/real.rs",
        "sidebar-a-project-folder-with-a-rather-long-name-{}",
    ),
    ("native/scenes/src/chat/peer.rs", "peer-view-host-{}"),
    ("native/scenes/src/chat/peer.rs", "peer-view-member-{}"),
    ("native/scenes/src/chat/peer.rs", "peer-view-file-{}"),
    ("native/scenes/src/chat/peer.rs", "peer-view-share-{}"),
    ("native/scenes/src/chat/peer.rs", "peer-view-held-{}"),
    ("native/scenes/src/chat/turn.rs", "chat-turn-project-{}"),
    ("native/scenes/src/chat/turn.rs", "chat-reply-project-{}"),
    ("native/scenes/src/chat/turn.rs", "chat-seqd-{}"),
    (
        "native/scenes/src/pages/foundations/interaction_tests.rs",
        "workspace-projects-{}",
    ),
    (
        "native/scenes/src/pages/foundations/interaction_tests.rs",
        "workspace-card-{}",
    ),
    (
        "native/scenes/src/pages/foundations/interaction_tests.rs",
        "workspace-new-folder-{}",
    ),
    (
        "native/scenes/src/pages/foundations/sidebar_tests.rs",
        "sidebar-menu-proj-{}",
    ),
    (
        "native/scenes/src/pages/settings/setup.rs",
        "nova-setup-{tag}-{}-{}",
    ),
    (
        "native/scenes/src/pages/surfaces/real_tests.rs",
        "surfaces-plain-{}",
    ),
    (
        "native/scenes/src/pages/surfaces/real_tests.rs",
        "term-pane-{}",
    ),
    ("native/scenes/tests/agent_page.rs", "{tag}-project-{}"),
];

/// Names that end in a file extension are files (`.db`, `.sock`, `.log`), not dirs.
const FILE_EXT: &[&str] = &[
    ".db", ".log", ".sock", ".lock", ".json", ".txt", ".html", ".png", ".jpg", ".svg", ".pid",
    ".tmp", ".out", ".err", ".csv", ".xml", ".yaml", ".yml", ".toml", ".md", ".ts", ".js", ".pem",
    ".crt", ".key", ".diff", ".patch", ".bin", ".dat", ".wal", ".shm", ".cmd", ".exe", ".dll",
    ".so", ".dylib", ".wasm", ".map",
];

/// Guard evidence in the same test: an RAII temp dir or an explicit cleanup.
const GUARD: &[&str] = &[
    "tempdir(",
    "TempDir",
    "TestDir",
    "tempfile::",
    "remove_dir_all",
    "ClaudeMcpConfigFile",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The part of a file that is test code (same rule as test_sleeps.rs, plus `*_tests.rs` files,
/// which are test modules included by their parent under `#[cfg(test)]`).
fn test_part<'a>(rel: &str, s: &'a str) -> Option<&'a str> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if rel.split('/').any(|p| p == "tests")
        || name == "tests.rs"
        || name.ends_with("_tests.rs")
        || name.starts_with("test_")
    {
        return Some(s);
    }
    let at = s.find("#[cfg(test)]")?;
    Some(&s[at..])
}

/// The first string literal inside `format!(` in `window`.
fn dir_prefix(window: &str) -> Option<String> {
    let at = window.find("format!(")? + "format!(".len();
    let rest = window[at..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn is_item_start(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("#[")
        || t.starts_with("pub fn")
        || t.starts_with("fn ")
        || t.starts_with("async fn ")
}

/// (1-based line, dir-name prefix) for each `<temp>/<prefix><unique>` `src` builds with no guard
/// within the same test (three lines back to the next item, at most 80 lines ahead).
fn violations(src: &str) -> Vec<(usize, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if !l.contains("temp_dir()") {
            continue;
        }
        let window = lines[i..(i + 5).min(lines.len())].join("\n");
        if !window.contains(".join(format!") {
            continue;
        }
        let Some(prefix) = dir_prefix(&window) else {
            continue;
        };
        if FILE_EXT.iter().any(|e| prefix.ends_with(e)) {
            continue;
        }
        let start = i.saturating_sub(3);
        let end = (i + 80).min(lines.len());
        let mut guarded = false;
        for (j, l) in lines.iter().enumerate().take(end).skip(start) {
            if j > i + 2 && is_item_start(l) {
                break;
            }
            if GUARD.iter().any(|g| l.contains(g)) {
                guarded = true;
                break;
            }
        }
        if !guarded {
            out.push((i + 1, prefix));
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if !matches!(name.as_str(), "target" | "node_modules" | ".git") {
                rust_files(&p, out);
            }
        } else if name.ends_with(".rs") {
            out.push(p);
        }
    }
}

#[test]
fn temp_root_dirs_in_tests_are_guarded() {
    let root = root();
    let mut files = vec![];
    for d in ["crates", "native"] {
        rust_files(&root.join(d), &mut files);
    }
    let mut found = BTreeSet::new();
    let mut bad = vec![];
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "crates/seq-guards/tests/temp_dirs.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Some(src) = test_part(&rel, &text) else {
            continue;
        };
        for (line, prefix) in violations(src) {
            found.insert((rel.clone(), prefix.clone()));
            if !ALLOWED.contains(&(rel.as_str(), prefix.as_str())) {
                bad.push(format!("{rel}:{line} {prefix}"));
            }
        }
    }
    let stale: Vec<_> = ALLOWED
        .iter()
        .filter(|(p, pre)| !found.contains(&((*p).to_string(), (*pre).to_string())))
        .collect();
    assert!(
        bad.is_empty() && stale.is_empty(),
        "unguarded test temp dirs (guard with TempDir/TestDir/tempdir() or remove_dir_all):\n{}\n\nstale ALLOWED entries (site is gone or guarded now, remove them):\n{}",
        bad.join("\n"),
        stale
            .iter()
            .map(|(p, pre)| format!("{p} {pre}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn the_scan_flags_an_unguarded_dir_and_passes_guarded_ones() {
    // Positive control: a bare temp-root dir with no cleanup is flagged.
    let unguarded = "fn t() {\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}\", std::process::id()));\n    std::fs::create_dir_all(&dir).unwrap();\n}\n";
    assert_eq!(violations(unguarded).len(), 1, "{unguarded}");
    // Negative controls: an RAII guard, an explicit remove, a file (not a dir), and a
    // fixed-name join that cannot accumulate.
    let raii = "fn t() {\n    let _d = tempfile::Builder::new().prefix(\"seq-x-\").tempdir().unwrap();\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}\", std::process::id()));\n}\n";
    assert!(violations(raii).is_empty(), "{raii}");
    let manual = "fn t() {\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}\", std::process::id()));\n    std::fs::create_dir_all(&dir).unwrap();\n    let _ = std::fs::remove_dir_all(&dir);\n}\n";
    assert!(violations(manual).is_empty(), "{manual}");
    let file = "fn t() {\n    let p = std::env::temp_dir().join(format!(\"seq-x-{}.db\", std::process::id()));\n}\n";
    assert!(violations(file).is_empty(), "{file}");
    let fixed = "fn t() {\n    let dir = std::env::temp_dir().join(\"seq-x\");\n}\n";
    assert!(violations(fixed).is_empty(), "{fixed}");
    // Non-test code is out of scope: the caller only scans test_part() output.
    let prod = "fn helper() {\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}\", std::process::id()));\n}\n";
    assert_eq!(violations(prod).len(), 1);
    assert!(test_part("crates/core/src/lib.rs", prod).is_none());
}

// Ticket 985: a temp dir named from the process id and a clock value alone. The macOS clock ticks in
// microseconds, so two tests that start in the same tick share one dir and the first to finish
// deletes it under the other (a 60 s hang about once in 20 runs of seq-providers' sessions.rs).
//
// What the scan can see: inside a test fn that mentions `temp_dir()`, a `format!(..)` holding
// `process::id()` or `{pid}` together with a clock value (a CLOCK word in the call itself, in a
// `let` the call names, or in a same-file fn the call names), while neither that fn nor the named
// fn holds a UNIQUE word. It does not follow a second call level, other files, or macros.

const CLOCK: &[&str] = &["nanos", "micros", "millis", "SystemTime"];
const UNIQUE: &[&str] = &[
    "AtomicU",
    "fetch_add",
    "rand::",
    "fastrand",
    "getrandom",
    "uuid",
    "Uuid",
];

/// (repo-relative file, dir-name literal) sites that predate the guard (ticket 985). Never add a
/// pair: put a process-wide counter in the name instead. Remove a pair when its site is fixed.
const CLOCK_ONLY_ALLOWED: &[(&str, &str)] = &[];

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn has_word(text: &str, word: &str) -> bool {
    !word.is_empty()
        && text.match_indices(word).any(|(i, _)| {
            !text[..i].ends_with(is_word) && !text[i + word.len()..].starts_with(is_word)
        })
}

/// (name, text) of each fn: from its `fn` line to the next one.
fn fns(src: &str) -> Vec<(&str, String)> {
    let mut out: Vec<(&str, String)> = vec![];
    for l in src.lines() {
        let mut t = l.trim_start();
        for p in ["pub(crate) ", "pub ", "async "] {
            t = t.strip_prefix(p).unwrap_or(t);
        }
        if let Some(t) = t.strip_prefix("fn ") {
            out.push((
                &t[..t.find(|c| !is_word(c)).unwrap_or(t.len())],
                String::new(),
            ));
        }
        if let Some(f) = out.last_mut() {
            f.1.push_str(l);
            f.1.push('\n');
        }
    }
    out
}

/// The dir-name literal of each temp dir `src` names from the process id and a clock alone.
fn clock_only_names(src: &str) -> Vec<String> {
    let fns = fns(src);
    let mut out = vec![];
    for (name, body) in fns.iter().filter(|f| f.1.contains("temp_dir()")) {
        for (at, _) in body.match_indices("format!(") {
            let (mut depth, mut end) = (0, body.len());
            for (k, c) in body[at..].char_indices() {
                depth += (c == '(') as i32 - (c == ')') as i32;
                if c == ')' && depth == 0 {
                    end = at + k + 1;
                    break;
                }
            }
            let call = &body[at..end];
            if !call.contains("process::id()") && !call.contains("{pid}") {
                continue;
            }
            let named: String = fns
                .iter()
                .filter(|(h, _)| h != name && has_word(call, h) && call.contains(&format!("{h}(")))
                .map(|(_, text)| text.as_str())
                .collect();
            let mut value = format!("{call}{named}");
            for stmt in body[..at].split(';') {
                if let Some((_, rest)) = stmt.rsplit_once("let ") {
                    let rest = rest.strip_prefix("mut ").unwrap_or(rest);
                    let var = &rest[..rest.find(|c| !is_word(c)).unwrap_or(rest.len())];
                    if has_word(call, var) {
                        value.push_str(rest);
                    }
                }
            }
            if CLOCK.iter().any(|c| value.contains(c))
                && !UNIQUE.iter().any(|u| body.contains(u) || named.contains(u))
            {
                out.push(dir_prefix(call).unwrap_or_default());
            }
        }
    }
    out
}

#[test]
fn temp_names_from_the_process_id_and_a_clock_alone_are_flagged() {
    let root = root();
    let mut files = vec![];
    for d in ["crates", "native"] {
        rust_files(&root.join(d), &mut files);
    }
    let mut found = BTreeSet::new();
    for f in files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "crates/seq-guards/tests/temp_dirs.rs" {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        if let Some(src) = test_part(&rel, &text) {
            found.extend(clock_only_names(src).into_iter().map(|n| (rel.clone(), n)));
        }
    }
    let allowed: BTreeSet<(String, String)> = CLOCK_ONLY_ALLOWED
        .iter()
        .map(|(p, n)| (p.to_string(), n.to_string()))
        .collect();
    let list = |s: Vec<&(String, String)>| {
        s.iter()
            .map(|(p, n)| format!("(\"{p}\", \"{n}\"),"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(
        found == allowed,
        "temp dirs named from the process id and a clock alone (add a process-wide counter, ticket 985): {}\n{}\n\nstale CLOCK_ONLY_ALLOWED entries (site is gone or fixed now, remove them):\n{}",
        found.difference(&allowed).count(),
        list(found.difference(&allowed).collect()),
        list(allowed.difference(&found).collect())
    );
}

#[test]
fn the_clock_scan_flags_pid_and_clock_and_passes_a_counter() {
    let clock = "    fn rand() -> u128 {\n        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()\n    }\n";
    let dir = "    fn new(tag: &str) -> Self {\n        let p = std::env::temp_dir().join(format!(\"seqp-{tag}-{}-{}\", std::process::id(), rand()));\n        Dir(p)\n    }\n";
    // Positive controls: the clock behind a same-file fn (sessions.rs before PR 968), in a `let`
    // the name uses, and inline in the call.
    assert_eq!(
        clock_only_names(&format!("{dir}{clock}")),
        ["seqp-{tag}-{}-{}"]
    );
    let bound = "fn new(tag: &str) -> Self {\n    let n = std::time::SystemTime::now()\n        .duration_since(std::time::UNIX_EPOCH)\n        .unwrap()\n        .as_nanos();\n    let p = std::env::temp_dir().join(format!(\"seqp-guard-{tag}-{}-{n}\", std::process::id()));\n}\n";
    assert_eq!(clock_only_names(bound), ["seqp-guard-{tag}-{}-{n}"]);
    let inline = "fn t() {\n    let dir = std::env::temp_dir().join(format!(\n        \"seq-x-{}-{}\",\n        std::process::id(),\n        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()\n    ));\n}\n";
    assert_eq!(clock_only_names(inline), ["seq-x-{}-{}"]);
    // Negative controls: the fixed shape (the clock fn also takes a process-wide counter), a
    // counter in place of the clock, a clock fn the name only mentions as a word, the process id
    // alone, and a clock the name does not use.
    let fixed = "    fn rand() -> u128 {\n        static NEXT: AtomicU32 = AtomicU32::new(0);\n        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();\n        (nanos << 32) | NEXT.fetch_add(1, Ordering::Relaxed) as u128\n    }\n";
    assert!(clock_only_names(&format!("{dir}{fixed}")).is_empty());
    let counter = "fn t() {\n    static NEXT: AtomicUsize = AtomicUsize::new(0);\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}-{}\", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));\n}\n";
    assert!(clock_only_names(counter).is_empty());
    let word = "fn spend() -> i64 {\n    now().as_millisecond()\n}\nfn t() {\n    let dir = std::env::temp_dir().join(format!(\"seq-spend-{}\", std::process::id()));\n}\n";
    assert!(clock_only_names(word).is_empty());
    let pid = "fn t() {\n    let dir = std::env::temp_dir().join(format!(\"seq-x-{}\", std::process::id()));\n    let now = std::time::SystemTime::now();\n}\n";
    assert!(clock_only_names(pid).is_empty());
}
