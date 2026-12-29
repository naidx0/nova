use super::*;
use std::{path::Path, process::Stdio};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
};

struct Editor {
    child: Child,
    input: ChildStdin,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Editor {
    fn start(protocol: &str, folder: &Path) -> Self {
        // An older binary would take 'editor' for a host data folder. It cannot start one here.
        std::fs::write(folder.join("editor"), []).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_nova-host"))
            .current_dir(folder)
            .args(["editor", protocol, "--data"])
            .arg(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        Self { child, input, lines }
    }

    async fn send(&mut self, line: Value) {
        self.input.write_all(format!("{line}\n").as_bytes()).await.unwrap();
    }

    async fn ask(&mut self, id: u64, method: &str, params: Value) {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})).await;
    }

    async fn hear(&mut self) -> Value {
        let line = timeout(LONG_ENOUGH, self.lines.next_line()).await.unwrap().unwrap().expect("a JSON-RPC line");
        let answer: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["jsonrpc"], "2.0");
        answer
    }

    async fn result(&mut self, id: u64) -> Value {
        let reply = self.hear().await;
        assert_eq!(reply["id"], id, "{reply}");
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    async fn initialize(&mut self, version: Value) -> Value {
        self.ask(1, "initialize", json!({"protocolVersion":version,"capabilities":{},"clientCapabilities":{}})).await;
        let result = self.result(1).await;
        assert_eq!(result["protocolVersion"], version);
        result
    }

    async fn end(mut self) {
        drop(self.input);
        assert!(timeout(LONG_ENOUGH, self.child.wait()).await.unwrap().unwrap().success());
        assert!(self.lines.next_line().await.unwrap().is_none(), "unexpected extra output");
    }
}

#[tokio::test]
async fn mcp_negotiates_without_opening_a_profile_and_refuses_unknown_calls() {
    let folder = tempfile::tempdir().unwrap();
    let mut editor = Editor::start("mcp", folder.path());
    editor.ask(0, "tools/list", json!({})).await;
    assert!(editor.hear().await["error"].is_object());
    let hello = editor.initialize(json!("2025-06-18")).await;
    assert!(hello["capabilities"]["tools"].is_object());
    editor.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
    editor.ask(2, "tools/list", json!({})).await;
    let list = editor.result(2).await;
    let tools = list["tools"].as_array().unwrap();
    for name in ["sessions", "read_session", "new_session", "prompt", "inbox", "pages", "read_page"] {
        let tool = tools.iter().find(|t| t["name"] == name).expect(name);
        assert_eq!(tool["inputSchema"]["type"], "object");
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    }
    for args in [
        json!({"name":"answer"}),
        json!({"name":"inbox","arguments":{"sql":"delete"}}),
        json!({"name":"prompt","arguments":{"sessionId":"bad","text":"test"}}),
    ] {
        editor.ask(3, "tools/call", args).await;
        assert_eq!(editor.hear().await["error"]["code"], -32602);
    }
    editor.ask(4, "tools/call", json!({"name":"sessions"})).await;
    let no_host = editor.result(4).await;
    assert_eq!(no_host["isError"], true);
    assert!(!folder.path().join("nova.db").exists());
    editor.end().await;
}

#[tokio::test]
async fn mcp_serves_session_results_and_questions_stay_in_nova() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("mcp", house.folder.path());
    editor.initialize(json!("2025-11-25")).await;
    editor.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
    let text = "ask a-command\nsay editor-answer";
    let args = json!({"sessionId":house.thread,"text":text});
    editor.ask(2, "tools/call", json!({"name":"prompt","arguments":args})).await;
    allow(&mut owner, "a-command").await;
    loop {
        if let Down::Items { items, thing, .. } = owner.hear().await.unwrap()
            && thing == house.thread
            && let Some(id) = items.iter().find_map(|it| match &it.body {
                Body::Ask(ask) if matches!(ask.kind, AskKind::Permission { .. }) => Some(ask.id),
                _ => None,
            })
        {
            editor.ask(3, "tools/call", json!({"name":"answer","arguments":{"id":id}})).await;
            assert_eq!(editor.hear().await["error"]["code"], -32602);
            owner.does(Act::Answer { ask: id, answer: Answer::Allow }).await;
            break;
        }
    }
    let result = editor.result(2).await;
    assert_ne!(result["isError"], true, "{result}");
    assert!(result["content"][0]["text"].as_str().unwrap().contains("editor-answer"));
    editor.end().await;
}

#[tokio::test]
async fn acp_opens_a_real_session_and_replays_its_public_words() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let cwd = house.work.path().display().to_string();
    let mut editor = Editor::start("acp", house.folder.path());
    let hello = editor.initialize(json!(1)).await;
    assert_eq!(hello["agentCapabilities"]["loadSession"], true);
    assert!(hello["agentCapabilities"]["sessionCapabilities"]["list"].is_object());
    editor.ask(2, "session/list", json!({"cwd":cwd})).await;
    allow(&mut owner, "sessions").await;
    let sessions = editor.result(2).await;
    assert_eq!(sessions["sessions"][0]["sessionId"], house.thread.to_string());
    editor.ask(3, "session/new", json!({"cwd":cwd,"mcpServers":[]})).await;
    allow(&mut owner, &cwd).await;
    let session = editor.result(3).await["sessionId"].clone();
    let thing: ThingId = serde_json::from_value(session.clone()).unwrap();
    assert_ne!(thing, house.thread);
    owner.open(thing);
    let text = "think hidden-step\nsay only-this-answer";
    let prompt = json!({"sessionId":session,"prompt":[{"type":"text","text":text}]});
    editor.ask(4, "session/prompt", prompt).await;
    allow(&mut owner, "only-this-answer").await;
    let reply = editor.hear().await;
    assert_eq!(reply["method"], "session/update");
    assert_eq!(reply["params"]["sessionId"], session);
    let update = &reply["params"]["update"];
    assert_eq!(update["sessionUpdate"], "agent_message_chunk");
    assert_eq!(update["content"]["text"], "only-this-answer");
    assert_eq!(editor.result(4).await["stopReason"], "end_turn");
    editor.end().await;

    let mut other = Editor::start("acp", house.folder.path());
    other.initialize(json!(1)).await;
    other.ask(5, "session/load", json!({"cwd":cwd,"sessionId":session,"mcpServers":[]})).await;
    allow(&mut owner, "read").await;
    let from = other.hear().await;
    assert_eq!(from["params"]["update"]["sessionUpdate"], "user_message_chunk");
    assert_eq!(from["params"]["update"]["content"]["text"], text);
    assert_eq!(other.hear().await, reply);
    assert!(other.result(5).await.is_object());
    assert_eq!(house.log().matches("say think hidden-step").count(), 1);
    other.end().await;
}

#[tokio::test]
async fn acp_cancellation_withdraws_the_open_question_and_never_runs_it() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("acp", house.folder.path());
    editor.initialize(json!(1)).await;
    let cwd = house.work.path().display().to_string();
    editor.ask(2, "session/load", json!({"sessionId":house.thread,"cwd":cwd,"mcpServers":[]})).await;
    allow(&mut owner, "read").await;
    editor.result(2).await;
    let prompt = json!({"sessionId":house.thread,"prompt":[{"type":"text","text":"say do-not-start"}]});
    editor.ask(3, "session/prompt", prompt).await;
    let ask = question(&mut owner).await;
    editor.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":house.thread}})).await;
    assert_eq!(editor.result(3).await["stopReason"], "cancelled");
    loop {
        if let Down::Items { items, .. } = owner.hear().await.unwrap()
            && items.iter().any(|it| matches!(&it.body, Body::Ask(a) if a.id == ask.id && a.state == AskState::Over))
        {
            break;
        }
    }
    assert!(matches!(owner.act(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await, Outcome::No(_)));
    assert!(!house.log().contains("do-not-start"));
    editor.end().await;
}

#[tokio::test]
async fn malformed_requests_and_protocol_mixups_never_reach_nova() {
    let folder = tempfile::tempdir().unwrap();
    let mut acp = Editor::start("acp", folder.path());
    acp.initialize(json!(1)).await;
    for (method, args) in [
        ("session/new", json!({"cwd":folder.path(),"mcpServers":[{"name":"other"}]})),
        ("session/new", json!({"cwd":"relative"})),
        ("session/load", json!({"cwd":folder.path(),"sessionId":"bad-id"})),
        ("session/prompt", json!({"sessionId":ThingId::new(),"prompt":[{"type":"text","text":"say hello"}]})),
        ("session/list", json!(17)),
        ("session/list", json!({"cwd":false})),
    ] {
        acp.ask(2, method, args.clone()).await;
        let line = acp.hear().await;
        assert_eq!(line["error"]["code"], -32602, "{method} {args} sent {line}");
    }
    acp.ask(3, "tools/list", json!({})).await;
    assert_eq!(acp.hear().await["error"]["code"], -32601);
    acp.end().await;

    let mut mcp = Editor::start("mcp", folder.path());
    mcp.initialize(json!("2025-11-25")).await;
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
    mcp.ask(2, "session/list", json!({})).await;
    assert_eq!(mcp.hear().await["error"]["code"], -32601);
    for args in [json!({"cwd":null}), json!({"cursor":null}), json!({"extra":true})] {
        mcp.ask(3, "tools/call", json!({"name":"sessions","arguments":args})).await;
        let line = mcp.hear().await;
        assert_eq!(line["error"]["code"], -32602, "{args} sent {line}");
    }
    mcp.end().await;
}

#[tokio::test]
async fn cancelling_a_running_prompt_stops_its_turn_in_nova() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("acp", house.folder.path());
    editor.initialize(json!(1)).await;
    editor.ask(2, "session/load", json!({"sessionId":house.thread,"cwd":house.work.path(),"mcpServers":[]})).await;
    allow(&mut owner, "read").await;
    editor.result(2).await;
    let prompt = json!({"sessionId":house.thread,"prompt":[{"type":"text","text":"say started\nwait"}]});
    editor.ask(3, "session/prompt", prompt).await;
    allow(&mut owner, "started").await;
    owner.until_said("started").await;
    editor.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":house.thread}})).await;
    assert_eq!(editor.result(3).await["stopReason"], "cancelled");
    owner.until_over().await;
    assert!(owner.items().iter().any(|it| matches!(&it.body, Body::Ended(end) if end.why == Why::Stopped)));
    editor.end().await;
}

#[tokio::test]
async fn cancelling_an_mcp_request_withdraws_just_its_own_question() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("mcp", house.folder.path());
    editor.initialize(json!("2025-11-25")).await;
    editor.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).await;
    editor.ask(2, "tools/call", json!({"name":"sessions"})).await;
    let first = question(&mut owner).await;
    editor.ask(3, "tools/call", json!({"name":"pages"})).await;
    let second = question(&mut owner).await;
    editor.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2}})).await;
    owner
        .until("the withdrawn question", |s| {
            s.items().iter().any(|it| matches!(&it.body, Body::Ask(a) if a.id == first.id && a.state == AskState::Over))
        })
        .await;
    owner.does(Act::Answer { ask: second.id, answer: Answer::Picked(vec![0]) }).await;
    assert_eq!(editor.result(3).await["structuredContent"], json!({"pages":[]}));
    editor.end().await;
}

#[tokio::test]
async fn acp_inbox_and_pages_use_the_same_questions_and_no_agent_turn() {
    let (house, mut owner) = House::new().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("acp", house.folder.path());
    editor.initialize(json!(1)).await;
    editor.ask(2, "session/load", json!({"sessionId":house.thread,"cwd":house.work.path(),"mcpServers":[]})).await;
    allow(&mut owner, "read").await;
    editor.result(2).await;
    let page = ThingId::new();
    let url = "https://page.example.test/food";
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    owner.does(Act::Make { id: page, workspace: house.space, kind, name: None }).await;
    owner.up(&Up::Pages(vec![page]));
    let ask = |text: &str| json!({"sessionId":house.thread,"prompt":[{"type":"text","text":text}]});
    editor.ask(3, "session/prompt", ask("/pages")).await;
    allow(&mut owner, "web pages").await;
    let answer = editor.hear().await;
    let pages: Value = serde_json::from_str(answer["params"]["update"]["content"]["text"].as_str().unwrap()).unwrap();
    assert_eq!(pages["pages"][0]["pageId"], page.to_string());
    assert_eq!(editor.result(3).await["stopReason"], "end_turn");
    editor.ask(4, "session/prompt", ask(&format!("/read-page {page}"))).await;
    allow(&mut owner, url).await;
    loop {
        if let Down::Page(it) = owner.hear().await.unwrap() {
            assert_eq!(it.want, PageWant::Look);
            owner.up(&Up::Paged {
                id: it.id,
                answer: PageAnswer {
                    ok: true,
                    text: format!("\"Recipes\" {url}\nWe bake on Friday"),
                    ..Default::default()
                },
            });
            break;
        }
    }
    assert!(editor.hear().await["params"]["update"]["content"]["text"].as_str().unwrap().contains("bake on Friday"));
    assert_eq!(editor.result(4).await["stopReason"], "end_turn");
    editor.ask(5, "session/prompt", ask("/inbox bread")).await;
    let inbox = question(&mut owner).await;
    assert!(inbox.text.contains("Inbox") && inbox.text.contains("bread"));
    owner.does(Act::Answer { ask: inbox.id, answer: Answer::Picked(vec![1]) }).await;
    assert!(editor.hear().await["error"].is_object());
    assert!(house.log().is_empty());
    editor.end().await;
}

/// An ordinary session is resumable even while a worker beside it waits for its own permission.
pub(crate) async fn resume_beside_team(
    w: &mut crate::desk::Window,
    data: &Path,
    cwd: &Path,
    ordinary: ThingId,
    private: [ThingId; 2],
) {
    let main = w.nova.unwrap();
    w.look_at(main).await;
    let mut editor = Editor::start("acp", data);
    editor.initialize(json!(1)).await;
    let load = |id: ThingId| json!({"cwd":cwd,"sessionId":id,"mcpServers":[]});
    for (n, id) in private.into_iter().enumerate() {
        let seq = n as u64 + 2;
        editor.ask(seq, "session/load", load(id)).await;
        let reply = editor.hear().await;
        assert_eq!(reply["id"], seq, "{reply}");
        assert!(reply["error"]["message"].as_str().unwrap().contains("private session"), "{reply}");
    }
    editor.ask(4, "session/load", load(ordinary)).await;
    w.until("permission for the editor", |w| w.asks(main).iter().any(|a| a.state == AskState::Open)).await;
    let question = w.asks(main).into_iter().find(|a| a.state == AskState::Open).unwrap();
    assert_eq!(question.wants, Wants::Leave);
    assert!(question.text.contains("read recent") && question.text.contains("editor"), "{}", question.text);
    let ask = question.id;
    w.ok(Act::Answer { ask, answer: Answer::Picked(vec![0]) }).await;
    for (kind, text) in [("user_message_chunk", "say In the editor"), ("agent_message_chunk", "In the editor")] {
        let line = editor.hear().await;
        assert_eq!(line["method"], "session/update");
        assert_eq!(line["params"]["sessionId"], ordinary.to_string());
        let update = &line["params"]["update"];
        assert_eq!(update["sessionUpdate"], kind);
        assert_eq!(update["content"]["text"], text);
    }
    assert!(editor.result(4).await.is_object());
    editor.end().await;
}

async fn loaded(house: &House, owner: &mut Seat, session: &str) -> Editor {
    watch_questions(owner).await;
    let mut editor = Editor::start("acp", house.folder.path());
    editor.initialize(json!(1)).await;
    editor.ask(2, "session/load", json!({"sessionId":session,"cwd":house.work.path(),"mcpServers":[]})).await;
    allow(owner, "read").await;
    editor.result(2).await;
    editor
}

fn prompt(session: &str, text: &str) -> Value {
    json!({"sessionId":session,"prompt":[{"type":"text","text":text}]})
}

#[tokio::test]
async fn stopping_in_nova_reports_an_acp_cancellation() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    editor.ask(3, "session/prompt", prompt(&session, "say started\nwait")).await;
    allow(&mut owner, "started").await;
    owner.until_said("started").await;
    owner.does(Act::Stop { thing: house.thread }).await;
    owner.until_over().await;
    assert!(owner.items().iter().any(|it| matches!(&it.body, Body::Ended(end) if end.why == Why::Stopped)));
    assert_eq!(editor.result(3).await["stopReason"], "cancelled");
    editor.end().await;
}

#[tokio::test]
async fn cancel_recognizes_the_same_session_spelling_as_load_and_prompt() {
    let (house, mut owner) = House::new().await;
    let session = "A1234567-1234-7123-8123-123456789ABC";
    let id = session.parse().unwrap();
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    owner.does(Act::Make { id, workspace: house.space, kind: Kind::Thread { pick }, name: None }).await;
    let mut editor = loaded(&house, &mut owner, session).await;
    editor.ask(3, "session/prompt", prompt(session, "say never")).await;
    let ask = question(&mut owner).await;
    editor.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})).await;
    assert_eq!(editor.result(3).await["stopReason"], "cancelled");
    owner
        .until("withdrawal", |s| {
            s.items().iter().any(|i| matches!(&i.body, Body::Ask(a) if a.id == ask.id && a.state == AskState::Over))
        })
        .await;
    assert!(!house.log().contains("never"));
    editor.end().await;
}

#[tokio::test]
async fn loading_during_a_prompt_cannot_replay_the_same_stream_twice() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    editor.ask(3, "session/prompt", prompt(&session, "say first\nthink hidden\nhold\nsay last")).await;
    allow(&mut owner, "first").await;
    owner.until_said("first").await;
    editor.ask(4, "session/load", json!({"sessionId":session,"cwd":house.work.path(),"mcpServers":[]})).await;
    let error = tokio::select! {
        value = editor.hear() => value,
        ask = question(&mut owner) => panic!("the session is already busy: {}", ask.text),
    };
    assert_eq!(error["id"], 4);
    assert_eq!(error["error"]["code"], -32000);
    std::fs::write(house.folder.path().join("go"), []).unwrap();
    assert_eq!(editor.hear().await["params"]["update"]["content"]["text"], "first\nlast");
    assert_eq!(editor.result(3).await["stopReason"], "end_turn");
    editor.end().await;
}

#[tokio::test]
async fn an_acp_session_moved_to_another_project_needs_a_new_load() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    let other = tempfile::tempdir().unwrap();
    let workspace = WorkspaceId::new();
    let folder = Some(other.path().display().to_string());
    owner.does(Act::MakeWorkspace { id: workspace, name: "Elsewhere".into(), folder }).await;
    owner.does(Act::Move { id: house.thread, workspace }).await;
    editor.ask(3, "session/prompt", prompt(&session, "say wrong-folder")).await;
    let error = tokio::select! {
        value = editor.hear() => value,
        ask = question(&mut owner) => panic!("must reload before asking for work: {}", ask.text),
    };
    assert_eq!(error["id"], 3);
    assert_eq!(error["error"]["code"], -32000);
    assert!(!house.log().contains("wrong-folder"));
    editor.ask(4, "session/load", json!({"sessionId":session,"cwd":other.path(),"mcpServers":[]})).await;
    allow(&mut owner, "read").await;
    editor.result(4).await;
    editor.ask(5, "session/prompt", prompt(&session, "say right-folder")).await;
    allow(&mut owner, "right-folder").await;
    assert_eq!(editor.hear().await["params"]["update"]["content"]["text"], "right-folder");
    assert_eq!(editor.result(5).await["stopReason"], "end_turn");
    editor.end().await;
}

#[tokio::test]
async fn an_unsent_message_cannot_claim_part_of_an_editor_turn() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    editor.ask(3, "session/prompt", prompt(&session, "say started\nwait")).await;
    allow(&mut owner, "started").await;
    owner.until_said("started").await;
    let queued = house::say(house.thread, "say never", How::Next);
    let Act::Say { item, .. } = queued else { unreachable!() };
    owner.does(queued).await;
    owner.does(Act::TakeBack { item }).await;
    editor.send(json!({"jsonrpc":"2.0","method":"session/cancel","params":{"sessionId":session}})).await;
    assert_eq!(editor.result(3).await["stopReason"], "cancelled");
    timeout(std::time::Duration::from_secs(5), owner.until_over()).await.expect("the editor still owns the turn");
    assert!(owner.items().iter().any(|it| matches!(&it.body, Body::Ended(end) if end.why == Why::Stopped)));
    assert!(!house.log().contains("say say never"));
    editor.end().await;
}

// Wait until the adapter has started writing a reply much larger than the pipe, then stop reading.
async fn stalled(eof: bool) {
    let (house, mut owner) = House::new().await;
    assert_eq!(owner.says(house.thread, "flood 131").await, Outcome::Ok);
    owner.until_over().await;
    let id = ThingId::new();
    let pick = Some(Pick { agent: "pretend".into(), model: None, effort: None });
    owner.does(Act::Make { id, workspace: house.space, kind: Kind::Thread { pick }, name: None }).await;
    owner.open(id);
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("mcp", house.folder.path());
    editor.initialize(json!("2025-11-25")).await;
    let args = json!({"sessionId":id,"text":"say started\nwait"});
    editor.ask(2, "tools/call", json!({"name":"prompt","arguments":args})).await;
    allow(&mut owner, "started").await;
    owner.until_said("started").await;
    let read = json!({"name":"read_session","arguments":{"sessionId":house.thread}});
    editor.ask(3, "tools/call", read).await;
    allow(&mut owner, "read recent").await;
    let first = timeout(LONG_ENOUGH, editor.lines.get_mut().fill_buf()).await.unwrap().unwrap();
    assert_eq!(first.first(), Some(&b'{'));
    if !eof {
        editor.send(json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":2}})).await;
    }
    let Editor { mut child, input, mut lines } = editor;
    let mut input = Some(input);
    if eof {
        drop(input.take());
    }
    let stopped = owner.until("the isolated prompt to stop despite a blocked pipe", |s| {
        s.heard.iter().any(|d| {
            matches!(d, Down::Items { thing, items, .. } if *thing == id &&
            items.iter().any(|it| matches!(&it.body, Body::Ended(end) if end.why == Why::Stopped)))
        })
    });
    timeout(std::time::Duration::from_secs(5), stopped).await.expect("stdout blocked cancellation");
    if !eof {
        let reply = timeout(LONG_ENOUGH, lines.next_line()).await.unwrap().unwrap().unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["id"], 3);
        assert_eq!(reply["result"]["structuredContent"]["messages"][1]["text"].as_str().unwrap().len(), 131006);
        drop(input);
    }
    assert!(timeout(LONG_ENOUGH, child.wait()).await.unwrap().unwrap().success());
}

#[tokio::test]
async fn an_unread_mcp_reply_does_not_block_cancellation() {
    stalled(false).await;
}

#[tokio::test]
async fn an_unread_mcp_reply_does_not_block_disconnect() {
    stalled(true).await;
}

#[tokio::test]
async fn a_failed_load_emits_no_partial_history_and_does_not_attach_the_session() {
    let (house, mut owner) = House::new().await;
    assert_eq!(owner.says(house.thread, "flood 132").await, Outcome::Ok);
    owner.until_over().await;
    watch_questions(&mut owner).await;
    let mut editor = Editor::start("acp", house.folder.path());
    editor.initialize(json!(1)).await;
    editor.ask(2, "session/load", json!({"sessionId":house.thread,"cwd":house.work.path()})).await;
    allow(&mut owner, "read recent").await;
    let error = editor.hear().await;
    assert_eq!(error["id"], 2, "no session/update for an incomplete history");
    assert_eq!(error["error"]["code"], -32000);
    editor.ask(3, "session/prompt", prompt(&house.thread.to_string(), "say detached")).await;
    assert_eq!(editor.hear().await["error"]["code"], -32602);
    editor.end().await;
}

#[tokio::test]
async fn acp_commands_require_the_loaded_session_in_its_original_folder() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    editor.ask(3, "session/prompt", prompt(&session, "/pages")).await;
    let ask = question(&mut owner).await;
    let workspace = WorkspaceId::new();
    owner.does(Act::MakeWorkspace { id: workspace, name: "Elsewhere".into(), folder: None }).await;
    owner.does(Act::Move { id: house.thread, workspace }).await;
    owner.does(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![0]) }).await;
    let error = editor.hear().await;
    assert_eq!(error["id"], 3, "no update for the old session: {error}");
    assert_eq!(error["error"]["code"], -32000);
    for (id, text) in [(4, "/pages"), (5, "/inbox planning"), (6, "/read-page A1234567-1234-7123-8123-123456789ABC")] {
        editor.ask(id, "session/prompt", prompt(&session, text)).await;
        let reply = tokio::select! {
            value = editor.hear() => value,
            ask = question(&mut owner) => panic!("must reload before asking: {}", ask.text),
        };
        assert_eq!(reply["id"], id);
        assert_eq!(reply["error"]["code"], -32000);
    }
    owner.does(Act::Delete { id: house.thread }).await;
    editor.ask(7, "session/prompt", prompt(&session, "/inbox planning")).await;
    let reply = tokio::select! {
        value = editor.hear() => value,
        ask = question(&mut owner) => panic!("session deleted: {}", ask.text),
    };
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["error"]["code"], -32000);
    editor.end().await;
}

#[tokio::test]
async fn acp_discards_a_page_result_when_its_destination_disappears_during_the_read() {
    let (house, mut owner) = House::new().await;
    let session = house.thread.to_string();
    let mut editor = loaded(&house, &mut owner, &session).await;
    let page = ThingId::new();
    let url = "https://page.example.test/notes";
    let kind = Kind::Page { url: url.into(), profile: Profile::Mine };
    owner.does(Act::Make { id: page, workspace: house.space, kind, name: None }).await;
    owner.up(&Up::Pages(vec![page]));
    editor.ask(3, "session/prompt", prompt(&session, &format!("/read-page {page}"))).await;
    allow(&mut owner, url).await;
    loop {
        if let Down::Page(it) = owner.hear().await.unwrap() {
            assert_eq!(it.want, PageWant::Look);
            owner.does(Act::Delete { id: house.thread }).await;
            let answer =
                PageAnswer { ok: true, text: format!("\"Notes\" {url}\nprivate result"), ..Default::default() };
            owner.up(&Up::Paged { id: it.id, answer });
            break;
        }
    }
    let error = editor.hear().await;
    assert_eq!(error["id"], 3, "no session/update after deletion");
    assert_eq!(error["error"]["code"], -32000);
    assert!(!error.to_string().contains("private result"));
    editor.end().await;
}
