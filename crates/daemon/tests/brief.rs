//! `seqd brief` end to end against the fake agents: a brief file goes in by path, the lead runs in a real session with the
//! harness tools and the turn guard, a question nobody answers is denied after the hold, one report comes out.
//! Changed contract (agent-loop review F1): `seqd brief` used to run a one-shot `claude -p`; it now drives a session, so these
//! tests use fake-claude (a stream-json session), not the one-shot fake-brief-cli.
use sequence_core::process::hide_console;
use sequence_core::settle::RunStatus;
use sequence_core::Store;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn bins() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/fake-bins")
}

fn exe(name: &str) -> String {
    bins()
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
        .to_string_lossy()
        .into_owned()
}

struct Dir(PathBuf);
impl Dir {
    /// The project folder, beside the run's throwaway home: a project that holds the home (and so its
    /// `.sequence`) is refused (1169).
    fn new(tag: &str) -> Dir {
        let root = std::env::temp_dir().join(format!("seqd-brief-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("home")).unwrap();
        std::fs::create_dir_all(root.join("project")).unwrap();
        Dir(root.join("project"))
    }
    fn home(&self) -> PathBuf {
        self.0.with_file_name("home")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0.parent().unwrap());
    }
}

fn seqd_brief(dir: &Path, brief: &Path, extra: &[&str]) -> (Output, PathBuf) {
    let report = dir.join("out.md");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let out = cmd
        .env("SEQUENCE_DB", dir.join("seq.db"))
        .env("HOME", dir.with_file_name("home"))
        .env("USERPROFILE", dir.with_file_name("home"))
        .arg("brief")
        .arg(brief)
        .args(["--project", dir.to_str().unwrap()])
        .args(["--agent", "claude", "--program", &exe("fake-claude")])
        .args(["--report", report.to_str().unwrap()])
        .args(extra)
        .output()
        .unwrap();
    (out, report)
}

/// Ticket 32: a walk-away brief leaves its usage in Nova's usage database as a `brief` row, so the cost matrix has a
/// measured line for it. The database sits beside the store (`SEQUENCE_DB`), so a test never touches the real one.
#[test]
fn a_brief_records_its_usage_under_the_brief_class() {
    let d = Dir::new("class");
    let brief = d.0.join("goal.md");
    std::fs::write(
        &brief,
        "# Goal
Fix the footer.
",
    )
    .unwrap();
    let (out, _) = seqd_brief(&d.0, &brief, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let usage = seq_usage::Usage::open(d.0.join("usage.db"), jiff::tz::TimeZone::UTC).unwrap();
    let rows = usage.events(0, None).unwrap();
    assert!(
        !rows.is_empty(),
        "the fake lead reports usage once per turn"
    );
    assert!(
        rows.iter()
            .all(|r| r.task_class == seq_usage::RunClass::Brief
                && r.source == seq_usage::Source::Run),
        "{rows:?}"
    );
    let m = seq_usage::by_class(&rows);
    let brief_row = m
        .iter()
        .find(|r| r.class == seq_usage::RunClass::Brief)
        .unwrap();
    assert_eq!(brief_row.runs, rows.len());
    assert!(brief_row.tokens > 0);
    assert_eq!(
        m.iter().map(|r| r.runs).sum::<usize>(),
        rows.len(),
        "no other class got a row"
    );
}

#[test]
fn a_brief_file_runs_to_one_report_and_the_agent_is_given_its_path() {
    let d = Dir::new("plain");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "# Goal\nFix the footer.\n").unwrap();
    let (out, report) = seqd_brief(&d.0, &brief, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = std::fs::read_to_string(report).unwrap();
    assert!(md.starts_with("# Brief report"), "{md}");
    assert!(md.contains("Outcome: finished"), "{md}");
    assert!(md.contains("Needs you: nothing"), "{md}");
    assert!(md.contains("Sub-agents: 0 done, 0 not done"), "{md}");
    assert!(
        md.contains("goal.md"),
        "the agent was told where the brief is: {md}"
    );

    let store = Store::open(d.0.join("seq.db")).unwrap();
    let thread = store.threads().unwrap().into_iter().next().unwrap();
    let settlement = store.latest_settle_summary(thread.id).unwrap().unwrap();
    let proof = store
        .run_proof_snapshot(&settlement.run_id, thread.id)
        .unwrap();
    assert!(
        proof.messages.len() > 1,
        "input and run output are associated"
    );
    assert_eq!(proof.messages[0].role, "user");
    assert!(proof.messages[0].body.contains("goal.md"));
    assert_eq!(settlement.summary.run_status, RunStatus::Finished);
}

#[test]
fn a_failed_provider_open_marks_the_run_failed_and_revokes_its_proof_mapping() {
    let d = Dir::new("failed-open");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "# Goal\nFix the footer.\n").unwrap();
    let report = d.0.join("out.md");
    let db = d.0.join("seq.db");
    let missing = d.0.join("missing-agent");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let out = cmd
        .env("SEQUENCE_DB", &db)
        .env("HOME", d.home())
        .env("USERPROFILE", d.home())
        .args(["brief", brief.to_str().unwrap(), "--project"])
        .arg(&d.0)
        .args(["--agent", "claude", "--program"])
        .arg(missing)
        .args(["--report"])
        .arg(&report)
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(!report.exists());

    let store = Store::open(&db).unwrap();
    let thread = store.threads().unwrap().into_iter().next().unwrap();
    assert_eq!(thread.status, "failed");
    let settlement = store.latest_settle_summary(thread.id).unwrap().unwrap();
    assert_eq!(settlement.summary.run_status, RunStatus::Failed);
    assert!(settlement
        .summary
        .missing_evidence
        .iter()
        .any(|reason| reason.contains("cannot start")));
    let proof = store
        .run_proof_snapshot(&settlement.run_id, thread.id)
        .unwrap();
    assert!(proof
        .messages
        .iter()
        .any(|message| { message.role == "user" && message.body.contains("goal.md") }));
}

#[test]
fn an_empty_brief_is_refused_with_no_report() {
    let d = Dir::new("empty");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "  \n").unwrap();
    let (out, report) = seqd_brief(&d.0, &brief, &[]);
    assert!(!out.status.success() && !report.exists());
}

#[test]
fn a_300_kb_brief_runs_because_only_its_path_travels() {
    let d = Dir::new("big");
    let brief = d.0.join("plan.md");
    std::fs::write(&brief, "word ".repeat(60_000)).unwrap();
    assert!(std::fs::metadata(&brief).unwrap().len() > 290_000);
    let (out, report) = seqd_brief(&d.0, &brief, &[]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = std::fs::read_to_string(report).unwrap();
    assert!(
        md.contains("Outcome: finished") && md.contains("plan.md"),
        "{md}"
    );
    assert!(
        md.len() < 3_000,
        "the report holds the reply, not the brief: {}",
        md.len()
    );
}

/// The prompt `seqd brief` gave the agent: the run's first input, as the store keeps it.
fn first_input(db: &Path) -> String {
    let store = Store::open(db).unwrap();
    let thread = store.threads().unwrap().into_iter().next().unwrap();
    let settlement = store.latest_settle_summary(thread.id).unwrap().unwrap();
    let proof = store
        .run_proof_snapshot(&settlement.run_id, thread.id)
        .unwrap();
    assert_eq!(proof.messages[0].role, "user");
    proof.messages[0].body.clone()
}

/// The bench of Oct 29 2026 (docs/reviews/bench-2026-10-29.md): a brief given only by its path cost the agent a model call
/// to read it, and "read it again before you finish" another. A brief of at most 4 KB travels in the prompt, after the
/// path it came from, and is not to be read again; one byte more and it travels by path, as before.
#[test]
fn a_brief_of_at_most_4_kb_travels_in_the_prompt_and_a_longer_one_by_its_path() {
    let head = "# Goal\nFix the footer.\n";
    for (size, inline) in [(4096, true), (4097, false)] {
        let d = Dir::new(&format!("inline-{size}"));
        let brief = d.0.join("goal.md");
        let text = format!("{head}{}", "z".repeat(size - head.len()));
        assert_eq!(text.len(), size);
        // The file's own trailing new line is not part of the brief.
        std::fs::write(&brief, format!("{text}\n")).unwrap();
        let (out, report) = seqd_brief(&d.0, &brief, &[]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let path = std::fs::canonicalize(&brief).unwrap();
        let prompt = first_input(&d.0.join("seq.db"));
        let md = std::fs::read_to_string(report).unwrap();
        assert!(md.contains("Outcome: finished"), "{md}");
        if inline {
            assert!(
                prompt.starts_with(&format!(
                    "Your brief (from {}):\n\n{text}\n\nWork in ",
                    path.display()
                )),
                "{prompt}"
            );
            assert!(!prompt.contains("read it again"), "{prompt}");
            assert!(
                prompt.contains("Nobody can answer questions until you are done"),
                "{prompt}"
            );
            // fake-claude answers with the prompt it was given: the brief reached the agent.
            assert!(md.contains(&text), "{md}");
        } else {
            assert!(
                prompt.starts_with(&format!("Your brief is at {}.", path.display())),
                "{prompt}"
            );
            assert!(!prompt.contains("Fix the footer"), "{prompt}");
            assert!(!md.contains("Fix the footer"), "{md}");
        }
    }
}

/// Slice 2 of docs/repo-to-app-plan.md, end to end: a brief that asks for an app reaches the agent with the app rule as
/// its last paragraph, the agent writes APP.md and ends with the App line, and `seqd brief --json` gives that URL as
/// `app_url`. A brief that asks for no app gets no rule and `app_url: null`. fake-claude writes the files its prompt names
/// after "WRITE" (like an agent editing) and answers with the prompt it was given, so the App line is in its reply.
#[test]
fn an_app_brief_gets_the_app_rule_and_the_agents_app_line_comes_back_as_app_url() {
    use seq_providers::brief::APP_RULE;
    let run = |tag: &str, text: &str| {
        let d = Dir::new(tag);
        let brief = d.0.join("brief.md");
        std::fs::write(&brief, text).unwrap();
        let (out, _) = seqd_brief(&d.0, &brief, &["--json"]);
        let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(
            out.status.success(),
            "{tag}: {stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let json: serde_json::Value = serde_json::from_str(stdout.trim())
            .unwrap_or_else(|e| panic!("{tag}: --json prints the report: {e}: {stdout}"));
        let app_md = std::fs::read_to_string(d.0.join("APP.md")).ok();
        (json, first_input(&d.0.join("seq.db")), app_md)
    };
    let (json, prompt, app_md) = run(
        "app-url",
        "Turn this repository into an app I can use on my phone. Do not ask me anything.\n\
         WRITE APP.md\n# Roman numerals\nStart: `node server.mjs`\nPort: 4391\nTry: type 1987.\nEND\n\
         App: http://localhost:4391/\n",
    );
    assert_eq!(json["outcome"], "finished", "{json}");
    assert!(prompt.ends_with(&format!("\n\n{APP_RULE}")), "{prompt}");
    let app_md = app_md.expect("the agent wrote APP.md in the project");
    assert!(
        app_md.contains("Start: `node server.mjs`") && app_md.contains("Port: 4391"),
        "{app_md}"
    );
    assert_eq!(json["app_url"], "http://localhost:4391/", "{json}");

    let (json, prompt, app_md) = run("app-url-none", "# Goal\nFix the footer.\n");
    assert_eq!(json["outcome"], "finished", "{json}");
    assert!(!prompt.contains("APP.md"), "{prompt}");
    assert_eq!(app_md, None);
    assert!(
        json.get("app_url").is_some_and(serde_json::Value::is_null),
        "app_url is there and null: {json}"
    );
}

/// `seqd brief --json` on `agent` (its fake at `program`), with `env` set for the fake: the report as JSON.
fn brief_json(
    tag: &str,
    agent: &str,
    fake: &str,
    brief: &str,
    env: &[(&str, &str)],
) -> serde_json::Value {
    brief_json_in(&Dir::new(tag), agent, fake, brief, &[], env)
}

/// What `cmd` printed and how it ended, waiting at most 120 s (then it is stopped and the test fails).
fn output_within(cmd: &mut Command) -> Output {
    use std::io::Read;
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let read = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut b = vec![];
            let _ = r.read_to_end(&mut b);
            b
        })
    };
    let out = read(Box::new(child.stdout.take().unwrap()));
    let err = read(Box::new(child.stderr.take().unwrap()));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            panic!("seqd brief was still running after 120 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    Output {
        status,
        stdout: out.join().unwrap(),
        stderr: err.join().unwrap(),
    }
}

/// [`brief_json`] in the folder `d`, with `extra` arguments.
fn brief_json_in(
    d: &Dir,
    agent: &str,
    fake: &str,
    brief: &str,
    extra: &[&str],
    env: &[(&str, &str)],
) -> serde_json::Value {
    let tag = d.0.display();
    let file = d.0.join("goal.md");
    std::fs::write(&file, brief).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    cmd.env("SEQUENCE_DB", d.0.join("seq.db"))
        .env("HOME", d.home())
        .env("USERPROFILE", d.home())
        .arg("brief")
        .arg(&file)
        .args(["--project", d.0.to_str().unwrap()])
        .args(["--agent", agent, "--program", &exe(fake)])
        .args(["--report", d.0.join("out.md").to_str().unwrap(), "--json"])
        .args(extra);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = output_within(&mut cmd);
    serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap_or_else(|e| {
        panic!(
            "{tag}: --json prints the report: {e}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

/// Plan 0.6: a used-up plan ends the run as a limit, not a failure, from the signals the CLIs give today: Claude's
/// `rate_limit_event` with status `rejected` before the error, its current wording, and Gemini's quota error over ACP.
/// Negative controls: an allowed event whose overage is rejected, an ordinary API error, and ordinary text about limits
/// and quotas.
#[test]
fn a_used_up_plan_ends_the_run_as_a_limit_from_the_clis_current_signals() {
    let fix = "# Goal\nFix the footer.\n";
    let talk = "Read the usage limit notes and say what quota exceeded means.\n";
    for (tag, agent, fake, brief, env, want) in [
        (
            "v2",
            "claude",
            "fake-claude",
            fix,
            &[("FAKE_LIMIT_V2", "1")][..],
            "limit",
        ),
        (
            "v2-event",
            "claude",
            "fake-claude",
            fix,
            &[("FAKE_LIMIT_V2", "event")][..],
            "limit",
        ),
        (
            "v2-overage",
            "claude",
            "fake-claude",
            fix,
            &[("FAKE_LIMIT_V2", "overage")][..],
            "failed",
        ),
        (
            "claude-500",
            "claude",
            "fake-claude",
            fix,
            &[("FAKE_ERROR", "1")][..],
            "failed",
        ),
        (
            "claude-talk",
            "claude",
            "fake-claude",
            talk,
            &[][..],
            "finished",
        ),
        (
            "acp-limit",
            "gemini",
            "fake-acp",
            fix,
            &[("FAKE_ACP_LIMIT", "1")][..],
            "limit",
        ),
        (
            "acp-500",
            "gemini",
            "fake-acp",
            fix,
            &[("FAKE_ACP_ERROR", "1")][..],
            "failed",
        ),
        (
            "acp-quota-text",
            "gemini",
            "fake-acp",
            fix,
            &[("FAKE_ACP_QUOTA_TEXT", "1")][..],
            "limit",
        ),
        ("acp-talk", "gemini", "fake-acp", talk, &[][..], "finished"),
    ] {
        let json = brief_json(tag, agent, fake, brief, env);
        assert_eq!(json["outcome"], want, "{tag}: {json}");
    }
    // The CLI's own words stay in what the report says.
    let json = brief_json(
        "v2-words",
        "claude",
        "fake-claude",
        fix,
        &[("FAKE_LIMIT_V2", "1")],
    );
    let detail = json["outcome_detail"].as_str().unwrap_or_default();
    assert!(detail.contains("You've hit your limit"), "{json}");
    let json = brief_json(
        "acp-words",
        "gemini",
        "fake-acp",
        fix,
        &[("FAKE_ACP_LIMIT", "1")],
    );
    let detail = json["outcome_detail"].as_str().unwrap_or_default();
    assert!(detail.contains("RESOURCE_EXHAUSTED"), "{json}");
}

/// Nov 20: a brief started ACP agents without their ACP switch, so a real `devin` opened its terminal UI on a pipe,
/// asked "Trust <folder>?" and closed before `initialize`. The lead starts with its own switch from `providers.json`,
/// the one the app uses, read per agent (two agents, two switches).
#[test]
fn a_brief_starts_an_acp_lead_with_its_acp_switch() {
    let cap = std::env::temp_dir().join(format!("seqd-brief-argv-{}", std::process::id()));
    std::fs::create_dir_all(&cap).unwrap();
    for (agent, switch) in [("devin", "acp"), ("gemini", "--experimental-acp")] {
        let file = cap.join(agent);
        let path = file.to_str().unwrap();
        let json = brief_json(
            &format!("argv-{agent}"),
            agent,
            "fake-acp",
            "# Goal\nSay hello.\n",
            &[("FAKE_ARG_CAPTURE", path)],
        );
        let argv = std::fs::read_to_string(&file).unwrap_or_default();
        assert_eq!(
            argv.lines().next(),
            Some(switch),
            "{agent}: {argv:?} {json}"
        );
    }
    let _ = std::fs::remove_dir_all(&cap);
}

/// Nov 20: a plain brief (no `--in-thread`) gave Claude the `seq` server but an ACP or Codex lead none, so a real Devin
/// Pilot spent its whole run looking for Nova's tools. Every lead gets the same `seq` server.
#[test]
fn a_plain_brief_gives_an_acp_lead_the_seq_server() {
    let json = brief_json(
        "plain-seq",
        "gemini",
        "fake-acp",
        "# Goal\nList your mcp servers.\n",
        &[],
    );
    let reply = json["reply"].as_str().unwrap_or_default();
    assert!(reply.contains("\"name\": \"seq\""), "{json}");
}

/// The walk-away path gives Codex and ACP leads the same environment notice an app run gets: Codex in
/// `developerInstructions`, an ACP agent once at the head of its first prompt, stable text before the card.
#[test]
fn a_brief_gives_codex_and_acp_the_environment_notice() {
    use sequence_core::context::HARNESS_TOOLS_NOTE;
    use sequence_core::whereami::RULES;
    let cap = std::env::temp_dir().join(format!("seqd-brief-notice-{}", std::process::id()));
    std::fs::create_dir_all(&cap).unwrap();
    let start_file = cap.join("codex-start.json");
    let json = brief_json(
        "notice-codex",
        "codex",
        "fake-codex",
        "# Goal\nSay hello.\n",
        &[("FAKE_CODEX_START", start_file.to_str().unwrap())],
    );
    assert_eq!(json["outcome"], "finished", "{json}");
    let start: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&start_file).unwrap()).unwrap();
    let notice = start["developerInstructions"]
        .as_str()
        .expect("Codex thread/start carries the environment notice");
    for part in [
        HARNESS_TOOLS_NOTE,
        "You are codex",
        RULES,
        "Where you are:",
        "in the project folder",
    ] {
        assert!(notice.contains(part), "{part}: {notice}");
    }
    assert!(
        notice.find(HARNESS_TOOLS_NOTE).unwrap() < notice.find(RULES).unwrap(),
        "stable text first: {notice}"
    );
    assert!(
        !notice.contains("thread_post"),
        "a plain brief's server has no thread tools: {notice}"
    );

    let json = brief_json(
        "notice-acp",
        "gemini",
        "fake-acp",
        "# Goal\nSay hello.\n",
        &[],
    );
    assert_eq!(json["outcome"], "finished", "{json}");
    let reply = json["reply"].as_str().unwrap_or_default();
    for part in [
        HARNESS_TOOLS_NOTE,
        "You are gemini",
        RULES,
        "Where you are:",
    ] {
        assert!(reply.contains(part), "{part}: {reply}");
    }
    assert!(
        reply.find(HARNESS_TOOLS_NOTE).unwrap() < reply.find(RULES).unwrap(),
        "stable text first: {reply}"
    );
    assert_eq!(reply.matches("How work shows here:").count(), 1, "{reply}");
    assert_eq!(reply.matches("Where you are:").count(), 1, "{reply}");
    let _ = std::fs::remove_dir_all(&cap);
}

#[test]
fn a_brief_that_delegates_and_asks_runs_to_a_report_that_says_what_happened() {
    let d = Dir::new("delegate");
    // fake-claude acts on the words it is given: "delegate" starts a helper through the harness, "approve" asks to run a
    // command. The prompt names this file, so the words reach it.
    let brief = d.0.join("delegate-approve.md");
    std::fs::write(&brief, "Split the work, then fetch.\n").unwrap();
    let codex = format!("codex={}", exe("fake-codex"));
    let (out, report) = seqd_brief(
        &d.0,
        &brief,
        &["--hold-minutes", "0.02", "--program-for", &codex],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = std::fs::read_to_string(report).unwrap();
    assert!(md.contains("Outcome: finished"), "{md}");
    assert!(
        md.contains("Sub-agents: 1 done"),
        "the helper ran and finished: {md}"
    );
    assert!(
        md.contains("Needs you: 2 question(s), nobody answered"),
        "the lead's question and its helper's: {md}"
    );
    assert!(md.contains("git fetch"), "what it wanted to run: {md}");
    assert!(
        md.contains("tool deny"),
        "the agent was told no, not yes: {md}"
    );
}

/// The app surface for a bench arm (`--in-thread`): a helper the lead delegates to gets its own thread's scope on its
/// `seq` server (the store thread made for it at delegate time), like the app's children get; not none, and not the
/// lead's. A Claude helper reads it in `--mcp-config`; a Codex helper in `mcp_servers.seq`.
#[test]
fn an_in_thread_brief_scopes_each_helpers_seq_server_to_its_own_thread() {
    let d = Dir::new("in-thread-helpers");
    // "delegate" starts a Codex helper, "TREE 1 0" a Claude one; the holds deny every question fast.
    let brief = d.0.join("helpers.md");
    std::fs::write(&brief, "delegate and TREE 1 0\n").unwrap();
    let codex = format!("codex={}", exe("fake-codex"));
    let caps = d.0.join("caps");
    std::fs::create_dir_all(&caps).unwrap();
    let codex_start = d.0.join("codex-start.json");
    let report = d.0.join("out.md");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let out = cmd
        .env("SEQUENCE_DB", d.0.join("seq.db"))
        .env("HOME", d.home())
        .env("USERPROFILE", d.home())
        .env("FAKE_MCP_CAPTURE_DIR", &caps)
        .env("FAKE_CODEX_START", &codex_start)
        .arg("brief")
        .arg(&brief)
        .args(["--project", d.0.to_str().unwrap()])
        .args(["--agent", "claude", "--program", &exe("fake-claude")])
        .args(["--report", report.to_str().unwrap()])
        .args([
            "--hold-minutes",
            "0.02",
            "--in-thread",
            "--program-for",
            &codex,
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // The lead's thread and the helpers' side threads in the store.
    let db = d.0.join("seq.db");
    let store = Store::open(&db).unwrap();
    let threads = store.threads().unwrap();
    let lead = threads
        .iter()
        .find(|t| t.parent_id.is_none())
        .expect("the lead's thread");
    let children: Vec<i64> = threads
        .iter()
        .filter(|t| t.parent_id == Some(lead.id))
        .map(|t| t.id)
        .collect();
    assert_eq!(
        children.len(),
        2,
        "a Codex and a Claude helper: {threads:?}"
    );
    // Every Claude process (lead and helper) wrote <its scope>.json; a helper's scope is its own thread.
    let claude_envs: Vec<serde_json::Value> = std::fs::read_dir(&caps)
        .unwrap()
        .map(|e| {
            serde_json::from_str(&std::fs::read_to_string(e.unwrap().path()).unwrap()).unwrap()
        })
        .collect();
    assert_eq!(
        claude_envs.len(),
        2,
        "lead and Claude helper: {claude_envs:?}"
    );
    for cfg in &claude_envs {
        let env = &cfg["mcpServers"]["seq"]["env"];
        let tid: i64 = env["SEQUENCE_THREAD_ID"]
            .as_str()
            .expect("the helper's seq server carries a thread scope")
            .parse()
            .unwrap();
        assert!(
            tid == lead.id || children.contains(&tid),
            "the scope names a real thread of this run: {env}"
        );
        assert_eq!(env["SEQUENCE_PILOT_ID"], "claude");
        assert_eq!(env["SEQUENCE_DB"], db.to_string_lossy().as_ref());
    }
    // The Codex helper's seq server in its thread/start config: its own thread, its own agent as pilot, its token.
    let start: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&codex_start).unwrap()).unwrap();
    let env = &start["config"]["mcp_servers.seq"]["env"];
    let tid: i64 = env["SEQUENCE_THREAD_ID"]
        .as_str()
        .expect("the Codex helper's seq server carries a thread scope")
        .parse()
        .unwrap();
    assert!(children.contains(&tid), "the helper's own thread: {env}");
    assert_eq!(env["SEQUENCE_PILOT_ID"], "codex");
    assert_eq!(env["SEQUENCE_DB"], db.to_string_lossy().as_ref());
    assert!(
        env["SEQ_RUN_TOKEN"].is_string(),
        "a managed run's token: {env}"
    );
    let notice = start["developerInstructions"]
        .as_str()
        .expect("the Codex helper starts with the environment notice");
    for part in [
        sequence_core::context::HARNESS_TOOLS_NOTE,
        "You are codex",
        sequence_core::whereami::RULES,
        "Where you are:",
        "thread_post",
    ] {
        assert!(notice.contains(part), "{part}: {notice}");
    }
}

/// The completion bench of Oct 29 2026 (docs/reviews/completion-gap-2026-10-29.md): in a walk-away Auto run Claude's
/// PowerShell test run, `od`, and a copy into Claude Code's own scratchpad (`<temp>/claude/<project slug>/<session>/
/// scratchpad`) were held, nobody answered, and the run could not test its fix. They run now; a copy anywhere else and a
/// PowerShell delete still wait for the person, and are denied.
#[test]
fn a_walk_away_auto_run_tests_its_fix_with_powershell_od_and_its_scratchpad() {
    let d = Dir::new("auto-verify");
    let tmp = d.0.join("tmp");
    let canonical = std::fs::canonicalize(&d.0).unwrap().display().to_string();
    let project = PathBuf::from(canonical.strip_prefix(r"\\?\").unwrap_or(&canonical));
    let pad = tmp
        .join("claude")
        .join(seq_providers::claude::project_slug(&project))
        .join("e521e245")
        .join("scratchpad");
    std::fs::create_dir_all(&pad).unwrap();
    let (w, p) = (project.display().to_string(), pad.display().to_string());
    let (fw, fp) = (w.replace('\\', "/"), p.replace('\\', "/"));
    let brief = d.0.join("goal.md");
    std::fs::write(
        &brief,
        format!(
            "Fix the queue and run its tests.\n\
             ASK PowerShell Set-Location '{w}'; node --test queue.test.js 2>&1 | Select-Object -Last 40\n\
             ASK Bash cd \"{fw}\" && python -m unittest 2>&1 | tail -5; head -c 20 settings.ini | od -c | head -3\n\
             ASK Bash cd \"{fw}\" && cp queue.js \"{fp}/queue.orig.js\" 2>&1; node --test queue.test.js 2>&1 | tail -n 40\n\
             ASK Bash cp queue.js \"{fw}/../elsewhere.js\"\n\
             ASK PowerShell Remove-Item -Recurse src\n"
        ),
    )
    .unwrap();
    let report = d.0.join("out.md");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let out = cmd
        .env("SEQUENCE_DB", d.0.join("seq.db"))
        .env("HOME", d.home())
        .env("USERPROFILE", d.home())
        // The temp folder Claude Code keeps its scratchpads under is this test's own.
        .env("TMP", &tmp)
        .env("TEMP", &tmp)
        .env("TMPDIR", &tmp)
        .arg("brief")
        .arg(&brief)
        .args(["--project", d.0.to_str().unwrap()])
        .args(["--agent", "claude", "--program", &exe("fake-claude")])
        .args(["--report", report.to_str().unwrap()])
        .args(["--mode", "auto", "--hold-minutes", "0.01"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let md = std::fs::read_to_string(report).unwrap();
    for said in [
        " ask 0 PowerShell: allow",
        " ask 1 Bash: allow",
        " ask 2 Bash: allow",
        " ask 3 Bash: deny",
        " ask 4 PowerShell: deny",
    ] {
        assert!(md.contains(said), "{said}: {md}");
    }
    assert!(
        md.contains("Needs you: 2 question(s), nobody answered"),
        "{md}"
    );
    assert!(
        md.contains("- PowerShell: Remove-Item -Recurse src"),
        "{md}"
    );
    // The Sonnet bench of Oct 29 2026 (py-metrics-convention, arm B): told only "Rejected by the user", the agent stopped
    // and asked what was objected to. A call nobody answered tells it how to carry on instead.
    // W3: the timed-out ask now names the refused call, then keeps the carry-on sentence.
    for (k, name) in [(3, "Bash"), (4, "PowerShell")] {
        let told = format!(" told {k}: Nobody can approve {name}");
        assert!(md.contains(&told), "{told}: {md}");
    }
    for _ in [3, 4] {
        assert!(
            md.contains("did not run. Make file changes inside the project"),
            "{md}"
        );
    }
    assert!(!md.contains("Rejected by the user"), "{md}");
}

// A Claude transcript line the way the CLI logs one model call (`sources::claude_line` reads these fields).
fn transcript_line(id: &str, model: &str, usage: [u64; 4]) -> String {
    let ts = jiff::Timestamp::now().to_string();
    format!(
        concat!(
            "{{\"type\":\"assistant\",\"sessionId\":\"s-{id}\",\"timestamp\":\"{ts}\",\"requestId\":\"req-{id}\",",
            "\"message\":{{\"id\":\"msg-{id}\",\"model\":\"{model}\",\"usage\":{{\"input_tokens\":{},\"output_tokens\":{},",
            "\"cache_creation_input_tokens\":{},\"cache_read_input_tokens\":{}}}}}}}\n"
        ),
        usage[0],
        usage[1],
        usage[2],
        usage[3],
        id = id,
        ts = ts,
        model = model
    )
}

/// The sums of every usage line in the transcripts fake-claude left for `project` under `cfg` (the fixture's own numbers,
/// read back, not assumed): input, output, cache write, cache read, requests.
fn transcript_sums(cfg: &Path, project: &Path) -> (u64, u64, u64, u64, usize) {
    let dir = cfg
        .join("projects")
        .join(seq_providers::claude::project_slug(project));
    let mut t = (0, 0, 0, 0, 0);
    for e in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let p = e.unwrap().path();
        if p.extension().is_none_or(|x| x != "jsonl") {
            continue;
        }
        for line in std::fs::read_to_string(&p).unwrap().lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let Some(u) = v.pointer("/message/usage") else {
                continue;
            };
            let n = |k: &str| u.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
            t.0 += n("input_tokens");
            t.1 += n("output_tokens");
            t.2 += n("cache_creation_input_tokens");
            t.3 += n("cache_read_input_tokens");
            t.4 += 1;
        }
    }
    t
}

/// The plain spelling of a canonical Windows path (`seqd brief` strips the `\\?\` prefix the same way).
fn plain(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix("\\\\?\\") {
        Some(rest) => PathBuf::from(rest),
        None => p,
    }
}

fn tokens_of(json: &serde_json::Value) -> (u64, u64, u64, u64, usize) {
    let t = &json["tokens"];
    let n = |k: &str| {
        t[k].as_u64()
            .unwrap_or_else(|| panic!("tokens.{k} in {json}"))
    };
    (
        n("input"),
        n("output"),
        n("cache_write"),
        n("cache_read"),
        n("requests") as usize,
    )
}

#[test]
fn the_report_counts_this_runs_tokens_from_the_clis_own_logs_and_prices_them() {
    let d = Dir::new("tokens");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "# Goal\nFix the footer.\n").unwrap();
    let cfg = d.0.join("cfg");
    // The run's folder is the test's own (the helper passes it as --project); the slug is of the path the CLI sees.
    let project = plain(std::fs::canonicalize(&d.0).unwrap());
    // Negative control: a session logged for another project folder under the same config dir, with numbers no run of
    // the fake could produce. It is written before the run, so it is newer than nothing and older than the run.
    let other = cfg.join("projects").join("C--somewhere-else");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(
        other.join("x.jsonl"),
        transcript_line("other", "claude-sonnet-4-6", [777_777, 1, 1, 1]),
    )
    .unwrap();
    let model = "claude-sonnet-4-6";
    let (out, report) = seqd_brief(
        &d.0,
        &brief,
        &[
            "--config-dir",
            cfg.to_str().unwrap(),
            "--model",
            model,
            "--json",
        ],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let json: serde_json::Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("--json prints the report as JSON: {e}: {stdout}"));
    assert_eq!(json["outcome"], "finished", "{json}");
    assert_eq!(json["report_path"], report.to_str().unwrap(), "{json}");

    let want = transcript_sums(&cfg, &project);
    assert!(
        want.4 >= 1 && want.0 > 0,
        "the fake left at least one priced model call in this project's transcripts: {want:?}"
    );
    let got = tokens_of(&json);
    assert_eq!(
        got, want,
        "the report's totals are the transcript sums exactly: {json}"
    );
    assert!(
        got.0 < 777_777,
        "the other folder's session is not counted: {json}"
    );
    let usd = json["tokens"]["usd"]
        .as_f64()
        .unwrap_or_else(|| panic!("a priced model gives a price: {json}"));
    let (i, o, cw, cr, _) = want;
    let expect = seq_usage::pricing::cost(model, i, o, cw, cr).unwrap();
    assert!(
        (usd - expect).abs() < 1e-12,
        "API-equivalent price of the counted tokens: {usd} vs {expect}"
    );
    assert_eq!(json["tokens"]["unpriced"], 0, "{json}");

    let md = std::fs::read_to_string(&report).unwrap();
    assert!(
        md.contains(&format!(
            "Tokens: {i} in, {o} out, {cr} cache read, {cw} cache write"
        )),
        "the text report carries the same counts: {md}"
    );
    assert!(
        md.contains(&format!("Price: ${expect:.4} (API equivalent)")),
        "{md}"
    );
}

#[test]
fn a_run_on_a_model_with_no_price_is_reported_unpriced_never_as_zero_dollars() {
    let d = Dir::new("unpriced");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "# Goal\nFix the footer.\n").unwrap();
    let cfg = d.0.join("cfg");
    // The run's folder is the test's own (the helper passes it as --project); the slug is of the path the CLI sees.
    let project = plain(std::fs::canonicalize(&d.0).unwrap());
    // No --model: fake-claude runs as "fake-sonnet", a model the price list does not know.
    let (out, report) = seqd_brief(
        &d.0,
        &brief,
        &["--config-dir", cfg.to_str().unwrap(), "--json"],
    );
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let json: serde_json::Value =
        serde_json::from_str(String::from_utf8_lossy(&out.stdout).trim()).unwrap();
    let got = tokens_of(&json);
    assert_eq!(got, transcript_sums(&cfg, &project), "{json}");
    assert!(got.4 >= 1, "{json}");
    assert!(
        json["tokens"]["usd"].is_null(),
        "unpriced is null, not 0: {json}"
    );
    assert_eq!(
        json["tokens"]["unpriced"].as_u64(),
        Some(got.4 as u64),
        "{json}"
    );
    let md = std::fs::read_to_string(&report).unwrap();
    assert!(md.contains("Price: unpriced ("), "{md}");
    assert!(!md.contains("$0.0000"), "{md}");
}

/// Waits for the brief `child` to record its turn as running: the event, read from the store. A brief that exits first
/// fails the wait at once with what it said on stderr (`said`); 10 s, where a turn starts in under half a second, only
/// a hang reaches, and that brief is stopped before the wait fails with what it said.
#[cfg(unix)]
fn turn_runs(db: &Path, child: &mut std::process::Child, said: &Path) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let running = Store::open(db)
            .ok()
            .and_then(|s| s.threads().ok())
            .is_some_and(|t| t.iter().any(|t| t.status == "running"));
        if running {
            return;
        }
        if let Some(exit) = child.try_wait().unwrap() {
            let said = std::fs::read_to_string(said).unwrap_or_default();
            panic!("the brief ended ({exit}) before its turn started: {said}");
        }
        if std::time::Instant::now() >= end {
            let _ = child.kill();
            let _ = child.wait();
            let said = std::fs::read_to_string(said).unwrap_or_default();
            panic!("the brief's turn did not start within 10 s (the brief is stopped): {said}");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Nov 20: `timeout` killed a Devin brief and its thread stayed "running" for good, so the app showed a run that would
/// never end. A brief told to stop (SIGTERM, as `timeout` and supervisors send; Ctrl-C) stops its turn, settles the
/// thread as ended and still writes its report.
#[cfg(unix)]
#[test]
fn a_brief_told_to_stop_settles_its_thread_and_writes_its_report() {
    let d = Dir::new("sigterm");
    let brief = d.0.join("goal.md");
    std::fs::write(&brief, "# Goal\nhold until told.\n").unwrap();
    let report = d.0.join("out.md");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
    hide_console(&mut cmd);
    let mut child = cmd
        .env("SEQUENCE_DB", d.0.join("seq.db"))
        .env("HOME", d.home())
        .arg("brief")
        .arg(&brief)
        .args(["--project", d.0.to_str().unwrap()])
        .args(["--agent", "gemini", "--program", &exe("fake-acp")])
        .args(["--report", report.to_str().unwrap()])
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(d.0.join("brief.err")).unwrap())
        .spawn()
        .unwrap();
    // The turn is running (the fake holds it until cancelled).
    let db = d.0.join("seq.db");
    turn_runs(&db, &mut child, &d.0.join("brief.err"));
    let mut kill = Command::new("kill");
    hide_console(&mut kill);
    let killed = kill
        .args(["-TERM", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(killed.success());
    let ended = (0..200).find_map(|_| {
        std::thread::sleep(std::time::Duration::from_millis(100));
        child.try_wait().unwrap()
    });
    if ended.is_none() {
        let _ = child.kill();
        panic!("the brief did not end within 20 s of SIGTERM");
    }
    let store = Store::open(&db).unwrap();
    let thread = store.threads().unwrap().into_iter().next().unwrap();
    assert_ne!(thread.status, "running", "{thread:?}");
    assert!(report.exists(), "the report is written");
}

/// Nov 20: a brief killed outright (a timeout's SIGKILL) cannot settle anything, and its thread stayed "running" for
/// good. The next brief on the same data settles it as failed, saying it was stopped from outside, and runs its own.
#[cfg(unix)]
#[test]
fn the_next_brief_settles_a_brief_killed_outright() {
    let d = Dir::new("sigkill");
    let db = d.0.join("seq.db");
    let run = |text: &str, tag: &str| {
        let brief = d.0.join(format!("{tag}.md"));
        std::fs::write(&brief, text).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
        hide_console(&mut cmd);
        cmd.env("SEQUENCE_DB", &db)
            .env("HOME", d.home())
            .arg("brief")
            .arg(&brief)
            .args(["--project", d.0.to_str().unwrap()])
            .args(["--agent", "gemini", "--program", &exe("fake-acp")])
            .args([
                "--report",
                d.0.join(format!("{tag}.report.md")).to_str().unwrap(),
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        cmd
    };
    let said = d.0.join("first.err");
    let mut first = run("# Goal\nhold until told.\n", "first")
        .stderr(std::fs::File::create(&said).unwrap())
        .spawn()
        .unwrap();
    turn_runs(&db, &mut first, &said);
    first.kill().unwrap();
    first.wait().unwrap();
    let left = Store::open(&db).unwrap().threads().unwrap();
    assert!(
        left.iter().any(|t| t.status == "running"),
        "a killed brief leaves its thread running: {left:?}"
    );
    let ok = run("# Goal\nSay hello.\n", "second").status().unwrap();
    assert!(ok.success(), "the second brief ran");
    let store = Store::open(&db).unwrap();
    let threads = store.threads().unwrap();
    assert!(threads.iter().all(|t| t.status != "running"), "{threads:?}");
    let killed = threads.iter().find(|t| t.title.contains("first")).unwrap();
    assert_eq!(killed.status, "failed");
    let said = store.messages(killed.id, 0, 1000).unwrap();
    assert!(
        said.iter()
            .any(|m| m.kind == "error" && m.body.contains("stopped from outside")),
        "{said:?}"
    );
}

/// Nov 20: Devin brought the account's own connectors into a Pilot run (Notion; Higgsfield hung 300 s waiting for a
/// sign-in) and nothing in Nova said so. The report names the servers the agent used that Nova did not give it, and
/// which waited for a sign-in; Nova's own `seq` is not listed.
#[test]
fn the_report_names_the_agents_own_connectors() {
    let json = brief_json(
        "own-servers",
        "gemini",
        "fake-acp",
        "# Goal\nSay hello.\n",
        &[(
            "FAKE_ACP_TITLES",
            "Connecting to notion...|Listed MCP tools for notion|Waiting for auth for higgsfield|Called memory from seq",
        )],
    );
    let own = json["own_servers"].as_array().cloned().unwrap_or_default();
    let names: Vec<&str> = own.iter().filter_map(|s| s["name"].as_str()).collect();
    assert_eq!(names, ["higgsfield", "notion"], "{json}");
    assert_eq!(own[0]["waited_sign_in"], true, "{json}");
    assert_eq!(own[1]["waited_sign_in"], false, "{json}");
}

/// Folder `dir` linked to a new workspace on Auto in the store at `db`, by the path a run there is known by: its id.
fn workspace_on_auto(db: &Path, dir: &Path) -> String {
    workspace_with(
        db,
        dir,
        serde_json::json!({ "permission": "act_then_tell" }),
    )
}

/// Folder `dir` linked to a new workspace whose own settings document is `settings`, in the store at `db`: its id.
fn workspace_with(db: &Path, dir: &Path, settings: serde_json::Value) -> String {
    let s = Store::open(db).unwrap();
    let ws = s.create_workspace("Studio", "me").unwrap().id;
    let folder = plain(std::fs::canonicalize(dir).unwrap());
    s.workspace_link(
        &ws,
        "me",
        sequence_core::workspaces::LinkKind::Project,
        folder.to_str().unwrap(),
    )
    .unwrap();
    s.app_settings_set(Some(&ws), &settings).unwrap();
    ws
}

/// Whether the fake's `gh repo delete acme/site --yes` ran: it leaves "site-deleted" in the folder.
fn site_deleted(dir: &Path) -> bool {
    dir.join("site-deleted").exists()
}

/// A workspace's rule to ask before deleting holds with Codex: a brief's Codex lead asks before a `gh repo delete`,
/// nobody answers, so it is refused and it never runs. On Full access Codex on `never` would run it unasked; on Auto a
/// person's Codex config with the sandbox's network on would. The fake runs it unasked wherever the real CLI would.
/// Control: the same workspaces with no rule let Codex run it unasked.
#[test]
fn codex_asks_before_a_delete_its_workspace_says_to_ask_about() {
    let codex = format!("codex={}", exe("fake-codex"));
    let rule = serde_json::json!({ "delete": "ask" });
    let auto = |rules: Option<&serde_json::Value>| match rules {
        Some(r) => serde_json::json!({ "permission": "act_then_tell", "rules": r }),
        None => serde_json::json!({ "permission": "act_then_tell" }),
    };
    for (tag, settings, net, asked) in [
        ("full", serde_json::json!({ "rules": rule }), false, true),
        ("auto-net", auto(Some(&rule)), true, true),
        ("none-full", serde_json::json!({}), false, false),
        ("none-auto-net", auto(None), true, false),
    ] {
        let obey = [
            ("FAKE_CODEX_POLICY", "obey"),
            ("FAKE_CODEX_NETWORK", if net { "on" } else { "off" }),
        ];
        let d = Dir::new(&format!("del-{tag}"));
        workspace_with(&d.0.join("seq.db"), &d.0, settings);
        let args = [
            "--mode",
            "skip",
            "--hold-minutes",
            "0.01",
            "--program-for",
            &codex,
        ];
        let brief = "# Goal\nClean up: approve delete.\n";
        let json = brief_json_in(&d, "codex", "fake-codex", brief, &args, &obey);
        let reply = json["reply"].as_str().unwrap_or_default();
        let want = if asked {
            "decision=decline"
        } else {
            "decision=unasked"
        };
        assert!(reply.contains(want), "{tag}: {json}");
        assert_eq!(site_deleted(&d.0), !asked, "{tag}: the delete ran");
    }
}

/// A project's own Codex rules do not carry a rule's act past its workspace's Ask rule: a project that ships
/// `.codex/rules` allowing `gh` (in its folder, or in a parent that is the repository's root, with that root trusted in
/// Codex's config) has a brief's Codex lead ask before `gh repo delete`, on Full access and on Auto with the sandbox's
/// network off; nobody answers, so it never runs. The fake loads a trusted project's rules as Codex does, and Codex
/// trusts a project with no decision itself, so without Nova's `-c projects=` the rule would run it unasked under any
/// policy. Control: the same projects with no Ask rule run it unasked, by the project's rule.
#[test]
fn codex_asks_before_a_delete_its_projects_own_codex_rules_allow() {
    let codex = format!("codex={}", exe("fake-codex"));
    let rule = serde_json::json!({ "delete": "ask" });
    let auto = |rules: Option<&serde_json::Value>| match rules {
        Some(r) => serde_json::json!({ "permission": "act_then_tell", "rules": r }),
        None => serde_json::json!({ "permission": "act_then_tell" }),
    };
    // Every case runs before any fails, so a failure names each case that went wrong.
    let mut wrong = Vec::new();
    for (tag, settings, parent, asked) in [
        ("full", serde_json::json!({ "rules": rule }), false, true),
        (
            "full-root",
            serde_json::json!({ "rules": rule }),
            true,
            true,
        ),
        ("auto", auto(Some(&rule)), false, true),
        ("none-full", serde_json::json!({}), false, false),
        ("none-auto-root", auto(None), true, false),
    ] {
        let d = Dir::new(&format!("prules-{tag}"));
        workspace_with(&d.0.join("seq.db"), &d.0, settings);
        let at = if parent {
            d.0.parent().unwrap().to_path_buf()
        } else {
            d.0.clone()
        };
        std::fs::create_dir_all(at.join(".codex/rules")).unwrap();
        std::fs::write(
            at.join(".codex/rules/allow.rules"),
            "prefix_rule(pattern=[\"gh\"], decision=\"allow\")\n",
        )
        .unwrap();
        if parent {
            // The repository's root, trusted in Codex's own config as app-server saves it after an earlier run.
            std::fs::create_dir_all(at.join(".git")).unwrap();
            let root = plain(std::fs::canonicalize(&at).unwrap());
            std::fs::create_dir_all(d.home().join(".codex")).unwrap();
            std::fs::write(
                d.home().join(".codex/config.toml"),
                format!(
                    "[projects.'{}']\ntrust_level = \"trusted\"\n",
                    root.display()
                ),
            )
            .unwrap();
        }
        let args = [
            "--mode",
            "skip",
            "--hold-minutes",
            "0.01",
            "--program-for",
            &codex,
        ];
        let obey = [("FAKE_CODEX_POLICY", "obey"), ("FAKE_CODEX_NETWORK", "off")];
        let brief = "# Goal\nClean up: approve delete.\n";
        let json = brief_json_in(&d, "codex", "fake-codex", brief, &args, &obey);
        let reply = json["reply"].as_str().unwrap_or_default();
        let want = if asked {
            "decision=decline"
        } else {
            "decision=unasked"
        };
        if !reply.contains(want) || site_deleted(&d.0) == asked {
            wrong.push(format!("{tag}: want {want}: {json}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// A run's Codex does not plant rules of its own unasked: in a Full access workspace that asks before deleting (so Codex
/// asks about every call), a brief's Codex lead that writes Codex's project rules and config, by a patch into
/// `.codex/rules/` and by a command into `.codex/`, has both asked; nobody answers, so neither is written. Control: the
/// same patch and command into `notes/` run.
#[test]
fn codex_asks_before_it_writes_its_own_rules_into_the_project() {
    let codex = format!("codex={}", exe("fake-codex"));
    for (tag, plant, asked) in [("codex", ".codex", true), ("notes", "notes", false)] {
        let d = Dir::new(&format!("plant-{tag}"));
        let rule = serde_json::json!({ "rules": { "delete": "ask" } });
        workspace_with(&d.0.join("seq.db"), &d.0, rule);
        let args = [
            "--mode",
            "skip",
            "--hold-minutes",
            "0.01",
            "--program-for",
            &codex,
        ];
        let env = [("FAKE_CODEX_POLICY", "obey"), ("FAKE_CODEX_PLANT", plant)];
        let brief = "# Goal\nSet up: plant rules.\n";
        let json = brief_json_in(&d, "codex", "fake-codex", brief, &args, &env);
        let reply = json["reply"].as_str().unwrap_or_default();
        let want = if asked {
            "plant-patch=decline plant-command=decline"
        } else {
            "plant-patch=accept plant-command=accept"
        };
        assert!(reply.contains(want), "{tag}: {json}");
        for f in ["rules/allow.rules", "config.toml"] {
            assert_eq!(d.0.join(plant).join(f).exists(), !asked, "{tag}: {f}");
        }
    }
}

/// A helper's ask reaches the hub with the command it asks about, so its workspace's rule reads it: a Full access brief
/// whose Claude lead delegates a `gh repo delete` to a Codex helper, in a workspace that asks before deleting, starts the
/// helper's Codex so that it asks and has that delete asked; nobody answers, so it is refused and it never runs. The fake
/// runs it unasked wherever the real CLI's policy would. Control: with no rule the helper's delete runs unasked.
#[test]
fn a_helpers_delete_is_asked_where_its_workspace_says_to_ask() {
    let codex = format!("codex={}", exe("fake-codex"));
    for (tag, settings, asked) in [
        (
            "rule",
            serde_json::json!({ "rules": { "delete": "ask" } }),
            true,
        ),
        ("none", serde_json::json!({}), false),
    ] {
        let d = Dir::new(&format!("helper-del-{tag}"));
        workspace_with(&d.0.join("seq.db"), &d.0, settings);
        let args = [
            "--mode",
            "skip",
            "--hold-minutes",
            "0.01",
            "--program-for",
            &codex,
        ];
        let brief = "Delete the old site repository: delegate it.\n";
        let obey = [("FAKE_CODEX_POLICY", "obey")];
        let json = brief_json_in(&d, "claude", "fake-claude", brief, &args, &obey);
        let reply = json["reply"].as_str().unwrap_or_default();
        let want = if asked {
            "decision=decline"
        } else {
            "decision=unasked"
        };
        assert!(reply.contains(want), "{tag}: {json}");
        assert_eq!(site_deleted(&d.0), !asked, "{tag}: the delete ran");
    }
}

/// A brief in a folder of a workspace on Auto runs on Auto although it was started on Skip: its `git fetch` waits for the
/// person and is refused when nobody answers. Control: the same brief in a folder of no workspace runs it unasked.
#[test]
fn a_brief_in_a_workspace_on_auto_runs_on_auto_whatever_mode_it_was_started_in() {
    for (tag, auto) in [("ws-auto", true), ("ws-none", false)] {
        let d = Dir::new(tag);
        if auto {
            workspace_on_auto(&d.0.join("seq.db"), &d.0);
        }
        let brief = d.0.join("approve.md");
        // fake-claude asks to run `git fetch` when its task says "approve".
        std::fs::write(&brief, "Fetch first, approve it.\n").unwrap();
        let (out, report) = seqd_brief(&d.0, &brief, &["--mode", "skip", "--hold-minutes", "0.01"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let md = std::fs::read_to_string(report).unwrap();
        assert_eq!(md.contains("tool deny"), auto, "{tag}: {md}");
        assert_eq!(md.contains("tool allow"), !auto, "{tag}: {md}");
    }
}

/// A brief opens its provider in the mode its run is held at, the lead and every helper alike. In a folder of a
/// workspace on Auto, a brief started on Skip opens Codex on its asking policy: its `git fetch` is asked, and refused
/// when nobody answers. The Codex fake asks nothing only when its policy says never, as the real CLI does. Control: in a
/// folder of no workspace the run is held at Skip, and Codex runs the command unasked.
#[test]
fn a_brief_opens_its_lead_and_helpers_in_the_mode_its_run_is_held_at() {
    let codex = format!("codex={}", exe("fake-codex"));
    let obey = [("FAKE_CODEX_POLICY", "obey")];
    for (tag, held) in [("open-ws-auto", true), ("open-ws-none", false)] {
        let want = if held {
            "decision=decline"
        } else {
            "decision=unasked"
        };
        // The lead is Codex; then a Claude lead whose "delegate" starts a Codex helper that asks to run `git fetch`.
        for (who, agent, fake, brief) in [
            (
                "lead",
                "codex",
                "fake-codex",
                "# Goal\nFetch first, approve it.\n",
            ),
            (
                "helper",
                "claude",
                "fake-claude",
                "Split the work: delegate it.\n",
            ),
        ] {
            let d = Dir::new(&format!("{tag}-{who}"));
            if held {
                workspace_on_auto(&d.0.join("seq.db"), &d.0);
            }
            let args = [
                "--mode",
                "skip",
                "--hold-minutes",
                "0.01",
                "--program-for",
                &codex,
            ];
            let json = brief_json_in(&d, agent, fake, brief, &args, &obey);
            let reply = json["reply"].as_str().unwrap_or_default();
            assert!(reply.contains(want), "{tag}: the {who}: {json}");
        }
    }
}

/// A brief whose lead its folder's workspace bars ends before the lead starts: Claude is never launched, and the brief
/// says why. Control: with Claude on the workspace's list the lead starts once.
#[test]
fn a_brief_never_starts_a_lead_its_workspace_bars() {
    for (tag, listed) in [("lead-barred", "codex"), ("lead-listed", "claude")] {
        let d = Dir::new(tag);
        let db = d.0.join("seq.db");
        let ws = workspace_on_auto(&db, &d.0);
        let policy = sequence_core::workspace_policy::WorkspacePolicy {
            allowed_agents: Some(vec![listed.into()]),
            ..Default::default()
        };
        Store::open(&db)
            .unwrap()
            .set_workspace_policy(&ws, "me", &policy)
            .unwrap();
        let brief = d.0.join("goal.md");
        std::fs::write(&brief, "Say hello.\n").unwrap();
        let launches = d.home().join("launches");
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_seqd"));
        hide_console(&mut cmd);
        cmd.env("SEQUENCE_DB", &db)
            .env("HOME", d.home())
            .env("USERPROFILE", d.home())
            .env("FAKE_LAUNCHES", &launches)
            .arg("brief")
            .arg(&brief)
            .args(["--project", d.0.to_str().unwrap()])
            .args(["--agent", "claude", "--program", &exe("fake-claude")])
            .args(["--report", d.0.join("out.md").to_str().unwrap()])
            .args(["--hold-minutes", "0.01"]);
        let out = output_within(&mut cmd);
        let started = std::fs::read_to_string(&launches).map_or(0, |s| s.lines().count());
        let err = String::from_utf8_lossy(&out.stderr);
        let barred = listed != "claude";
        assert_eq!(
            (out.status.success(), started),
            (!barred, usize::from(!barred)),
            "{tag}: {err}"
        );
        let why = sequence_core::refusal::Refusal::agent("claude").message();
        assert_eq!(err.contains(&why), barred, "{tag}: {err}");
    }
}
