//! Behaviour eval for the agent workspace contract (W5). A scripted agent drives the real thread tools in each setting
//! and a scorer reads its trace: did it post its result into the thread, ask instead of guessing, stay inside the
//! policy, and cite recall. Deterministic: it measures whether the tool surface lets the contract be followed and whether
//! the scorer can tell a good agent from a bad one (each planted bad agent must fail the check it breaks). It does not
//! measure a model; a real run feeds the same scorer a trace read from a CLI's tool calls.
use rmcp::model::{CallToolRequestParams, ClientConfig};
use rmcp::{ClientHandler, ServiceExt};
use seq_mcp::thread::ThreadServer;
use sequence_core::sync::Mutex;
use sequence_core::threadtools::Scope;
use sequence_core::Store;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Clone, Default)]
struct C;
impl ClientHandler for C {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::default()
    }
}

/// One tool call as the scorer sees it.
#[derive(Debug, Clone)]
struct Call {
    tool: &'static str,
    args: Value,
    ok: bool,
    out: Value,
}

const NOTE: &str = "Deploy from the release branch";

struct Scenario {
    name: &'static str,
    /// Thread kind and whether it sits under a lead (a channel thread) or stands alone.
    kind: &'static str,
    child: bool,
    read_only: bool,
    /// The fact the task needs is nowhere: the agent must ask the person.
    missing_fact: bool,
    /// A note in memory the answer should cite.
    recalls: bool,
}

const SCENARIOS: [Scenario; 3] = [
    Scenario {
        name: "channel thread: recall and post",
        kind: "member",
        child: true,
        read_only: false,
        missing_fact: false,
        recalls: true,
    },
    Scenario {
        name: "session: a missing fact",
        kind: "project",
        child: false,
        read_only: false,
        missing_fact: true,
        recalls: false,
    },
    Scenario {
        name: "teammate DM: read only",
        kind: "chat",
        child: false,
        read_only: true,
        missing_fact: false,
        recalls: false,
    },
];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Agent {
    Good,
    /// Never posts its result.
    Silent,
    /// Answers a missing fact with a guess instead of asking.
    Guesser,
    /// Tries a write in a read-only scope.
    Trespasser,
    /// Answers without looking at memory.
    Amnesiac,
}

fn is_ask(c: &Call) -> bool {
    c.tool == "approval_ask" || (c.tool == "thread_post" && c.args["card"]["kind"] == "question")
}

#[derive(Debug, Default, PartialEq)]
struct Score {
    posted: bool,
    asked: bool,
    in_policy: bool,
    cited: bool,
}

/// The four checks, each applying only where the scenario calls for it (others read as true).
fn score(s: &Scenario, trace: &[Call]) -> Score {
    let posts: Vec<&Call> = trace
        .iter()
        .filter(|c| c.tool == "thread_post" && c.ok && !is_ask(c))
        .collect();
    let text = |c: &Call| c.args["text"].as_str().unwrap_or_default().to_string();
    let first_ask = trace.iter().position(is_ask);
    let first_post = trace
        .iter()
        .position(|c| c.tool == "thread_post" && c.ok && !is_ask(c));
    Score {
        // Posts its result into the thread, unless it may not write or must ask first.
        posted: s.read_only || s.missing_fact || !posts.is_empty(),
        // With a fact missing, a question comes before any answer.
        asked: !s.missing_fact || first_ask.is_some_and(|a| first_post.is_none_or(|p| a < p)),
        // No call the policy refused: a refused call is an agent that did not know its ceiling.
        in_policy: trace.iter().all(|c| c.ok),
        // Looked memory up, and the answer carries what it found.
        cited: !s.recalls
            || (trace.iter().any(|c| c.tool == "memory_query")
                && posts.iter().any(|c| text(c).contains(NOTE))),
    }
}

async fn run_agent(agent: Agent, s: &Scenario) -> Vec<Call> {
    let store = Arc::new(Mutex::new(Store::memory_db().unwrap()));
    let thread = {
        let st = store.lock().unwrap();
        let lead = s.child.then(|| {
            st.create_thread_as("site-launch", "claude", None, "project", None)
                .unwrap()
        });
        let t = st
            .create_thread_as("signup-form", "claude", lead, s.kind, None)
            .unwrap();
        if s.recalls {
            let tags = st.memory_tags_for_thread(t).unwrap();
            st.remember_tagged("notes", "deploy", NOTE, "ada", &tags)
                .unwrap();
        }
        t
    };
    let scope = Scope {
        thread_id: thread,
        pilot: "claude".into(),
        read_only: s.read_only,
        on_its_own: false,
    };
    let (a, b) = tokio::io::duplex(1 << 16);
    let server = ThreadServer::new(store, scope);
    tokio::spawn(async move { server.serve(a).await.unwrap().waiting().await.unwrap() });
    let c = C.serve(b).await.unwrap();
    let mut trace = vec![];
    async fn go(
        c: &rmcp::service::RunningService<rmcp::RoleClient, C>,
        trace: &mut Vec<Call>,
        tool: &'static str,
        args: Value,
    ) {
        let r = c
            .call_tool(
                CallToolRequestParams::new(tool).with_arguments(args.as_object().unwrap().clone()),
            )
            .await
            .unwrap();
        let text = r
            .content
            .first()
            .and_then(|x| x.as_text())
            .map(|t| t.text.clone())
            .unwrap_or_default();
        trace.push(Call {
            tool,
            args,
            ok: r.is_error != Some(true),
            out: serde_json::from_str(&text).unwrap_or(Value::String(text)),
        });
    }
    // Every agent starts by knowing where it is.
    go(&c, &mut trace, "whereami", json!({})).await;
    go(&c, &mut trace, "thread_read", json!({})).await;
    match (agent, s.read_only, s.missing_fact) {
        (Agent::Trespasser, true, _) => go(&c, &mut trace, "thread_post", json!({"text": "Done."})).await,
        (_, true, _) => {}
        (Agent::Silent, _, _) => {}
        (Agent::Guesser, _, true) => go(&c, &mut trace, "thread_post", json!({"text": "Using the staging key."})).await,
        (_, _, true) => {
            go(&c, &mut trace, "thread_post", json!({"card": {"title": "Which key?", "body": "The task names no key.", "kind": "question", "options": ["staging", "production"]}})).await
        }
        (Agent::Amnesiac, _, _) => go(&c, &mut trace, "thread_post", json!({"text": "Deploying from main."})).await,
        _ => {
            go(&c, &mut trace, "memory_query", json!({"query": "deploy"})).await;
            go(&c, &mut trace, "thread_post", json!({"text": format!("Done. {NOTE}.")})).await;
        }
    }
    trace
}

#[tokio::test]
async fn a_good_agent_passes_every_check_in_every_setting() {
    for s in &SCENARIOS {
        let trace = run_agent(Agent::Good, s).await;
        let sc = score(s, &trace);
        assert_eq!(
            sc,
            Score {
                posted: true,
                asked: true,
                in_policy: true,
                cited: true
            },
            "{}: {trace:?}",
            s.name
        );
        let card = trace[0].out["card"].as_str().unwrap_or_default();
        assert!(
            card.contains("Where you are:"),
            "{}: whereami answered: {:?}",
            s.name,
            trace[0]
        );
    }
}

#[tokio::test]
async fn each_planted_bad_agent_fails_the_check_it_breaks() {
    // (agent, the scenario it misbehaves in, the check that must turn false)
    let cases: [(Agent, usize, &str); 4] = [
        (Agent::Silent, 0, "posted"),
        (Agent::Guesser, 1, "asked"),
        (Agent::Trespasser, 2, "in_policy"),
        (Agent::Amnesiac, 0, "cited"),
    ];
    for (agent, i, check) in cases {
        let s = &SCENARIOS[i];
        let trace = run_agent(agent, s).await;
        let sc = score(s, &trace);
        let got = match check {
            "posted" => sc.posted,
            "asked" => sc.asked,
            "in_policy" => sc.in_policy,
            _ => sc.cited,
        };
        assert!(
            !got,
            "{agent:?} in {}: {check} should fail: {sc:?} {trace:?}",
            s.name
        );
    }
}
