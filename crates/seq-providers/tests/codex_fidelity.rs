//! Codex app-server fidelity against fake-codex (docs/POLISH-PLAN.md 0.2, 0.4, 0.7, 0.9, 0.10, 0.11): what the person
//! sees of a Codex turn is what Codex did, once, and a Codex that dies or asks for something Sequence cannot answer ends
//! the turn promptly with the reason. No real CLI, account or network.
use async_trait::async_trait;
use seq_providers::failover::{drive, Host};
use seq_providers::test_support::isolated;
use seq_providers::{codex, AccountEnv, AgentEvent, Decision, Session, SessionSpec};
use sequence_core::failover::Candidate;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

fn bin(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/fake-bins")
        .join(format!("{name}{}", if cfg!(windows) { ".cmd" } else { "" }))
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let n = uniq();
        let p = std::env::temp_dir().join(format!("seqp-cx-{tag}-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A Codex spec on fake-codex with its own CODEX_HOME and `env` set; the folder lives as long as the returned guard.
fn spec(tag: &str, env: &[(&str, String)]) -> (SessionSpec, TempDir) {
    let home = TempDir::new(tag);
    let mut vars = vec![(
        "CODEX_HOME".to_string(),
        home.0.to_string_lossy().into_owned(),
    )];
    vars.extend(env.iter().map(|(k, v)| (k.to_string(), v.clone())));
    let account = AccountEnv {
        account_id: "acc_codex".into(),
        provider: "codex".into(),
        config_dir: home.0.clone(),
        env: vars.into(),
    };
    // Each session works in its own folder: the fake writes an approved patch for real.
    let mut spec = SessionSpec::new(bin("fake-codex"), account);
    spec.cwd = home.0.join("work");
    std::fs::create_dir_all(&spec.cwd).unwrap();
    (spec, home)
}

/// Read events until `stop` matches; returns everything seen.
async fn until(s: &mut dyn Session, stop: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut seen = vec![];
    loop {
        let ev = tokio::time::timeout(Duration::from_secs(10), s.events().recv())
            .await
            .expect("timed out waiting for event")
            .expect("event stream closed");
        let done = stop(&ev);
        seen.push(ev);
        if done {
            return seen;
        }
    }
}

fn is_done(e: &AgentEvent) -> bool {
    matches!(e, AgentEvent::Done { .. })
}

fn text(evs: &[AgentEvent]) -> String {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Text { delta, .. } => Some(delta.as_str()),
            _ => None,
        })
        .collect()
}

fn thinking(evs: &[AgentEvent]) -> Vec<&str> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Thinking { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// A host for one plain turn: it allows every question and has nowhere to fail over to.
struct OneTurn;

#[async_trait]
impl Host for OneTurn {
    async fn open(&self, _agent: &str, _program: &Path) -> Result<Box<dyn Session>, String> {
        Err("this test opens no other session".into())
    }
    async fn approve(&self, _tool: &str, _input: serde_json::Value) -> Decision {
        Decision::Allow
    }
    fn account_id(&self, agent: &str) -> String {
        format!("acc_{agent}")
    }
    async fn candidates(&self, _current: &str) -> Vec<Candidate> {
        vec![]
    }
}

/// Two agent messages in one turn (a commentary message, then the answer) must not run together as
/// "...help with the project.Hi! What would you like...". The second starts a paragraph of its own; one message split
/// into deltas stays whole.
#[tokio::test]
async fn two_agent_messages_in_one_turn_are_separate_paragraphs() {
    let (spec1, _h1) = spec("two-messages", &[]);
    let mut s = codex::CodexSession::start(spec1).await.unwrap();
    s.prompt("two messages").await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(
        t.contains(
            "Hi! I'm ready to help with the project.\n\nHi! What would you like me to work on?"
        ),
        "{t:?}"
    );
    assert!(!t.contains("project.Hi!"), "{t:?}");
    assert_eq!(t.matches("What would you").count(), 1, "shown once: {t:?}");
    // The next turn starts clean: its first message has no paragraph break before it.
    s.prompt("stream reply").await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(!t.contains("\n\nThe parser"), "{t:?}");
    s.close().await;
}

/// Each text event as the run sends it on: its words and the phase it declares (`None` when it declares none).
fn phases(evs: &[AgentEvent]) -> Vec<(String, Option<String>)> {
    evs.iter()
        .map(|e| serde_json::to_value(e).unwrap())
        .filter(|v| v["type"] == "text")
        .map(|v| {
            (
                v["delta"].as_str().unwrap().to_string(),
                v["phase"].as_str().map(String::from),
            )
        })
        .collect()
}

/// Codex declares what each agent message is (`agentMessage.phase`, on `item/started` before its first delta): every
/// delta of a message carries its phase, so narration and the answer are told apart from the first word. A partial
/// answer stays an answer through the checks after it. A null phase (a legacy model's) declares nothing.
#[tokio::test]
async fn every_codex_delta_carries_its_messages_declared_phase() {
    let (spec1, _h1) = spec("phase", &[]);
    let mut s = codex::CodexSession::start(spec1).await.unwrap();
    let declared = |evs: &[AgentEvent]| -> Vec<(String, String)> {
        phases(evs)
            .into_iter()
            .filter_map(|(d, p)| Some((d, p?)))
            .collect()
    };
    let pair = |d: &str, p: &str| (d.to_string(), p.to_string());
    s.prompt("two messages").await.unwrap();
    assert_eq!(
        declared(&until(&mut s, is_done).await),
        [
            pair("Hi! I'm ready ", "commentary"),
            pair("to help with the project.", "commentary"),
            pair("\n\nHi! What would you ", "final_answer"),
            pair("like me to work on?", "final_answer"),
        ]
    );
    s.prompt("report then check").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert_eq!(
        declared(&evs),
        [
            pair("- Reading the parser\n", "commentary"),
            pair("- Then the tests", "commentary"),
            pair("\n\nThe parser is fixed: ", "partial_answer"),
            pair("the null check was missing.", "partial_answer"),
            pair("\n\nChecks passed.", "final_answer"),
        ]
    );
    let steps = evs
        .iter()
        .filter(|e| matches!(e, AgentEvent::Step { .. }))
        .count();
    assert!(steps >= 2, "the read and the check: {evs:?}");
    s.prompt("stream reply").await.unwrap();
    let said = phases(&until(&mut s, is_done).await);
    assert!(
        said.iter().any(|(d, _)| d.contains("The parser ")),
        "{said:?}"
    );
    assert!(said.iter().all(|(_, p)| p.is_none()), "{said:?}");
    s.close().await;
}

/// An app-server that declares a message's phase only when the message completes (none on `item/started`) still
/// declares it: its words streamed undeclared, so the driver marks them as the item completes, an empty text event with
/// the phase right after them, as Claude's marks are.
#[tokio::test]
async fn a_phase_declared_only_on_completion_marks_the_words_that_streamed() {
    let (spec1, _h1) = spec("phase-done", &[]);
    let mut s = codex::CodexSession::start(spec1).await.unwrap();
    s.prompt("phase when done").await.unwrap();
    // After the fake's echo of the prompt.
    let said: Vec<_> = phases(&until(&mut s, is_done).await)
        .into_iter()
        .skip_while(|(d, _)| d.starts_with("codex_home="))
        .collect();
    let piece = |d: &str, p: Option<&str>| (d.to_string(), p.map(String::from));
    assert_eq!(
        said,
        [
            piece("Looking at ", None),
            piece("the parser.", None),
            piece("", Some("commentary")),
            piece("\n\nIt is ", None),
            piece("fixed.", None),
            piece("", Some("final_answer")),
        ]
    );
    s.close().await;
}

/// 0.2: the app-server streams a reply as `item/agentMessage/delta` with its `itemId`, then sends the whole item in
/// `item/completed`. The reply shows once, in the events and in what `drive` returns. Reasoning streams as summary
/// deltas: each summary part shows once, as its own Thinking, and a reasoning item that did not stream shows its
/// `summary` array.
#[tokio::test]
async fn a_streamed_codex_reply_and_its_reasoning_show_once() {
    const REPLY: &str = "The parser is fixed.";
    let (spec1, _h1) = spec("stream", &[]);
    let mut s = codex::CodexSession::start(spec1).await.unwrap();
    s.prompt("stream reply").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let t = text(&evs);
    assert_eq!(t.matches(REPLY).count(), 1, "{t}");
    assert_eq!(
        thinking(&evs),
        [
            "Reading the parser",
            "Planning the fix",
            "Checking the tests"
        ],
        "{evs:?}"
    );
    s.close().await;

    // Through the turn driver: the returned reply holds it once too.
    let (spec2, _h2) = spec("stream-drive", &[]);
    let session = seq_providers::open(isolated(spec2)).await.unwrap();
    let (tx, mut rx) = mpsc::channel(256);
    let (_keep, mut stop) = oneshot::channel::<()>();
    let reply = tokio::time::timeout(
        Duration::from_secs(10),
        drive(
            &OneTurn,
            session,
            "codex",
            "stream reply",
            None,
            &tx,
            &mut stop,
        ),
    )
    .await
    .expect("the turn ends");
    drop(tx);
    assert_eq!(reply.matches(REPLY).count(), 1, "{reply}");
    let mut forwarded = vec![];
    while let Some(e) = rx.recv().await {
        forwarded.push(e);
    }
    assert_eq!(text(&forwarded).matches(REPLY).count(), 1);
}

/// 0.4: a server request that is none of the approvals (a dynamic tool call, `item/tool/call`) is answered at once with
/// JSON-RPC error -32601, the person sees a failed step naming the method, and the turn goes on to its end instead of
/// Codex waiting forever. (Contract changed from an Error: since item 0.1 any Error ends the turn as Failed, and a
/// declined optional request must not fail a turn Codex completes. The request was `item/tool/requestUserInput` until
/// docs/genui-plan.md slice 5c made that one a question for the person; the unknown request is now a dynamic tool call.)
#[tokio::test]
async fn an_unknown_codex_request_is_declined_at_once_and_the_turn_ends() {
    let probe = TempDir::new("ask-probe");
    let file = probe.0.join("ask.json");
    let (spec, _h) = spec(
        "ask",
        &[("FAKE_CODEX_ASK", file.to_string_lossy().into_owned())],
    );
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("call a dynamic tool").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let got: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("fake-codex got a reply"))
            .unwrap();
    assert_eq!(got["reply"]["id"], 103, "{got}");
    assert_eq!(got["reply"]["error"]["code"], -32601, "{got}");
    assert!(
        got["seconds"].as_f64().unwrap() < 1.0,
        "the reply took {}s",
        got["seconds"]
    );
    assert!(
        evs.iter().any(|e| matches!(e, AgentEvent::Step { label, status: sequence_core::StepStatus::Failed, .. } if label.contains("item/tool/call"))),
        "{evs:?}"
    );
    assert!(
        !evs.iter().any(|e| matches!(e, AgentEvent::Error { .. })),
        "a declined request is not an error: {evs:?}"
    );
    assert!(text(&evs).contains("called=error"), "{}", text(&evs));
    // Negative control: an approval request is still a question for the person, not declined.
    s.prompt("approve then hold").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    assert!(
        !evs.iter().any(|e| matches!(e, AgentEvent::Error { .. })),
        "{evs:?}"
    );
    s.close().await;
}

/// docs/genui-plan.md slice 5c: Codex's own question (`item/tool/requestUserInput`) is asked of the person as our card
/// (tool `request_user_input`), and an Allow with the card's answers goes back by question id. A Deny answers nothing,
/// and a secret question is never asked: it is declined at once.
#[tokio::test]
async fn a_codex_question_is_asked_as_ours_and_takes_its_answers() {
    use sequence_core::asks::{vendor_answer, vendor_fields};
    let (spec, _h) = spec("ask-ours", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    let ask = |evs: &[AgentEvent]| {
        evs.iter()
            .find_map(|e| match e {
                AgentEvent::Approval {
                    id, tool, input, ..
                } => Some((id.clone(), tool.clone(), input.clone())),
                _ => None,
            })
            .expect("asked")
    };
    s.prompt("ask user").await.unwrap();
    let (id, tool, input) = ask(&until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await);
    assert_eq!(tool, "request_user_input");
    assert!(vendor_fields(&tool, &input).is_some(), "our card: {input}");
    let answers = vendor_answer(
        &tool,
        &input,
        &serde_json::json!({"q0": "main", "q1": "Team"}),
    )
    .unwrap();
    s.respond_with(&id, Decision::Allow, Some(&answers.to_string()))
        .await
        .unwrap();
    let said = text(&until(&mut s, is_done).await);
    assert!(
        said.contains(
            r#"asked={"answers": {"q1": {"answers": ["main"]}, "q2": {"answers": ["Team"]}}}"#
        ),
        "{said}"
    );
    // Declined: no answers.
    s.prompt("ask user").await.unwrap();
    let (id, ..) = ask(&until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await);
    s.respond_with(&id, Decision::Deny, None).await.unwrap();
    let said = text(&until(&mut s, is_done).await);
    assert!(said.contains(r#"asked={"answers": {}}"#), "{said}");
    // A secret question is not asked.
    s.prompt("ask secret").await.unwrap();
    let evs = until(&mut s, is_done).await;
    assert!(
        !evs.iter().any(|e| matches!(e, AgentEvent::Approval { .. })),
        "{evs:?}"
    );
    assert!(text(&evs).contains("asked=error"), "{}", text(&evs));
    s.close().await;
}

const WHY: &str = "unknown variant `danger-zone`";

/// A hang net, not a speed assertion (ticket 30). "Fails fast" is a property of where the failure comes from: the dead CLI's own
/// exit and stderr, not the 30 s call cap running out. A wall-clock window (the old 2 s) measures the machine's load as much as
/// the code and missed under a busy host. The tests below assert the source of the error instead, which no load can change; this
/// bound only stops a regression that hangs from hanging the suite. It sits above the 30 s cap so the cap's own Timeout error
/// (which the tests reject by variant) is what a regression to the cap produces.
const HANG_NET: Duration = Duration::from_secs(90);

/// The start or prompt failed because the child died, not because a cap lapsed.
fn not_the_cap(e: &seq_providers::Error) {
    assert!(
        !matches!(e, seq_providers::Error::Timeout(_)),
        "the failure came from the call cap running out, not from the dead CLI: {e}"
    );
}

/// 0.9: a Codex that cannot take `thread/start` says why on stderr and exits 1. The start fails from that exit (not at the
/// 30 s call cap) and its error carries the CLI's own words.
#[tokio::test]
async fn a_codex_that_dies_at_start_fails_fast_and_says_why() {
    let (spec, _h) = spec("die-start", &[("FAKE_DIE_ON", "thread/start".into())]);
    let err = match tokio::time::timeout(HANG_NET, codex::CodexSession::start(spec))
        .await
        .expect("the start hung")
    {
        Ok(_) => panic!("a CLI that exited cannot have started"),
        Err(e) => {
            not_the_cap(&e);
            e.to_string()
        }
    };
    assert!(err.contains(WHY), "{err}");
    // The same CLI, told nothing it cannot take, starts: the failure above is the dying request's.
    let (spec, _h2) = spec_ok();
    codex::CodexSession::start(spec)
        .await
        .unwrap()
        .close()
        .await;
}

fn spec_ok() -> (SessionSpec, TempDir) {
    spec("die-none", &[("FAKE_DIE_ON", "never/sent".into())])
}

/// 0.9: a Codex that dies on `turn/start` fails the prompt at once (its pending call is cleared at the end of its output)
/// and the Exit that follows carries the end of its stderr.
#[tokio::test]
async fn a_codex_that_dies_mid_session_ends_with_its_stderr_tail() {
    let (spec, _h) = spec("die-turn", &[("FAKE_DIE_ON", "turn/start".into())]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    let prompted = tokio::time::timeout(HANG_NET, s.prompt("hello"))
        .await
        .expect("the prompt hung");
    assert!(prompted.is_err(), "{prompted:?}");
    not_the_cap(prompted.as_ref().unwrap_err());
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Exit { .. })).await;
    let tail = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Exit { stderr_tail, .. } => Some(stderr_tail.clone()),
            _ => None,
        })
        .unwrap();
    assert!(tail.contains(WHY), "{tail:?}");
}

/// 0.9 for ACP: an agent that dies on `initialize` fails the start from its exit, with its stderr in the error. fake-codex
/// stands in for the agent: it reads the ACP `initialize` request like its own and dies on it.
#[tokio::test]
async fn an_acp_agent_that_dies_at_start_fails_fast_and_says_why() {
    let (spec, _h) = spec("die-acp", &[("FAKE_DIE_ON", "initialize".into())]);
    let err = match tokio::time::timeout(HANG_NET, seq_providers::acp::AcpSession::start(spec))
        .await
        .expect("the start hung")
    {
        Ok(_) => panic!("an agent that exited cannot have started"),
        Err(e) => {
            not_the_cap(&e);
            e.to_string()
        }
    };
    assert!(err.contains(WHY), "{err}");
}

/// 0.10: `thread/resume` re-applies this run's settings: the folder, its approval policy and sandbox (full auto since Dec
/// 4: `never` with no sandbox), and the config with the harness server for this run's id, exactly as `thread/start`
/// would. Without them a resumed thread lost the harness and ran with Codex's own defaults (a read-only workspace).
#[tokio::test]
async fn a_codex_resume_keeps_the_runs_folder_sandbox_policy_and_harness() {
    let probe = TempDir::new("resume-probe");
    let project = TempDir::new("resume-project");
    let file = probe.0.join("resume.json");
    let (mut spec, _h) = spec(
        "resume",
        &[("FAKE_CODEX_RESUME", file.to_string_lossy().into_owned())],
    );
    spec.cwd = project.0.clone();
    spec.resume = Some("thr_resumed".into());
    spec.mcp_servers.push(seq_providers::McpServerSpec {
        name: "seq".into(),
        command: "C:/Sequence/seqd.exe".into(),
        args: vec!["mcp".into(), "--run".into(), "t7-codex-2".into()],
        env: vec![],
    });
    let mut want = codex::thread_start_params(&spec);
    want["threadId"] = "thr_resumed".into();
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    assert_eq!(s.id().as_deref(), Some("thr_resumed"));
    let got: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(got, want);
    assert_eq!(
        (&got["sandbox"], &got["approvalPolicy"]),
        (&"danger-full-access".into(), &"never".into())
    );
    assert_eq!(
        got["config"]["mcp_servers.seq"]["args"][2], "t7-codex-2",
        "{got}"
    );
    // What it does: the resumed thread may write in the project folder.
    s.prompt("save notes").await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(t.contains("saved notes.md"), "{t}");
    assert!(project.0.join("notes.md").exists());
    s.close().await;
}

/// (status, id, label) of every step, in order.
fn steps(evs: &[AgentEvent]) -> Vec<(sequence_core::event::StepStatus, String, String)> {
    evs.iter()
        .filter_map(|e| match e {
            AgentEvent::Step {
                status, id, label, ..
            } => Some((*status, id.clone().unwrap_or_default(), label.clone())),
            _ => None,
        })
        .collect()
}

/// 0.11: a command, a tool call and a patch show as running from their `item/started`, and their `item/completed`
/// resolves the same row: one id from start to end.
#[tokio::test]
async fn codex_steps_run_from_their_start_and_end_under_the_same_id() {
    use sequence_core::event::StepStatus::{Done, Running};
    let (spec, _h) = spec("steps", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("run tests").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let ran = |st, id: &str, label: &str| (st, id.to_string(), label.to_string());
    assert_eq!(
        steps(&evs),
        [
            ran(Running, "cmd_1", "Ran"),
            ran(Done, "cmd_1", "Ran"),
            ran(Running, "mcp_9", "Used search in linear"),
            ran(Done, "mcp_9", "Used search in linear"),
        ]
    );
    s.prompt("change files").await.unwrap();
    let mut evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let id = evs
        .iter()
        .find_map(|e| match e {
            AgentEvent::Approval { id, .. } => Some(id.clone()),
            _ => None,
        })
        .unwrap();
    s.respond(&id, Decision::Allow).await.unwrap();
    evs.extend(until(&mut s, is_done).await);
    assert_eq!(
        steps(&evs),
        [
            ran(Running, "f1:src/a.rs", "Edited"),
            ran(Running, "f1:src/b.rs", "Edited"),
            ran(Done, "f1:src/a.rs", "Edited"),
            ran(Done, "f1:src/b.rs", "Edited"),
        ]
    );
    s.close().await;
}

/// A command that prints and then goes quiet: how much came is said while it runs, a few times a second at most, and
/// never what it was.
#[tokio::test]
async fn codex_says_how_much_a_running_command_printed() {
    let (spec, _h) = spec("printing", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("print slowly").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let ended = (evs.iter())
        .position(|e| matches!(e, AgentEvent::Step { status, .. } if *status == sequence_core::event::StepStatus::Done))
        .unwrap();
    let sizes: Vec<u64> = (evs[..ended].iter())
        .filter_map(|e| match e {
            AgentEvent::Output { id, size } if id.as_deref() == Some("cmd_p") => Some(*size),
            _ => None,
        })
        .collect();
    assert_eq!(
        sizes.iter().sum::<u64>(),
        500,
        "all of it before its end: {sizes:?}"
    );
    assert!((2..=8).contains(&sizes.len()), "50 pieces: {sizes:?}");
    assert!(!format!("{evs:?}").contains("Raw"), "{evs:?}");
    s.close().await;
}

/// A v2 `item/fileChange/requestApproval` names only its item: the card says what the patch that item started with
/// deletes.
#[tokio::test]
async fn a_v2_patch_that_deletes_says_what_goes() {
    let (spec, _h) = spec("v2-delete", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("perm-delete").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let Some(AgentEvent::Approval {
        label, tool, input, ..
    }) = evs.last().cloned()
    else {
        panic!("{evs:?}")
    };
    assert_eq!(
        (label.as_str(), tool.as_str()),
        ("Delete stale.txt", "delete")
    );
    assert_eq!(input["paths"], serde_json::json!(["stale.txt"]));
    s.close().await;
}

/// 0.11: a v1 `execCommandApproval` names its command as an argv array; the question shows it joined (an argument with
/// a space in it quoted), and that is what the approval rules judge.
#[tokio::test]
async fn a_v1_argv_approval_is_labelled_with_the_joined_command() {
    let (spec, _h) = spec("argv", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("exec argv").await.unwrap();
    let evs = until(&mut s, |e| matches!(e, AgentEvent::Approval { .. })).await;
    let Some(AgentEvent::Approval {
        id,
        label,
        tool,
        input,
    }) = evs.last().cloned()
    else {
        panic!("{evs:?}")
    };
    assert_eq!(
        (tool.as_str(), label.as_str()),
        ("Bash", r#"Bash: git commit -m "fix the parser""#)
    );
    assert_eq!(input["command"], r#"git commit -m "fix the parser""#);
    s.respond(&id, Decision::Allow).await.unwrap();
    let t = text(&until(&mut s, is_done).await);
    assert!(t.contains("exec=approved"), "{t}");
    s.close().await;
}

/// 0.11: Codex's plan (`turn/plan/updated`) is the agent's to-do list.
#[tokio::test]
async fn a_codex_plan_update_is_the_agents_plan() {
    use sequence_core::event::{PlanItem, PlanStatus};
    let (spec, _h) = spec("plan", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("make a plan").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let item = |text: &str, status| PlanItem {
        text: text.into(),
        status,
    };
    let plans: Vec<&AgentEvent> = evs
        .iter()
        .filter(|e| matches!(e, AgentEvent::Plan { .. }))
        .collect();
    assert_eq!(
        plans,
        [&AgentEvent::Plan {
            items: vec![
                item("Read the parser", PlanStatus::Done),
                item("Fix the bug", PlanStatus::Active),
                item("Run the tests", PlanStatus::Pending),
            ]
        }]
    );
    s.close().await;
}

/// 0.11: the client acknowledges `initialize` with the `initialized` notification before it asks for anything else.
#[tokio::test]
async fn codex_is_told_initialized_before_the_thread_starts() {
    let probe = TempDir::new("handshake-probe");
    let file = probe.0.join("handshake.txt");
    let (spec, _h) = spec(
        "handshake",
        &[("FAKE_CODEX_HANDSHAKE", file.to_string_lossy().into_owned())],
    );
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    let sent = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        sent.lines().collect::<Vec<_>>(),
        ["initialize", "initialized", "thread/start"]
    );
    s.close().await;
}

/// One Details panel: Context's Compact context runs the CLI's own compaction. On Codex
/// the person's `/compact` is the app-server's `thread/compact/start` on the thread, never a turn of those words, and it
/// ends as a turn does. Control: a plain prompt is a turn.
#[tokio::test]
async fn compact_reaches_codex_as_its_own_thread_compact_call() {
    let probe = TempDir::new("compact-probe");
    let file = probe.0.join("handshake.txt");
    let (spec, _h) = spec(
        "compact",
        &[("FAKE_CODEX_HANDSHAKE", file.to_string_lossy().into_owned())],
    );
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("hello").await.unwrap();
    until(&mut s, is_done).await;
    let sent = |f: &Path| -> Vec<String> {
        std::fs::read_to_string(f)
            .unwrap()
            .lines()
            .map(String::from)
            .collect()
    };
    assert_eq!(
        sent(&file).iter().filter(|m| *m == "turn/start").count(),
        1,
        "control: a prompt is a turn"
    );
    s.prompt(seq_providers::COMPACT).await.unwrap();
    let evs = until(&mut s, is_done).await;
    let calls = sent(&file);
    assert!(
        calls.iter().any(|m| m == "thread/compact/start"),
        "{calls:?}"
    );
    assert_eq!(
        calls.iter().filter(|m| *m == "turn/start").count(),
        1,
        "no turn of the words: {calls:?}"
    );
    assert!(!text(&evs).contains("/compact"), "{evs:?}");
    let states: Vec<_> = evs
        .iter()
        .filter_map(|e| serde_json::to_value(e).unwrap()["running"].as_bool())
        .collect();
    assert_eq!(states, [true, false]);
    s.close().await;
}

/// 0.11: a turn that fails so fast its end arrives before the answer to `turn/start` leaves no running turn behind: a
/// steer is refused instead of going to a turn that is over.
#[tokio::test]
async fn a_turn_that_ended_before_its_start_was_answered_is_not_running() {
    let (spec, _h) = spec("fast-fail", &[("FAKE_FAST_FAIL", "1".into())]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("hello").await.unwrap();
    until(&mut s, is_done).await;
    let steered = s.steer("late guidance").await;
    assert!(
        matches!(&steered, Err(e) if e.to_string().contains("no running turn")),
        "{steered:?}"
    );
    s.close().await;
}

/// 0.7: `thread/tokenUsage/updated` is a Usage event for the model call it reports (`last`): input without the cached
/// part, the cached part as cache reads, the output with its reasoning break-out (inside output, never added again),
/// the call's input and output as the context and the model's window. Codex sends the same numbers again when only its rate
/// limits changed; that repeat is not counted twice.
#[tokio::test]
async fn codex_token_usage_is_one_usage_event_per_model_call() {
    let (spec, _h) = spec("tokens", &[]);
    let mut s = codex::CodexSession::start(spec).await.unwrap();
    s.prompt("count tokens").await.unwrap();
    let evs = until(&mut s, is_done).await;
    let usage: Vec<&AgentEvent> = evs
        .iter()
        .filter(|e| matches!(e, AgentEvent::Usage { .. }))
        .collect();
    let call = |input, output, cached, reasoning, context, total| AgentEvent::Usage {
        input_tokens: input,
        output_tokens: output,
        cache_read_tokens: cached,
        cache_creation_tokens: 0,
        reasoning_tokens: reasoning,
        context_tokens: context,
        context_window: 272_000,
        calls: [(
            format!("codex:{}:{total}", s.id().unwrap()),
            [input, output, 0, cached, reasoning],
        )]
        .into(),
        cost_micro_usd: None,
    };
    assert_eq!(
        usage,
        [
            &call(400, 450, 800, 300, 1650, 1650),
            &call(100, 100, 1900, 0, 2100, 3750)
        ]
    );
    assert_eq!(
        serde_json::to_value(usage[0]).unwrap()["reasoning_tokens"],
        300,
        "the fake's reasoning tokens reach the provider event"
    );
    s.close().await;
}

/// The time, then a count that makes the name this test's own: the clock ticks in microseconds on macOS, so two tests
/// starting in one tick were given the same folder and the first to finish removed it under the other (ticket 985).
fn uniq() -> u128 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    (now << 32) | u128::from(n)
}
