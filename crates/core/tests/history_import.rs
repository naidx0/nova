//! 836: past sessions of Claude Code and Codex, read from fake transcripts (tests/fixtures/sessions) laid out in a temp
//! folder, never this computer's own.
use sequence_core::brain::import_claude::LINE_MAX;
use sequence_core::history_import::{
    import_sessions, import_sessions_with, read_session, scan, session_count, session_files,
    Imported, Never, Session, FILE_MAX, PEEK_MAX, TOTAL_MAX,
};
use sequence_core::proof::{redact_secrets, REDACTED};
use sequence_core::setup_import::apply::{home_var, source_root};
use sequence_core::setup_import::Source;
use sequence_core::Store;
use serde_json::json;
use std::path::{Path, PathBuf};

const CLAUDE_ID: &str = "0b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f";
const CODEX_ID: &str = "5f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f";

fn ms(t: &str) -> i64 {
    t.parse::<jiff::Timestamp>().unwrap().as_millisecond()
}

fn fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions")
        .join(name);
    std::fs::read_to_string(p).unwrap()
}

fn temp(tag: &str) -> tempfile::TempDir {
    let prefix = format!("seq-history-{tag}-");
    tempfile::Builder::new().prefix(&prefix).tempdir().unwrap()
}

fn put(root: &Path, rel: &str, text: &str) -> PathBuf {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, text).unwrap();
    p
}

fn claude_at(root: &Path, id: &str, text: &str) -> PathBuf {
    put(root, &format!("projects/-Users-sam-app/{id}.jsonl"), text)
}

fn codex_at(root: &Path, id: &str, text: &str) -> PathBuf {
    put(
        root,
        &format!("sessions/2026/03/05/rollout-2026-03-05T09-00-00-{id}.jsonl"),
        text,
    )
}

fn says(s: &Session) -> Vec<(&str, &str)> {
    s.lines.iter().map(|l| (l.role, l.text.as_str())).collect()
}

#[test]
fn a_claude_session_brings_its_title_and_turns_never_tools_or_harness_text() {
    let root = temp("claude");
    let root = root.path();
    let path = claude_at(root, CLAUDE_ID, &fixture("claude-session.jsonl"));
    let s = read_session(Source::Claude, &path)
        .unwrap()
        .expect("a session");
    assert_eq!(s.key, format!("claude:{CLAUDE_ID}"));
    assert_eq!(
        s.title, "Login redirect loop",
        "the CLI's own title beats the older summary"
    );
    assert_eq!(s.at, ms("2026-03-04T10:00:00.000Z"));
    assert_eq!(
        says(&s),
        [
            ("user", "Why does the login page loop?"),
            ("agent", "The redirect sends you back to /login."),
            (
                "user",
                "Fixed it, thanks. The db password=[redacted] stays local."
            ),
            ("agent", "Good."),
        ],
        "text only: no tool call, tool result, thinking, /clear or system reminder"
    );
    assert_eq!(s.lines[2].at, ms("2026-03-04T10:01:00.000Z"));

    // A /rename wins over every other title; with no title at all, the first thing the person asked.
    let renamed = format!(
        "{}{}\n",
        fixture("claude-session.jsonl"),
        json!({"type": "custom-title", "customTitle": "Auth fix", "sessionId": CLAUDE_ID})
    );
    let path = claude_at(root, CLAUDE_ID, &renamed);
    assert_eq!(
        read_session(Source::Claude, &path).unwrap().unwrap().title,
        "Auth fix"
    );
    let untitled: String = fixture("claude-session.jsonl")
        .lines()
        .filter(|l| !l.contains("\"summary\"") && !l.contains("ai-title"))
        .map(|l| format!("{l}\n"))
        .collect();
    let path = claude_at(root, CLAUDE_ID, &untitled);
    assert_eq!(
        read_session(Source::Claude, &path).unwrap().unwrap().title,
        "Why does the login page loop?"
    );
}

/// #867: a fixture holding the person's prompt, the main agent's reply and one record nobody of those two wrote. Only
/// the person's prompt is labelled theirs and only the main agent's reply the agent's (the control); the other is left out.
fn only_the_person_and_the_main_agent(name: &str, other: &str) {
    let root = temp("who");
    let path = claude_at(root.path(), CLAUDE_ID, &fixture(name));
    let s = read_session(Source::Claude, &path).unwrap().unwrap();
    assert_eq!(
        says(&s),
        [
            ("user", "Why does the login page loop?"),
            ("agent", "The redirect sends you back to /login."),
        ],
        "{name}: {other} reached the thread"
    );
}

#[test]
fn a_prompt_an_sdk_program_wrote_is_not_the_persons() {
    only_the_person_and_the_main_agent("claude-prompt-sdk.jsonl", "an SDK prompt");
}

#[test]
fn a_prompt_the_cli_wrote_is_not_the_persons() {
    only_the_person_and_the_main_agent("claude-prompt-system.jsonl", "a system prompt");
}

#[test]
fn a_block_prompt_with_no_turn_origin_is_not_the_persons() {
    only_the_person_and_the_main_agent("claude-prompt-blocks.jsonl", "a block prompt");
}

#[test]
fn a_sub_agents_reply_is_not_the_main_agents() {
    only_the_person_and_the_main_agent("claude-sidechain-reply.jsonl", "a sidechain reply");
}

/// #937: an older Claude Code stored a prompt typed with a pasted image as text and image blocks with no `turnOrigin`;
/// with `promptSource` absent or "user" it is the person's, their typed text kept and the image only marked.
#[test]
fn a_prompt_typed_with_a_pasted_image_on_an_older_cli_is_the_persons() {
    let root = temp("image");
    let path = claude_at(
        root.path(),
        CLAUDE_ID,
        &fixture("claude-prompt-image.jsonl"),
    );
    let s = read_session(Source::Claude, &path).unwrap().unwrap();
    assert_eq!(
        says(&s),
        [
            ("user", "Why does the login page loop?\n\n[image]"),
            ("user", "It happens right after sign in.\n\n[image]"),
            ("agent", "The redirect sends you back to /login."),
        ]
    );
    assert_eq!(s.title, "Why does the login page loop?");
}

/// #937: the same text and image shape stays out when anything says it is not the person's.
#[test]
fn an_image_prompt_from_an_sdk_a_hook_a_tool_or_a_sub_agent_is_not_the_persons() {
    for (name, other) in [
        ("claude-prompt-image-sdk.jsonl", "an SDK image prompt"),
        ("claude-prompt-image-meta.jsonl", "an isMeta image prompt"),
        (
            "claude-prompt-image-tool.jsonl",
            "a tool result with an image",
        ),
        (
            "claude-prompt-image-sidechain.jsonl",
            "a sub-agent's image prompt",
        ),
    ] {
        only_the_person_and_the_main_agent(name, other);
    }
}

#[test]
fn a_codex_rollout_brings_its_meta_and_messages_never_tool_calls_or_context() {
    let root = temp("codex");
    let root = root.path();
    let path = codex_at(root, CODEX_ID, &fixture("codex-rollout.jsonl"));
    let s = read_session(Source::Codex, &path)
        .unwrap()
        .expect("a session");
    assert_eq!(
        s.key,
        format!("codex:rollout-2026-03-05T09-00-00-{CODEX_ID}")
    );
    assert_eq!(
        s.title, "Add a health check endpoint",
        "the first line of the first thing asked"
    );
    assert_eq!(s.at, ms("2026-03-05T09:00:00.000Z"));
    assert_eq!(
        says(&s),
        [
            ("user", "Add a health check endpoint\nwith a test"),
            ("agent", "Added GET /health and its test.")
        ]
    );
    // An older CLI's environment message, sent as a `user_message` with a kind, is not the person's.
    let older = format!(
        "{}{}\n",
        fixture("codex-rollout.jsonl"),
        json!({"timestamp": "2026-03-05T09:01:00.000Z", "type": "event_msg", "payload": {"type": "user_message", "message": "<environment_context/>", "kind": "environment_context"}})
    );
    let path = codex_at(root, CODEX_ID, &older);
    assert_eq!(
        read_session(Source::Codex, &path)
            .unwrap()
            .unwrap()
            .lines
            .len(),
        2
    );
}

/// Security: only session transcripts by their documented names and depth are listed; credential and token files, other
/// JSONL files, sub-agent transcripts, compressed rollouts and links are not, so they are never opened.
#[test]
fn only_session_transcripts_are_listed_never_a_credential_file_or_a_link() {
    let (claude, codex) = (temp("allow-claude"), temp("allow-codex"));
    let (claude, codex) = (claude.path(), codex.path());
    let sentinel = "SENTINEL-NEVER-READ";
    let (sub, flat) = (
        format!("projects/p/subagents/{CLAUDE_ID}.jsonl"),
        format!("projects/{CLAUDE_ID}.jsonl"),
    );
    let line = |who: &str| {
        json!({"type": "user", "message": {"content": format!("{who} {sentinel}")}}).to_string()
    };
    for (root, rel) in [
        (claude, ".credentials.json"),
        (claude, "projects/p/.credentials.json"),
        (claude, "projects/p/auth.jsonl"),
        (claude, "projects/p/agent-1a2b3c4d.jsonl"),
        (claude, sub.as_str()),
        (claude, flat.as_str()),
        (claude, "history.jsonl"),
        (codex, "auth.json"),
        (codex, "history.jsonl"),
        (codex, "sessions/rollout-2026-03-05T09-00-00-x.jsonl"),
        (
            codex,
            "sessions/2026/3/05/rollout-2026-03-05T09-00-00-x.jsonl",
        ),
        (
            codex,
            "sessions/2026/03/05/rollout-2026-03-05T09-00-00-x.jsonl.zst",
        ),
        (codex, "sessions/2026/03/05/auth.json"),
        (codex, "sessions/2026/03/05/notes.jsonl"),
        (
            codex,
            "archived_sessions/rollout-2026-03-05T09-00-00-x.jsonl",
        ),
    ] {
        put(root, rel, &line(rel));
    }
    let good_claude = claude_at(claude, CLAUDE_ID, &fixture("claude-session.jsonl"));
    let good_codex = codex_at(codex, CODEX_ID, &fixture("codex-rollout.jsonl"));
    #[cfg(unix)]
    {
        let linked = "1b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f";
        std::os::unix::fs::symlink(
            claude.join(".credentials.json"),
            claude.join(format!("projects/p/{linked}.jsonl")),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            codex.join("auth.json"),
            codex.join("sessions/2026/03/05/rollout-link.jsonl"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            claude.join("projects/p"),
            claude.join("projects/linked-folder"),
        )
        .unwrap();
    }
    assert_eq!(session_files(Source::Claude, claude), [good_claude]);
    assert_eq!(session_files(Source::Codex, codex), [good_codex]);
    for (source, root) in [(Source::Claude, claude), (Source::Codex, codex)] {
        let mut seen = vec![];
        scan(source, root, TOTAL_MAX, |i, n, s| seen.push((i, n, s)));
        let read = seen
            .iter()
            .filter(|(_, _, s)| matches!(s, Ok(Some(_))))
            .count();
        assert_eq!((seen.len(), read), (1, 1));
        let seen = format!("{seen:?}");
        assert!(
            !seen.contains(sentinel),
            "nothing from a file outside the allowlist: {seen}"
        );
    }
}

#[test]
fn malformed_oversized_and_unknown_files_are_skipped_and_counted_with_progress() {
    let (claude, codex) = (temp("skip-claude"), temp("skip-codex"));
    let (claude, codex) = (claude.path(), codex.path());
    claude_at(claude, CLAUDE_ID, &fixture("claude-session.jsonl"));
    claude_at(
        claude,
        "2b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f",
        "not json\n{broken\n",
    );
    let big = claude_at(claude, "3b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f", "");
    std::fs::File::options()
        .write(true)
        .open(&big)
        .unwrap()
        .set_len(FILE_MAX + 1)
        .unwrap();
    let nova =
        json!({"type": "user", "cwd": "/tmp/seq-abc", "message": {"content": "Nova's own run"}});
    claude_at(
        claude,
        "4b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f",
        &format!("{nova}\n"),
    );
    assert_eq!(
        read_session(Source::Claude, &big),
        Err("not_a_file_or_too_large")
    );
    let mut heard = vec![];
    scan(Source::Claude, claude, TOTAL_MAX, |i, n, s| {
        heard.push((i, n, s.map(|s| s.is_some())))
    });
    assert_eq!(
        heard,
        [
            (1, 4, Ok(true)),
            (2, 4, Err("malformed")),
            (3, 4, Err("not_a_file_or_too_large")),
            (4, 4, Ok(false))
        ],
        "each file is heard as it is read: a session, malformed, too large, Nova's own run"
    );

    // Codex: the documented shape only. An older rollout without `type` lines, or one whose first line is not the
    // session's meta, is skipped; a session nobody spoke in brings nothing.
    let legacy = json!({"id": CODEX_ID, "timestamp": "2025-05-01T09:00:00Z", "instructions": null})
        .to_string();
    let p = codex_at(codex, "legacy", &format!("{legacy}\n"));
    assert_eq!(read_session(Source::Codex, &p), Err("unknown_shape"));
    let quiet = fixture("codex-rollout.jsonl")
        .lines()
        .next()
        .unwrap()
        .to_string();
    let p = codex_at(codex, "quiet", &format!("{quiet}\n"));
    assert_eq!(read_session(Source::Codex, &p), Ok(None));
    let headless: String = fixture("codex-rollout.jsonl")
        .lines()
        .skip(1)
        .map(|l| format!("{l}\n"))
        .collect();
    let p = codex_at(codex, "headless", &headless);
    assert_eq!(read_session(Source::Codex, &p), Err("unknown_shape"));
}

#[test]
fn a_scan_reads_no_more_than_its_total() {
    let root = temp("total");
    let root = root.path();
    let one = fixture("claude-session.jsonl");
    for k in 1..=3 {
        claude_at(
            root,
            &format!("{k}b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f"),
            &one,
        );
    }
    let mut heard = vec![];
    scan(Source::Claude, root, 2 * one.len() as u64, |_, _, s| {
        heard.push(s.map(|s| s.is_some()))
    });
    assert_eq!(heard, [Ok(true), Ok(true), Err("total")]);
}

/// An obviously fake credential for a test, built at run time so no literal looks like one.
fn fake(tag: &str) -> String {
    format!("FAKE-not-a-token-{tag}")
}

/// The secret shapes agent-sync redacts, plus Authorization headers and `password=` values: none survives in a title
/// or a turn, and a key that straddles the title's cut is still found whole.
#[test]
fn each_secret_shape_is_redacted_in_imported_titles_and_turns() {
    let pem = format!(
        "-----BEGIN RSA PRIVATE KEY-----\n{}\n-----END RSA PRIVATE KEY-----",
        "MIIEowIBAAKCAQEA".repeat(3)
    );
    let cases = [
        (
            "anthropic key",
            format!("sk-ant-api03-{}", "a1B2".repeat(6)),
            None,
        ),
        (
            "openai project key",
            format!("sk-proj-{}", "Ab3d".repeat(8)),
            None,
        ),
        ("openai key", format!("sk-{}", "Zz9y".repeat(8)), None),
        ("github token", format!("ghp_{}", "A1b2".repeat(9)), None),
        (
            "github fine-grained token",
            format!("github_pat_{}", "11AB".repeat(8)),
            None,
        ),
        (
            "aws access key",
            format!("AKIA{}", "ABCDEFGH23456789"),
            None,
        ),
        ("slack token", format!("xoxb-{}", "1234-5678-abcd"), None),
        (
            "hugging face token",
            format!("hf_{}", "aB3d".repeat(9)),
            None,
        ),
        ("google api key", format!("AIza{}A", "Sy".repeat(17)), None),
        (
            "jwt",
            format!(
                "eyJ{}.eyJ{}.{}",
                "hbGciOiJIUzI1", "zdWIiOiIxMjM0", "SflKxwRJSMeKKF2QT4fwpM"
            ),
            None,
        ),
        ("private key", pem.clone(), Some("MIIEowIBAAKCAQEA")),
        (
            "authorization bearer",
            format!("Authorization: Bearer {}", fake("bearer")),
            Some("FAKE-not-a-token-bearer"),
        ),
        (
            "authorization basic json",
            format!("\"Authorization\": \"Basic {}\"", fake("basic")),
            Some("FAKE-not-a-token-basic"),
        ),
        (
            "password value",
            "password=hunter2hunter2".into(),
            Some("hunter2hunter2"),
        ),
    ];
    let root = temp("secrets");
    let root = root.path();
    for (name, secret, part) in cases {
        let hidden = part.unwrap_or(&secret);
        let records = [
            json!({"type": "user", "timestamp": "2026-03-04T10:00:00Z", "message": {"content": format!("deploy with {secret} now")}}),
            json!({"type": "assistant", "message": {"content": [{"type": "text", "text": format!("Used {secret}.")}]}}),
            json!({"type": "custom-title", "customTitle": format!("{} {secret}", "x".repeat(70))}),
        ];
        let text: String = records.iter().map(|r| format!("{r}\n")).collect();
        let s = read_session(Source::Claude, &claude_at(root, CLAUDE_ID, &text))
            .unwrap()
            .unwrap();
        let all = format!("{} {:?}", s.title, s.lines);
        assert!(!all.contains(hidden), "{name}: {all}");
        assert!(
            s.lines
                .iter()
                .all(|l| l.text.contains(sequence_core::proof::REDACTED)),
            "{name}: {all}"
        );
        if part.is_none() {
            assert!(
                !s.title.contains(&secret[..secret.len().min(6)]),
                "{name}: the cut title keeps no head of it: {}",
                s.title
            );
        }
    }
}

// ---------- Round 3: credential-file hardening ----------

#[cfg(unix)]
const SENTINEL: &str = "CRED-SENTINEL-7781";

fn claude_line(cwd: &str, text: &str) -> String {
    let rec = json!({"type": "user", "cwd": cwd, "timestamp": "2026-03-04T10:00:00Z", "message": {"content": text}});
    format!("{rec}\n")
}

fn codex_lines(cwd: &str, text: &str) -> String {
    format!(
        "{}\n{}\n",
        json!({"timestamp": "2026-03-05T09:00:00Z", "type": "session_meta", "payload": {"id": "x", "cwd": cwd}}),
        json!({"timestamp": "2026-03-05T09:00:01Z", "type": "event_msg", "payload": {"type": "user_message", "message": text}})
    )
}

#[cfg(unix)]
fn heard(source: Source, root: &Path) -> String {
    let mut got = vec![];
    scan(source, root, TOTAL_MAX, |i, n, s| {
        got.push(format!("{i}/{n} {s:?}"))
    });
    got.join("\n")
}

/// a1: a hard link to Claude Code's credential file, named like a session, has a regular file's metadata;
/// the opened file's own link count refuses it, so its contents never reach a session.
#[cfg(unix)]
#[test]
fn a_hard_link_to_claudes_credential_file_named_as_a_session_is_never_read() {
    let root = temp("hardlink-claude");
    let root = root.path();
    let cred = put(
        root,
        ".credentials.json",
        &claude_line("/Users/sam/app", SENTINEL),
    );
    std::fs::create_dir_all(root.join("projects/p")).unwrap();
    let named = root.join(format!("projects/p/{CLAUDE_ID}.jsonl"));
    std::fs::hard_link(&cred, &named).unwrap();
    let got = heard(Source::Claude, root);
    assert!(
        !got.contains(SENTINEL),
        "the credential file was read:\n{got}"
    );
    assert_eq!(read_session(Source::Claude, &named), Err("link"));
    let never = Never::for_home(root, root);
    assert_eq!(
        never.read_project_session(Source::Claude, root, &named, false, |_| panic!()),
        Err("link")
    );
}

/// a2: the same for Codex's `auth.json` named as a rollout.
#[cfg(unix)]
#[test]
fn a_hard_link_to_codexs_auth_file_named_as_a_rollout_is_never_read() {
    let root = temp("hardlink-codex");
    let root = root.path();
    let cred = put(root, "auth.json", &codex_lines("/Users/sam/api", SENTINEL));
    std::fs::create_dir_all(root.join("sessions/2026/03/05")).unwrap();
    std::fs::hard_link(&cred, root.join("sessions/2026/03/05/rollout-x.jsonl")).unwrap();
    let got = heard(Source::Codex, root);
    assert!(!got.contains(SENTINEL), "auth.json was read:\n{got}");
    let never = Never::for_home(root, root);
    let named = root.join("sessions/2026/03/05/rollout-x.jsonl");
    assert_eq!(
        never.read_project_session(Source::Codex, root, &named, true, |_| panic!()),
        Err("link")
    );
}

/// a5: another process swaps the session for a link to the credential file while it is read. The open
/// itself refuses a link (O_NOFOLLOW) and the opened file's own metadata is checked, so there is no window between a
/// check and the open: no timing can read the credential file. Bounded to 2 s (and the first hit): on broken code a
/// shorter run can only find fewer hits, and on fixed code the result does not depend on timing, so it cannot flake.
#[cfg(unix)]
#[test]
fn a_session_swapped_for_a_link_while_it_is_read_never_opens_the_credential_file() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    let dir = temp("swap");
    let root = dir.path().to_path_buf();
    let cred = put(
        &root,
        ".credentials.json",
        &claude_line("/Users/sam/app", SENTINEL),
    );
    let target = claude_at(&root, CLAUDE_ID, &claude_line("/Users/sam/app", "benign"));
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let (halt, folder, at) = (
        stop.clone(),
        target.parent().unwrap().to_path_buf(),
        target.clone(),
    );
    let swapper = std::thread::spawn(move || {
        let (plain, link) = (folder.join("tmp-plain"), folder.join("tmp-link"));
        let mut swaps = 0u64;
        while !halt.load(Ordering::Relaxed) {
            std::fs::write(&plain, claude_line("/Users/sam/app", "benign")).unwrap();
            std::fs::rename(&plain, &at).unwrap();
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&cred, &link).unwrap();
            std::fs::rename(&link, &at).unwrap();
            swaps += 1;
        }
        swaps
    });
    let (mut hits, mut tries, start) = (0, 0, Instant::now());
    while hits == 0 && start.elapsed() < Duration::from_secs(2) {
        tries += 1;
        if let Ok(Some(s)) = read_session(Source::Claude, &target) {
            hits += usize::from(format!("{s:?}").contains(SENTINEL));
        }
    }
    stop.store(true, Ordering::Relaxed);
    let swaps = swapper.join().unwrap();
    assert_eq!(hits, 0, "the credential file was read through a swapped link {hits} times in {tries} reads ({swaps} swaps)");
    // The swapper's last step leaves a link in the session's place: refused, and said to be a link.
    assert_eq!(read_session(Source::Claude, &target), Err("link"));
}

/// A FIFO named like a session never blocks the read: the open does not wait for a writer, and the opened file is not a
/// regular file, so it is refused (a swap to a FIFO would otherwise hang the import).
#[cfg(unix)]
#[test]
fn a_fifo_named_as_a_session_is_refused_at_once() {
    let root = temp("fifo");
    // read_session walks up three levels to the Claude root. Keep that walk inside the fixture
    // so a symlink above it (macOS /tmp) cannot mask the FIFO refusal.
    let project = root.path().join("projects/-Users-sam-app");
    std::fs::create_dir_all(&project).unwrap();
    let fifo = project.join(format!("{CLAUDE_ID}.jsonl"));
    let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(read_session(Source::Claude, &fifo)).unwrap());
    let got = rx.recv_timeout(std::time::Duration::from_secs(5));
    assert_eq!(got, Ok(Err("not_a_file_or_too_large")));
}

/// A line longer than brain's `LINE_MAX` is skipped without being held whole and counted; the lines around it are read.
/// A file whose only line is too long says so.
#[test]
fn a_line_longer_than_line_max_is_skipped_unread_and_counted() {
    let root = temp("long-line");
    let root = root.path();
    let huge = claude_line("/Users/sam/app", &"x".repeat(LINE_MAX));
    let text = format!(
        "{huge}{}",
        claude_line("/Users/sam/app", "after the long line")
    );
    let s = read_session(Source::Claude, &claude_at(root, CLAUDE_ID, &text))
        .unwrap()
        .unwrap();
    let texts: Vec<&str> = s
        .lines
        .iter()
        .map(|l| &l.text[..l.text.len().min(40)])
        .collect();
    assert_eq!((texts, s.long_lines), (vec!["after the long line"], 1));
    let p = claude_at(root, CLAUDE_ID, &huge);
    assert_eq!(read_session(Source::Claude, &p), Err("line_too_long"));
}

/// Claude Code's project folder for a run: its folder with every character but a letter or digit written `-`.
fn project_folder(cwd: &str) -> String {
    cwd.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// Nova's own runs (its naming runs in `<temp>/sequence-title`, its `seq-*` run folders in the
/// system temp folder) bring nothing and are not counted; a person's own `~/tmp/seq-notes` session is theirs.
#[test]
fn novas_own_runs_are_neither_read_nor_counted_a_persons_tmp_folder_is() {
    let root = temp("nova");
    let root = root.path();
    let tmp = std::env::temp_dir();
    let real = tmp.canonicalize().unwrap();
    let ours = [
        tmp.join("sequence-title"),
        real.join("sequence-title"),
        tmp.join("seq-run-1"),
        PathBuf::from("/tmp/seq-abc"),
        PathBuf::from("/private/tmp/seq-abc"),
        PathBuf::from(r"C:\Users\x\AppData\Local\Temp\seq-run-12"),
    ];
    let theirs = [
        PathBuf::from("/Users/sam/tmp/seq-notes"),
        tmp.join("notes"),
        PathBuf::from("/Users/sam/sequence-title"),
    ];
    let mut kept = vec![];
    for (k, cwd) in ours.iter().chain(&theirs).enumerate() {
        let cwd = cwd.to_string_lossy();
        let rel = format!(
            "projects/{}/{k}b6f4c2e-1a2b-4c3d-8e9f-0a1b2c3d4e5f.jsonl",
            project_folder(&cwd)
        );
        let p = put(root, &rel, &claude_line(&cwd, "hello"));
        let got = read_session(Source::Claude, &p).unwrap();
        assert_eq!(got.is_some(), k >= ours.len(), "{cwd}: {got:?}");
        if k >= ours.len() {
            kept.push(p);
        }
    }
    kept.sort();
    assert_eq!(
        session_files(Source::Claude, root),
        kept,
        "the count leaves Nova's runs out"
    );
    let codex = temp("nova-codex");
    let naming = tmp.join("sequence-title");
    let p = codex_at(
        codex.path(),
        "naming",
        &codex_lines(&naming.to_string_lossy(), "Name this chat"),
    );
    assert_eq!(read_session(Source::Codex, &p), Ok(None));
    let p = codex_at(
        codex.path(),
        "notes",
        &codex_lines("/Users/sam/tmp/seq-notes", "hello"),
    );
    assert!(read_session(Source::Codex, &p).unwrap().is_some());
}

// One test per secret shape. Values are built at run time so no literal looks like a credential.

fn token() -> String {
    "abcDEF123456".repeat(2)
}

fn hides(text: &str, hidden: &[&str]) {
    let got = redact_secrets(text);
    for h in hidden {
        assert!(!got.contains(h), "{h:?} survives in {got:?}");
    }
    assert!(got.contains(REDACTED), "{got:?}");
}

macro_rules! redacts {
    ($($name:ident: $text:expr;)*) => {$(
        #[test]
        fn $name() {
            hides(&$text, &[&token()]);
        }
    )*};
}

redacts! {
    an_authorization_bearer_after_a_tab_is_redacted: format!("Authorization: Bearer\t{}", token());
    an_authorization_bearer_after_two_spaces_is_redacted: format!("Authorization: Bearer  {}", token());
    an_aws_secret_access_key_in_json_is_redacted: format!("{{\"SecretAccessKey\": \"{}\"}}", token());
    an_aws_session_token_in_json_is_redacted: format!("{{\"SessionToken\": \"{}\"}}", token());
    a_camel_case_access_token_is_redacted: format!("{{\"accessToken\": \"{}\"}}", token());
    a_camel_case_refresh_token_is_redacted: format!("{{\"refreshToken\": \"{}\"}}", token());
    a_camel_case_api_key_is_redacted: format!("{{\"apiKey\": \"{}\"}}", token());
    a_camel_case_client_secret_is_redacted: format!("{{\"clientSecret\": \"{}\"}}", token());
}

#[test]
fn an_aws_temporary_key_id_is_redacted() {
    let id = format!("ASIA{}", "ABCDEFGH23456789");
    hides(&format!("key {id} end"), &["ABCDEFGH23456789"]);
}

#[test]
fn a_private_key_with_no_end_line_is_redacted_to_the_end_of_the_text() {
    let body = format!("b3BlbnNz{}", token());
    let text = format!(
        "-----BEGIN OPENSSH PRIVATE KEY-----\n{body}\nand the rest {}",
        token()
    );
    hides(&text, &[&body, "the rest"]);
}

#[test]
fn a_pgp_private_key_block_is_redacted() {
    let body = format!("lQOYBF0{}", token());
    hides(
        &format!(
            "-----BEGIN PGP PRIVATE KEY BLOCK-----\n{body}\n-----END PGP PRIVATE KEY BLOCK-----"
        ),
        &[&body],
    );
}

#[test]
fn every_value_of_a_cookie_header_is_redacted() {
    let (a, b) = (format!("A{}", token()), format!("B{}", token()));
    hides(&format!("Cookie: session={a}; csrftoken={b}"), &[&a, &b]);
}

/// A Hugging Face token is `hf_` and 34 letters (gitleaks `huggingface-access-token`, TruffleHog's huggingface
/// detector): redacted from that length on; one shorter is not a token.
#[test]
fn a_hugging_face_token_is_redacted_from_its_real_length() {
    let body = |n: usize| "aBcDeFgHiJ".repeat(4)[..n].to_string();
    hides(&format!("use hf_{} now", body(34)), &[&body(34)]);
    let short = format!("use hf_{} now", body(33));
    assert_eq!(redact_secrets(&short), short);
}

// ---------- Round 4: credential-file races ----------

/// r13: the session name is a hard link to the credential file when it is opened, and another process
/// renames a plain file over it before the check, so the opened file has one name again (its own). The check refuses a
/// credential file by its id and re-reads the path and the fd, so no timing reads it: 0 hits. Bounded to 3 s and the
/// first hit; on fixed code the result does not depend on timing, so the bound cannot make it flaky.
#[cfg(unix)]
#[test]
fn a_hard_link_to_the_credential_file_replaced_between_open_and_check_is_never_read() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};
    let dir = temp("r13");
    let root = dir.path().to_path_buf();
    let cred = put(
        &root,
        ".credentials.json",
        &claude_line("/Users/sam/app", SENTINEL),
    );
    let at = claude_at(&root, CLAUDE_ID, &claude_line("/Users/sam/app", "benign"));
    let stop = std::sync::Arc::new(AtomicBool::new(false));
    let (halt, c2, a2) = (stop.clone(), cred.clone(), at.clone());
    let swapper = std::thread::spawn(move || {
        let folder = a2.parent().unwrap().to_path_buf();
        let (link, plain) = (folder.join("tmp-link"), folder.join("tmp-plain"));
        let mut swaps = 0u64;
        while !halt.load(Ordering::Relaxed) {
            let _ = std::fs::remove_file(&link);
            std::fs::hard_link(&c2, &link).unwrap();
            std::fs::rename(&link, &a2).unwrap();
            std::fs::write(&plain, claude_line("/Users/sam/app", "benign")).unwrap();
            std::fs::rename(&plain, &a2).unwrap();
            swaps += 1;
        }
        swaps
    });
    let (mut hits, mut reads, start) = (0, 0, Instant::now());
    let never = Never::for_home(&root, &root);
    while hits == 0 && start.elapsed() < Duration::from_secs(3) {
        reads += 1;
        if let Ok(Some(s)) = read_session(Source::Claude, &at) {
            hits += usize::from(format!("{s:?}").contains(SENTINEL));
        }
        if let Ok(Some(s)) =
            never.read_project_session(Source::Claude, &root, &at, reads & 1 == 0, |_| {})
        {
            hits += usize::from(format!("{s:?}").contains(SENTINEL));
        }
    }
    stop.store(true, Ordering::Relaxed);
    let swaps = swapper.join().unwrap();
    assert!(
        cred.exists(),
        "the credential file kept its own name throughout"
    );
    assert_eq!(
        hits, 0,
        "the credential file was read {hits} times in {reads} reads ({swaps} swaps)"
    );
}

// ---------- 868 and 870 ----------

/// 868: Claude Code's folder is the one `$CLAUDE_CONFIG_DIR` names, as Codex's is `$CODEX_HOME`'s; without one it is the
/// home's own. The folders are handed in (a temp one here), so no test reads this process's environment.
#[test]
fn a_moved_claude_folder_is_the_one_counted_as_a_moved_codex_folder_is() {
    let (home, moved) = (temp("home"), temp("moved"));
    claude_at(moved.path(), CLAUDE_ID, &fixture("claude-session.jsonl"));
    codex_at(moved.path(), CODEX_ID, &fixture("codex-rollout.jsonl"));
    assert_eq!(
        (home_var(Source::Claude), home_var(Source::Codex)),
        ("CLAUDE_CONFIG_DIR", "CODEX_HOME")
    );
    for (source, dir) in [(Source::Claude, ".claude"), (Source::Codex, ".codex")] {
        assert_eq!(
            source_root(source, home.path(), None),
            home.path().join(dir)
        );
        let root = source_root(source, home.path(), Some(moved.path()));
        assert_eq!(root, moved.path(), "{source:?}");
        assert_eq!(session_count(source, &root), 1, "{source:?}");
        let unmoved = source_root(source, home.path(), None);
        assert_eq!(session_count(source, &unmoved), 0, "{source:?}");
    }
}

/// 870: a rollout's name carries no folder, so Codex's count reads each rollout's first line (its `session_meta`, at
/// most `PEEK_MAX` bytes) and leaves Nova's own naming runs out, as the import does. A first line it cannot judge (longer
/// than the bound, or not a `session_meta`) stays counted.
#[test]
fn codexs_count_leaves_novas_own_runs_out() {
    let root = temp("count");
    let naming = std::env::temp_dir().join("sequence-title");
    let id = |n: u8| format!("{n}f0c9a1e-2b3c-4d5e-8f90-1a2b3c4d5e6f");
    codex_at(root.path(), &id(1), &fixture("codex-rollout.jsonl"));
    codex_at(root.path(), &id(2), &codex_lines("/Users/sam/api", "mine"));
    codex_at(
        root.path(),
        &id(3),
        &codex_lines(&naming.to_string_lossy(), "Name this chat"),
    );
    assert_eq!(session_files(Source::Codex, root.path()).len(), 3);
    assert_eq!(session_count(Source::Codex, root.path()), 2);
    let long = json!({"type": "session_meta", "payload": {"id": "x", "instructions": "i".repeat(PEEK_MAX as usize), "cwd": naming}});
    codex_at(root.path(), &id(4), &format!("{long}\n"));
    codex_at(root.path(), &id(5), "not json\n");
    assert_eq!(session_count(Source::Codex, root.path()), 4);
}

const CLAUDE_B: &str = "1c7a5d3f-2b3c-4d5e-9fa0-1b2c3d4e5f60";

/// A second Claude Code session with no title of its own: one prompt (with `extra` in it) and one reply.
fn second_claude(extra: &str) -> String {
    let user = json!({"type": "user", "cwd": "/Users/sam/app", "timestamp": "2026-02-01T08:00:00.000Z",
        "message": {"role": "user", "content": format!("Ship the release notes{extra}")}});
    let agent = json!({"type": "assistant", "cwd": "/Users/sam/app", "timestamp": "2026-02-01T08:00:09.000Z",
        "message": {"role": "assistant", "content": [{"type": "text", "text": "Shipped."}]}});
    format!("{user}\n{agent}\n")
}

/// A fake home in a temp folder: both agents' folders with their three sessions, and a store of the test's own.
fn imported_home(tag: &str) -> (tempfile::TempDir, PathBuf, PathBuf, Store) {
    let home = temp(tag);
    let (claude, codex) = (home.path().join(".claude"), home.path().join(".codex"));
    claude_at(&claude, CLAUDE_ID, &fixture("claude-session.jsonl"));
    claude_at(&claude, CLAUDE_B, &second_claude(""));
    codex_at(&codex, CODEX_ID, &fixture("codex-rollout.jsonl"));
    let store = Store::open(home.path().join("sequence.db")).unwrap();
    (home, claude, codex, store)
}

fn did(added: usize, skipped_existing: usize, failed: usize) -> Imported {
    Imported {
        added,
        skipped_existing,
        failed,
    }
}

/// The stored messages of a thread as (role, kind, body, time).
fn stored(s: &Store, thread: i64) -> Vec<(String, String, String, i64)> {
    let all = s.messages(thread, 0, 1000).unwrap();
    all.into_iter()
        .map(|m| (m.role, m.kind, m.body, m.created_at))
        .collect()
}

/// 836 slice 2: three fake sessions (two Claude Code, one Codex) come in as three threads with the session's own title,
/// date, turns in order and roles; they are idle, never unread and know where they came from; a second import adds
/// none, also when a session's file grew since (the rule: an imported session is skipped whole).
#[test]
fn three_sessions_import_as_three_dated_threads_and_a_second_import_adds_none() {
    let (_home, claude, codex, s) = imported_home("import");
    let mine = s.create_thread("Mine", "claude", None).unwrap();
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(2, 0, 0)
    );
    assert_eq!(
        import_sessions(&s, Source::Codex, &codex).unwrap(),
        did(1, 0, 0)
    );
    let threads = s.threads().unwrap();
    let shown: Vec<_> = threads
        .iter()
        .map(|t| (t.title.as_str(), t.agent.as_str(), t.updated_at))
        .collect();
    assert_eq!(threads[0].id, mine, "a thread of today sorts first");
    assert_eq!(
        shown[1..],
        [
            (
                "Add a health check endpoint",
                "codex",
                ms("2026-03-05T09:00:00.000Z")
            ),
            (
                "Login redirect loop",
                "claude",
                ms("2026-03-04T10:00:00.000Z")
            ),
            (
                "Ship the release notes",
                "claude",
                ms("2026-02-01T08:00:00.000Z")
            ),
        ],
        "newest session first, each at its own date"
    );
    let turn = |role: &str, body: &str, at: &str| {
        (
            role.to_string(),
            "text".to_string(),
            body.to_string(),
            ms(at),
        )
    };
    assert_eq!(
        stored(&s, threads[1].id),
        [
            turn(
                "user",
                "Add a health check endpoint\nwith a test",
                "2026-03-05T09:00:02.000Z"
            ),
            turn(
                "agent",
                "Added GET /health and its test.",
                "2026-03-05T09:00:06.000Z"
            ),
        ]
    );
    assert_eq!(
        stored(&s, threads[2].id),
        [
            turn(
                "user",
                "Why does the login page loop?",
                "2026-03-04T10:00:00.000Z"
            ),
            turn(
                "agent",
                "The redirect sends you back to /login.",
                "2026-03-04T10:00:05.000Z"
            ),
            turn(
                "user",
                "Fixed it, thanks. The db password=[redacted] stays local.",
                "2026-03-04T10:01:00.000Z"
            ),
            turn("agent", "Good.", "2026-03-04T10:01:02.000Z"),
        ]
    );
    assert_eq!(
        stored(&s, threads[3].id),
        [
            turn("user", "Ship the release notes", "2026-02-01T08:00:00.000Z"),
            turn("agent", "Shipped.", "2026-02-01T08:00:09.000Z"),
        ]
    );
    let keys: Vec<_> = threads
        .iter()
        .map(|t| s.imported_key(t.id).unwrap())
        .collect();
    let rollout = format!("codex:rollout-2026-03-05T09-00-00-{CODEX_ID}");
    assert_eq!(
        keys,
        [
            None,
            Some(rollout),
            Some(format!("claude:{CLAUDE_ID}")),
            Some(format!("claude:{CLAUDE_B}")),
        ]
    );
    for t in &threads[1..] {
        assert_eq!(
            (t.status.as_str(), t.parent_id),
            ("idle", None),
            "{}",
            t.title
        );
    }
    let unread = s.thread_unread(None).unwrap();
    assert_eq!(unread.len(), 4);
    assert!(unread.iter().all(|u| u.unread == 0), "{unread:?}");

    // Again: nothing new. Then one session's file grows: still not a second thread, and its thread is as it was.
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(0, 2, 0)
    );
    assert_eq!(
        import_sessions(&s, Source::Codex, &codex).unwrap(),
        did(0, 1, 0)
    );
    let grown = format!("{}{}", second_claude(""), second_claude(" again"));
    claude_at(&claude, CLAUDE_B, &grown);
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(0, 2, 0)
    );
    assert_eq!(s.threads().unwrap().len(), 4);
    assert_eq!(stored(&s, threads[3].id).len(), 2);
}

/// A secret planted in a session (a password in the fixture, a key in a prompt that is also the title) is redacted in
/// the stored thread: no title or body holds it. The control: the words around it are stored.
#[test]
fn a_planted_secret_is_redacted_in_the_stored_title_and_body() {
    let (_home, claude, _codex, s) = imported_home("import-secret");
    let key = format!("sk-ant-api03-{}", "a1B2".repeat(6));
    claude_at(&claude, CLAUDE_B, &second_claude(&format!(" with {key}")));
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(2, 0, 0)
    );
    let threads = s.threads().unwrap();
    let mut all = String::new();
    for t in &threads {
        all += &format!("{}\n", t.title);
        for m in stored(&s, t.id) {
            all += &format!("{}\n", m.2);
        }
    }
    assert!(!all.contains("hunter2") && !all.contains(&key), "{all}");
    assert!(
        all.contains(&format!("The db password={REDACTED} stays local.")),
        "{all}"
    );
    let kept = |l: &&str| l.starts_with("Ship the release notes with ") && l.contains(REDACTED);
    assert_eq!(
        all.lines().filter(kept).count(),
        2,
        "the title and the prompt: {all}"
    );
}

/// A session name that is a symlink (never opened) or a hard link (refused once opened) is counted failed and makes no
/// thread, on every import; the plain session beside them still comes in. Neither link's text reaches the store.
#[cfg(unix)]
#[test]
fn a_symlink_or_a_hard_link_named_as_a_session_is_refused_and_counted_failed() {
    let home = temp("import-links");
    let claude = home.path().join(".claude");
    claude_at(&claude, CLAUDE_ID, &fixture("claude-session.jsonl"));
    let folder = claude.join("projects/-Users-sam-app");
    let elsewhere = put(
        home.path(),
        "elsewhere.jsonl",
        &claude_line("/Users/sam/app", SENTINEL),
    );
    let other = put(
        home.path(),
        "other.jsonl",
        &claude_line("/Users/sam/app", SENTINEL),
    );
    std::os::unix::fs::symlink(&elsewhere, folder.join(format!("{CLAUDE_B}.jsonl"))).unwrap();
    let hard = "2d8b6e4a-3c4d-4e5f-a0b1-2c3d4e5f6a7b";
    std::fs::hard_link(&other, folder.join(format!("{hard}.jsonl"))).unwrap();
    let s = Store::open(home.path().join("sequence.db")).unwrap();
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(1, 0, 2)
    );
    assert_eq!(
        import_sessions(&s, Source::Claude, &claude).unwrap(),
        did(0, 1, 2)
    );
    let threads = s.threads().unwrap();
    assert_eq!(threads.len(), 1);
    assert_eq!(threads[0].title, "Login redirect loop");
    let bodies = stored(&s, threads[0].id);
    assert!(bodies.iter().all(|m| !m.2.contains(SENTINEL)), "{bodies:?}");
}

/// Read-only in the store: no path adds a message to an imported thread, and the refusal says why. The control: a thread
/// made here still takes one.
#[test]
fn an_imported_thread_takes_no_new_message() {
    let (_home, claude, _codex, s) = imported_home("import-readonly");
    import_sessions(&s, Source::Claude, &claude).unwrap();
    let mine = s.create_thread("Mine", "claude", None).unwrap();
    s.add_message(mine, "user", "text", "hello").unwrap();
    s.add_run_message("run-1", mine, "agent", "text", "hi")
        .unwrap();
    let imported: Vec<i64> = s
        .threads()
        .unwrap()
        .iter()
        .filter(|t| t.id != mine)
        .map(|t| t.id)
        .collect();
    assert_eq!(imported.len(), 2);
    for id in imported {
        let before = stored(&s, id);
        let plain = s.add_message(id, "user", "text", "one more").unwrap_err();
        let run = s
            .add_run_message("run-2", id, "agent", "text", "a reply")
            .unwrap_err();
        for e in [plain, run] {
            assert!(
                e.to_string().contains("imported session: it is read-only"),
                "{e}"
            );
        }
        assert_eq!(stored(&s, id), before);
    }
    assert_eq!(stored(&s, mine).len(), 2);
}

// ---------- Ticket 836, slice 2b: what must hold before Import is wired ----------

const READ_ONLY: &str = "imported session: it is read-only";

/// A second connection to the test's own store, for what no store function does.
fn raw(home: &tempfile::TempDir) -> rusqlite::Connection {
    let c = rusqlite::Connection::open(home.path().join("sequence.db")).unwrap();
    c.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
    c
}

fn n(c: &rusqlite::Connection, sql: &str) -> i64 {
    c.query_row(sql, [], |r| r.get(0)).unwrap()
}

fn status(c: &rusqlite::Connection, id: i64) -> String {
    c.query_row("SELECT status FROM threads WHERE id=?1", [id], |r| r.get(0))
        .unwrap()
}

/// Item 1, the reviewer's case with its assertions: marking an imported thread "running" must not leave every
/// interrupted chat made here "working" on the next start.
#[test]
fn an_imported_thread_marked_running_does_not_stop_other_orphans_from_settling() {
    let (home, _claude, codex, store) = imported_home("import-orphans");
    import_sessions(&store, Source::Codex, &codex).unwrap();
    let c = raw(&home);
    let imported = n(&c, "SELECT id FROM threads WHERE imported IS NOT NULL");
    let native = store.create_thread("native", "claude", None).unwrap();
    store.add_message(native, "user", "text", "work").unwrap();
    store.set_status(native, "running").unwrap();
    let _ = store.set_status(imported, "running");
    let settled = store.settle_orphans("This run ended when the app closed.");
    assert!(
        settled.is_ok(),
        "settle_orphans fails for the whole store: {settled:?}"
    );
    assert_eq!(
        status(&c, native),
        "failed",
        "the native orphan stays working forever"
    );
    assert_ne!(
        status(&c, imported),
        "running",
        "the imported thread stays working forever"
    );
}

/// Item 1: each working status is refused on an imported thread in the guard's own words (a settled one is not), and
/// one forced onto it behind the store's back is left out of settling: the chat made here still settles and the
/// imported thread gains no message.
#[test]
fn an_imported_thread_refuses_a_working_status_and_a_forced_one_is_left_out_of_settling() {
    let (home, _claude, codex, store) = imported_home("import-working");
    import_sessions(&store, Source::Codex, &codex).unwrap();
    let c = raw(&home);
    let imported = n(&c, "SELECT id FROM threads WHERE imported IS NOT NULL");
    for working in ["running", "queued", "waiting"] {
        let e = store.set_status(imported, working).unwrap_err();
        assert!(e.to_string().contains(READ_ONLY), "{working}: {e}");
        assert_eq!(status(&c, imported), "idle");
    }
    store.set_status(imported, "done").unwrap();
    let before = stored(&store, imported);
    let native = store.create_thread("native", "claude", None).unwrap();
    store.set_status(native, "waiting").unwrap();
    c.execute("UPDATE threads SET status='queued' WHERE id=?1", [imported])
        .unwrap();
    assert_eq!(store.settle_orphans("The app closed.").unwrap(), 1);
    assert_eq!(status(&c, native), "failed");
    assert_eq!(stored(&store, imported), before);
}

/// Item 2: a turn queued for an imported thread would be taken off the queue and then refused, so it is refused when
/// it is queued, with the reason. The control: a thread made here queues one.
#[test]
fn an_imported_thread_queues_no_turn() {
    let (home, _claude, codex, store) = imported_home("import-queue");
    import_sessions(&store, Source::Codex, &codex).unwrap();
    let c = raw(&home);
    let imported = n(&c, "SELECT id FROM threads WHERE imported IS NOT NULL");
    let e = store.queue_add(imported, "one more").unwrap_err();
    assert_eq!(e.code, "conflict");
    assert!(e.message.contains(READ_ONLY), "{e:?}");
    assert_eq!(n(&c, "SELECT COUNT(*) FROM turn_queue"), 0);
    let native = store.create_thread("native", "claude", None).unwrap();
    store.queue_add(native, "next").unwrap();
    assert_eq!(store.queue_list(native).unwrap().len(), 1);
}

/// Both agents' sessions, as one count.
fn import_both(s: &Store, claude: &Path, codex: &Path) -> Imported {
    let (a, b) = (
        import_sessions(s, Source::Claude, claude).unwrap(),
        import_sessions(s, Source::Codex, codex).unwrap(),
    );
    did(
        a.added + b.added,
        a.skipped_existing + b.skipped_existing,
        a.failed + b.failed,
    )
}

/// Item 3: a deleted imported thread stays deleted. Each of the three, discarded in turn, is skipped as existing by the
/// next import and no thread comes back.
#[test]
fn a_discarded_imported_thread_does_not_come_back_on_the_next_import() {
    let (_home, claude, codex, s) = imported_home("import-tombstone");
    assert_eq!(import_both(&s, &claude, &codex), did(3, 0, 0));
    for left in [2, 1, 0] {
        let gone = s.threads().unwrap()[0].id;
        assert!(s.discard_thread(gone).unwrap());
        assert_eq!(import_both(&s, &claude, &codex), did(0, 3, 0));
        assert_eq!(s.threads().unwrap().len(), left);
    }
}

/// Item 3: a version 42 store (imported threads, the INSERT guard only, no record of imported keys) upgrades knowing
/// its imported sessions: a second import adds none, also after one of them is discarded.
#[test]
fn a_version_42_store_with_imported_threads_upgrades_and_a_second_import_adds_none() {
    let (home, claude, codex, s) = imported_home("import-v42");
    assert_eq!(import_both(&s, &claude, &codex), did(3, 0, 0));
    drop(s);
    let c = raw(&home);
    c.execute_batch(
        "DROP TRIGGER IF EXISTS imported_sealed; DROP TRIGGER IF EXISTS imported_kept;
         DROP TRIGGER IF EXISTS imported_not_replaced; DROP TRIGGER IF EXISTS imported_stays;
         DROP TABLE IF EXISTS imported_keys; PRAGMA user_version=42;",
    )
    .unwrap();
    let named = "SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'imported%'";
    assert_eq!(n(&c, named), 1, "the version 42 shape: only its guard");
    let s = Store::open(home.path().join("sequence.db")).unwrap();
    assert_eq!(
        n(&c, "PRAGMA user_version"),
        crate::common::current_schema_version()
    );
    assert_eq!(n(&c, "SELECT COUNT(*) FROM imported_keys"), 3);
    assert_eq!(import_both(&s, &claude, &codex), did(0, 3, 0));
    let gone = s.threads().unwrap()[0].id;
    assert!(s.discard_thread(gone).unwrap());
    assert_eq!(import_both(&s, &claude, &codex), did(0, 3, 0));
    assert_eq!(s.threads().unwrap().len(), 2);
}

/// Item 5: read-only is the whole thread, also for SQL no store function runs. An imported thread's message cannot be
/// edited, moved out, deleted or replaced, none can be moved in, and the thread cannot stop being imported; each
/// refusal says why. The control: the same statements on a thread made here work, and an imported thread is renamed.
#[test]
fn an_imported_threads_messages_cannot_be_edited_moved_or_deleted_and_it_stays_imported() {
    let (home, claude, _codex, s) = imported_home("import-sealed");
    import_sessions(&s, Source::Claude, &claude).unwrap();
    let c = raw(&home);
    let imported = n(&c, "SELECT MIN(id) FROM threads WHERE imported IS NOT NULL");
    let mine = s.create_thread("Mine", "claude", None).unwrap();
    let m = s.add_message(mine, "user", "text", "mine").unwrap();
    let (before, key) = (stored(&s, imported), s.imported_key(imported).unwrap());
    assert!(before.len() >= 2 && key.is_some());
    let refused = [
        format!("UPDATE messages SET body='edited' WHERE thread_id={imported}"),
        format!("UPDATE messages SET created_at=1 WHERE thread_id={imported}"),
        format!("UPDATE messages SET thread_id={mine} WHERE thread_id={imported}"),
        format!("UPDATE messages SET thread_id={imported} WHERE id={m}"),
        format!("DELETE FROM messages WHERE thread_id={imported}"),
        format!(
            "INSERT OR REPLACE INTO messages(id,thread_id,role,kind,body,created_at)
             SELECT MIN(id),{mine},'user','text','replaced',1 FROM messages WHERE thread_id={imported}"
        ),
        format!("UPDATE threads SET imported=NULL WHERE id={imported}"),
        format!("UPDATE threads SET imported='claude:another' WHERE id={imported}"),
    ];
    for sql in &refused {
        let e = c.execute(sql, []).expect_err(sql);
        assert!(e.to_string().contains(READ_ONLY), "{sql}: {e}");
    }
    assert_eq!(stored(&s, imported), before);
    assert_eq!(s.imported_key(imported).unwrap(), key);
    assert_eq!(stored(&s, mine).len(), 1);
    assert!(s.rename_thread(imported, "Renamed").unwrap());
    let edit = format!("UPDATE messages SET body='edited' WHERE id={m}");
    assert_eq!(c.execute(&edit, []).unwrap(), 1);
    let delete = format!("DELETE FROM messages WHERE id={m}");
    assert_eq!(c.execute(&delete, []).unwrap(), 1);
}

/// Item 5, the control: discarding an imported thread still works and takes its messages with it.
#[test]
fn a_discarded_imported_thread_takes_its_messages_with_it() {
    let (home, claude, _codex, s) = imported_home("import-discard");
    import_sessions(&s, Source::Claude, &claude).unwrap();
    let c = raw(&home);
    let imported = n(&c, "SELECT MIN(id) FROM threads WHERE imported IS NOT NULL");
    let of_thread = format!("SELECT COUNT(*) FROM messages WHERE thread_id={imported}");
    assert!(n(&c, &of_thread) >= 2);
    assert!(s.discard_thread(imported).unwrap());
    assert_eq!(n(&c, &of_thread), 0);
    assert_eq!(s.threads().unwrap().len(), 1);
}

/// Item 4: an npm access token is `npm_` and 36 letters or digits (gitleaks `npm-access-token`): redacted from that
/// length on; one shorter is not a token.
#[test]
fn an_npm_token_is_redacted_from_its_real_length() {
    let body = |n: usize| "aBcDeFgHiJ".repeat(4)[..n].to_string();
    hides(&format!("use npm_{} now", body(36)), &[&body(36)]);
    let short = format!("use npm_{} now", body(35));
    assert_eq!(redact_secrets(&short), short);
}

/// PR 994 review: the store is needed only for each session's write. Another thread holds the store's lock for the
/// whole time a session's file is listed, read, parsed and redacted, and lets go only once the write is asked for: the
/// import still reaches every write, so nothing before the write waits on the store. No sleeps: each step is handed
/// over on a channel.
#[test]
fn the_store_is_free_while_each_session_is_read() {
    use std::sync::mpsc::channel;
    let (_home, claude, _codex, s) = imported_home("import-unlocked");
    let store = &sequence_core::sync::Mutex::new(s);
    let (asked, on_asked) = channel::<bool>();
    let (answered, on_answered) = channel::<()>();
    let mut held_reads = 0;
    let got = std::thread::scope(|scope| {
        let holder = scope.spawn(move || {
            // Held from before the first file is listed.
            let mut held = Some(store.lock().unwrap());
            answered.send(()).unwrap();
            let mut reads = 0;
            // true: a write is asked for (the read before it ran while this thread held the store), so let go.
            // false: the write is over, so hold the store again across the next read.
            while let Ok(write) = on_asked.recv() {
                if write {
                    reads += usize::from(held.take().is_some());
                } else {
                    held = Some(store.lock().unwrap());
                }
                answered.send(()).unwrap();
            }
            reads
        });
        on_answered.recv().unwrap();
        let got = import_sessions_with(Source::Claude, &claude, |session| {
            asked.send(true).unwrap();
            on_answered.recv().unwrap();
            let put = store.lock().unwrap().import_session("claude", session);
            asked.send(false).unwrap();
            on_answered.recv().unwrap();
            put
        });
        drop(asked);
        held_reads = holder.join().unwrap();
        got
    });
    assert_eq!(got.unwrap(), did(2, 0, 0));
    assert_eq!(
        held_reads, 2,
        "each session was read while another thread held the store"
    );
    assert_eq!(store.lock().unwrap().threads().unwrap().len(), 2);
}

#[test]
fn project_history_keeps_the_vendor_key_and_file_seal() {
    let dir = temp("recent");
    let root = dir.path();
    let text = fixture("bring-codex.jsonl");
    let path = codex_at(root, CODEX_ID, &text);
    let never = Never::for_home(root, root);
    let mut seen = 0;
    never
        .read_project_session(Source::Codex, root, &path, true, |_| seen += 1)
        .unwrap()
        .unwrap();
    assert_eq!(seen, 3);
    seen = 0;
    let mut session = never
        .read_project_session(Source::Codex, root, &path, false, |_| seen += 1)
        .unwrap()
        .unwrap();
    assert_eq!(seen, text.lines().count());
    assert_eq!(session.lines.len(), 2);
    let bad = put(root, "sessions/2026/03/05/unrelated.jsonl", &text);
    assert!(never
        .read_project_session(Source::Codex, root, &bad, false, |_| panic!())
        .is_err());
    let db = Store::open(root.join("store.db")).unwrap();
    let legacy = session.key.clone();
    session.key = format!("codex:{CODEX_ID}");
    let project = root.to_str().unwrap();
    let id = db
        .import_project_session("codex", &session, &legacy, project, "gpt-5.4", None)
        .unwrap()
        .unwrap();
    assert_eq!(
        db.thread(id).unwrap().unwrap().project.as_deref(),
        Some(project)
    );
    assert_eq!(db.last_turn_identity(id).unwrap().1, "gpt-5.4");
    assert_eq!(db.imported_key(id).unwrap().unwrap(), session.key);
    assert!(db.add_message(id, "user", "text", "change").is_err());
    assert_eq!(
        db.import_project_session("codex", &session, "codex:renamed", project, "gpt-5.4", None)
            .unwrap(),
        None
    );
    session.key = legacy;
    assert!(!db.import_session("codex", &session).unwrap());
}

#[cfg(unix)]
#[test]
fn project_history_checks_the_custom_root_against_home_and_refuses_linked_parents() {
    let dir = temp("history");
    let home = dir.path().join("user");
    let root = dir.path().join("elsewhere/cli");
    let text = fixture("bring-claude.jsonl");
    let cred = put(&home, ".codex/auth.json", &text);
    let never = Never::for_home(&root, &home);
    let path = claude_at(&root, CLAUDE_ID, &text);
    let read =
        |path: &Path| never.read_project_session(Source::Claude, &root, path, true, |_| panic!());
    std::fs::rename(cred, &path).unwrap();
    assert_eq!(read(&path), Err("credential"));
    let link = root.join("projects/linked");
    std::os::unix::fs::symlink(path.parent().unwrap(), &link).unwrap();
    assert_eq!(
        read(&link.join(path.file_name().unwrap())),
        Err("not a transcript")
    );
    let ours = put(
        &root,
        &format!("projects/-tmp-seq-run-1/{CLAUDE_ID}.jsonl"),
        &text,
    );
    assert_eq!(read(&ours), Err("not a transcript"));
}

#[test]
fn project_history_reserves_runs_even_after_a_failed_turn_or_discarded_fork() {
    let db = Store::memory_db().unwrap();
    let tid = db.create_thread("Run", "claude", None).unwrap();
    let event = |id: &str| sequence_core::AgentEvent::Session {
        session_id: id.into(),
        model: String::new(),
    };
    db.record_event(tid, "claude", "2026-12-17", &event("first"))
        .unwrap();
    db.record_run_event_id("run", tid, "codex", "2026-12-17", &event("second"))
        .unwrap();
    db.record_resume(
        tid,
        &sequence_core::resume::Resumable {
            agent: "claude".into(),
            session_id: "fork".into(),
            account_id: String::new(),
            config_id: String::new(),
            cwd: String::new(),
        },
    )
    .unwrap();
    db.discard_thread(tid).unwrap();
    let seen = db.imported_keys().unwrap();
    for id in ["claude:first", "codex:second", "claude:fork"] {
        assert!(seen.contains(id), "{id}");
    }
}

#[test]
fn project_history_undo_never_deletes_a_later_conversation() {
    let dir = temp("undo");
    let path = dir.path().to_str().unwrap();
    let db = Store::open(dir.path().join("store.db")).unwrap();
    let session = Never::for_home(dir.path(), dir.path())
        .read_project_session(
            Source::Claude,
            dir.path(),
            &claude_at(dir.path(), CLAUDE_ID, &fixture("bring-claude.jsonl")),
            false,
            |_| {},
        )
        .unwrap()
        .unwrap();
    let id = db
        .import_project_session(
            "claude",
            &session,
            &session.key,
            path,
            "model",
            Some("group"),
        )
        .unwrap()
        .unwrap();
    db.discard_thread(id).unwrap();
    let new = db
        .create_thread_as("Later", "claude", None, "chat", Some(path))
        .unwrap();
    db.undo_import("group").unwrap();
    assert_eq!(db.thread(new).unwrap().unwrap().title, "Later");
    assert!(db.remove_project(path).unwrap());
}
