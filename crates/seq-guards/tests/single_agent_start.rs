//! #547: the app starts a vendor agent through one door, the Session engine: `open_native_session`, called from
//! `Live::open_with` alone, where the hub, the thread's account and the harness tools are set. The harnessed session
//! starts this scan derives (not the naming or sign-in probes, which carry no Nova harness) must also wire the
//! environment notice and the ACP where-you-are block. The older one-shot
//! engine (`AgentRun::spawn`, `run_reply_with`, `AgentSpec::for_cli`) keeps a shrink-only list of known sites in the
//! app's code, and a group chat reply is not one of them: a new site of either fails here. #618 scans `crates/daemon`
//! too (`src` alone: `tests/` is test code by definition), so `seqd run`'s one-shot spawn is on the same list.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const SESSION_START: &str = "open_native_session(";
/// The spec builder call that puts a run under the hub: a one-shot spawn without one is refused below.
const HUB_JUDGED: &str = "with_approvals(";
/// The one-shot engine's doors: the spawn itself, the spec the app handed it, and core's calls that run a spec (or a
/// closure that makes one) on it.
const ONE_SHOT: &[&str] = &[
    "AgentRun::spawn(",
    "run_reply_with(",
    "AgentSpec::for_cli(",
    "run_reply(",
    "group_turn_with(",
    "chat_turn_with(",
    "chat_turn_run(",
    "run_mate_task_with(",
];

/// The one-shot sites left, by file and call, with why each is still there. Remove an entry when its site goes; never add.
const KNOWN: &[(&str, &str, usize)] = &[
    // `group_turn_in`: core's group turn on a spec closure, called by tests alone.
    ("crates/seq-shell/src/team.rs", "group_turn_with(", 1),
    // `group_chat_turn`'s own call, its runner the SessionRunner: a second site hands a spec
    // closure to the one-shot engine.
    ("crates/seq-shell/src/team.rs", "chat_turn_run(", 1),
    // `start_turn`'s fallback when the run engine has not started (tests, `seqd`).
    ("crates/seq-shell/src/turn.rs", "AgentRun::spawn(", 1),
    // `seqd run`: a headless run has no Live engine, so it drives the one-shot engine itself; its
    // spec still goes through `with_approvals`, the app's shared rules and the spend/internet limits.
    ("crates/daemon/src/main.rs", "AgentRun::spawn(", 1),
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some("target" | "node_modules" | ".git")
            ) {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// `source` with its comments and the insides of its string and char literals blanked (line breaks kept).
fn blank(source: &str) -> String {
    let c: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let blank_to = |out: &mut String, from: usize, to: usize| {
        for ch in &c[from..to.min(c.len())] {
            out.push(if *ch == '\n' { '\n' } else { ' ' });
        }
    };
    let mut i = 0;
    while i < c.len() {
        let at = |k: usize| c.get(i + k).copied();
        let word_before = i > 0 && (c[i - 1].is_alphanumeric() || c[i - 1] == '_');
        let hashes = (1..).take_while(|&k| at(k) == Some('#')).count();
        let end = if at(0) == Some('/') && at(1) == Some('/') {
            (i..c.len()).find(|&k| c[k] == '\n').unwrap_or(c.len())
        } else if at(0) == Some('/') && at(1) == Some('*') {
            let mut depth = 0;
            let mut k = i;
            while k + 1 < c.len() {
                match (c[k], c[k + 1]) {
                    ('/', '*') => (depth, k) = (depth + 1, k + 2),
                    ('*', '/') if depth == 1 => break,
                    ('*', '/') => (depth, k) = (depth - 1, k + 2),
                    _ => k += 1,
                }
            }
            k + 2
        } else if at(0) == Some('r') && !word_before && at(1 + hashes) == Some('"') {
            let close: Vec<char> = std::iter::once('"')
                .chain("#".repeat(hashes).chars())
                .collect();
            let from = i + 2 + hashes;
            (from..c.len())
                .find(|&k| c[k..].starts_with(&close))
                .map_or(c.len(), |k| k + close.len())
        } else if at(0) == Some('"') {
            let mut k = i + 1;
            while k < c.len() && c[k] != '"' {
                k += if c[k] == '\\' { 2 } else { 1 };
            }
            k + 1
        } else if at(0) == Some('\'') && at(1) == Some('\\') {
            (i + 3..c.len())
                .find(|&k| c[k] == '\'')
                .map_or(c.len(), |k| k + 1)
        } else if at(0) == Some('\'') && at(2) == Some('\'') {
            i + 3
        } else {
            out.push(c[i]);
            i += 1;
            continue;
        };
        blank_to(&mut out, i, end);
        i = end;
    }
    out
}

/// Whether the attribute `attr` (`#[cfg(...)]`, any spacing) compiles its item only in tests: `cfg(test)`, or an
/// `all(...)` that has `test` among its own terms. `any(test, ..)` and `not(test)` are product code in some build, and so
/// is an `all(..)` whose `test` sits inside one of them.
fn test_only(attr: &str) -> bool {
    let a: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(inner) = a.strip_prefix("#[cfg(").and_then(|r| r.strip_suffix(")]")) else {
        return false;
    };
    let mut depth = 0;
    let top = |c: char| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        c == ',' && depth == 0
    };
    inner == "test"
        || inner
            .strip_prefix("all(")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|terms| terms.split(top).any(|t| t == "test"))
}

/// `source`'s product code: blanked ([`blank`]), and without each item under a test-only `#[cfg(..)]` ([`test_only`]: a
/// test module wherever it sits in the file, a test-only function, a `mod tests;`), up to its `;` or the brace that
/// closes it.
fn product_code(source: &str) -> String {
    let code = blank(source);
    let (mut out, mut rest) = (String::new(), code.as_str());
    while let Some(at) = rest.find("#[cfg") {
        let mut depth = 0;
        let attr_end = rest[at + 1..]
            .find(|ch| {
                depth += match ch {
                    '[' => 1,
                    ']' => -1,
                    _ => 0,
                };
                depth == 0
            })
            .map_or(rest.len(), |k| at + 1 + k + 1);
        if !test_only(&rest[at..attr_end]) {
            out.push_str(&rest[..attr_end]);
            rest = &rest[attr_end..];
            continue;
        }
        out.push_str(&rest[..at]);
        let item = &rest[attr_end..];
        let open = item.find(['{', ';']).unwrap_or(item.len());
        rest = if item[open..].starts_with('{') {
            let mut depth = 0;
            let close = item[open..].find(|ch| {
                depth += match ch {
                    '{' => 1,
                    '}' => -1,
                    _ => 0,
                };
                depth == 0
            });
            close.map_or("", |k| &item[open + k + 1..])
        } else {
            item.get(open + 1..).unwrap_or("")
        };
    }
    out.push_str(rest);
    out
}

/// How often each call in `calls` is made in `source`'s product code (a function's own definition is not a call).
fn sites(source: &str, calls: &[&str]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for line in product_code(source).lines() {
        for call in calls {
            let n = line.matches(call).count() - line.matches(&format!("fn {call}")).count();
            if n > 0 {
                *out.entry(call.to_string()).or_default() += n;
            }
        }
    }
    out
}

const PROVIDER_OPEN: &str = "seq_providers::open(";
const NATIVE_OPEN: &str = "open_native_session(";

#[derive(Debug)]
struct FnBody {
    name: String,
    start: usize,
    end: usize,
}

fn keyword_at(code: &str, at: usize, word: &str) -> bool {
    let b = code.as_bytes();
    let edge = |i: usize| {
        b.get(i)
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
    };
    code.get(at..).is_some_and(|rest| rest.starts_with(word))
        && (at == 0 || edge(at - 1))
        && edge(at + word.len())
}

/// The `fn` items of already-blanked product code, with byte spans that end after the body's closing brace. Function
/// types and trait declarations (no body) are skipped; closures are not items, so a start inside one belongs to the
/// function or closure's outer `fn` here, which is what the wiring scan wants.
fn function_bodies(code: &str) -> Vec<FnBody> {
    let mut out = vec![];
    let bytes = code.as_bytes();
    let mut at = 0;
    while at < code.len() {
        if !keyword_at(code, at, "fn") {
            at += 1;
            continue;
        }
        let mut name_at = at + 2;
        while bytes.get(name_at).is_some_and(|c| c.is_ascii_whitespace()) {
            name_at += 1;
        }
        let name_end = bytes[name_at..]
            .iter()
            .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'))
            .map(|n| name_at + n)
            .unwrap_or(code.len());
        if name_end == name_at {
            at += 2;
            continue;
        }
        let name = code[name_at..name_end].to_string();
        let header_end = code[name_end..].find(['{', ';']).map(|n| name_end + n);
        let Some(open) = header_end.filter(|&i| bytes.get(i) == Some(&b'{')) else {
            at = name_end;
            continue;
        };
        let mut depth = 0usize;
        let mut close = None;
        for (i, ch) in bytes[open..].iter().enumerate() {
            match ch {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        close = Some(open + i + 1);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(end) = close {
            out.push(FnBody {
                name,
                start: at,
                end,
            });
            at = end;
        } else {
            at = name_end;
        }
    }
    out
}

fn function_at(fns: &[FnBody], at: usize) -> Option<&FnBody> {
    fns.iter()
        .filter(|f| f.start <= at && at < f.end)
        .max_by_key(|f| f.start)
}

/// Whether this start is a harnessed Nova run rather than a provider utility session. A demo harness on an in-memory
/// store starts only fixture agents, so it is not a real entry point.
fn harnessed_run(body: &str) -> bool {
    !body.contains("Store::memory_db")
        && [
            "configure_harness_mcp(",
            "claude_mcp_config(",
            "McpServerSpec",
        ]
        .iter()
        .any(|mark| body.contains(mark))
}

fn notice_wired(segment: &str) -> bool {
    segment.contains("spec.instructions = Some") && segment.contains("spec.where_block =")
}

/// Harnessed `seq_providers::open` sites whose own spec-building segment lacks the notice wiring. The app's central
/// resume wrapper receives a spec built by its one product caller, so that caller's body is what this checks; direct
/// starts are checked from the previous direct start in the same function, so a helper's wiring cannot cover its lead.
fn notice_misses(file: &str, source: &str) -> Vec<String> {
    let code = product_code(source);
    let fns = function_bodies(&code);
    let opens: Vec<usize> = code
        .match_indices(PROVIDER_OPEN)
        .map(|(at, _)| at)
        .collect();
    let mut misses = vec![];
    let mut native_reported = false;
    for at in opens.iter().copied() {
        let Some(f) = function_at(&fns, at) else {
            continue;
        };
        if f.name == "open_native_session" {
            if native_reported {
                continue;
            }
            native_reported = true;
            let caller = code
                .match_indices(NATIVE_OPEN)
                .map(|(at, _)| at)
                .filter_map(|at| function_at(&fns, at))
                .find(|caller| caller.name != "open_native_session");
            let Some(caller) = caller else {
                misses.push(format!("{file}:open_native_session has no product caller"));
                continue;
            };
            let body = &code[caller.start..caller.end];
            let before_open = body.find(NATIVE_OPEN).unwrap_or(body.len());
            if harnessed_run(body) && !notice_wired(&body[..before_open]) {
                misses.push(format!("{file}:{}", caller.name));
            }
            continue;
        }
        let body = &code[f.start..f.end];
        if !harnessed_run(body) {
            continue;
        }
        let previous = opens
            .iter()
            .copied()
            .rfind(|other| *other < at && f.start <= *other)
            .map(|other| other + PROVIDER_OPEN.len())
            .unwrap_or(f.start);
        if !notice_wired(&code[previous..at]) {
            misses.push(format!("{file}:{}", f.name));
        }
    }
    misses
}

#[test]
fn a_vendor_agent_starts_through_one_door() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for dir in ["crates/seq-shell/src", "crates/daemon/src", "native"] {
        rust_files(&root.join(dir), &mut files);
    }
    assert!(files.len() > 20, "no app sources found");
    assert!(
        files.contains(&root.join("crates/daemon/src/main.rs")),
        "crates/daemon is not being scanned"
    );
    let (mut session, mut one_shot, mut judged) = (vec![], BTreeMap::new(), BTreeMap::new());
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(f).unwrap();
        for (call, n) in sites(&source, &[SESSION_START]) {
            session.push((rel.clone(), call, n));
        }
        for (call, n) in sites(&source, ONE_SHOT) {
            one_shot.insert((rel.clone(), call), n);
        }
        for (_, n) in sites(&source, &[HUB_JUDGED]) {
            judged.insert(rel.clone(), n);
        }
    }
    assert_eq!(
        session,
        [(
            "crates/seq-shell/src/live.rs".to_string(),
            SESSION_START.to_string(),
            1
        )],
        "the Session engine starts an agent from Live::open_with alone"
    );
    let known: BTreeMap<(String, String), usize> = KNOWN
        .iter()
        .map(|(f, c, n)| ((f.to_string(), c.to_string()), *n))
        .collect();
    assert_eq!(
        one_shot, known,
        "a one-shot start outside the Session engine (the hub never sees it): start it through Live instead; when a known site goes, take it off KNOWN"
    );
    // A known spawn still answers to the hub: the file that spawns builds at least as many
    // hub-judged specs (with_approvals, or a builder wired the same way) as it spawns.
    for ((file, call), n) in &one_shot {
        if call == "AgentRun::spawn(" {
            let hub = judged.get(file).copied().unwrap_or(0);
            assert!(
                hub >= *n,
                "{file}: {n} AgentRun::spawn but {hub} with_approvals: a run the hub never sees"
            );
        }
    }
}

/// Every harnessed provider session start the product code contains wires the environment notice and the ACP card
/// source. The starts are derived by scanning for the provider door in every crate's product `src`, not listed here;
/// the live and brief assertions only prove the scan reached the two entry points this task fixed.
#[test]
fn every_harnessed_provider_session_start_carries_the_environment_notice() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&entry.path().join("src"), &mut files);
    }
    rust_files(&root.join("native"), &mut files);
    assert!(files.len() > 100, "no product sources found");
    let (mut opens, mut misses, mut seen) = (0, vec![], vec![]);
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(f).unwrap();
        if !source.contains(PROVIDER_OPEN) {
            continue;
        }
        let n = product_code(&source).matches(PROVIDER_OPEN).count();
        if n > 0 {
            seen.push((rel.clone(), n));
            opens += n;
        }
        misses.extend(notice_misses(&rel, &source));
    }
    assert!(
        opens >= 5,
        "the scan found too few provider starts: {seen:?}"
    );
    for (file, minimum) in [
        ("crates/seq-shell/src/live.rs", 1),
        ("crates/daemon/src/brief.rs", 2),
    ] {
        assert!(
            seen.iter().any(|(f, n)| f == file && *n >= minimum),
            "{file} is not being scanned: {seen:?}"
        );
    }
    assert_eq!(
        misses,
        Vec::<String>::new(),
        "a harnessed provider session starts without the environment notice or the ACP card source"
    );
}

/// The planted negative control: a harnessed start with no notice is reported, wiring before one start never covers the
/// next, while utility sessions, fixture-only demo sessions and correctly wired starts pass.
#[test]
fn the_notice_scan_finds_a_planted_start_without_the_notice() {
    let planted = r#"
fn bad() {
    configure_harness_mcp(&mut spec);
    let mut spec = SessionSpec::new(program, account);
    seq_providers::open(spec).await;
}
fn utility_probe() {
    seq_providers::open(spec).await;
}
fn fixture_demo() {
    let store = sequence_core::Store::memory_db().unwrap();
    claude_mcp_config(&exe, &sock, &run, depth);
    seq_providers::open(spec).await;
}
fn good() {
    configure_harness_mcp(&mut spec);
    spec.instructions = Some(notice);
    spec.where_block = Some(block);
    seq_providers::open(spec).await;
}
fn two() {
    configure_harness_mcp(&mut spec);
    spec.instructions = Some(notice);
    spec.where_block = Some(block);
    seq_providers::open(spec).await;
    spec.instructions = Some(notice);
    seq_providers::open(spec).await;
}
"#;
    assert_eq!(
        notice_misses("planted.rs", planted),
        ["planted.rs:bad".to_string(), "planted.rs:two".to_string()]
    );
    let central = r#"
fn open_with() {
    configure_harness_mcp(&mut spec);
    spec.instructions = Some(notice);
    spec.where_block = Some(block);
    open_native_session(spec).await;
}
async fn open_native_session(spec: SessionSpec) {
    seq_providers::open(spec).await;
    seq_providers::open(spec).await;
}
"#;
    assert_eq!(notice_misses("central.rs", central), Vec::<String>::new());
    let missing = central.replacen("spec.instructions = Some(notice);", "", 1);
    assert_eq!(
        notice_misses("central.rs", &missing),
        ["central.rs:open_with".to_string()]
    );
}

/// The planted control: a start in product code is found, also after a test module in the middle of a file (live.rs has
/// one near its top); the same call in a comment, a string, a test module or a test-only function is not, and a
/// function's definition is not a call.
#[test]
fn the_scan_finds_a_planted_start_and_skips_tests_and_comments() {
    let planted = r##"fn reply() {
    let run = AgentRun::spawn(&spec); // AgentRun::spawn( again in a comment
    /* AgentSpec::for_cli( in a block comment */
    let said = "run_reply_with( in a string";
}
async fn open_native_session(spec: S) {}
#[cfg(test)]
mod remote_tests {
    fn t() { AgentSpec::for_cli("claude", p, "}"); let open = '{'; }
}
fn after_the_test_module() {
    let (s, _) = open_native_session(spec).await;
    run_reply_with(&spec, &on).await;
    gc::run_reply(&spec).await;
}
#[cfg(test)]
fn helper() { AgentRun::spawn(&s); }
#[cfg(test)]
mod more;
fn last() { AgentRun::spawn(&r#"x"#); }
"##;
    let found = sites(planted, ONE_SHOT);
    assert_eq!(
        found.into_iter().collect::<Vec<_>>(),
        [
            ("AgentRun::spawn(".to_string(), 2),
            ("run_reply(".to_string(), 1),
            ("run_reply_with(".to_string(), 1)
        ]
    );
    assert_eq!(
        sites(planted, &[SESSION_START])
            .into_iter()
            .collect::<Vec<_>>(),
        [(SESSION_START.to_string(), 1)],
        "the call after the test module, not the definition"
    );
    assert!(sites("", ONE_SHOT).is_empty());
}

/// #618 control on the real daemon source: a spawn planted in main.rs product code counts one over
/// the KNOWN entry (the guard above then fails), and the same plant inside a test module adds nothing.
#[test]
fn a_spawn_planted_in_daemon_product_code_fails() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = std::fs::read_to_string(root.join("crates/daemon/src/main.rs")).unwrap();
    let spawns = |s: &str| sites(s, &["AgentRun::spawn("]).values().sum::<usize>();
    assert_eq!(spawns(&src), 1, "the seqd run site KNOWN lists");
    let product = format!("{src}\nfn planted_door() {{ AgentRun::spawn(&spec).unwrap(); }}\n");
    assert_eq!(
        spawns(&product),
        2,
        "a spawn in daemon product code beats KNOWN"
    );
    let tested = format!(
        "{src}\n#[cfg(test)]\nmod planted {{ fn t() {{ AgentRun::spawn(&spec).unwrap(); }} }}\n"
    );
    assert_eq!(
        spawns(&tested),
        1,
        "a spawn in a test module is not product code"
    );
}

/// Lane 29: a run start pins its thread's workspace through one function, `pin_workspace`, which sets the admins'
/// policy and the workspace's own access together, so no start keeps one and drops the other.
const WS_PINS: &[&str] = &["set_run_workspace_policy(", "set_run_workspace_access("];
const WS_DOOR: (&str, &str) = ("crates/core/src/workspace_rules.rs", "pin_workspace");
const WS_DOOR_CALL: &str = "pin_workspace(";

/// Each call of a [`WS_PINS`] setter outside [`WS_DOOR`] in `code` (a file's [`product_code`]), as
/// `file:function:call`.
fn pin_misses(file: &str, code: &str) -> Vec<String> {
    let fns = function_bodies(code);
    let mut out = vec![];
    for call in WS_PINS {
        for (at, _) in code.match_indices(call) {
            if code[..at].ends_with("fn ") {
                continue;
            }
            let name = function_at(&fns, at).map_or("", |f| f.name.as_str());
            if (file, name) != WS_DOOR {
                out.push(format!("{file}:{name}:{call}"));
            }
        }
    }
    out
}

/// What gives a run a mode on the hub: each seat setter, called as a method or by its path, on any line layout.
/// `set_run_ceiling` too: it lowers a seated run, and seats a run that has none at the person's default mode.
const SEATS: &[&str] = &[
    "set_run_mode",
    "set_run_held_with_mode",
    "set_run_held",
    "set_run_peer",
    "set_run_device",
    "set_run_unattended",
    "set_run_declining",
    "set_run_ceiling",
];
/// The hub module's other functions that write a run's seat, each with why a call of one is no start. [`SEATS`] and this
/// list are checked against the module's source (`the_scan_knows_every_seat_setter_the_hub_has`).
const NOT_SEATS: &[(&str, &str)] = &[
    (
        "inherit_run",
        "a child keeps its lead's mode and both of its pins (workspace_rules::tests::hub::a_pin_never_leaves_a_run_less_held_than_it_was)",
    ),
    (
        "set_run_workspace_policy",
        "it is half of the pin, called only by pin_workspace (pin_misses)",
    ),
];
/// A new hub gives every run it has not seated its default mode.
const NEW_HUB: &str = "ApprovalHub";
/// The hub module, its file and its child modules: its setters call each other there, and none of that is a start.
const HUB_FILE: &str = "crates/core/src/approval.rs";
const HUB_DIR: &str = "crates/core/src/approval/";
/// Each start that pins no workspace, as (file, function, call), with why the run is in no thread's workspace. A start
/// here seats a run of its own, never one it is given: a function that does is a seat helper, and its callers are the
/// starts ([`listed_helpers`]). Shrink only; a new start calls `pin_workspace` after it seats the run.
const UNPINNED: &[(&str, &str, &str)] = &[
    // A sandbox's setup script, run from Settings for this computer: it belongs to no thread, so to no thread's
    // workspace; it is judged as the person's own call in their saved mode, in the sandbox's folder.
    (
        "crates/seq-shell/src/home.rs",
        "sandbox_setup",
        "set_run_mode",
    ),
    // The Gmail import's probe of the mail connector, started from Settings: it belongs to no thread, and the grant
    // the person's yes gave holds it to the reads they agreed to.
    (
        "crates/seq-shell/src/gmail_import.rs",
        "open",
        "set_run_mode",
    ),
    // A brief's approver holds a run the hub has not met (a helper's) at Ask with nobody to answer, so every call but a
    // read is refused after the hold: Ask is the floor, below anything a workspace could set.
    ("crates/daemon/src/brief.rs", "run", "set_run_held"),
    // The app's hub, made once at boot with the person's saved mode: it belongs to no thread and seats no run. A run
    // on it that no start seated is refused (`refuse_unseated`, `unrefused_hubs`), never judged at that mode.
    ("crates/seq-shell/src/node.rs", "boot", "ApprovalHub::new"),
    (
        "native/data/src/boot.rs",
        "boot_with_seqd",
        "ApprovalHub::new",
    ),
];

/// The hub module's source under `root`: its file and every file of its child modules, which reach the same state.
fn hub_module(root: &Path) -> String {
    let mut files = vec![root.join(HUB_FILE)];
    rust_files(&root.join(HUB_DIR), &mut files);
    files
        .iter()
        .map(|f| std::fs::read_to_string(f).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The functions of `hub` (the hub module's source) that write a run's seat, derived: each that writes it through
/// `put_policy` or by itself (`.policy = `), and each that calls one of those.
fn seat_writers(hub: &str) -> Vec<String> {
    let code = product_code(hub);
    let fns = function_bodies(&code);
    let body = |f: &FnBody| &code[f.start..f.end];
    let mut writers: Vec<String> = vec![];
    loop {
        let found: Vec<String> = fns
            .iter()
            .filter(|f| f.name != "put_policy" && !writers.contains(&f.name))
            .filter(|f| {
                !named_calls(body(f), "put_policy").is_empty()
                    || body(f).contains(".policy = ")
                    || writers.iter().any(|s| !calls_at(body(f), s).is_empty())
            })
            .map(|f| f.name.clone())
            .collect();
        if found.is_empty() {
            break;
        }
        writers.extend(found);
    }
    writers.sort();
    writers.dedup();
    writers
}

fn prev_char(code: &str, at: usize) -> Option<char> {
    code[..at].chars().rev().find(|c| !c.is_whitespace())
}

fn next_char(code: &str, at: usize) -> Option<char> {
    code[at..].chars().find(|c| !c.is_whitespace())
}

/// Where blanked `code` calls `name`: a method call or a path call, with any spacing; never its definition.
fn calls_at(code: &str, name: &str) -> Vec<usize> {
    code.match_indices(name)
        .map(|(at, _)| at)
        .filter(|&at| {
            keyword_at(code, at, name)
                && next_char(code, at + name.len()) == Some('(')
                && matches!(prev_char(code, at), Some('.' | ':'))
        })
        .collect()
}

/// Where blanked `code` calls the function `name`, by its bare name, its path or as a method; never its definition.
fn named_calls(code: &str, name: &str) -> Vec<usize> {
    code.match_indices(name)
        .map(|(at, _)| at)
        .filter(|&at| {
            keyword_at(code, at, name)
                && next_char(code, at + name.len()) == Some('(')
                && !code[..at].trim_end().ends_with("fn")
        })
        .collect()
}

/// Where blanked `code` makes a hub: `ApprovalHub::new(`, with any spacing.
fn new_hubs_at(code: &str) -> Vec<usize> {
    code.match_indices(NEW_HUB)
        .map(|(at, _)| at)
        .filter(|&at| {
            let rest = code[at + NEW_HUB.len()..].trim_start();
            keyword_at(code, at, NEW_HUB)
                && rest.strip_prefix("::").is_some_and(|r| {
                    let r = r.trim_start();
                    keyword_at(r, 0, "new") && next_char(r, 3) == Some('(')
                })
        })
        .collect()
}

/// The top-level pieces between the `(` at `open` of blanked `code` and its `)`, split at commas. `angles`: `<..>` are
/// brackets too, as in a parameter list's types.
fn pieces(code: &str, open: usize, angles: bool) -> Vec<&str> {
    let b = code.as_bytes();
    let (mut depth, mut start, mut out) = (0i32, open + 1, vec![]);
    for k in open..b.len() {
        match b[k] {
            b'(' | b'[' | b'{' => depth += 1,
            b'<' if angles => depth += 1,
            b'>' if angles && b[k - 1] != b'-' => depth -= 1,
            b')' | b']' | b'}' => {
                depth -= 1;
                if depth == 0 {
                    out.push(&code[start..k]);
                    break;
                }
            }
            b',' if depth == 1 => {
                out.push(&code[start..k]);
                start = k + 1;
            }
            _ => {}
        }
    }
    out.retain(|p| !p.trim().is_empty());
    out
}

/// The name an expression or a parameter starts with, past `&`, `*`, `mut` and a lifetime: `&mut run_id` is `run_id`.
fn lead_name(s: &str) -> &str {
    let mut s = s.trim_start();
    loop {
        if let Some(r) = s.strip_prefix(['&', '*']) {
            s = r.trim_start();
        } else if let Some(r) = s.strip_prefix('\'') {
            s = r
                .trim_start_matches(|c: char| c.is_ascii_alphanumeric() || c == '_')
                .trim_start();
        } else if keyword_at(s, 0, "mut") {
            s = s[3..].trim_start();
        } else {
            break;
        }
    }
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// The parameter names of function `f` of blanked `code`, `self` among them.
fn params(code: &str, f: &FnBody) -> Vec<String> {
    let head = &code[f.start..f.end];
    let after = head.find(&f.name).map_or(0, |n| n + f.name.len());
    let mut angle = 0i32;
    let open = head[after..].char_indices().find_map(|(k, c)| {
        match c {
            '<' => angle += 1,
            '>' => angle -= 1,
            '(' if angle == 0 => return Some(Some(after + k)),
            '{' | ';' => return Some(None),
            _ => {}
        }
        None
    });
    let Some(Some(open)) = open else {
        return vec![];
    };
    pieces(head, open, true)
        .iter()
        .map(|p| lead_name(p.split(':').next().unwrap_or_default()).to_string())
        .collect()
}

/// A brace pair of blanked code, or a bare `match` arm; `own` when it is a scope of its own, run later or elsewhere: a
/// closure's body or an async block.
struct Block {
    open: usize,
    close: usize,
    own: bool,
}

fn blocks(code: &str) -> Vec<Block> {
    let (mut stack, mut out) = (vec![], vec![]);
    for (i, ch) in code.char_indices() {
        match ch {
            '{' => stack.push(i),
            '}' => {
                if let Some(open) = stack.pop() {
                    let before = code[..open].trim_end();
                    let own = before.ends_with('|')
                        || ["move", "async"].iter().any(|w| {
                            before.ends_with(w) && keyword_at(before, before.len() - w.len(), w)
                        });
                    out.push(Block {
                        open,
                        close: i,
                        own,
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// The bare arms of blanked `code`'s `match`es (`Pat => expr,`), each a branch from its `=>` to the `,` or brace that
/// ends it; an arm in braces is a block already.
fn arms(code: &str) -> Vec<Block> {
    let b = code.as_bytes();
    let mut out = vec![];
    for (at, _) in code.match_indices("=>") {
        let open = at + 2;
        if next_char(code, open) == Some('{') {
            continue;
        }
        let mut depth = 0i32;
        let close = (open..b.len()).find(|&k| {
            match b[k] {
                b'(' | b'[' | b'{' => depth += 1,
                b')' | b']' | b'}' if depth == 0 => return true,
                b')' | b']' | b'}' => depth -= 1,
                b',' if depth == 0 => return true,
                _ => {}
            }
            false
        });
        out.push(Block {
            open,
            close: close.unwrap_or(b.len()),
            own: false,
        });
    }
    out
}

/// Whether block `b` of blanked `code` always runs where it stands: a plain statement block or a block expression (after
/// `;`, `{`, `}` or `=`), not a branch, an arm, a loop body or a scope of its own.
fn plain(code: &str, b: &Block) -> bool {
    !b.own && matches!(prev_char(code, b.open), Some(';' | '{' | '}' | '='))
}

/// The innermost block around `at` that need not run when the code around it does (a branch, an arm, a loop body, a
/// function body), skipping plain blocks ([`plain`]).
fn branch_at<'a>(code: &str, blocks: &'a [Block], at: usize) -> Option<&'a Block> {
    blocks
        .iter()
        .filter(|b| b.open < at && at < b.close && !plain(code, b))
        .max_by_key(|b| b.open)
}

/// The closures of blanked `code` whose body is not a plain block, as spans from the head to the `,`, `;` or closing
/// bracket that ends a bare body, or to the brace that closes a body after a return type (`|| -> T { .. }`). A head is a
/// `|` where an expression starts, so `a || b` is none.
fn bare_closures(code: &str) -> Vec<(usize, usize)> {
    let b = code.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        // Only at a `|`: trimming back from every byte would walk each blanked comment once per byte in it.
        let head = b[i] == b'|' && {
            let before = code[..i].trim_end();
            before.ends_with(['(', ',', '=', '{', ';', '>'])
                || before.ends_with("move") && keyword_at(before, before.len() - 4, "move")
        };
        if !head {
            i += 1;
            continue;
        }
        let Some(close) = (i + 1..b.len()).find(|&k| b[k] == b'|') else {
            break;
        };
        let body = close + 1;
        if code[body..].trim_start().starts_with("->") {
            let open = code[body..].find('{').map_or(b.len(), |n| body + n);
            let mut depth = 0i32;
            let end = (open..b.len())
                .find(|&k| {
                    depth += match b[k] {
                        b'{' => 1,
                        b'}' => -1,
                        _ => 0,
                    };
                    depth == 0
                })
                .map_or(b.len(), |k| k + 1);
            out.push((i, end));
        } else if next_char(code, body) != Some('{') {
            let mut depth = 0i32;
            let mut end = b.len();
            for (k, &c) in b[body..].iter().enumerate() {
                match c {
                    b'(' | b'[' | b'{' => depth += 1,
                    b')' | b']' | b'}' if depth == 0 => {
                        end = body + k;
                        break;
                    }
                    b')' | b']' | b'}' => depth -= 1,
                    b',' | b';' if depth == 0 => {
                        end = body + k;
                        break;
                    }
                    _ => {}
                }
            }
            out.push((i, end));
        }
        i = body;
    }
    out
}

/// The innermost scope of its own around `at` (a closure's body or an async block), else the function `f`.
fn scope_at(blocks: &[Block], bare: &[(usize, usize)], f: &FnBody, at: usize) -> (usize, usize) {
    let own = blocks
        .iter()
        .filter(|b| b.own)
        .map(|b| (b.open, b.close))
        .chain(bare.iter().copied());
    own.filter(|&(s, e)| s < at && at < e && s >= f.start)
        .max_by_key(|&(s, _)| s)
        .unwrap_or((f.start, f.end))
}

/// A seat helper: a product function that seats a run it got as a parameter, with no pin after the seat. A call of it is
/// the start, and its caller pins. `run` is the run's place among `params`.
#[derive(Clone, Debug, PartialEq)]
struct Helper {
    file: String,
    name: String,
    params: Vec<String>,
    run: usize,
}

/// Each call in blanked `code` that seats a run, as (where, the call, the run it seats): a seat setter (the run is its
/// first argument, its second by path), a helper's call (the run at the helper's place, one less as a method) or a new
/// hub (no run).
fn seat_calls(code: &str, helpers: &[Helper]) -> Vec<(usize, String, Option<String>)> {
    let run_arg = |at: usize, name: &str, place: usize| {
        let open = at + name.len() + code[at + name.len()..].find('(')?;
        pieces(code, open, false)
            .get(place)
            .map(|a| lead_name(a).to_string())
    };
    let mut out = vec![];
    for s in SEATS {
        for at in calls_at(code, s) {
            let place = usize::from(prev_char(code, at) == Some(':'));
            out.push((at, s.to_string(), run_arg(at, s, place)));
        }
    }
    for h in helpers {
        let method = h.params.first().is_some_and(|p| p == "self");
        for at in named_calls(code, &h.name) {
            let by_dot = method && prev_char(code, at) == Some('.');
            out.push((
                at,
                h.name.clone(),
                run_arg(at, &h.name, h.run - usize::from(by_dot)),
            ));
        }
    }
    let hubs = new_hubs_at(code).into_iter();
    out.extend(hubs.map(|at| (at, "ApprovalHub::new".to_string(), None)));
    out.sort();
    out
}

/// What a seat comes to: a pin follows it, it is a helper's (the run it seats is the function's parameter at this place),
/// or it is a start with no pin.
#[derive(PartialEq)]
enum Verdict {
    Pinned,
    Helper(usize),
    Start,
}

/// Whether the call at `q` of blanked `code` is reached from `from` on every way on, in `from`'s scope, both in function
/// `f`: after it, in the same scope of its own, and in no branch `from` is outside of.
fn reached(
    code: &str,
    blocks: &[Block],
    bare: &[(usize, usize)],
    f: &FnBody,
    from: usize,
    q: usize,
) -> bool {
    let block = branch_at(code, blocks, q);
    from < q
        && scope_at(blocks, bare, f, q) == scope_at(blocks, bare, f, from)
        && block.is_none_or(|b| b.open < from && from < b.close)
}

/// Each `ApprovalHub::new` in `code` (a file's [`product_code`]) that no `refuse_unseated` call reaches ([`reached`]),
/// as `file:function`. Every hub the product makes is for its runs, so none judges a run no start seated at its default
/// mode; a hub used as a library would be listed here with why.
fn unrefused_hubs(file: &str, code: &str) -> Vec<String> {
    let fns = function_bodies(code);
    let (mut blocks, bare) = (blocks(code), bare_closures(code));
    blocks.extend(arms(code));
    let refusals = calls_at(code, "refuse_unseated");
    let mut out = vec![];
    for at in new_hubs_at(code) {
        let Some(f) = function_at(&fns, at) else {
            out.push(format!("{file}:"));
            continue;
        };
        let refused = refusals
            .iter()
            .any(|&q| reached(code, &blocks, &bare, f, at, q));
        if !refused {
            out.push(format!("{file}:{}", f.name));
        }
    }
    out
}

/// Each seat in `code` (a file's [`product_code`]) as (its function, the function's parameters, the call, its
/// [`Verdict`]). Pinned when a `pin_workspace` call follows it in the same scope and in no branch the seat is outside of
/// (so every way past the seat reaches the pin; a plain block counts as no branch). A later seat of a run that scope
/// already seated (or made a child of its lead, `inherit_run`) and then pinned is pinned too: `put_policy` and
/// `set_run_ceiling` replace only the seat and keep both pins, so the limits a start puts on its run after the pin need
/// no second one. A first seat with the pin before it is still a start.
fn judge_seats(code: &str, helpers: &[Helper]) -> Vec<(String, Vec<String>, String, Verdict)> {
    let fns = function_bodies(code);
    let (mut blocks, bare) = (blocks(code), bare_closures(code));
    blocks.extend(arms(code));
    let pins = named_calls(code, "pin_workspace");
    let seats = seat_calls(code, helpers);
    let mut seated: Vec<(usize, Option<String>)> = seats
        .iter()
        .map(|(at, _, run)| (*at, run.clone()))
        .collect();
    for at in calls_at(code, "inherit_run") {
        let open = at + code[at..].find('(').unwrap_or(0);
        let child = pieces(code, open, false)
            .get(1 + usize::from(prev_char(code, at) == Some(':')))
            .map(|a| lead_name(a).to_string());
        seated.push((at, child));
    }
    let mut out = vec![];
    for (at, call, run) in seats {
        let Some(f) = function_at(&fns, at) else {
            out.push((String::new(), vec![], call, Verdict::Start));
            continue;
        };
        let scope = scope_at(&blocks, &bare, f, at);
        let reaches = |from: usize, q: usize| reached(code, &blocks, &bare, f, from, q);
        let pinned = pins.iter().any(|&q| {
            reaches(at, q)
                || run.is_some()
                    && q < at
                    && scope_at(&blocks, &bare, f, q) == scope
                    && branch_at(code, &blocks, q).is_none_or(|b| b.open < at && at < b.close)
                    && seated.iter().any(|(s0, r0)| *r0 == run && reaches(*s0, q))
        });
        let params = params(code, f);
        let place = run.and_then(|r| params.iter().position(|p| *p == r && r != "self"));
        let verdict = match (pinned, place) {
            (true, _) => Verdict::Pinned,
            (false, Some(p)) => Verdict::Helper(p),
            (false, None) => Verdict::Start,
        };
        out.push((f.name.clone(), params, call, verdict));
    }
    out
}

/// The seat helpers of `files` (each a path and its [`product_code`]), derived to a fixpoint: a function that seats a run
/// it was given with no pin after, and each function whose call of a helper passes on a run it was given in turn.
fn seat_helpers(files: &[(String, String)]) -> Vec<Helper> {
    let mut helpers: Vec<Helper> = vec![];
    loop {
        let mut found = vec![];
        for (file, code) in files {
            for (name, params, _, verdict) in judge_seats(code, &helpers) {
                let Verdict::Helper(run) = verdict else {
                    continue;
                };
                let h = Helper {
                    file: file.clone(),
                    name,
                    params,
                    run,
                };
                if !helpers.contains(&h) && !found.contains(&h) {
                    found.push(h);
                }
            }
        }
        if found.is_empty() {
            return helpers;
        }
        helpers.extend(found);
    }
}

/// The [`UNPINNED`] entries that are seat helpers: a listing there would excuse every caller.
fn listed_helpers(helpers: &[Helper]) -> Vec<String> {
    helpers
        .iter()
        .filter(|h| {
            UNPINNED
                .iter()
                .any(|(f, n, _)| *f == h.file && *n == h.name)
        })
        .map(|h| format!("{}:{}", h.file, h.name))
        .collect()
}

/// Each start in `code` (a file's [`product_code`]) that no pin follows ([`judge_seats`]), as `file:function:call` in
/// source order, leaving out [`UNPINNED`].
fn unpinned_starts(file: &str, code: &str, helpers: &[Helper]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for (name, _, call, verdict) in judge_seats(code, helpers) {
        let known = UNPINNED
            .iter()
            .any(|(uf, un, uc)| *uf == file && *un == name && *uc == call);
        let entry = format!("{file}:{name}:{call}");
        if verdict == Verdict::Start && !known && !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

/// The name of the module a `mod` item declares on line `t` (blanked and trimmed), if it is one.
fn mod_name(t: &str) -> Option<&str> {
    let t = ["pub(crate) ", "pub(super) ", "pub "]
        .iter()
        .find_map(|p| t.strip_prefix(p))
        .unwrap_or(t);
    let rest = t.strip_prefix("mod ")?.trim_start();
    let name = rest
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .next()?;
    (!name.is_empty() && rest[name.len()..].trim_start().starts_with([';', '{'])).then_some(name)
}

/// The module files `file` declares (`mod x;`), each with whether it is declared under `#[cfg(test)]`, directly or
/// inside a `#[cfg(test)]` inline module. A `#[path]` is followed.
fn module_decls(file: &Path, source: &str) -> Vec<(PathBuf, bool)> {
    let dir = file.parent().unwrap_or(Path::new(""));
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let base = match stem.as_ref() {
        "mod" | "lib" | "main" => dir.to_path_buf(),
        _ => dir.join(stem.as_ref()),
    };
    let code = blank(source);
    let mut out = vec![];
    let mut inline: Vec<(i32, PathBuf, bool)> = vec![];
    let (mut depth, mut test, mut path) = (0i32, false, None::<String>);
    for (b, raw) in code.lines().zip(source.lines()) {
        let t = b.trim();
        if t.starts_with("#[") {
            test |= test_only(t);
            if t.starts_with("#[path") {
                path = raw.split('"').nth(1).map(String::from);
            }
        } else if let Some(name) = mod_name(t) {
            let (at, in_test) = inline
                .last()
                .map_or((base.clone(), false), |(_, d, t)| (d.clone(), *t));
            if t.ends_with('{') {
                inline.push((depth + 1, at.join(name), test || in_test));
            } else {
                let child = match &path {
                    Some(p) if inline.is_empty() => dir.join(p),
                    Some(p) => at.join(p),
                    None if at.join(format!("{name}.rs")).exists() => at.join(format!("{name}.rs")),
                    None => at.join(name).join("mod.rs"),
                };
                out.push((child, test || in_test));
            }
            (test, path) = (false, None);
        } else if !t.is_empty() {
            (test, path) = (false, None);
        }
        for ch in b.chars() {
            match ch {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    while inline.last().is_some_and(|(d, ..)| *d > depth) {
                        inline.pop();
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// The files of `files` that are test code: a crate's `tests/` targets, each module file declared under `#[cfg(test)]`,
/// and every module a test module declares in turn. Told by the declarations, never by a file's name.
fn test_files(files: &[PathBuf]) -> std::collections::HashSet<PathBuf> {
    let mut tests: std::collections::HashSet<PathBuf> = files
        .iter()
        .filter(|f| {
            f.ancestors().skip(1).any(|a| {
                a.file_name().is_some_and(|n| n == "tests")
                    && a.parent().is_some_and(|c| c.join("Cargo.toml").exists())
            })
        })
        .cloned()
        .collect();
    let decls: Vec<(PathBuf, Vec<(PathBuf, bool)>)> = files
        .iter()
        .map(|f| {
            let source = std::fs::read_to_string(f).unwrap_or_default();
            (f.clone(), module_decls(f, &source))
        })
        .collect();
    loop {
        let before = tests.len();
        for (f, children) in &decls {
            let parent_test = tests.contains(f);
            for (child, test) in children {
                if *test || parent_test {
                    tests.insert(child.clone());
                }
            }
        }
        if tests.len() == before {
            return tests;
        }
    }
}

#[test]
fn a_run_start_pins_its_workspace_through_one_function() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&entry.path().join("src"), &mut files);
    }
    rust_files(&root.join("native"), &mut files);
    let tests = test_files(&files);
    let (mut misses, mut callers, mut product) = (vec![], vec![], vec![]);
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(f).unwrap();
        // Blanked once: it is most of the scan's time.
        let code = product_code(&source);
        misses.extend(pin_misses(&rel, &code));
        let fns = function_bodies(&code);
        for (at, _) in code.match_indices(WS_DOOR_CALL) {
            if !code[..at].ends_with("fn ") {
                let name = function_at(&fns, at).map_or("", |f| f.name.as_str());
                callers.push(format!("{rel}:{name}"));
            }
        }
        if !tests.contains(f) && rel != HUB_FILE && !rel.starts_with(HUB_DIR) {
            product.push((rel, code));
        }
    }
    assert_eq!(
        misses,
        Vec::<String>::new(),
        "a run start pins a workspace's policy or access itself: call sequence_core::workspace_rules::pin_workspace"
    );
    let helpers = seat_helpers(&product);
    assert_eq!(
        listed_helpers(&helpers),
        Vec::<String>::new(),
        "a listed start seats a run it is given: its callers are the starts, so it comes off UNPINNED"
    );
    let unpinned: Vec<String> = product
        .iter()
        .flat_map(|(rel, code)| unpinned_starts(rel, code, &helpers))
        .collect();
    let unrefused: Vec<String> = product
        .iter()
        .flat_map(|(rel, code)| unrefused_hubs(rel, code))
        .collect();
    assert_eq!(
        unrefused,
        Vec::<String>::new(),
        "a hub the product makes for its runs refuses a run no start seated: call refuse_unseated right after ApprovalHub::new"
    );
    assert_eq!(
        unpinned,
        Vec::<String>::new(),
        "a run start seats a run and pins no workspace: call sequence_core::workspace_rules::pin_workspace after it, in the same scope"
    );
    // The test code the scan leaves out was found by its declarations: a module file declared under `#[cfg(test)]`.
    for test in [
        "crates/seq-shell/src/live/tests/rev1259.rs",
        "crates/core/src/connectors_rev1259_tests.rs",
        "crates/seq-shell/src/pilot_morning_tests.rs",
    ] {
        assert!(tests.contains(&root.join(test)), "{test} is test code");
    }
    assert!(!tests.contains(&root.join("crates/seq-shell/src/live.rs")));
    // The scan reached every run start this lane wired (derived from the source, so a new start is counted too).
    for start in [
        "crates/seq-shell/src/turn.rs:start_turn_inner",
        "crates/seq-shell/src/team.rs:run",
        "crates/seq-shell/src/live.rs:spawn_side_at",
        "crates/seq-shell/src/live.rs:fork_thread",
        "crates/seq-shell/src/live.rs:worktree_ship",
        "crates/daemon/src/brief.rs:run",
        "crates/daemon/src/main.rs:main",
    ] {
        assert!(
            callers.iter().any(|c| c == start),
            "{start} is not pinned: {callers:?}"
        );
    }
}

/// The planted controls: a setter called outside the door is found, in product code only; the door's own calls and a
/// definition are not.
#[test]
fn the_pin_scan_finds_a_planted_setter_outside_the_door() {
    let planted = r#"
fn start() {
    hub.set_run_mode(&run, mode);
    hub.set_run_workspace_policy(&run, p); // set_run_workspace_access( in a comment
}
pub fn set_run_workspace_access(&self, run: &str) {}
#[cfg(test)]
mod tests {
    fn t() { hub.set_run_workspace_access("r", &a); }
}
"#;
    assert_eq!(
        pin_misses("crates/seq-shell/src/live.rs", &product_code(planted)),
        ["crates/seq-shell/src/live.rs:start:set_run_workspace_policy(".to_string()]
    );
    let door = "pub fn pin_workspace() {\n    hub.set_run_workspace_policy(r, p);\n    hub.set_run_workspace_access(r, a);\n}\n";
    assert_eq!(
        pin_misses(WS_DOOR.0, &product_code(door)),
        Vec::<String>::new()
    );
    assert_eq!(
        pin_misses("crates/core/src/other.rs", &product_code(door)).len(),
        2,
        "the door's name in another file is no door"
    );
}

/// The planted controls for run starts. Found, once each: a mode set and nothing pinned; the same call split over lines
/// and called by its path; a held seat; a ceiling on a fresh run; a new hub; a mode set in a bare closure, a closure's
/// block (`|r| {..}`, `move || {..}`), a closure with a return type, an `async {}` or an `async move {}` block, one `if`
/// branch or one bare `match` arm, with the pin outside it; a pin before the mode; a limit on another run than the one
/// pinned; a function under `cfg(any(test, ..))` or an `all(..)` whose `test` is inside an `any`. Not found: a pin after
/// the mode, a pin after a `match` that seats the run in each arm, a pin in a plain block after the mode, a limit after
/// the run's seat and pin, a limit after a child is made and pinned, a child made by `inherit_run`, a definition, a test
/// module under `cfg(test)` or `cfg(all(test, ..))`, and a start on [`UNPINNED`] in its own file.
#[test]
fn the_start_scan_finds_every_planted_way_to_seat_a_run_without_a_pin() {
    let planted = r#"
fn bare() {
    hub.set_run_mode(&run, mode);
}
fn split() {
    hub
        .set_run_mode
        (&run, mode);
}
fn by_path() {
    ApprovalHub::set_run_mode(&hub, &run, mode);
}
fn held() {
    hub.set_run_held_with_mode(&run, 1, mode);
}
fn ceiling_seat() {
    hub.set_run_ceiling(&fresh, Mode::Auto);
}
fn new_hub() {
    let (hub, _asks) = sequence_core::approval::ApprovalHub :: new(mode);
}
fn in_a_closure() {
    let seat = |r: &str| hub.set_run_mode(r, mode);
    pin_workspace(&hub, &s, tid, &run);
    seat(&run);
}
fn in_a_block_closure() {
    let seat = |r: &str| {
        hub.set_run_mode(r, mode);
    };
    pin_workspace(&hub, &s, tid, &run);
}
fn in_a_thread() {
    std::thread::spawn(move || {
        hub.set_run_mode(&run, mode);
    });
    pin_workspace(&hub, &s, tid, &run);
}
fn in_a_typed_closure() {
    std::thread::spawn(move || -> Result<(), E> {
        hub.set_run_mode(&run, mode);
        Ok(())
    });
    pin_workspace(&hub, &s, tid, &run);
}
fn in_an_async_block() {
    let later = async {
        hub.set_run_mode(&run, mode);
    };
    pin_workspace(&hub, &s, tid, &run);
}
fn in_a_task() {
    tokio::spawn(async move {
        hub.set_run_mode(&run, mode);
    });
    pin_workspace(&hub, &s, tid, &run);
}
fn in_one_branch() {
    if fresh {
        hub.set_run_mode(&run, mode);
    } else {
        pin_workspace(&hub, &s, tid, &run);
    }
}
fn in_one_arm() {
    match who {
        Who::Own => hub.set_run_mode(&run, mode),
        Who::Other => pin_workspace(&hub, &s, tid, &run),
    }
}
fn pin_first() {
    pin_workspace(&hub, &s, tid, &run);
    hub.set_run_mode(&run, mode);
}
fn other_run() {
    hub.set_run_mode(&run, mode);
    pin_workspace(&hub, &s, tid, &run);
    hub.set_run_ceiling(&fresh, Mode::Auto);
}
fn pinned() {
    hub.set_run_mode(&run, mode);
    sequence_core::workspace_rules::pin_workspace(&hub, &s, tid, &run);
}
fn each_arm() {
    match judge {
        Judge::Mode(m) => hub.set_run_mode(&run, m),
        Judge::Held { ms, mode } => {
            hub.set_run_held_with_mode(&run, ms, mode);
        }
    }
    let store = live.store.lock().unwrap();
    pin_workspace(&hub, &store, tid, &run);
}
fn locked() {
    hub.set_run_mode(&run, mode);
    {
        let s = store.lock().unwrap();
        pin_workspace(&hub, &s, tid, &run);
    }
}
fn limited() {
    hub.set_run_mode(&run, mode);
    pin_workspace(&hub, &s, tid, &run);
    hub.set_run_ceiling(&run, Mode::Auto);
}
fn child() {
    hub.inherit_run(&lead, &run);
    pin_workspace(&hub, &s, tid, &run);
    hub.set_run_ceiling(&run, Mode::Ask);
}
pub fn set_run_mode(&self, run: &str, mode: Mode) {}
fn sandbox_setup() {
    self.hub.set_run_mode(&run, mode);
}
#[cfg(any(test, feature = "demo"))]
fn demo() {
    hub.set_run_mode(&run, mode);
}
#[cfg(all(unix, any(feature = "x", test, target_os = "macos")))]
fn nested_any() {
    hub.set_run_mode(&run, mode);
}
#[cfg(test)]
mod tests {
    fn t() { hub.set_run_mode("r", Mode::Skip); }
}
#[cfg(all(test, unix))]
mod unix_tests {
    fn t() { hub.set_run_mode("r", Mode::Skip); }
}
"#;
    let home = "crates/seq-shell/src/home.rs";
    let want: Vec<String> = [
        "bare:set_run_mode",
        "split:set_run_mode",
        "by_path:set_run_mode",
        "held:set_run_held_with_mode",
        "ceiling_seat:set_run_ceiling",
        "new_hub:ApprovalHub::new",
        "in_a_closure:set_run_mode",
        "in_a_block_closure:set_run_mode",
        "in_a_thread:set_run_mode",
        "in_a_typed_closure:set_run_mode",
        "in_an_async_block:set_run_mode",
        "in_a_task:set_run_mode",
        "in_one_branch:set_run_mode",
        "in_one_arm:set_run_mode",
        "pin_first:set_run_mode",
        "other_run:set_run_ceiling",
        "demo:set_run_mode",
        "nested_any:set_run_mode",
    ]
    .map(|s| format!("{home}:{s}"))
    .to_vec();
    assert_eq!(unpinned_starts(home, &product_code(planted), &[]), want);
    let other = "crates/seq-shell/src/other.rs";
    assert!(
        unpinned_starts(other, &product_code(planted), &[])
            .contains(&format!("{other}:sandbox_setup:set_run_mode")),
        "a listed start in another file is not listed"
    );
}

/// The planted controls for app hubs. Found, once each: a hub made with no `refuse_unseated`, with it only in one branch
/// or a closure, or before the hub is made. Not found: a hub refused right after it is made, or in a plain block after
/// it, and a test module's hub.
#[test]
fn the_hub_scan_finds_a_planted_hub_that_would_judge_a_run_no_start_seated() {
    let planted = r#"
fn forgot() {
    let (hub, _asks) = ApprovalHub::new(mode);
}
fn in_a_branch() {
    let (hub, _asks) = ApprovalHub::new(mode);
    if app {
        hub.refuse_unseated();
    }
}
fn in_a_closure() {
    let (hub, _asks) = ApprovalHub::new(mode);
    let later = || hub.refuse_unseated();
}
fn first() {
    hub.refuse_unseated();
    let (hub, _asks) = sequence_core::approval::ApprovalHub::new(mode);
}
fn refused() {
    let (hub, _asks) = ApprovalHub::new(mode);
    hub.refuse_unseated();
}
fn in_a_block() {
    let (hub, mut asks) = ApprovalHub::new(mode);
    {
        hub.refuse_unseated();
    }
}
#[cfg(test)]
mod tests {
    fn t() { let (hub, _a) = ApprovalHub::new(Mode::Skip); }
}
"#;
    let boot = "crates/seq-shell/src/node.rs";
    assert_eq!(
        unrefused_hubs(boot, &product_code(planted)),
        ["forgot", "in_a_branch", "in_a_closure", "first"].map(|f| format!("{boot}:{f}"))
    );
}

/// Seat helpers are derived, to a fixpoint, never listed: a function that seats a run it was given (as a free function
/// or a method) is a helper, and so is one that passes a run it was given on to a helper. Found, once each: a helper's
/// call with a run of the caller's own, through one helper, through two and as a method, in another file than the
/// helper's. Not found: a helper's own seat, and a helper's call after the run's seat and pin. A wrapper on
/// [`UNPINNED`] is a helper all the same, so its caller is found and the listing is told apart ([`listed_helpers`]).
#[test]
fn the_scan_derives_every_seat_helper_and_finds_its_unpinned_callers() {
    let limits = r#"
pub fn apply_internet(hub: &ApprovalHub, run_id: &str, internet: Internet) {
    match internet {
        Internet::Approved => hub.set_run_ceiling(run_id, Mode::Auto),
        Internet::None => hub.set_run_declining(run_id, Mode::Auto),
    }
}
pub fn wrapped<'a>(hub: &ApprovalHub, mut run: &'a str) {
    apply_internet(hub, run, Internet::None);
}
"#;
    let caller = r#"
fn by_helper() {
    sequence_core::limits::apply_internet(&hub, &fresh, Internet::None);
}
fn by_wrapper() {
    wrapped(&hub, &fresh);
}
fn wired() {
    hub.set_run_mode(&run, mode);
    pin_workspace(&hub, &s, tid, &run);
    apply_internet(&hub, &run, Internet::None);
}
impl Live {
    fn seat_me(&self, run: &str) {
        self.hub.set_run_mode(run, mode);
    }
    fn by_method(&self) {
        self.seat_me(&fresh);
    }
}
fn by_listed() {
    sandbox_setup(&hub, &fresh);
}
"#;
    let home = r#"
fn sandbox_setup(hub: &ApprovalHub, run: &str) {
    hub.set_run_mode(run, mode);
}
"#;
    let files: Vec<(String, String)> = [
        ("crates/core/src/limits.rs", limits),
        ("crates/seq-shell/src/live.rs", caller),
        ("crates/seq-shell/src/home.rs", home),
    ]
    .map(|(f, s)| (f.to_string(), product_code(s)))
    .to_vec();
    let helpers = seat_helpers(&files);
    let names: Vec<(&str, usize)> = helpers.iter().map(|h| (h.name.as_str(), h.run)).collect();
    assert_eq!(
        names,
        [
            ("apply_internet", 1),
            ("seat_me", 1),
            ("sandbox_setup", 1),
            ("wrapped", 1)
        ]
    );
    let found: Vec<String> = files
        .iter()
        .flat_map(|(f, c)| unpinned_starts(f, c, &helpers))
        .collect();
    let live = "crates/seq-shell/src/live.rs";
    assert_eq!(
        found,
        [
            "by_helper:apply_internet",
            "by_wrapper:wrapped",
            "by_method:seat_me",
            "by_listed:sandbox_setup"
        ]
        .map(|s| format!("{live}:{s}"))
    );
    assert_eq!(
        listed_helpers(&helpers),
        ["crates/seq-shell/src/home.rs:sandbox_setup"],
        "a listed start that seats a run it is given"
    );
}

/// Test code is told by its declarations, never by its name: a module declared under `#[cfg(test)]` or
/// `#[cfg(all(test, ..))]` (by its own name, by `#[path]`, or inside such an inline module), every module such a module
/// declares, and a crate's `tests/` targets. A file named `*_tests.rs` that is declared as product code is product code,
/// and so is one under `#[cfg(any(test, ..))]`.
#[test]
fn test_code_is_told_by_cfg_test_not_by_its_name() {
    let root = std::env::temp_dir().join(format!("guard-test-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let files = [
        ("Cargo.toml", ""),
        (
            "src/lib.rs",
            "pub mod live;\nmod shipped_tests;\n#[cfg(test)]\n#[path = \"lib_tests.rs\"]\nmod by_path;\n#[cfg(test)]\nmod tests;\n#[cfg(all(test, unix))]\nmod unix_tests;\n#[cfg(any(test, feature = \"demo\"))]\nmod demo;\n",
        ),
        ("src/unix_tests.rs", ""),
        ("src/demo.rs", ""),
        ("src/lib_tests.rs", ""),
        ("src/shipped_tests.rs", ""),
        ("src/tests.rs", "mod nested;\n"),
        ("src/tests/nested.rs", ""),
        ("src/live.rs", "fn run() {}\n#[cfg(test)]\nmod tests {\n    mod rev;\n}\n"),
        ("src/live/tests/rev.rs", ""),
        ("tests/it.rs", ""),
    ];
    let mut paths = vec![];
    for (rel, text) in files {
        let at = root.join(rel);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(&at, text).unwrap();
        if rel.ends_with(".rs") {
            paths.push(at);
        }
    }
    let tests = test_files(&paths);
    let is_test = |rel: &str| tests.contains(&root.join(rel));
    for rel in [
        "src/lib_tests.rs",
        "src/tests.rs",
        "src/tests/nested.rs",
        "src/live/tests/rev.rs",
        "src/unix_tests.rs",
        "tests/it.rs",
    ] {
        assert!(is_test(rel), "{rel} is test code");
    }
    for rel in [
        "src/lib.rs",
        "src/shipped_tests.rs",
        "src/live.rs",
        "src/demo.rs",
    ] {
        assert!(!is_test(rel), "{rel} is product code");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The seats the scan looks for are the hub module's own, derived from its source: every function of the module, its child
/// modules too, that writes a run's seat (through `put_policy`, by itself, or by calling one that does) is on [`SEATS`]
/// or on [`NOT_SEATS`] with why, so a new one fails here until the scan knows it. Planted control: a setter, a function
/// that calls it, a direct writer and a reader are told apart, and a writer in a child module is read.
#[test]
fn the_scan_knows_every_seat_setter_the_hub_has() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut listed: Vec<String> = SEATS
        .iter()
        .copied()
        .chain(NOT_SEATS.iter().map(|(n, _)| *n))
        .map(String::from)
        .collect();
    listed.sort();
    assert_eq!(
        seat_writers(&hub_module(&root)),
        listed,
        "every writer of a seat is a seat or is named, with why"
    );
    let planted = "impl Hub {
    fn put_policy(&self) { st.policy = Some(p); }
    pub fn seat(&self, r: &str) { self.put_policy(r, |c| p); }
    pub fn seat_again(&self, r: &str) { self.seat(r); }
    pub fn lower(&self) { st.policy = Some(p); }
    pub fn read(&self) -> Mode { self.mode() }
}
";
    assert_eq!(seat_writers(planted), ["lower", "seat", "seat_again"]);
    let tree = std::env::temp_dir().join(format!("seat-writers-{}", std::process::id()));
    std::fs::create_dir_all(tree.join(HUB_DIR)).unwrap();
    std::fs::write(tree.join(HUB_FILE), planted).unwrap();
    let kid = "impl Hub {\n    pub fn kid_seat(&self, r: &str) { self.put_policy(r, |c| p); }\n}\n";
    std::fs::write(tree.join(HUB_DIR).join("kid.rs"), kid).unwrap();
    let module = hub_module(&tree);
    std::fs::remove_dir_all(&tree).unwrap();
    assert_eq!(
        seat_writers(&module),
        ["kid_seat", "lower", "seat", "seat_again"],
        "a child module's writer"
    );
}
