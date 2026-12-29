//! A program asks about two choices of the same tool. Only one has the person's permission.
#![allow(clippy::unwrap_used)]

use crate::desk::{Engine, Window, puppet::pick_of};
use nova_model::{
    AcpCommand, Act, Answer, AskAcp, AskKind, Get, Got, Rights, Tool, Up,
    servers::{AskServer, DoServer, May, Works},
};
use nova_store::{Keep, Store};
use serde_json::{Value, json};

async fn request(w: &mut Window, get: Get) -> Got {
    let n = w.got.len();
    w.send(Up::Get { id: n as u64 + 1, get });
    w.until("the command or service", |w| w.got.len() > n || !w.no.is_empty()).await;
    assert!(w.no.is_empty(), "{:?}", w.no);
    w.got[n].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_saved_yes_to_find_never_buys_or_inherits_a_yes_to_the_wrapper() {
    let (data, shop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let host = Engine::start(data.path());
    let mut w = Window::open(data.path());
    w.ok(Act::Rights(Rights::Asks)).await;
    let extra: Vec<_> = (0..25)
        .map(|n| json!({"name":format!("shelf_{n}"),"inputSchema":{"type":"object"},"annotations":{"readOnlyHint":true}}))
        .collect();
    std::fs::write(shop.path().join("tools.json"), serde_json::to_vec(&extra).unwrap()).unwrap();
    let text = json!({"mcpServers":{"shop":{"command":env!("CARGO_BIN_EXE_nova-host"),
        "args":["pretend-server",shop.path()]}}})
    .to_string();
    let Got::Added(ids) = request(&mut w, Get::Server(AskServer::Add { text, mail: false })).await else { panic!() };
    let id = ids[0];
    w.until("the shop", |w| w.servers.get(&id).is_some_and(|s| s.works == Works::Yes)).await;
    assert!(w.servers[&id].tools.len() > 25);
    w.ok(Act::Server(DoServer::May { id, may: May::Agents })).await;

    // Use the choices that the relay actually offered, including its service and definition IDs.
    let catalog = w.thread().await;
    w.say(catalog, r#"tool find_tool {"words":"find buy"}"#).await;
    w.ended(catalog, 1).await;
    let choices = w.words(catalog).last().copied().unwrap();
    let list: Vec<Value> = serde_json::from_str(choices.lines().nth(1).unwrap()).unwrap();
    let key = |name: &str| list.iter().find(|t| t["name"] == name).unwrap()["tool"].as_str().unwrap();
    let (find, buy) = (key("find"), key("buy"));
    assert_ne!(find, buy);

    let test = std::env::current_exe().unwrap();
    let command =
        format!(r#""{}" --exact asks::acp::protocol --nocapture --quiet --skip=run-as-acp-already"#, test.display());
    let add = AskAcp::Add(AcpCommand { label: "Maple".into(), command });
    let Got::AcpChanged(agent) = request(&mut w, Get::Acp(add)).await else { panic!() };
    let thread = w.thread_with(pick_of(&agent)).await;
    drop((w, host));
    // The previous version kept this without a choice. It cannot say which operation the person saw.
    let mut store = Store::open(&data.path().join("nova.db")).unwrap();
    let old = [
        (agent.clone(), Tool::Other("nova use_tool".into()), String::new()),
        (agent, Tool::Other("nova shop__note-save".into()), String::new()),
    ];
    store
        .write(Keep::Disk, |w| {
            w.change_thing(thread, |t| t.allowed = true)?;
            w.keep("allowed", thread.0, Some(&old))
        })
        .unwrap();
    drop(store);

    let _host = Engine::start(data.path());
    let mut w = Window::open(data.path());
    w.look_at(thread).await;
    for (n, (choice, operation, answer, said)) in [
        (find, "find", Some(Answer::AllowAlways), "allowed"),
        (find, "find", None, "allowed"),
        (buy, "buy", Some(Answer::Deny), "denied"),
        ("gone/0123456789abcdef", "", Some(Answer::AllowAlways), "allowed"),
        ("gone/0123456789abcdef", "", Some(Answer::Deny), "denied"),
        (find, "find", None, "allowed"),
    ]
    .into_iter()
    .enumerate()
    {
        let before = w.asks(thread).len();
        w.say(thread, &format!("use server direct nova use_tool={choice}")).await;
        w.until("the question or reply", |w| w.asks(thread).len() > before || w.ends(thread).len() > n).await;
        if let Some(answer) = answer {
            let ask = w.asks(thread)[before];
            let AskKind::Permission { tool, target, always } = &ask.kind else { panic!("{ask:?}") };
            assert_eq!(*always, !operation.is_empty());
            if *always {
                assert!(ask.text.contains("shop"), "{ask:?}");
                assert_eq!(target, operation);
                assert_eq!(ask.why, "cup: blue");
            } else {
                assert!(!tool.can_hold(target));
            }
            w.ok(Act::Answer { ask: ask.id, answer }).await;
        } else {
            assert_eq!(w.asks(thread).len(), before, "only the granted operation can repeat");
        }
        w.ended(thread, n + 1).await;
        assert_eq!(w.words(thread).last().copied(), Some(said));
    }

    // The same short name can mean note.save under Reads and note-save under Agents.
    for (answer, said) in [(Answer::AllowAlways, "allowed"), (Answer::Deny, "denied")] {
        let (before, ends) = (w.asks(thread).len(), w.ends(thread).len());
        w.say(thread, "use server direct nova shop__note-save").await;
        w.until("a direct question or reply", |w| w.asks(thread).len() > before || w.ends(thread).len() > ends).await;
        assert_eq!(w.asks(thread).len(), before + 1, "a previous short name must not answer this");
        let ask = w.asks(thread)[before];
        let AskKind::Permission { tool, target, always: false } = &ask.kind else { panic!("{ask:?}") };
        assert!(!tool.can_hold(target));
        assert!(ask.text.contains("shop__note-save"), "{ask:?}");
        w.ok(Act::Answer { ask: ask.id, answer }).await;
        w.ended(thread, ends + 1).await;
        assert_eq!(w.words(thread).last().copied(), Some(said));
    }
}
