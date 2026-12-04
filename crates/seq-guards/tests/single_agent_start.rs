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
/// `all(...)` that has `test` among its terms. `any(test, ..)` and `not(test)` are product code in some build.
fn test_only(attr: &str) -> bool {
    let a: String = attr.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(inner) = a.strip_prefix("#[cfg(").and_then(|r| r.strip_suffix(")]")) else {
        return false;
    };
    inner == "test"
        || inner
            .strip_prefix("all(")
            .and_then(|r| r.strip_suffix(')'))
            .is_some_and(|terms| terms.split(',').any(|t| t == "test"))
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

/// What gives a run a mode on the hub: each seat setter, called as a method or by its path, on any line layout. Not
/// `inherit_run`: it copies the parent's mode together with both of its workspace pins (`ws_policy` and `ws_access`), so
/// a child is never wider than the run that started it (`workspace_rules::tests::hub::a_child_keeps_both_of_its_leads_pins`).
const SEATS: &[&str] = &[
    "set_run_mode",
    "set_run_held_with_mode",
    "set_run_held",
    "set_run_peer",
    "set_run_device",
    "set_run_unattended",
    "set_run_declining",
];
/// The hub's functions that write a run's seat themselves, past `put_policy` (the writer every seat setter goes
/// through), each with why it is no seat. [`SEATS`] and this list are checked against the hub's source
/// (`the_scan_knows_every_seat_setter_the_hub_has`).
const NOT_SEATS: &[(&str, &str)] = &[
    (
        "set_run_ceiling",
        "it only lowers the seat a start already gave the run",
    ),
    (
        "inherit_run",
        "a child keeps its lead's mode and both of its pins",
    ),
];
/// Functions that seat the run they are given, as (file, function): a call of one is a start where it is called, and the
/// setters inside it are not.
const SEAT_HELPERS: &[(&str, &str)] = &[("crates/seq-shell/src/turn.rs", "judge_unattended")];
/// A new hub gives every run it has not seated its default mode.
const NEW_HUB: &str = "ApprovalHub";
/// The hub itself: its setters call each other there, and none of that is a start.
const HUB_FILE: &str = "crates/core/src/approval.rs";
/// Each start that pins no workspace, as (file, function, call), with why the run is in no thread's workspace or no
/// workspace could narrow it. Shrink only; a new start calls `pin_workspace` after it seats the run.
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
    // The internet setting narrows a run its caller has already seated and pinned (`seqd run`): it lowers the mode and
    // keeps the run's pins (`put_policy` replaces only the seat).
    (
        "crates/core/src/limits.rs",
        "apply_internet",
        "set_run_declining",
    ),
    // A brief's approver holds a run the hub has not met (a helper's) at Ask with nobody to answer, so every call but a
    // read is refused after the hold: Ask is the floor, below anything a workspace could set.
    ("crates/daemon/src/brief.rs", "run", "set_run_held"),
    // The app's hub, made once at boot with the person's saved mode: it seats no run. Every run on it is seated by a
    // start that pins (a turn, a teammate, a side thread, a fork, Ship).
    ("crates/seq-shell/src/node.rs", "boot", "ApprovalHub::new"),
    (
        "native/data/src/boot.rs",
        "boot_with_seqd",
        "ApprovalHub::new",
    ),
];

/// Test code by its file: a `tests/` folder, a `tests.rs` or a `*_tests.rs` (each reached through `#[cfg(test)] mod`).
fn test_file(rel: &str) -> bool {
    rel.contains("/tests/") || rel.ends_with("/tests.rs") || rel.ends_with("_tests.rs")
}

/// The seat setters in `hub` (the hub's source), derived: each function that writes a run's seat through `put_policy`,
/// or calls one that does; and each other function that writes a seat itself (`.policy = Some(`).
fn seat_setters(hub: &str) -> (Vec<String>, Vec<String>) {
    let code = product_code(hub);
    let fns = function_bodies(&code);
    let body = |f: &FnBody| &code[f.start..f.end];
    let mut seats: Vec<String> = vec![];
    loop {
        let found: Vec<String> = fns
            .iter()
            .filter(|f| f.name != "put_policy" && !seats.contains(&f.name))
            .filter(|f| {
                !named_calls(body(f), "put_policy").is_empty()
                    || seats.iter().any(|s| !calls_at(body(f), s).is_empty())
            })
            .map(|f| f.name.clone())
            .collect();
        if found.is_empty() {
            break;
        }
        seats.extend(found);
    }
    let mut direct: Vec<String> = fns
        .iter()
        .filter(|f| f.name != "put_policy" && body(f).contains(".policy = Some("))
        .map(|f| f.name.clone())
        .collect();
    seats.sort();
    seats.dedup();
    direct.sort();
    direct.dedup();
    (seats, direct)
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

/// A brace pair of blanked code; `own` when it is a scope of its own, run later or elsewhere: a closure's body or an
/// async block.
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

/// Whether block `b` of blanked `code` always runs where it stands: a plain statement block or a block expression (after
/// `;`, `{`, `}` or `=`), not a branch, a loop body or a scope of its own.
fn plain(code: &str, b: &Block) -> bool {
    !b.own && matches!(prev_char(code, b.open), Some(';' | '{' | '}' | '='))
}

/// The innermost block around `at` that need not run when the code around it does (a branch, a loop body, a function
/// body), skipping plain blocks ([`plain`]).
fn branch_at<'a>(code: &str, blocks: &'a [Block], at: usize) -> Option<&'a Block> {
    blocks
        .iter()
        .filter(|b| b.open < at && at < b.close && !plain(code, b))
        .max_by_key(|b| b.open)
}

/// The closures of blanked `code` whose body is not a block, as spans from the head to the `,`, `;` or closing bracket
/// that ends the body. A head is a `|` where an expression starts, so `a || b` is none.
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
        if next_char(code, body) != Some('{') {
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

/// Each start in `code` (a file's [`product_code`]) that no `pin_workspace` call follows in the same scope and in no branch the
/// start is outside of (so every way past the start reaches the pin; a plain block counts as no branch), as
/// `file:function:call` in source order, leaving out [`UNPINNED`].
fn unpinned_starts(file: &str, code: &str) -> Vec<String> {
    let fns = function_bodies(code);
    let (blocks, bare) = (blocks(code), bare_closures(code));
    let pins = named_calls(code, "pin_workspace");
    let helper = |f: &FnBody| {
        SEAT_HELPERS
            .iter()
            .any(|&(hf, hn)| hf == file && hn == f.name)
    };
    let mut starts: Vec<(usize, &str)> = SEATS
        .iter()
        .flat_map(|s| calls_at(code, s).into_iter().map(move |at| (at, *s)))
        .filter(|&(at, _)| !function_at(&fns, at).is_some_and(helper))
        .chain(
            SEAT_HELPERS
                .iter()
                .flat_map(|&(_, h)| named_calls(code, h).into_iter().map(move |at| (at, h))),
        )
        .chain(
            new_hubs_at(code)
                .into_iter()
                .map(|at| (at, "ApprovalHub::new")),
        )
        .collect();
    starts.sort();
    let mut out: Vec<String> = vec![];
    for (at, call) in starts {
        let Some(f) = function_at(&fns, at) else {
            out.push(format!("{file}::{call}"));
            continue;
        };
        let scope = scope_at(&blocks, &bare, f, at);
        let pinned = pins.iter().any(|&q| {
            let block = branch_at(code, &blocks, q);
            q > at
                && scope_at(&blocks, &bare, f, q) == scope
                && block.is_none_or(|b| b.open < at && at < b.close)
        });
        let known = UNPINNED
            .iter()
            .any(|(uf, un, uc)| *uf == file && *un == f.name && *uc == call);
        let entry = format!("{file}:{}:{call}", f.name);
        if !pinned && !known && !out.contains(&entry) {
            out.push(entry);
        }
    }
    out
}

#[test]
fn a_run_start_pins_its_workspace_through_one_function() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for entry in std::fs::read_dir(root.join("crates")).unwrap().flatten() {
        rust_files(&entry.path().join("src"), &mut files);
    }
    rust_files(&root.join("native"), &mut files);
    let (mut misses, mut callers, mut unpinned) = (vec![], vec![], vec![]);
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
        if !test_file(&rel) && rel != HUB_FILE {
            unpinned.extend(unpinned_starts(&rel, &code));
        }
        let fns = function_bodies(&code);
        for (at, _) in code.match_indices(WS_DOOR_CALL) {
            if !code[..at].ends_with("fn ") {
                let name = function_at(&fns, at).map_or("", |f| f.name.as_str());
                callers.push(format!("{rel}:{name}"));
            }
        }
    }
    assert_eq!(
        misses,
        Vec::<String>::new(),
        "a run start pins a workspace's policy or access itself: call sequence_core::workspace_rules::pin_workspace"
    );
    assert_eq!(
        unpinned,
        Vec::<String>::new(),
        "a run start seats a run and pins no workspace: call sequence_core::workspace_rules::pin_workspace after it, in the same scope"
    );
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
/// and called by its path; a held seat; a new hub; a mode set in a closure, in an async block or in one branch, with the
/// pin outside it; a pin before the mode; a function under `cfg(any(test, ..))`; a seat helper's call with no pin. Not
/// found: a pin after the mode, a pin after a `match` that seats the run in each arm, a pin in a plain block after the
/// mode, a child made by `inherit_run`, a definition, a test module under `cfg(test)` or `cfg(all(test, ..))`, a seat
/// helper's own setters, a helper's call with a pin after it, and a start on [`UNPINNED`] in its own file.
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
fn new_hub() {
    let (hub, _asks) = sequence_core::approval::ApprovalHub :: new(mode);
}
fn in_a_closure() {
    let seat = |r: &str| hub.set_run_mode(r, mode);
    pin_workspace(&hub, &s, tid, &run);
    seat(&run);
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
fn pin_first() {
    pin_workspace(&hub, &s, tid, &run);
    hub.set_run_mode(&run, mode);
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
fn child() {
    hub.inherit_run(&lead, &run);
}
pub fn set_run_mode(&self, run: &str, mode: Mode) {}
fn sandbox_setup() {
    self.hub.set_run_mode(&run, mode);
}
#[cfg(any(test, feature = "demo"))]
fn demo() {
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
        "new_hub:ApprovalHub::new",
        "in_a_closure:set_run_mode",
        "in_a_task:set_run_mode",
        "in_one_branch:set_run_mode",
        "pin_first:set_run_mode",
        "demo:set_run_mode",
    ]
    .map(|s| format!("{home}:{s}"))
    .to_vec();
    assert_eq!(unpinned_starts(home, &product_code(planted)), want);
    let other = "crates/seq-shell/src/other.rs";
    assert!(
        unpinned_starts(other, &product_code(planted))
            .contains(&format!("{other}:sandbox_setup:set_run_mode")),
        "a listed start in another file is not listed"
    );
    let helpers = r#"
pub fn judge_unattended(hub: &ApprovalHub, run_id: &str, mode: Mode) {
    hub.set_run_declining(run_id, mode)
}
fn by_helper() {
    judge_unattended(&hub, &run, mode);
}
fn by_helper_pinned() {
    if unattended {
        judge_unattended(&hub, &run, mode);
    } else {
        hub.set_run_mode(&run, mode);
    }
    pin_workspace(&hub, &s, tid, &run);
}
"#;
    let turn = "crates/seq-shell/src/turn.rs";
    assert_eq!(
        unpinned_starts(turn, &product_code(helpers)),
        [format!("{turn}:by_helper:judge_unattended")]
    );
    assert!(
        unpinned_starts(other, &product_code(helpers))
            .contains(&format!("{other}:judge_unattended:set_run_declining")),
        "the helper's name in another file is no helper"
    );
    assert!(test_file("crates/seq-shell/src/live/tests/rev1259.rs"));
    assert!(test_file("crates/core/src/connectors_rev1259_tests.rs"));
    assert!(!test_file("crates/seq-shell/src/live.rs"));
}

/// The seats the scan looks for are the hub's own, derived from its source: a new seat setter fails here until the scan
/// knows it, and a function that writes a seat by itself, past `put_policy`, is one of [`NOT_SEATS`] or fails here.
/// Planted control: a setter, a function that calls it, a direct writer and a reader are told apart.
#[test]
fn the_scan_knows_every_seat_setter_the_hub_has() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (seats, direct) = seat_setters(&std::fs::read_to_string(root.join(HUB_FILE)).unwrap());
    let mut listed: Vec<String> = SEATS.iter().map(|s| s.to_string()).collect();
    listed.sort();
    assert_eq!(seats, listed, "SEATS is the hub's seat setters");
    let mut not: Vec<String> = NOT_SEATS.iter().map(|(n, _)| n.to_string()).collect();
    not.sort();
    assert_eq!(
        direct, not,
        "every other writer of a seat is named, with why"
    );
    let planted = "impl Hub {
    fn put_policy(&self) { st.policy = Some(p); }
    pub fn seat(&self, r: &str) { self.put_policy(r, |c| p); }
    pub fn seat_again(&self, r: &str) { self.seat(r); }
    pub fn lower(&self) { st.policy = Some(p); }
    pub fn read(&self) -> Mode { self.mode() }
}
";
    assert_eq!(
        seat_setters(planted),
        (
            vec!["seat".to_string(), "seat_again".to_string()],
            vec!["lower".to_string()]
        )
    );
}
