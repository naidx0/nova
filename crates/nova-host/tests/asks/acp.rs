//! Saved commands go through the same host that answers a window. Only this test program is started.
use super::{list, run};
use crate::desk::{Window, puppet::pick_of};
use nova_model::{
    AcpCommand, Act, AgentInfo, Answer, AskAcp, Body, CallState, Get, Got, NoCode, Rights, Sent, StepState, ThingId,
    Tool, Up, Why,
};
use serde_json::json;

#[path = "../../../nova-agents/tests/fake/saved.rs"]
mod fake;

const PROTOCOL: &str = "asks::acp::protocol";
const SAVED: [(&str, &str); 3] = [("Maple", "already"), ("Alder", "switch"), ("Birch", "legacy")];

mod refresh;
pub(crate) mod team;

#[test]
fn protocol() {
    if let Some(path) = std::env::args().find_map(|s| s.strip_prefix("--skip=count-starts=").map(String::from)) {
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(path).unwrap().write_all(b"x").unwrap();
    }
    if std::env::args().any(|it| it == "--skip=use-pretend-shop") {
        fake::protocol_with(Some(shop_call));
    } else if std::env::args().any(|it| it == "--skip=use-team-board") {
        fake::protocol_with(Some(board_call));
    } else if std::env::args().any(|it| it == "--skip=run-as-acp-shop") {
        fake::protocol_with(Some(team::call));
    } else {
        fake::protocol();
    }
}

/// Start only the test engine's own tools, exactly as offered in session/new.
fn offered_tools(open: &serde_json::Value, extra: &[&str]) -> nova_model::servers::Ready {
    use nova_model::files::real;
    use nova_model::servers::{Patience, Reach, Ready};

    let server = open["mcpServers"].as_array().unwrap().iter().find(|it| it["name"] == "nova").unwrap();
    let command = server["command"].as_str().unwrap().to_owned();
    assert!(real(&command).unwrap() == real(env!("CARGO_BIN_EXE_nova-host")).unwrap());
    let args: Vec<String> = serde_json::from_value(server["args"].clone()).unwrap();
    assert!(args.len() == 2 + extra.len() && args[0] == "mcp" && &args[2..] == extra);
    let with: Vec<(String, String)> = server["env"]
        .as_array()
        .unwrap()
        .iter()
        .map(|it| (it["name"].as_str().unwrap().into(), it["value"].as_str().unwrap().into()))
        .collect();
    Ready {
        name: "nova".into(),
        reach: Reach::Program { command, args },
        // The board names a seat by its ID. Keep the proof private even in successful tool results.
        secrets: with
            .iter()
            .filter(|(name, _)| name != nova_agents::runs::SESSION)
            .map(|(_, value)| value.clone())
            .collect(),
        with,
        access: None,
        folder: open["cwd"].as_str().unwrap().into(),
        tools: vec![],
        reads: false,
        patience: Patience { start: 5000, silent: 5000 },
    }
}

#[test]
fn the_test_client_can_compare_its_own_board_id_but_keeps_private_values_hidden() {
    let session = uuid::Uuid::new_v4().to_string();
    let private = uuid::Uuid::new_v4().to_string();
    let open = json!({"cwd":".","mcpServers":[{
        "name":"nova","command":env!("CARGO_BIN_EXE_nova-host"),"args":["mcp",".",nova_mcp::SWARM],
        "env":[{"name":nova_agents::runs::SESSION,"value":session},{"name":"private","value":private}]
    }]});
    let ready = offered_tools(&open, &[nova_mcp::SWARM]);
    assert!(ready.with.iter().any(|(name, value)| name == nova_agents::runs::SESSION && *value == session));
    assert!(ready.secrets.contains(&private) && !ready.secrets.contains(&session));
}

fn shop_call(open: &serde_json::Value, word: &str) -> String {
    use nova_mcp::client::Client;
    assert!(matches!(word, "find" | "buy"));
    let ready = offered_tools(open, &[]);
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let nova = Client::open(&ready).await.unwrap_or_else(|_| panic!("cannot open Nova tools"));
        assert!(!nova.tools.iter().any(|it| it["name"] == "board"));
        let refused = nova.call("board", &json!({"after":0})).await.unwrap();
        assert_eq!(refused["isError"], true);
        assert!(refused["content"][0]["text"].as_str().unwrap().contains("Only an active member of a swarm"));
        let tool = format!("shop__{word}");
        let listed = nova.tools.iter().any(|it| it["name"] == tool);
        // Attempt even the hidden tool, as an agent that still remembers it could.
        let reply = nova.call(&tool, &json!({"what":"tea"})).await.unwrap_or_else(|_| panic!("no answer from Nova"));
        let text = reply["content"][0]["text"].as_str().unwrap();
        if reply["isError"] == true {
            assert!(!listed && word == "buy" && text.starts_with("There is no such tool in this list"));
            return "refused".into();
        }
        assert!(listed && matches!(text, "find: tea" | "buy: tea"));
        text.into()
    })
}

/// Each command gets one turn in its own working copy. The only handoff is the board Nova offered it.
fn board_call(open: &serde_json::Value, words: &str) -> String {
    use nova_mcp::client::Client;
    use nova_model::{files::real, servers::Reach};
    use std::{fs, path::Path};
    if words.starts_with("Swarm update") {
        return "My pass is complete".into();
    }
    let mut ready = offered_tools(open, &[nova_mcp::SWARM]);
    ready.patience.silent = 60_000;
    let profile = std::env::args().find_map(|s| s.strip_prefix("--skip=run-as-acp-").map(String::from)).unwrap();
    let Reach::Program { args, .. } = &ready.reach else { panic!() };
    let seat = SAVED.iter().position(|(_, command)| *command == profile).unwrap();
    let prior = seat as u64;
    let member = ready.with.iter().find(|(name, _)| name == nova_agents::runs::SESSION).unwrap().1.as_str();
    let folder = real(&ready.folder).unwrap();
    let copies = real(Path::new(&args[1]).join("copies")).unwrap();
    assert_eq!(folder.parent(), Some(copies.as_path()));
    assert_eq!(folder.file_name().unwrap(), member);
    let file = real(folder.join("speed.txt")).unwrap();
    assert_eq!(file.parent(), Some(folder.as_path()));
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let nova = Client::open(&ready).await.unwrap_or_else(|_| panic!("cannot open board tools"));
        assert!(nova.tools.iter().any(|it| it["name"] == "board"));
        let role = |i: usize| format!("{} pass {}", SAVED[i].1, i + 1);
        let read = async || {
            let reply = nova.call("board", &json!({"after":0})).await.ok()?;
            if reply["isError"] == true {
                return None;
            }
            let data = reply["content"][0]["text"].as_str().unwrap();
            Some(serde_json::from_str::<serde_json::Value>(data.lines().nth(1).unwrap()).unwrap())
        };
        // Nobody can edit until we have posted our role, so this reads the original budget.
        let initial = read().await.expect("the board is open");
        assert_eq!(initial["best"]["number"], 0);
        let limit = initial["left"].as_u64().unwrap();
        assert!(matches!(limit, 2 | 3));
        let part = json!({"part":role(seat),"how":"Reduce the measured time"});
        assert_ne!(nova.call("board", &part).await.unwrap()["isError"], true);
        // All three must start on the original tree. Only the board says when the next edit can begin.
        let view = tokio::time::timeout(std::time::Duration::from_secs(60), async {
            loop {
                let Some(view) = read().await else {
                    assert!(prior >= limit, "board closed before this seat could work");
                    return None;
                };
                let rows = view["members"].as_array().unwrap();
                assert_eq!(rows.len(), 3);
                assert_eq!(rows[0]["who"], member);
                assert_eq!(rows[0]["base"], 0);
                if (0..3).all(|i| rows.iter().any(|row| row["part"] == role(i))) && view["best"]["number"] == prior {
                    return Some(view);
                }
                tokio::time::sleep(std::time::Duration::from_millis(30)).await;
            }
        })
        .await
        .expect("all programs posted a role and the preceding attempt was scored");
        let Some(view) = view else { return "The board has closed".into() };
        assert!(prior < limit, "the board must close when the budget is spent");
        assert_eq!(view["left"], limit - prior);
        assert_eq!(fs::read_to_string(&file).unwrap().trim(), "480");
        if prior > 0 {
            let got = nova.call("board", &json!({"take":prior})).await.unwrap();
            assert_ne!(got["isError"], true);
        }
        let findings = view["findings"].as_array().unwrap();
        assert_eq!(findings.len() as u64, prior);
        for (n, row) in findings.iter().enumerate() {
            assert_eq!(row[1], format!("Measured {} before my edit", 480 - 100 * n));
        }
        let before: u64 = fs::read_to_string(&file).unwrap().trim().parse().unwrap();
        assert_eq!(before, 480 - prior * 100);
        assert_eq!(view["best"]["score"].as_f64(), Some(before as f64));
        for post in [
            json!({"claim":format!("Improve {before}")}),
            json!({"finding":format!("Measured {before} before my edit")}),
        ] {
            let reply = nova.call("board", &post).await.unwrap();
            assert_ne!(reply["isError"], true);
        }
        fs::write(&file, (before - 100).to_string()).unwrap();
        // The target or the attempt limit can stop the last agent before this reply arrives.
        let attempt = nova.call("board", &json!({"attempt":true})).await;
        if prior + 1 < limit {
            assert_ne!(attempt.unwrap()["isError"], true);
        }
        "Checked my edit".into()
    })
}

pub(crate) async fn team_members(w: &mut Window) -> Vec<(nova_model::Pick, &'static str)> {
    let mut picks = vec![];
    for (label, profile) in SAVED {
        let command = format!("{} --skip=use-team-board", fake::command(PROTOCOL, profile));
        let add = AskAcp::Add(AcpCommand { label: label.into(), command });
        let Got::AcpChanged(name) = request(w, Get::Acp(add)).await.unwrap() else { panic!("not added") };
        assert!(ready(w, label).await.iter().any(|it| it.label == label && it.name == name && !it.silent()));
        picks.push((pick_of(&name), profile));
    }
    picks
}

async fn request(w: &mut Window, get: Get) -> Result<Got, String> {
    let (yes, no) = (w.got.len(), w.no.len());
    w.send(Up::Get { id: 1 + (yes + no) as u64, get });
    w.until("the command was checked", |w| w.got.len() > yes || w.no.len() > no).await;
    w.got.get(yes).cloned().ok_or_else(|| w.no[no].words.clone())
}

fn add(label: &str, profile: &str) -> Get {
    let command = fake::command(PROTOCOL, profile);
    serde_json::from_value(json!({"acp": {"add": {"label": label, "command": command}}})).unwrap()
}

async fn ready(w: &mut Window, label: &str) -> Vec<AgentInfo> {
    for _ in 0..8 {
        let all = list(w).await;
        if all.iter().any(|it| it.label == label && !it.silent()) {
            return all;
        }
    }
    panic!("{label} did not answer");
}

async fn exercise(w: &mut Window, agent: &str) -> ThingId {
    let thing = w.thread_with(pick_of(agent)).await;
    w.say(thing, "work").await;
    w.ended(thing, 1).await;
    assert_eq!(w.ends(thing), [Why::Done]);
    assert!(w.all(thing).any(|i| matches!(&i.body, Body::Call(c)
        if c.tool == Tool::Run && c.state == CallState::Done && c.result == "48 passed")));
    assert!(w.all(thing).any(|i| matches!(&i.body, Body::Plan(p)
        if p.phases[0].steps[0].state == StepState::Done && p.phases[0].steps[1].text == "Fix")));
    let end = w
        .all(thing)
        .find_map(|i| match &i.body {
            Body::Ended(e) => Some(e),
            _ => None,
        })
        .unwrap();
    assert_eq!(end.agent, agent);
    let spent = end.spent.as_ref().unwrap();
    assert_eq!((spent.input, spent.output, spent.cached, spent.thought), (Some(100), Some(5), Some(90), Some(2)));
    for (n, answer, words) in [(1, Answer::Deny, "denied"), (2, Answer::Allow, "allowed")] {
        w.say(thing, "allow").await;
        w.until("a permission", |w| w.asks(thing).len() == n).await;
        let ask = w.asks(thing)[n - 1].id;
        assert_eq!(w.no(Act::Answer { ask, answer: Answer::Words("yes".into()) }).await, NoCode::Invalid);
        w.ok(Act::Answer { ask, answer }).await;
        w.ended(thing, n + 1).await;
        assert_eq!(w.words(thing).last().copied(), Some(words));
        assert_eq!(w.no(Act::Answer { ask, answer: Answer::Allow }).await, NoCode::Late);
    }
    w.say(thing, "steer").await;
    w.until("a turn in progress", |w| w.words(thing).contains(&"one")).await;
    let (item, now) = crate::desk::say_now(thing, "two");
    w.ok(now).await;
    w.ended(thing, 4).await;
    assert_eq!(w.sent(item), Some(Sent::Taken));
    assert!(w.words(thing).join("").ends_with("one two"));
    w.say(thing, "helpers").await;
    w.ended(thing, 5).await;
    let helper = w
        .all(thing)
        .find_map(|i| match &i.body {
            Body::Call(c) if c.tool == Tool::Agent && c.state == CallState::Done => c.helper,
            _ => None,
        })
        .expect("a helper with its own session");
    w.look_at(helper).await;
    w.until("the step of the helper", |w| {
        w.all(helper).any(|i| matches!(&i.body, Body::Call(c) if c.tool == Tool::Run && c.target == "ls"))
    })
    .await;
    assert!(w.words(helper).contains(&"I look"));
    thing
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_acp_command_joins_live_and_comes_back_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    assert!(list(&mut w).await.is_empty());
    w.ok(Act::Rights(Rights::Asks)).await;
    let mut names = vec![];
    let mut talks = vec![];
    for (label, profile) in SAVED {
        let get = if label == "Alder" {
            fake::install(&data, label, PROTOCOL, profile);
            let Got::AcpList(mut offers) = request(&mut w, Get::Acp(AskAcp::List)).await.unwrap() else {
                panic!("no list")
            };
            assert_eq!(offers.len(), 1);
            assert_eq!(offers[0].label, label);
            Get::Acp(AskAcp::Add(offers.remove(0)))
        } else {
            add(label, profile)
        };
        let Got::AcpChanged(name) = request(&mut w, get).await.unwrap() else { panic!("not added") };
        let all = ready(&mut w, label).await;
        assert_eq!(all.len(), names.len() + 1);
        let it = all.iter().find(|it| it.label == label).unwrap();
        assert_eq!(it.name, name);
        assert_eq!(it.signed_in, Some(true));
        assert!(it.can.steer && it.can.holds_asks && !it.can.holds_reads);
        assert!(it.models.iter().any(|m| m.id == "small"));
        assert!(!names.contains(&it.name));
        talks.push(exercise(&mut w, &it.name).await);
        names.push(it.name.clone());
    }
    assert_eq!(request(&mut w, Get::Acp(AskAcp::List)).await.unwrap(), Got::AcpList(vec![]));
    drop((w, first));
    let _second = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let all = list(&mut w).await;
    assert_eq!(all.iter().map(|a| a.name.clone()).collect::<Vec<_>>(), names);
    for (agent, old) in names.into_iter().zip(talks) {
        w.look_at(old).await;
        w.say(old, "about").await;
        w.ended(old, 6).await;
        assert_eq!(w.ends(old).last(), Some(&Why::Done), "{agent}");
        assert!(w.words(old).last().is_some_and(|words| words.ends_with("resume=s1")), "{agent}");
        let thing = w.thread_with(pick_of(&agent)).await;
        w.say(thing, "hello").await;
        w.ended(thing, 1).await;
        assert_eq!(w.words(thing), ["Hello there"]);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rejected_duplicate_and_removed_commands_never_appear_even_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let invalid = |command: &str| Get::Acp(AskAcp::Add(AcpCommand { label: "Maple".into(), command: command.into() }));
    for it in [
        invalid(""),
        invalid("missing-acp"),
        invalid("\"missing-acp"),
        invalid("missing-acp --password"),
        add("Maple", "wrong-version"),
        add("Maple", "no-session"),
        Get::Acp(AskAcp::Remove("claude".into())),
    ] {
        assert!(request(&mut w, it).await.is_err());
    }
    let why = request(&mut w, add("Maple", "sign-in-needed")).await.unwrap_err();
    assert!(why.contains("Sign in"), "{why}");
    assert!(list(&mut w).await.is_empty());
    let Got::AcpChanged(name) = request(&mut w, add("Maple", "already")).await.unwrap() else { panic!("not added") };
    assert!(request(&mut w, add("Other", "already")).await.is_err());
    assert!(request(&mut w, add("maple", "switch")).await.is_err());
    assert_eq!(list(&mut w).await.len(), 1);
    assert_eq!(w.no(Act::Program { agent: name.clone(), file: None }).await, NoCode::Missing);
    let change = Get::Acp(AskAcp::Remove(name.clone()));
    assert_eq!(request(&mut w, change.clone()).await.unwrap(), Got::AcpChanged(name));
    assert!(request(&mut w, change).await.is_err());
    assert!(list(&mut w).await.is_empty());
    drop((w, first));
    let _second = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    assert!(list(&mut w).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn only_the_local_window_can_list_or_start_commands() {
    use nova_link::{Local, connect};
    use nova_model::Down;
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let _host = run(dir.path(), &[]);
    fake::install(&data, "Maple", PROTOCOL, "already");
    // A local tools link has no window watching the owner's data.
    let (up, mut down) = connect(Local::of(&data).unwrap(), "tools");
    for (n, get) in [Get::Acp(AskAcp::List), add("Birch", "legacy"), Get::Acp(AskAcp::Remove("Maple".into()))]
        .into_iter()
        .enumerate()
    {
        up.send(Up::Get { id: n as u64, get }).unwrap();
        let reply = async {
            while let Some(line) = down.recv().await {
                if let Down::Got { id, got } = line {
                    assert_eq!(id, n as u64);
                    return got;
                }
            }
            panic!("the link ended");
        };
        let refused = tokio::time::timeout(Duration::from_secs(5), reply).await.unwrap().unwrap_err();
        assert_eq!(refused.code, NoCode::Forbidden);
    }
    let mut w = Window::open(&data);
    assert!(list(&mut w).await.is_empty());
    let Got::AcpList(all) = request(&mut w, Get::Acp(AskAcp::List)).await.unwrap() else { panic!("no list") };
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].label, "Maple");
    assert!(list(&mut w).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_installed_command_keeps_its_path_even_when_the_program_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let first = run(dir.path(), &[]);
    fake::install(&data, "Pear", PROTOCOL, "switch");
    let mut w = Window::open(&data);
    let ask = |command: &str| Get::Acp(AskAcp::Add(AcpCommand { command: command.into(), label: String::new() }));
    assert!(request(&mut w, ask("Pear-acp --password")).await.unwrap_err().contains("passwords"));
    assert!(request(&mut w, ask("Pear-acp | another")).await.unwrap_err().contains("one program"));
    let Got::AcpChanged(name) = request(&mut w, ask("Pear-acp")).await.unwrap() else { panic!("no agent") };
    assert_eq!(ready(&mut w, "Pear").await[0].name, name);
    drop((w, first));
    let bin = data.join("bin");
    std::fs::rename(bin, data.join("old bin")).unwrap();
    let _second = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let all = list(&mut w).await;
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, name);
    assert!(all[0].version.is_none());
    request(&mut w, Get::Acp(AskAcp::Remove(name))).await.unwrap();
    assert!(list(&mut w).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn listing_a_freshly_checked_command_never_opens_a_second_talk() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let _host = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    let starts = dir.path().join("program starts");
    std::fs::write(&starts, "").unwrap();
    let command = format!(r#"{} "--skip=count-starts={}""#, fake::command(PROTOCOL, "already"), starts.display());
    let add = Get::Acp(AskAcp::Add(AcpCommand { label: "Pear".into(), command }));
    request(&mut w, add).await.unwrap();
    assert_eq!(std::fs::read(&starts).unwrap(), b"x");
    let all = ready(&mut w, "Pear").await;
    assert_eq!(all[0].models[0].id, "small");
    // The usual initialize is enough to see that the program has the same version.
    assert!(std::fs::metadata(starts).unwrap().len() <= 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_grant_for_a_saved_command_stays_in_one_thread() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let _host = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    w.ok(Act::Rights(Rights::All)).await;
    let Got::AcpChanged(name) = request(&mut w, add("Pear", "plain")).await.unwrap() else { panic!("not added") };
    let thread = w.thread_with(pick_of(&name)).await;
    w.say(thread, "allow").await;
    w.until("a permission", |w| w.asks(thread).len() == 1).await;
    let ask = w.asks(thread)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::AllowAlways }).await;
    w.ended(thread, 1).await;
    assert_eq!(w.words(thread), ["allowed"], "the command gets only a single use");
    w.say(thread, "allow").await;
    w.ended(thread, 2).await;
    assert_eq!(w.asks(thread).len(), 1);
    assert_eq!(w.words(thread), ["allowed", "allowed"]);

    let other = w.thread_with(pick_of(&name)).await;
    w.say(other, "allow").await;
    w.until("a new question", |w| w.asks(other).len() == 1).await;
    let ask = w.asks(other)[0].id;
    w.ok(Act::Answer { ask, answer: Answer::Deny }).await;
    w.ended(other, 1).await;
    assert_eq!(w.words(other), ["denied"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_command_reads_a_service_and_waits_for_a_person_to_change_it() {
    for (label, profile) in SAVED {
        shop(label, profile).await;
    }
}

async fn pretend_shop(w: &mut Window, folder: &std::path::Path) -> nova_model::ServerId {
    use nova_model::servers::{AskServer, May, Works};
    w.ok(Act::Rights(Rights::Asks)).await;
    let text = json!({"mcpServers": {"shop": {
        "command": env!("CARGO_BIN_EXE_nova-host"), "args": ["pretend-server", folder]
    }}})
    .to_string();
    let service = request(w, Get::Server(AskServer::Add { text, mail: false })).await.unwrap();
    let Got::Added(ids) = service else { panic!("no shop") };
    let id = ids[0];
    w.until("the pretend shop is ready", |w| w.servers.get(&id).is_some_and(|s| s.works == Works::Yes)).await;
    assert_eq!(w.servers[&id].may(), May::Reads);

    id
}

async fn shop(label: &str, profile: &str) {
    use nova_model::servers::{DoServer, May};

    let data = tempfile::tempdir().unwrap();
    let shop = tempfile::tempdir().unwrap();
    let _host = crate::desk::Engine::start(data.path());
    let mut w = Window::open(data.path());
    let id = pretend_shop(&mut w, shop.path()).await;
    let command = format!("{} --skip=use-pretend-shop", fake::command(PROTOCOL, profile));
    let add = AskAcp::Add(AcpCommand { label: label.into(), command });
    let Got::AcpChanged(name) = request(&mut w, Get::Acp(add)).await.unwrap() else { panic!("not added") };
    let thread = w.thread_with(pick_of(&name)).await;
    let calls = |tool: &str| {
        let log = std::fs::read_to_string(shop.path().join("log")).unwrap();
        let prefix = format!("call {tool} ");
        log.lines().filter(|line| line.starts_with(&prefix)).count()
    };
    for (n, (permission, tool, expected, reads, writes)) in [
        (None, "find", "find: tea", 1, 0),
        (None, "buy", "refused", 1, 0),
        (Some(May::Agents), "buy", "buy: tea", 1, 1),
        (Some(May::Reads), "buy", "refused", 1, 1),
        (None, "find", "find: tea", 2, 1),
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(may) = permission {
            w.ok(Act::Server(DoServer::May { id, may })).await;
        }
        w.say(thread, tool).await;
        w.ended(thread, n + 1).await;
        assert_eq!(w.ends(thread).last(), Some(&Why::Done), "{label}: turn {}", n + 1);
        assert_eq!(w.words(thread).last().copied(), Some(expected), "{label}: turn {}", n + 1);
        assert_eq!((calls("find"), calls("buy")), (reads, writes), "{label}: turn {}", n + 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_acp_agent_can_offer_models_without_a_program_version() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let _host = run(dir.path(), &[]);
    let mut w = Window::open(&data);
    request(&mut w, add("Ash", "versionless")).await.unwrap();
    let all = ready(&mut w, "Ash").await;
    assert_eq!(all[0].signed_in, Some(true));
    assert_eq!(all[0].models[0].id, "small");
    assert!(all[0].can.holds_asks);
}
