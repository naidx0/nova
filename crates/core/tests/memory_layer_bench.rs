//! The memory layer's cost and quality on one fixed fixture: a store of 60 notes and a thread of 40 turns.
//! `cargo test -p sequence-core --test core_suite memory_layer_bench:: -- --nocapture` prints the numbers in
//! docs/reviews/memory-layer.md.
use sequence_core::context::{pack, pack_turn};
use sequence_core::recall::RecallCursor;
use sequence_core::{AgentEvent, StepKind, StepStatus, Store};

/// (scope, key, body) of the notes a person would keep, each relevant to one or two of [`QUERIES`].
const NOTES: &[(&str, &str, &str)] = &[
    ("workspace", "deploy-target", "Production deploys go through Vercel from the main branch; preview deployments are disabled for this repository."),
    ("workspace", "build-release", "Release builds use cargo build --release -p sequence-daemon, then node scripts/sidecar.mjs copies seqd next to the app."),
    ("workspace", "parser-config", "The config parser in crates/core/src/config.rs rejects unknown keys; add new keys to the KNOWN list before parsing."),
    ("workspace", "parser-errors", "Parser errors must carry the line and column; tests in config_parse.rs check the exact message text."),
    ("personal", "tone", "Answer briefly, lead with the result, no filler or recap."),
    ("workspace", "lint-gate", "Run cargo clippy --workspace --all-targets -- -D warnings before every commit; the hook rejects warnings."),
    ("workspace", "test-fakes", "Tests use the fake binaries in tests/fixtures/fake-bins; never call a real claude or codex CLI."),
    ("workspace", "line-endings", "Core Rust files are stored with CRLF; keep each file's own line endings and check git diff --ignore-cr-at-eol."),
    ("workspace", "footer-layout", "The site footer is a three-column grid on desktop and stacks on phones; links live in site/footer.html."),
    ("workspace", "home-hero", "The home page hero uses the Inter display font at 56px with the blue accent on the call to action."),
    ("team", "db-migrations", "Schema migrations bump SCHEMA_VERSION in store.rs and add a guarded ALTER TABLE step; old rows must stay readable."),
    ("team", "release-notes", "Release notes are drafted from merged PR titles every Friday and posted in the changelog."),
    ("personal", "package-manager", "Use pnpm, not npm, in the app/ui folder; the lockfile is pnpm-lock.yaml."),
    ("workspace", "windows-shell", "On Windows use Git Bash paths with forward slashes; PowerShell 5.1 lacks && chaining."),
    ("workspace", "usage-limits", "Claude usage resets at 8 a.m. EST; benchmarks must stay within the local quota."),
    ("workspace", "memory-budget", "Memory sent with a turn is capped at about 4 KB and pinned notes go first."),
    ("workspace", "approval-modes", "Approvals have three modes: Ask, Auto and Skip; unattended runs are always judged as Ask."),
    ("team", "code-review", "Every change gets two reviewers that did not write it, one for correctness and one for the user seat."),
    ("workspace", "ci-flaky", "The websocket relay test is flaky on CI under load; rerun it once before investigating."),
    ("personal", "commit-author", "Commits are authored as Ana with no co-author trailer; never push to main without asking."),
];

/// Topics of the 40 filler notes (meeting logs): words that overlap the queries only by accident.
const FILLER: &[&str] = &[
    "budget planning",
    "hiring",
    "the offsite",
    "roadmap themes",
    "an office move",
    "the newsletter",
    "a vendor contract",
    "travel policy",
    "onboarding",
    "the staff survey",
];

/// A request and the notes that answer it.
pub const QUERIES: &[(&str, &[&str])] = &[
    (
        "fix the parser so it accepts the new timeout key",
        &["parser-config"],
    ),
    (
        "why does the footer look broken on the home page",
        &["footer-layout", "home-hero"],
    ),
    ("deploy the site to production", &["deploy-target"]),
    ("make a release build of the daemon", &["build-release"]),
    (
        "add a database migration for the new column",
        &["db-migrations"],
    ),
    (
        "which package manager should I use for the ui",
        &["package-manager"],
    ),
    ("clippy is failing on my commit", &["lint-gate"]),
    ("the relay test failed again on CI", &["ci-flaky"]),
    (
        "how do approvals work for unattended runs",
        &["approval-modes"],
    ),
    ("write the release notes for this week", &["release-notes"]),
    (
        "run the tests without calling the real codex cli",
        &["test-fakes"],
    ),
    (
        "git diff shows every line changed in store.rs",
        &["line-endings"],
    ),
    ("when does the claude usage limit reset", &["usage-limits"]),
];

/// 60 notes: the 20 above (the tone note pinned) and 40 meeting logs, written oldest first.
pub fn notes_store() -> Store {
    let s = Store::memory_db().unwrap();
    for i in 0..40 {
        let a = FILLER[i % FILLER.len()];
        let b = FILLER[(i * 3 + 1) % FILLER.len()];
        s.remember(
            "team",
            &format!("log-{i:02}"),
            &format!(
                "Meeting log {i}: discussed {a} and {b} for the quarter, nothing decided yet."
            ),
            "you",
        )
        .unwrap();
    }
    for (scope, key, body) in NOTES {
        s.remember(scope, key, body, "you").unwrap();
    }
    assert!(s.pin_memory("personal", "tone", true).unwrap());
    s
}

fn step(
    kind: StepKind,
    label: &str,
    target: &str,
    status: StepStatus,
    id: &str,
    exit: Option<i32>,
) -> AgentEvent {
    AgentEvent::Step {
        place: None,
        kind,
        label: label.into(),
        target: target.into(),
        status,
        id: Some(id.into()),
        detail: None,
        added: (kind == StepKind::Edit).then_some(12),
        removed: (kind == StepKind::Edit).then_some(4),
        patch: (kind == StepKind::Edit).then(|| "-old line\n+new line\n".repeat(6)),
        exit_code: exit,
        output_hash: None,
        duration_ms: None,
        output: None,
        output_bytes: None,
        tool: None,
        result: None,
    }
}

const THINGS: &[&str] = &[
    "retry loop",
    "config loader",
    "token counter",
    "session cache",
    "error banner",
    "export button",
    "search index",
    "upload queue",
];

/// A thread of `turns` turns as a live Claude turn stores it: the request, streamed deltas around a read, an edit and a
/// test run (every fifth fails), an artifact every third turn, and the done summary.
pub fn thread(s: &Store, turns: usize) -> i64 {
    let t = s.create_thread("fixture", "claude", None).unwrap();
    let ev = |e: AgentEvent| s.record_event(t, "claude", "d1", &e).unwrap();
    for i in 1..=turns {
        let thing = THINGS[i % THINGS.len()];
        let file = format!("crates/core/src/mod{i:02}.rs");
        s.add_message(
            t,
            "user",
            "text",
            &format!("Please look at {file} and rework the {thing} so it handles the empty case. Keep the public API unchanged and run the tests after."),
        )
        .unwrap();
        ev(AgentEvent::Text {
            delta: format!("I'll start by reading {file} to see how the {thing} works today."),
            phase: None,
        });
        let read = format!("r{i}");
        ev(step(
            StepKind::Read,
            "Read",
            &file,
            StepStatus::Running,
            &read,
            None,
        ));
        ev(step(
            StepKind::Read,
            "Read",
            &file,
            StepStatus::Done,
            &read,
            None,
        ));
        for k in 0..8 {
            ev(AgentEvent::Text {
                delta: format!(" The {thing} walks its inputs in order {k} and returns early when a value is missing, which is where the empty case goes wrong; the caller then reads a default that hides the failure."), phase: None });
        }
        let edit = format!("e{i}");
        ev(step(
            StepKind::Edit,
            "Edit",
            &file,
            StepStatus::Running,
            &edit,
            None,
        ));
        ev(step(
            StepKind::Edit,
            "Edit",
            &file,
            StepStatus::Done,
            &edit,
            None,
        ));
        let fail = i % 5 == 0;
        let run = format!("b{i}");
        ev(step(
            StepKind::Term,
            "Bash",
            "cargo test -p sequence-core",
            StepStatus::Running,
            &run,
            None,
        ));
        ev(step(
            StepKind::Term,
            "Bash",
            "cargo test -p sequence-core",
            if fail {
                StepStatus::Failed
            } else {
                StepStatus::Done
            },
            &run,
            Some(if fail { 101 } else { 0 }),
        ));
        if i % 3 == 0 {
            ev(AgentEvent::Artifact {
                artifact_id: None,
                version: None,
                key: String::new(),
                title: format!("notes-{i}.md"),
                path: format!("docs/notes-{i}.md"),
                kind: "file".into(),
                language: "markdown".into(),
                content: "# Notes\n".into(),
            });
        }
        let answer = if fail {
            format!("The {thing} now handles the empty case, but one test still fails in cargo test. The failing case expects the old default; I left it for you to decide.")
        } else {
            format!("The {thing} now handles the empty case and the tests pass. I changed only {file}; the public API is the same.")
        };
        ev(AgentEvent::Text {
            delta: format!("\n\n{answer}"),
            phase: None,
        });
        ev(AgentEvent::Done { summary: answer });
    }
    t
}

/// Bytes of the `<memory>` block and of everything else before the request (the history and its note) in a packed prompt.
fn split(prompt: &str, request: &str) -> (usize, usize) {
    let body = &prompt[..prompt.len() - request.len()];
    let mem = match (body.find("<memory>\n"), body.find("</memory>\n")) {
        (Some(a), Some(b)) => b + "</memory>\n".len() - a,
        _ => 0,
    };
    (mem, body.len() - mem)
}

/// The app's call site at the base (`app/src-tauri/src/lib.rs`, the turn's context): up to 50 recalled notes and the
/// thread's text history packed into 24,000 estimated tokens. It still compiles and runs until the call site moves to
/// [`fresh`]; this branch already holds its memory to 4 KB.
fn today(s: &Store, t: i64, request: &str) -> (usize, usize) {
    let mem: Vec<_> = s
        .recall_for_turn_in(request, 50, None)
        .unwrap()
        .into_iter()
        .map(|(m, _)| m)
        .collect();
    let hist = s.text_messages(t, 4000).unwrap();
    split(&pack(&mem, &hist, request, 24_000).prompt, request)
}

/// What [`today`] measured on this fixture at the base, 6ff2119a5 (`cargo test --test core_suite memory_layer_bench::` there, with
/// the fixture and `today` as they are here).
const BASE_MEMORY: usize = 5_747;
const BASE_HISTORY: usize = 75_355;
/// What the base's recall gave on [`QUERIES`]: relevant notes sent, mean reciprocal rank of the first relevant match,
/// match rows in all, and the match rows of "the" alone.
const BASE_FOUND: usize = 14;
const BASE_MRR: f64 = 1.0;
/// Changed contract (ticket 59, newest wins within the tie band): the floor on the mean reciprocal rank is 0.96, was the
/// base's 1.0. One query of 14 ("clippy is failing on my commit") now ranks the lint note second, behind the newer
/// `commit-author` note whose score is within the tie band of it (measured 0.962 = 13 firsts and one second, over 14
/// queries). All 14 relevant notes are still sent. The eval's 20 literal queries keep MRR 1.000.
const MIN_MRR: f64 = 0.96;
const BASE_MATCH_ROWS: usize = 544;
const BASE_THE_ROWS: usize = 49;

/// The new path for a fresh vendor session: the compacted history, then the turn's memory, then the request.
fn fresh(s: &Store, t: i64, request: &str) -> (String, String, RecallCursor) {
    let (mem, cursor) = s.recall_turn(request, 24_000, None).unwrap().block(None);
    let hist = s.compact_history(t, request, 24_000).unwrap();
    let p = pack_turn(&hist, &mem, request);
    assert_eq!(split(&p, request), (mem.len(), hist.len()));
    (mem, hist, cursor)
}

#[test]
fn memory_and_history_bytes_for_40_turns_and_60_notes() {
    let s = notes_store();
    let t = thread(&s, 40);
    assert_eq!(s.recall("", 1000).unwrap().len(), 60, "fixture: 60 notes");
    let request = "Now add a regression test for the empty case in the session cache.";
    println!(
        "base 6ff2119a5, today's call site: memory {BASE_MEMORY} B, history {BASE_HISTORY} B, total {} B",
        BASE_MEMORY + BASE_HISTORY
    );
    let (mem, hist) = today(&s, t, request);
    println!(
        "this branch, today's call site: memory {mem} B, history {hist} B, total {} B",
        mem + hist
    );
    let (m, h, cursor) = fresh(&s, t, request);
    println!(
        "this branch, new call site, fresh session: memory {} B, history {} B, total {} B",
        m.len(),
        h.len(),
        m.len() + h.len()
    );
    // A session that continues (warm or resumed): no history, and only the notes it has not read. The next request
    // brings in the clippy note; the one after shares only "nothing" with the 40 meeting logs (no noise comes in).
    let next = "Before you commit, run clippy on the session cache change.";
    let noise = "Also cover the session cache when the config loader returns nothing.";
    let (quiet, _) = s
        .recall_turn(noise, 24_000, None)
        .unwrap()
        .block(Some(&cursor));
    let (same, _) = s
        .recall_turn(request, 24_000, None)
        .unwrap()
        .block(Some(&cursor));
    let (delta, _) = s
        .recall_turn(next, 24_000, None)
        .unwrap()
        .block(Some(&cursor));
    println!(
        "this branch, new call site, continuing session: memory {} B for the same request, {} B for {next:?}, {} B for {noise:?}; history 0 B",
        same.len(),
        delta.len(),
        quiet.len()
    );
    println!("--- continuing session memory for the next request ---\n{delta}---");
    println!("--- fresh session history (first 3 and last 8 lines) ---");
    let lines: Vec<&str> = h.lines().collect();
    for l in lines
        .iter()
        .take(3)
        .chain(lines.iter().skip(lines.len() - 8))
    {
        println!("{l}");
    }
    println!("--- fresh session memory ---\n{m}---");
    assert!(m.len() <= 4096 && h.len() <= 16 * 1024);
    assert!(
        mem <= 4096,
        "the old call site's memory is held to 4 KB too"
    );
    assert!(
        (m.len() + h.len()) * 4 < BASE_MEMORY + BASE_HISTORY,
        "a fresh session's context is under a quarter of the base's"
    );
    assert_eq!(
        same, "",
        "an unchanged store and request send nothing again"
    );
    // The next request sends the clippy note and at most one other line, not the block again.
    assert!(delta.contains("/lint-gate: "), "{delta}");
    // The two tags, the notes header (ticket 25) and at most two note lines: it was one line fewer before the header.
    // Changed contract (ticket 574): a note linked to two matched ones by rare words is counted apart, at most one
    // (measured: build-release, via "cargo" from lint-gate and "release" from release-notes).
    let linked: Vec<String> = s
        .recall_candidates(next, 64)
        .unwrap()
        .into_iter()
        .filter(|(_, why)| *why == "linked")
        .map(|(m, _)| format!("/{}: ", m.key))
        .collect();
    let is_linked = |l: &&str| linked.iter().any(|k| l.contains(k.as_str()));
    assert!(
        delta.lines().filter(|l| !is_linked(l)).count() <= 5,
        "{delta}"
    );
    assert!(delta.lines().filter(is_linked).count() <= 1, "{delta}");
    assert!(!quiet.contains("/log-"), "{quiet}");
}

/// Relevant notes sent, the reciprocal rank of the first relevant match, and the match rows, for one query's candidates
/// and the text that was sent.
fn score(
    got: &[(sequence_core::store::MemoryItem, &str)],
    want: &[&str],
    sent: &str,
) -> (usize, f64, usize) {
    let matches: Vec<&str> = got
        .iter()
        .filter(|(_, why)| *why == "match")
        .map(|(m, _)| m.key.as_str())
        .collect();
    let rr = matches
        .iter()
        .position(|k| want.contains(k))
        .map_or(0.0, |p| 1.0 / (p as f64 + 1.0));
    let found = want
        .iter()
        .filter(|k| {
            sent.contains(&format!(" {k}: "))
                || sent.contains(&format!("/{k}: "))
                || sent.contains(&format!("/{k} ("))
        })
        .count();
    (found, rr, matches.len())
}

#[test]
fn recall_quality_on_the_fixture_queries_does_not_regress() {
    let s = notes_store();
    let wanted: usize = QUERIES.iter().map(|(_, w)| w.len()).sum();
    let (mut found, mut rr, mut rows, mut bytes) = (0, 0.0, 0, 0);
    for (q, want) in QUERIES {
        let got = s.recall_candidates(q, 64).unwrap();
        let (block, _) = s.recall_turn(q, 24_000, None).unwrap().block(None);
        let (f, r, n) = score(&got, want, &block);
        println!(
            "new: {q:?}: memory {} B, {n} match rows, first relevant at {}",
            block.len(),
            if r > 0.0 {
                format!("{}", (1.0 / r).round())
            } else {
                "none".into()
            }
        );
        found += f;
        rr += r;
        rows += n;
        bytes += block.len();
    }
    let mrr = rr / QUERIES.len() as f64;
    let the = s
        .recall_candidates("the", 64)
        .unwrap()
        .iter()
        .filter(|(_, w)| *w == "match")
        .count();
    println!(
        "base 6ff2119a5: relevant notes sent {BASE_FOUND}/{wanted}, mean reciprocal rank {BASE_MRR:.3}, match rows {BASE_MATCH_ROWS}, \"the\" {BASE_THE_ROWS} match rows"
    );
    println!(
        "this branch: relevant notes sent {found}/{wanted}, mean reciprocal rank {mrr:.3}, match rows {rows}, \"the\" {the} match rows, memory {} B a query on average",
        bytes / QUERIES.len()
    );
    assert!(found >= BASE_FOUND, "{found} < {BASE_FOUND}");
    assert!(mrr >= MIN_MRR - 1e-9, "{mrr} < {MIN_MRR}");
    assert!(rows < BASE_MATCH_ROWS / 4, "{rows} match rows");
    assert_eq!(the, 0);
}
