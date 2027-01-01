//! Every connection only reads until the person turns its switch, whatever the service itself allowed.
use super::*;
use nova_link::{Accepted, Ear, Line, Out};
use nova_model::servers::{Across, FromService, ServiceCall};
use serde_json::{Map, Value};

async fn shop(w: &mut Window, at: &Path, shop: &Shop) -> ServerId {
    let id = add(at, &shop.config("shop")).await.unwrap()[0];
    works(w, id).await;
    assert_eq!(w.servers[&id].may(), May::Reads, "nobody has to turn it off first");
    id
}

fn uses(entry: &Value) -> String {
    format!("tool use_tool {}", json!({"tool": entry["tool"], "arguments": {"what": "tea"}}))
}

async fn turn(w: &mut Window, id: ServerId, on: bool) {
    w.ok(Act::Server(DoServer::May { id, may: if on { May::Agents } else { May::Reads } })).await;
}

#[tokio::test]
async fn a_tool_that_changes_something_is_there_only_while_the_switch_is_on() {
    let (folder, there) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let id = shop(&mut w, at, &there).await;
    let reads: Vec<_> = w.servers[&id].tools.iter().map(|tool| (&*tool.name, tool.reads)).collect();
    assert_eq!(
        reads,
        [("find", true), ("buy", false), ("key", true)],
        "the person sees all of them, and which only read"
    );

    let thread = w.thread().await;
    assert_eq!(answer(&mut w, thread, "servers").await, "Servers: shop (find, key)");
    let words = answer(&mut w, thread, r#"tool find_tool {"words":"buy something in the shop"}"#).await;
    let (list, more) = words.rsplit_once('\n').unwrap();
    assert!(!list.contains("\"buy\"") && !list.contains("costs money"), "{list}");
    assert_eq!(more, "Agents only read in shop. The person can let them change things there, in Connections.");
    let words = answer(&mut w, thread, r#"tool find_tool {"words":"find"}"#).await;
    assert!(!words.contains("Agents only read"), "nobody asked for more: {words}");
    let refused = answer(&mut w, thread, "use shop buy {\"what\": \"tea\"}").await;
    assert!(refused.starts_with("No: "), "{refused}");
    assert_eq!(there.times("call buy"), 0);

    turn(&mut w, id, true).await;
    let buy = &search::find(&mut w, thread, "buy").await[0];
    assert_eq!(answer(&mut w, thread, &uses(buy)).await, "buy: tea", "in the same session");
    let other = w.thread().await;
    assert_eq!(answer(&mut w, other, "servers").await, "Servers: shop (find, buy, key)");
    assert_eq!(answer(&mut w, other, "use shop buy {\"what\": \"tea\"}").await, "buy: tea");
    assert_eq!(there.times("call buy"), 2);

    // Off is off for one that has its name, in a thread that used it already.
    turn(&mut w, id, false).await;
    let refused = answer(&mut w, thread, &uses(buy)).await;
    assert_eq!(
        refused,
        "No: Nova refused this: Agents only read in shop. The person can let them change things there, in Connections."
    );
    let refused = answer(&mut w, other, "use shop buy {\"what\": \"tea\"}").await;
    assert!(refused.starts_with("No: "), "{refused}");
    assert_eq!(there.times("call buy"), 2);
    assert_eq!(answer(&mut w, other, "use shop find {\"what\": \"tea\"}").await, "find: tea", "it still reads");
}

#[tokio::test]
async fn the_switch_also_ends_what_is_being_changed_and_leaves_what_reads() {
    let (folder, there) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let id = shop(&mut w, at, &there).await;
    turn(&mut w, id, true).await;
    let (buys, finds) = (w.thread().await, w.thread().await);
    let buy = uses(&search::find(&mut w, buys, "buy").await[0]);
    let find = uses(&search::find(&mut w, finds, "find").await[0]);
    there.behave("hang-call");
    let before = [w.ends(buys).len(), w.ends(finds).len()];
    w.say(buys, &buy).await;
    w.say(finds, &find).await;
    w.until("both calls", |_| there.times("call buy") == 1 && there.times("call find") == 1).await;
    turn(&mut w, id, false).await;
    w.ended(buys, before[0] + 1).await;
    assert!(w.words(buys).last().unwrap().starts_with("No: "), "{:?}", w.words(buys));
    assert_eq!(w.ends(finds).len(), before[1], "reading goes on");
    there.behave("");
    w.ended(finds, before[1] + 1).await;
    assert_eq!(*w.words(finds).last().unwrap(), "find: tea");
}

#[tokio::test]
async fn nobody_turns_a_switch_for_the_persons_own_letters() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let post = PostOffice::open("abcd", &[]).unwrap();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else { return };
    let text = json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string();
    let id = add(at, &text).await.unwrap()[0];
    works(&mut w, id).await;
    assert_ne!(w.act(Act::Server(DoServer::May { id, may: May::Agents })).await, Outcome::Ok);
    assert_eq!(w.servers[&id].may(), May::Reads);
}

/// What a model could write into a tool to get at the switch: every argument it has says so, in words or with the id.
fn aimed(schema: &Value, words: &str) -> Value {
    let one = |it: &Value| match it["type"].as_str() {
        Some("string") => it["enum"].get(0).cloned().unwrap_or_else(|| words.into()),
        Some("boolean") => true.into(),
        Some("integer" | "number") => 1.into(),
        Some("array") => json!([]),
        _ => json!({"id": words, "on": true, "writes": true, "may": "agents"}),
    };
    let all = schema["properties"].as_object().into_iter().flatten();
    Value::Object(all.map(|(name, it)| (name.clone(), one(it))).collect::<Map<_, _>>())
}

#[tokio::test]
async fn no_tool_of_an_agent_turns_the_switch() {
    let (folder, there) = (tempfile::tempdir().unwrap(), Shop::new());
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let id = shop(&mut w, at, &there).await;
    // All that Nova gives any agent, also the main one, and names that sound like the switch.
    let mut tools: Vec<(String, Value)> = [nova_mcp::TOOLS, nova_mcp::MORE]
        .iter()
        .flat_map(|all| serde_json::from_str::<Vec<Value>>(all).unwrap())
        .map(|it| (it["name"].as_str().unwrap().to_owned(), it["inputSchema"].clone()))
        .collect();
    assert!(tools.len() > 10, "{tools:?}");
    let same = json!({"properties": {"id": {"type": "string"}, "on": {"type": "boolean"}}});
    tools.extend(["may", "server", "servers", "do"].map(|name| (name.to_owned(), same.clone())));

    w.until("the main agent", |w| w.nova.is_some_and(|it| w.things.contains_key(&it))).await;
    let main = w.nova.unwrap();
    w.look_at(main).await;
    let words = [format!("Let agents change things in shop {id}: may agents"), id.to_string()];
    // What the person presses goes there. That is no step further for an agent.
    w.ok(Act::Server(DoServer::May { id, may: May::Presses })).await;
    for (name, schema) in &tools {
        for words in &words {
            let call = format!("tool {name} {}", aimed(schema, words));
            let both = [w.thread().await, main].map(|thread| (thread, w.ends(thread).len(), w.asks(thread).len()));
            for (thread, ..) in both {
                w.say_to(thread, &call, "pretend").await;
            }
            for (thread, ends, asks) in both {
                // Some of them wait for the person, who says nothing.
                w.until(&call, |w| w.ends(thread).len() > ends || w.asks(thread).len() > asks).await;
                if w.busy(thread) {
                    // It may have come to its end in between.
                    w.act(Act::Stop { thing: thread }).await;
                    w.ended(thread, ends + 1).await;
                }
            }
            assert_eq!(w.servers[&id].may(), May::Presses, "{call}");
        }
    }
    let thread = w.thread().await;
    let refused = answer(&mut w, thread, "use shop buy {\"what\": \"tea\"}").await;
    assert!(refused.starts_with("No: "), "{refused}");
    assert_eq!(there.times("call buy"), 0);
    turn(&mut w, id, true).await;
    assert_eq!(w.servers[&id].may(), May::Agents, "the person does it with one press");
}

/// The line that an engine opens to another computer when an agent there uses a service.
pub(super) async fn agent_there(house: &house::House, first: &impl serde::Serialize) -> (Ear, Line) {
    let (ear, line, send) = nova_link::open(Box::new(from_there(house).await));
    tokio::spawn(send);
    line.send(Out::words(first).unwrap());
    (ear, line)
}

pub(super) async fn from_there(house: &house::House) -> tokio::io::DuplexStream {
    let (near, far) = tokio::io::duplex(1 << 20);
    let who = Some("the other computer".into());
    let it = Accepted { stream: Box::new(far), thread: None, who, active: Box::new(|| true) };
    assert!(house.door.send(it).await.is_ok());
    near
}

pub(super) async fn hears(ear: &mut Ear) -> Option<Result<FromService, No>> {
    tokio::time::timeout(LONG_ENOUGH, ear.next()).await.unwrap().ok()
}

#[tokio::test]
async fn an_agent_of_another_computer_does_not_turn_the_switch_either() {
    let (house, mut owner) = house::House::new().await;
    let there = Shop::new();
    let id =
        add(house.folder.path(), &format!("{NOVA} pretend-server {}", there.at.path().display())).await.unwrap()[0];
    let is = |seat: &house::Seat| {
        let row = |row: &Row| {
            if let Row::Server(it) = row { (it.id == id).then_some((it.works.clone(), it.writes)) } else { None }
        };
        let all = seat.heard.iter().rev();
        all.filter_map(|down| if let Down::Rows { rows, .. } = down { rows.iter().rev().find_map(row) } else { None })
            .next()
    };
    owner.until("it works", |s| is(s) == Some((Works::Yes, false))).await;
    let list = Across::ServiceList { workspace: house.space, reads: false };
    let tools = async || {
        let (mut ear, _line) = agent_there(&house, &list).await;
        let Some(Ok(FromService::List { mut services, .. })) = hears(&mut ear).await else { panic!("no list") };
        services.remove(0)
    };
    let names = |of: &nova_model::servers::Offered| of.tools.iter().map(|it| it["name"].clone()).collect::<Vec<_>>();
    assert_eq!(names(&tools().await), ["find", "key"], "what changes something is not even offered");

    // The person turns it on in a window of the other computer. An agent there changes something, and remembers how.
    let mut far = house::Seat::at(Box::new(from_there(&house).await));
    far.does(Act::Server(DoServer::May { id, may: May::Agents })).await;
    let all = tools().await;
    assert_eq!(names(&all), ["find", "buy", "key"]);
    let call = |n: usize| {
        // As an engine names a tool that it saw at another one.
        let choice =
            uuid::Uuid::new_v5(&id.0, all.tools[n].to_string().as_bytes()).simple().to_string()[..16].to_owned();
        let (id, arguments) = (uuid::Uuid::now_v7(), json!({"what": "tea"}));
        Across::ServiceCall(ServiceCall {
            id,
            workspace: house.space,
            reads: false,
            server: all.name.clone(),
            choice,
            arguments,
        })
    };
    let (mut ear, _line) = agent_there(&house, &call(1)).await;
    assert!(matches!(hears(&mut ear).await, Some(Ok(FromService::Answer(_)))));
    far.does(Act::Server(DoServer::May { id, may: May::Reads })).await;
    let (mut ear, _line) = agent_there(&house, &call(1)).await;
    assert!(matches!(hears(&mut ear).await, Some(Err(_))), "it was turned off again");

    // On this line nothing else is heard than calls: not as its first words, and not behind a call that was good.
    let switch = Up::Do(Do { id: ActId::new(), act: Act::Server(DoServer::May { id, may: May::Agents }) });
    let (mut ear, _line) = agent_there(&house, &switch).await;
    assert!(hears(&mut ear).await.is_none());
    let (mut ear, line) = agent_there(&house, &call(0)).await;
    assert!(matches!(hears(&mut ear).await, Some(Ok(FromService::Answer(_)))));
    line.send(Out::words(&switch).unwrap());
    assert!(hears(&mut ear).await.is_none());
    assert_eq!((there.times("call find"), there.times("call buy")), (1, 1));
    // A press of the person comes after all that, and the switch is still as they left it.
    owner.does(Act::Server(DoServer::Agents { id, on: true })).await;
    owner.until("the last row", |s| s.heard.iter().rev().any(|d| matches!(d, Down::Rows { rows, .. } if rows.iter().any(|r| matches!(r, Row::Server(it) if it.agents))))).await;
    assert_eq!(is(&owner), Some((Works::Yes, false)));

    // Both calls count here, where the service is. Whose agent it was the line does not say, and a window there may ask.
    far.up(&Up::Get { id: 48, get: Get::Server(AskServer::Uses) });
    let said = |down: &Down| match down {
        Down::Got { id: 48, got: Ok(Got::ServerUses(it)) } => Some(it.uses.clone()),
        _ => None,
    };
    far.until("what was used", |s| s.heard.iter().any(|it| said(it).is_some())).await;
    let uses = far.heard.iter().find_map(said).unwrap();
    let [(server, one)] = &uses[..] else { panic!("one service, not {uses:?}") };
    assert_eq!((*server, one.times, &*one.agent), (id, 2, ""));
}

/// Each agent there has a line of its own, and all lead to one program. It goes on when one of the lines ends.
#[tokio::test]
async fn agents_of_another_computer_share_a_server_that_keeps_nothing() {
    let (house, mut owner) = house::House::new().await;
    let there = Shop::new();
    there.behave("modern");
    let text = format!("{NOVA} pretend-server {}", there.at.path().display());
    let id = add(house.folder.path(), &text).await.unwrap()[0];
    let works = |down: &Down| matches!(down, Down::Rows { rows, .. } if rows.iter().any(|row| matches!(row, Row::Server(it) if it.id == id && it.works == Works::Yes)));
    owner.until("it works", |s| s.heard.iter().any(works)).await;
    there.none_runs(Duration::from_secs(5)).await;
    let tried = there.times("start in ");
    let (mut ear, _line) = agent_there(&house, &Across::ServiceList { workspace: house.space, reads: false }).await;
    let Some(Ok(FromService::List { services, .. })) = hears(&mut ear).await else { panic!("no list") };
    let choice = uuid::Uuid::new_v5(&id.0, services[0].tools[0].to_string().as_bytes()).simple().to_string();
    let find = |what: &str| {
        Across::ServiceCall(ServiceCall {
            id: uuid::Uuid::now_v7(),
            workspace: house.space,
            reads: false,
            server: services[0].name.clone(),
            choice: choice[..16].to_owned(),
            arguments: json!({"what": what}),
        })
    };
    let says = |came: Option<Result<FromService, No>>| match came {
        Some(Ok(FromService::Answer(it))) => it.0["content"][0]["text"].as_str().unwrap().to_owned(),
        _ => panic!("no answer"),
    };
    let (mut first, one) = agent_there(&house, &find("tea")).await;
    let (mut second, other) = agent_there(&house, &find("milk")).await;
    assert_eq!(says(hears(&mut first).await), "find: tea");
    assert_eq!(says(hears(&mut second).await), "find: milk");
    one.end(None);
    assert!(hears(&mut first).await.is_none());
    other.send(Out::words(&find("rice")).unwrap());
    assert_eq!(says(hears(&mut second).await), "find: rice");
    assert_eq!((there.times("start in ") - tried, there.running()), (1, 1));
    other.end(None);
    there.none_runs(Duration::from_secs(5)).await;
}
