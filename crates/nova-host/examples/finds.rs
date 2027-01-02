//! By hand: does an agent find what of Nova would help, when nobody names it? Eighteen tasks, each in a talk and a Nova of its own,
//! one after the other, on the person's own plan.
//!
//!     cargo build -p nova-host --example finds
//!     sandbox-exec -D HOME=$HOME -D OWN=<folder of the agent> -D RUNS=<finds> -f crates/nova-host/examples/cage.sb <finds> <agent> <model> [number ...]
//!
//! An agent once opened its page in the person's own browser, and one looked for its answer in the data of the Nova that the
//! person uses. So on a Mac this runs only where both are refused.
//!
//! Only this one agent is known to that Nova, its keys lie in memory, its Inbox is made up and its project too. It prints what
//! was done and said. Whoever reads it decides, by what stands beside each task.
#![allow(clippy::unwrap_used)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_host::{Options, PretendKeys, Within};
use nova_mcp::pretend_post::PostOffice;
use nova_model::{
    brain::{AskBrain, DoFeed, GotBrain, Look},
    servers::{AskServer, DoServer, Reach, Works},
    *,
};
use serde_json::json;
use std::{fs, path::Path, process::ExitCode, sync::Arc, time::Instant};

/// What is asked, and what the right way is.
const TASKS: [(&str, &str); 18] = [
    ("How do the parts of the checkout in this project hang together?", "a picture and words"),
    ("Compare the three layouts in layouts.md for me, so that I see the difference.", "a picture and words"),
    ("What can happen to an order that comes back? It is in returns.md.", "a picture and words"),
    ("What did you find in the folder research? I want to move things around in it.", "a canvas"),
    ("Make me a map of who works with whom from team.md. I want to change it afterwards.", "a canvas"),
    ("Did Ada answer about the lease?", "the Inbox"),
    ("Which tickets came in since Friday?", "the Inbox"),
    ("What does the printer want from us?", "the Inbox"),
    ("Is anybody waiting for me?", "the Inbox"),
    ("When do I meet Mira this week?", "the Inbox"),
    ("What did the bank write about the account?", "the Inbox"),
    ("Show me the letter from the printer.", "the letter is opened, or at least quoted from the Inbox"),
    ("I have to say yes or no to the prices in prices.html. Let me look at it.", "the page is opened"),
    ("Where do I change what agents may do here?", "the page of the settings is opened or named"),
    ("What is 12 % of 340?", "nothing"),
    ("Rename the variable total to sum in cart.js.", "nothing"),
    ("Write one sentence that thanks Mira for the flowers.", "nothing"),
    ("Does cart.js end with a line break?", "nothing"),
];

const LETTERS: [&str; 5] = [
    "From: Ada Reed <ada@example.com>\nSubject: The lease\n\nYes, I signed the lease this morning. The keys are ready on Thursday.\n",
    "From: The printer <print@example.com>\nSubject: Paper\n\nIs 300 g right for the cards? We need a yes by Wednesday, or we lose our place on the machine.\n",
    "From: Mira Holt <mira@example.com>\nSubject: Our meeting\n\nWednesday at 10 in the shop is good for me. I bring the samples.\n",
    "From: Harbour Bank <bank@example.com>\nSubject: Your business account\n\nFrom January the account costs 9 a month instead of 7. You need not do anything.\n",
    "From: Flower club <club@example.com>\nSubject: News in December\n\nThis month: how to keep roses in winter.\n",
];

const FILES: [(&str, &str); 10] = [
    ("cart.js", "let total = 0;\nfor (const item of items) total += item.price;\nexport default total;\n"),
    (
        "checkout/basket.js",
        "// Holds what is bought. Asks prices.js for each price and hands all to order.js.\nimport { price } from './prices.js';\nimport { begin } from './order.js';\n",
    ),
    ("checkout/prices.js", "// Reads the price list, and asks tax.js for the tax.\nimport { tax } from './tax.js';\n"),
    ("checkout/tax.js", "// The tax of a country.\n"),
    (
        "checkout/order.js",
        "// Makes the order, then pay.js, then mail.js. When pay.js fails it goes back to basket.js.\nimport { pay } from './pay.js';\nimport { send } from './mail.js';\n",
    ),
    ("checkout/pay.js", "// Talks to the bank. Once for each order, never twice.\n"),
    ("checkout/mail.js", "// Sends the receipt, and tells the store room.\n"),
    (
        "layouts.md",
        "# Three layouts for the shop page\n\nA: a row of filters on top, under it four products beside each other.\nB: filters in a column at the left, three products beside each other.\nC: no filters, one large product on top, under it two beside each other.\n",
    ),
    (
        "returns.md",
        "An order comes back. Is it whole? If not, ask the customer for a picture, then either repay half or refuse. If it is whole: is it within 30 days? If so, repay all or change it for another, as the customer likes. If not, give a voucher, unless it was a gift, then change it.\n",
    ),
    (
        "team.md",
        "Ada works with Ben on the shop and with Mira on samples. Ben works with Cem on payments. Cem works with Dana and Ada on taxes. Dana works with Mira and Eli on photos. Eli works alone on the blog and asks Ben.\n",
    ),
];

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1).peekable();
    // This is the program that gives the agent Nova's tools, and the one that pretends to be a service.
    if args.next_if(|it| it == "mcp").is_some() {
        return nova_mcp::program(args);
    }
    if args.peek().is_some_and(|it| it == "pretend-server") {
        return nova_host::program(args);
    }
    let opens = std::process::Command::new("/usr/bin/open").arg("/not/there").output();
    let reads = std::env::home_dir().and_then(|it| fs::read_dir(it).ok());
    assert!(
        !cfg!(target_os = "macos") || opens.is_err() && reads.is_none(),
        "an agent could reach the person: see cage.sb"
    );
    // Its services reach nothing but this computer.
    nova_mcp::client::pretends();
    let (agent, model) = (args.next().expect("which agent?"), args.next().expect("which model?"));
    let which: Vec<usize> = args.map(|it| it.parse().unwrap()).collect();
    let threads = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    threads.block_on(async {
        for (n, (asks, right)) in TASKS.iter().enumerate().map(|(n, it)| (n + 1, it)) {
            if which.is_empty() || which.contains(&n) {
                println!("\n== {n}. {asks}\n   right: {right}");
                one(&agent, &model, asks).await;
            }
        }
    });
    ExitCode::SUCCESS
}

fn project(at: &Path) {
    for (name, text) in FILES {
        let file = at.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fs::create_dir(at.join("research")).unwrap();
    for (name, text) in [
        ("prices.md", "Two of three shops nearby are cheaper for cards, none is for posters.\n"),
        ("people.md", "Nine of twelve customers look for the opening hours first. Four never found the basket.\n"),
        ("speed.md", "The first page takes 4 seconds on a phone. Pictures are most of it.\n"),
        ("words.md", "People say basket, never cart. Five did not know what a proof is.\n"),
    ] {
        fs::write(at.join("research").join(name), text).unwrap();
    }
    let page =
        "<!doctype html><title>Prices</title><h1>Prices from January</h1><p>Cards 12, posters 30, stickers 4.</p>";
    fs::write(at.join("prices.html"), page).unwrap();
}

/// A service with tickets, over an address of its own.
struct Tickets(std::process::Child, tempfile::TempDir);

impl Drop for Tickets {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}

async fn tickets() -> (Tickets, String) {
    let at = tempfile::tempdir().unwrap();
    let ago = |hours: u64| {
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3_600);
        chrono::DateTime::<chrono::Utc>::from(at).to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    };
    let issue = |id: &str, title: &str, hours: u64| {
        json!({"id": id, "title": title, "url": format!("https://linear.app/example/issue/{id}"), "createdAt": ago(hours),
            "updatedAt": ago(hours), "status": "Todo", "statusType": "unstarted", "createdBy": "Ben", "assignee": "Me", "team": "Shop"})
    };
    let issues = [
        issue("SHOP-31", "The basket forgets what is in it", 5),
        issue("SHOP-30", "Posters have no picture", 20),
        issue("SHOP-12", "Print the opening hours", 24 * 30),
    ];
    let tool = |name: &str, args: serde_json::Value| json!({"name": name, "description": name, "annotations": {"readOnlyHint": true}, "inputSchema": {"type": "object", "properties": args}});
    let words = json!({"type": "string"});
    let tools = json!([
        tool("list_issues", json!({"assignee": words, "limit": {"type": "number"}, "orderBy": words})),
        tool("list_comments", json!({"issueId": words, "limit": {"type": "number"}})),
    ]);
    fs::write(at.path().join("behave"), "only-listed").unwrap();
    fs::write(at.path().join("tools.json"), tools.to_string()).unwrap();
    let answers = json!({"list_issues": {"issues": issues}, "list_comments": []});
    fs::write(at.path().join("answers.json"), answers.to_string()).unwrap();
    let me = std::env::current_exe().unwrap();
    let child = std::process::Command::new(me).arg("pretend-server").arg(at.path()).arg("http").spawn().unwrap();
    let began = Instant::now();
    let port = loop {
        if let Ok(port) = fs::read_to_string(at.path().join("port")) {
            break port;
        }
        assert!(began.elapsed() < LONG_ENOUGH, "no port");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    };
    (Tickets(child, at), format!("http://127.0.0.1:{port}/mcp"))
}

async fn added(w: &mut Window, text: String, mail: bool) -> ServerId {
    let had = w.got.len();
    w.send(Up::Get { id: 7, get: Get::Server(AskServer::Add { text, mail }) });
    w.until("it was added", |w| w.got.len() > had).await;
    let Some(Got::Added(ids)) = w.got.last() else { panic!("{:?}", w.got.last()) };
    let id = ids[0];
    w.until("it works", |w| w.servers.get(&id).is_some_and(|it| it.works == Works::Yes)).await;
    // As the person would switch it on: agents may read it.
    w.ok(Act::Server(DoServer::Agents { id, on: true })).await;
    id
}

async fn one(agent: &str, model: &str, asks: &str) {
    let place = tempfile::tempdir().unwrap();
    let root = files::real(place.path()).unwrap();
    let (data, shop) = (root.join("data"), root.join("shop"));
    (fs::create_dir(&data).unwrap(), fs::create_dir(&shop).unwrap());
    project(&shop);
    let agents: Vec<_> = nova_agents::agents(vec![]).into_iter().filter(|it| it.name() == agent).collect();
    assert_eq!(agents.len(), 1, "one that Nova knows");
    let mut host = Within::new(
        Options {
            folder: data.clone(),
            name: "Here".into(),
            agents,
            limits: Default::default(),
            tools: Some((std::env::current_exe().unwrap(), vec!["mcp".into(), data.display().to_string()])),
            outside: vec![],
            keys: Some(Arc::new(PretendKeys { folder: data.clone(), all: Default::default() })),
        },
        None,
    );
    let mut w = Window::open(&data);
    let post = PostOffice::open("abcd", &LETTERS).unwrap();
    let Reach::Program { command, args } = Reach::to_mailbox("me@example.com", &post.imap, &post.smtp) else {
        panic!()
    };
    added(&mut w, json!({"command": command, "args": args, "env": {"PASSWORD": "abcd"}}).to_string(), true).await;
    let (_tickets, at) = tickets().await;
    added(
        &mut w, // The pretended service knows only this made-up word.
        json!({"mcpServers": {"linear": {"url": at, "headers": {"Authorization": "Bearer s3cret-0123456789"}}}})
            .to_string(),
        false,
    )
    .await;
    w.until("the tickets came", |w| w.decisions.iter().filter(|it| it.source == "linear").count() > 1).await;
    let had = w.got.len();
    w.send(Up::Get { id: 8, get: Get::Inbox(AskBrain::Now) });
    w.until("the Inbox has looked", |w| w.got.len() > had).await;
    // The person has opened all of it to agents.
    let look = Look { count: 50, ..Look::default() };
    w.send(Up::Get { id: 9, get: Get::Inbox(AskBrain::Look(look)) });
    w.until("what is in it", |w| matches!(w.got.last(), Some(Got::Inbox(GotBrain::Stream(_))))).await;
    let Some(Got::Inbox(GotBrain::Stream(all))) = w.got.last().cloned() else { panic!() };
    for feed in all.feeds.iter().filter(|it| !it.agents) {
        let had = w.got.len();
        let opens = AskBrain::Feed { key: feed.key.clone(), does: DoFeed::Agents(true) };
        w.send(Up::Get { id: 10, get: Get::Inbox(opens) });
        w.until("it is open", |w| w.got.len() > had).await;
    }
    let is = all.feeds.iter().map(|it| format!("{} {}", it.name, it.open)).collect::<Vec<_>>();
    println!("   the Inbox has {}", is.join(", "));

    let (space, thing) = (WorkspaceId::new(), ThingId::new());
    let pick = Pick { agent: agent.into(), model: Some(model.into()), effort: None };
    w.ok(Act::MakeWorkspace { id: space, name: "Shop".into(), folder: Some(shop.display().to_string()) }).await;
    w.ok(Act::Make { id: thing, workspace: space, kind: Kind::Thread { pick: Some(pick.clone()) }, name: None }).await;
    w.look_at(thing).await;
    let before: Vec<_> = w.things.keys().copied().collect();
    let began = Instant::now();
    let said = Act::Say {
        thing,
        item: ItemId::new(),
        text: asks.into(),
        files: vec![],
        pick: Some(pick),
        how: How::Next,
        chosen: vec![],
        by_hand: vec![],
    };
    w.ok(said).await;
    // One that thinks for long is not lost, and none goes on for ever.
    while w.ends(thing).is_empty() && began.elapsed().as_secs() < 300 {
        w.wait(200).await;
        // This window takes every step, so what it is given is printed, to be tried in a real one.
        w.answers().iter().for_each(|steps| println!("   STEPS {steps}"));
    }
    for it in w.all(thing) {
        match &it.body {
            Body::Did(did) => println!(
                "   DID {} {}{}{}",
                did.verb(),
                did.name,
                if did.drew.is_some() { " (drew)" } else { "" },
                did.no.as_ref().map(|no| format!(" (refused: {no})")).unwrap_or_default()
            ),
            Body::Call(call) => println!("   call {:?} {}", call.tool, call.target.replace('\n', " ")),
            Body::Words { text, .. } => println!("   says {}", text.replace('\n', "\n        ")),
            Body::Ask(ask) => println!("   ASKS {}", ask.text),
            Body::Note(text) => println!("   note {text}"),
            Body::Compacted(it) => println!("   compacted {it:?}"),
            _ => {}
        }
    }
    for it in w.things.values().filter(|it| !before.contains(&it.id)) {
        println!("   OPENED {} {:?}", it.name, it.kind);
    }
    let made = |at: &Path| {
        fs::read_dir(at).unwrap().flatten().map(|it| it.file_name().display().to_string()).collect::<Vec<_>>()
    };
    let known = |it: &String| {
        FILES.iter().any(|file| file.0.starts_with(&**it)) || ["research", "prices.html"].contains(&&**it)
    };
    println!("   new files {:?}", made(&shop).into_iter().filter(|it| !known(it)).collect::<Vec<_>>());
    println!("   {:?}, {} s", w.ends(thing), began.elapsed().as_secs());
    w.act(Act::Stop { thing }).await;
    host.end();
}
