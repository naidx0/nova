//! How long an agent waits for Nova: the pretend agent answers at once, so all of it is ours. By itself it only walks
//! through. The numbers, with 100,000 messages in the file:
//! `NOVA_TABLE=1 cargo nextest run --release -p nova-host -E 'test(/^speed::/)' --no-capture`.
#![allow(clippy::unwrap_used)]

use crate::{desk, thrift::Tools};
use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_model::*;
use nova_store::{Keep, Store};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::Instant;

fn measures() -> bool {
    std::env::var_os("NOVA_TABLE").is_some()
}

fn row(what: &str, mut all: Vec<Duration>) {
    all.sort_unstable();
    let ms = |part: usize| all[(all.len() * part).div_ceil(100) - 1].as_secs_f64() * 1000.0;
    if measures() {
        println!("| {what} | {:.1} ms | {:.1} ms | {} |", ms(50), ms(95), all.len());
    }
}

/// Every message has both words, so a search has to pass all of them.
fn fill(store: &mut Store, space: WorkspaceId, threads: usize, messages: usize) {
    let kind = Kind::Thread { pick: Some(pick_of("a")) };
    let ids: Vec<_> = (0..threads).map(|_| ThingId::new()).collect();
    let all = store.write(Keep::Soon, |w| {
        for (n, &id) in ids.iter().enumerate() {
            w.put_thing(Thing::new(id, space, kind.clone(), format!("Orders {n}"), w.now))?;
        }
        Ok(())
    });
    all.unwrap();
    for start in (0..messages).step_by(500) {
        let some = store.write(Keep::Soon, |w| {
            for n in start..(start + 500).min(messages) {
                let text = format!(
                    "The quartz lamp and the cobalt glass of order {n} are ready. {}",
                    "They go out on Tuesday. ".repeat(8)
                );
                w.add(ids[n % ids.len()], ItemId::new(), None, Body::Words { text, done: true })?;
            }
            Ok(())
        });
        some.unwrap();
    }
    store.indexes(1).unwrap();
}

async fn hears(p: &mut Program) -> String {
    let told = p.hear().await;
    let Tell::Say { key, .. } = told else { panic!("not a message: {told:?}") };
    p.tell(Event::Began(Some(key.clone()))).await;
    key
}

async fn uses(tools: &mut Tools, name: &str, given: &Value) -> Duration {
    let began = Instant::now();
    tools.say("tools/call", json!({"name": name, "arguments": given})).await;
    let came = tools.next().await;
    let took = began.elapsed();
    assert_ne!(came["result"]["isError"], true, "{came}");
    took
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn how_long_an_agent_waits_for_nova() {
    // More than ten rounds, after which agents may not go on by themselves.
    let (threads, messages, samples) = if measures() { (1_000, 100_000, 40) } else { (3, 12, 12) };
    let folder = tempfile::tempdir().unwrap();
    let shop = folder.path().join("shop");
    std::fs::create_dir(&shop).unwrap();
    std::fs::write(shop.join("orders.ts"), "export const total = 3;\n".repeat(40)).unwrap();
    let space = WorkspaceId::new();
    {
        let mut store = Store::open(&folder.path().join("nova.db")).unwrap();
        let folder = Some(shop.display().to_string());
        store.write(Keep::Soon, |w| w.put_workspace(Workspace::new(space, "shop".into(), folder, w.now))).unwrap();
        fill(&mut store, space, threads, messages);
    }
    let (agent, mut programs) = Puppet::new("a", Duration::ZERO);
    let program = env!("CARGO_BIN_EXE_nova-host").into();
    let _host = Here::by(folder.path(), &[&agent], Default::default(), Some((program, vec!["mcp".into()])));
    let mut w = Window::open(folder.path());
    let make = |name: &str| {
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        (ThingId::new(), kind, Some(name.to_owned()))
    };
    if measures() {
        println!("| What | half within | 95 of 100 within | Times |\n|---|---:|---:|---:|");
    }

    // From Send to the words at the agent.
    let mut fresh = vec![];
    for _ in 0..samples {
        let (id, kind, name) = make("Clerk");
        w.ok(Act::Make { id, workspace: space, kind, name }).await;
        let began = Instant::now();
        w.say(id, "Hello").await;
        let mut p = programs.next().await;
        let key = hears(&mut p).await;
        fresh.push(began.elapsed());
        p.end(key, Why::Done).await;
        w.wait(20).await;
    }
    row("Send, first message of a session", fresh);
    let (boss, kind, name) = make("Boss");
    w.ok(Act::Make { id: boss, workspace: space, kind, name }).await;
    w.say(boss, "Hello").await;
    let mut p = programs.next().await;
    let mut key = hears(&mut p).await;
    let mut again = vec![];
    for _ in 0..samples {
        p.end(key, Why::Done).await;
        w.wait(20).await;
        let began = Instant::now();
        w.say(boss, "And now?").await;
        key = hears(&mut p).await;
        again.push(began.elapsed());
    }
    row("Send, the next message", again);

    // A call and its answer, through the program of the tools.
    let mut tools = Tools::of(folder.path(), &p.proof, &p.who).await;
    for (what, name, given) in [
        ("`read` of a file", "read", json!({"what": "orders.ts"})),
        ("`remember`", "remember", json!({"words": "The oven is off on Mondays"})),
        ("`find` without words", "find", json!({})),
        ("`find`, one word", "find", json!({"words": "quartz"})),
        ("`find`, two words", "find", json!({"words": "quartz cobalt"})),
        ("`find`, two words that are never together", "find", json!({"words": "quartz marble"})),
    ] {
        let mut all = vec![];
        for n in 0..=samples {
            let took = uses(&mut tools, name, &given).await;
            w.wait(1).await;
            if n > 0 {
                all.push(took);
            }
        }
        row(what, all);
    }

    // A helper: until it has its words, and until what came of it is at the one who asked.
    let (mut begins, mut comes) = (vec![], vec![]);
    for n in 0..samples {
        let began = Instant::now();
        uses(&mut tools, "start", &json!({"words": format!("Count the orders of day {n}. Give back the number.")}))
            .await;
        let mut helper = programs.next().await;
        let its = hears(&mut helper).await;
        begins.push(began.elapsed());
        p.end(key, Why::Done).await;
        w.wait(20).await;
        helper.words(&its, "There were 214.").await;
        let began = Instant::now();
        helper.end(its, Why::Done).await;
        let last = hears(&mut p).await;
        comes.push(began.elapsed());
        p.end(last, Why::Done).await;
        w.wait(20).await;
        // Agents answer each other only so often before a person has to say something.
        w.say(boss, "Go on").await;
        key = hears(&mut p).await;
    }
    row("`start`, until the helper has its words", begins);
    row("End of a helper, until its answer is there", comes);
    p.end(key, Why::Done).await;
}
