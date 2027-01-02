//! By hand: a real window client, the real host as its own program, and a real agent on the person's own plan.
//!
//!     python tools/real.py -- <target>/debug/examples/real.exe claude
//!     cargo run --release -p nova-host --example real -- <codex|grok>
//!
//! Small models and an empty folder. It prints times, counts and the few words it asked for, nothing else: no paths, no
//! sign-in, no words of the program about itself.
#![allow(clippy::unwrap_used)]

#[path = "../tests/desk/mod.rs"]
mod desk;

use desk::*;
use nova_model::*;
use std::time::Instant;

fn main() {
    let agent = std::env::args().nth(1).expect("which agent?");
    tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap().block_on(async {
        match std::env::args().nth(2).as_deref() {
            Some("helper") => passes(&agent).await,
            Some("switch") => switches(&agent).await,
            _ => walk(&agent).await,
        }
    });
}

/// Words for a helper at work go to its session, as the box on its page sends them. Does a real model pass them on? Two turns.
async fn passes(agent: &str) {
    let place = tempfile::tempdir().unwrap();
    let (data, work) = (place.path().join("data"), place.path().join("work"));
    std::fs::create_dir(&work).unwrap();
    if agent == "claude" {
        quiet(&work);
    }
    let host = Engine::real(&data);
    let mut w = Window::open(&data);
    let (workspace, thing) = (WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Work".into(), folder: Some(work.display().to_string()) }).await;
    w.ok(Act::Make { id: thing, workspace, kind: Kind::Thread { pick: Some(small(agent)) }, name: None }).await;
    w.look_at(thing).await;
    let order = "Start one helper in the background with your Agent tool, described as Till. Its order: run `sleep 12` with the shell in the foreground, three times, \
        one call after the other, then say in one line which fruit it was told about, or that it was told of none. When it is done, repeat its line.";
    w.say(thing, order).await;
    let began = Instant::now();
    w.until("a helper that sleeps", |w| w.things.values().any(|it| it.inside && it.steps > 0)).await;
    let helper = w.things.values().find(|it| it.inside).unwrap().id;
    w.look_at(helper).await;
    let name = w.thing(helper).name.clone();
    println!("{name:?} sleeps after {} s, its session is busy: {}", began.elapsed().as_secs(), w.busy(thing));
    let (item, act) = say_now(thing, &format!("Pass this on to your helper \"{name}\": the fruit is banana"));
    w.ok(act).await;
    // Longer than any test waits.
    while began.elapsed().as_secs() < 150 && (w.sent(item) != Some(Sent::Taken) || w.busy(thing) || w.busy(helper)) {
        w.wait(500).await;
    }
    println!(
        "the words were sent on: {:?}, the session is busy: {}, the helper: {}",
        w.sent(item),
        w.busy(thing),
        w.busy(helper)
    );
    for (who, id) in [("session", thing), ("helper", helper)] {
        for it in w.all(id) {
            match &it.body {
                Body::Call(c) => println!("{who} call {:?} {:?} {:?}", c.tool, clip(&c.target, 90), c.state),
                Body::Said(s) => println!("{who} hears {:?}", clip(&s.text, 90)),
                Body::Words { text, .. } => println!("{who} says {:?}", clip(text, 300)),
                _ => {}
            }
        }
    }
    println!(
        "{} after {} s",
        if said(&w, helper, 0).to_lowercase().contains("banana") {
            "good, it heard of it"
        } else {
            "BAD, it never heard of it"
        },
        began.elapsed().as_secs()
    );
    drop(host);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
}

/// "Switch now" in the middle of a task. Does the next one go on where it stands, and is no step done twice? Two turns.
async fn switches(agent: &str) {
    let place = tempfile::tempdir().unwrap();
    let (data, work) = (place.path().join("data"), place.path().join("work"));
    std::fs::create_dir(&work).unwrap();
    if agent == "claude" {
        quiet(&work);
    }
    let host = Engine::real(&data);
    let mut w = Window::open(&data);
    let (workspace, thing) = (WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Work".into(), folder: Some(work.display().to_string()) }).await;
    w.ok(Act::Make { id: thing, workspace, kind: Kind::Thread { pick: Some(small(agent)) }, name: None }).await;
    w.look_at(thing).await;
    let order = "Do six steps, one after the other, each with one call of your shell tool in the foreground and never two in one call. \
        Step N is `sleep 4 && echo step N >> log.txt`, with its number for N. When all six are in log.txt say only: all six are there";
    w.say(thing, order).await;
    let log = || std::fs::read_to_string(work.join("log.txt")).unwrap_or_default();
    let began = Instant::now();
    while log().lines().count() < 2 && began.elapsed().as_secs() < 90 {
        w.wait(100).await;
    }
    // In the middle of the third.
    w.wait(2_500).await;
    let (before, then) = (log(), Instant::now());
    // Behind tools/real.py this name leads to the small model too.
    let next = Pick { model: Some("sonnet".into()), ..small(agent) };
    w.ok(Act::Switch { thing, pick: next.clone() }).await;
    let mut seen = vec![];
    while then.elapsed().as_secs() < 120 && (w.busy(thing) || w.ends(thing).len() < 2) {
        let it = w.thing(thing);
        let now = format!(
            "busy {}, at it {:?}, line {:?}",
            it.busy(),
            it.at_it.as_ref().and_then(|it| it.model.clone()),
            it.line
        );
        if seen.last().is_none_or(|(_, last)| *last != now) {
            seen.push((then.elapsed().as_millis(), now));
        }
        w.wait(50).await;
    }
    println!("switched after {} lines, over {} ms later", before.lines().count(), then.elapsed().as_millis());
    seen.iter().for_each(|(ms, it)| println!("  {ms} ms: {it}"));
    for it in w.all(thing) {
        match &it.body {
            Body::Said(s) => println!(
                "said by {} {:?} {:?}",
                if s.by == Who::Me { "me" } else { "nobody" },
                s.sent,
                clip(&s.text, 70)
            ),
            Body::Call(c) => {
                println!("call {:?} {:?} {:?} {:?}", c.tool, clip(&c.target, 70), c.state, clip(&c.result, 60))
            }
            Body::Words { text, .. } => println!("words {:?}", clip(text, 200)),
            Body::Speaks(who) => println!("SPEAKS {:?}", who.model),
            Body::Ended(e) => println!("ended {:?}, handed on: {}, by {:?}", e.why, e.goes_on.is_some(), e.model),
            Body::Note(it) => println!("note {it:?}"),
            Body::Compacted(it) => println!("compacted {it:?}"),
            _ => {}
        }
    }
    println!("log.txt: {:?}", log().lines().collect::<Vec<_>>());
    let good = log().lines().eq((1..=6).map(|n| format!("step {n}")).collect::<Vec<_>>().iter().map(String::as_str));
    println!("{}", if good { "good, six steps, each once and in order" } else { "BAD, not each step once" });
    drop(host);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
}

fn small(agent: &str) -> Pick {
    let (model, effort) = match agent {
        "claude" => (Some("haiku"), Some("low")),
        "codex" => (Some("gpt-5.6-luna"), Some("low")),
        _ => (None, None),
    };
    Pick { agent: agent.into(), model: model.map(Into::into), effort: effort.map(Into::into) }
}

/// Everything the agent said since the last look, on one line.
fn said(w: &Window, thing: ThingId, from: usize) -> String {
    w.words(thing)[from..].join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

async fn walk(agent: &str) {
    let place = tempfile::tempdir().unwrap();
    let (data, work) = (place.path().join("data"), place.path().join("work"));
    std::fs::create_dir(&work).unwrap();
    if agent == "claude" {
        quiet(&work);
    }
    let mut host = Engine::real(&data);
    let mut w = Window::open(&data);
    let (workspace, thing) = (WorkspaceId::new(), ThingId::new());
    w.ok(Act::MakeWorkspace { id: workspace, name: "Work".into(), folder: Some(work.display().to_string()) }).await;
    w.ok(Act::Make { id: thing, workspace, kind: Kind::Thread { pick: Some(small(agent)) }, name: None }).await;
    w.look_at(thing).await;
    let mut good = true;
    let mut tell = |flow: &str, ok: bool, what: String| {
        good &= ok;
        println!("{} {flow}: {what}", if ok { "good" } else { "BAD " });
    };

    let began = Instant::now();
    let first = w
        .say(
            thing,
            "The secret word is marmalade. Count from 1 to 40 in words, each on a line of its own. Use no tool.",
        )
        .await;
    w.until("the first word", |w| !w.words(thing).is_empty()).await;
    let word = began.elapsed().as_millis();
    w.ended(thing, 1).await;
    let ok = w.sent(first) == Some(Sent::Taken) && w.ends(thing) == [Why::Done] && w.grown > 1;
    tell(
        "send and streamed words",
        ok,
        format!(
            "first word after {word} ms, over after {} ms, in {} pieces, ends with {:?}, row {:?}",
            began.elapsed().as_millis(),
            w.grown + 1,
            said(&w, thing, 0).rsplit(' ').next().unwrap(),
            w.thing(thing).mark
        ),
    );

    let from = w.words(thing).len();
    w.say(thing, "Run the command `sleep 6` in the foreground with your shell tool. Then say only: slept").await;
    w.until("a command", |w| {
        w.all(thing).any(|i| matches!(&i.body, Body::Call(c) if c.tool == Tool::Run && c.target.contains("sleep")))
    })
    .await;
    let row = w.thing(thing).line.clone();
    let (now, act) = say_now(thing, "Also say the word banana at the end.");
    w.ok(act).await;
    let next = w.say(thing, "Say only: queued").await;
    w.until("all three", |w| w.sent(next) == Some(Sent::Taken) && !w.busy(thing)).await;
    let runs = |w: &Window, item| w.all(thing).find(|i| i.id == item).unwrap().run;
    let words = said(&w, thing, from).to_lowercase();
    let into = w.all(thing).filter(|i| i.run == runs(&w, now)).filter(|i| matches!(i.body, Body::Said(_))).count() == 2;
    let ok = words.contains("banana") && words.ends_with("queued") && w.sent(now) == Some(Sent::Taken);
    tell(
        "words into the running turn, and one behind it",
        ok,
        format!("into the turn: {into}, it said {words:?}, the row said {row:?}"),
    );

    let (from, ends) = (w.words(thing).len(), w.ends(thing).len());
    w.say(thing, "Write 600 words about rivers. Use no tool.").await;
    w.until("words", |w| w.words(thing).len() > from && w.words(thing)[from].len() > 60).await;
    let began = Instant::now();
    w.ok(Act::Stop { thing }).await;
    w.ended(thing, ends + 1).await;
    let ok = w.ends(thing).last() == Some(&Why::Stopped) && began.elapsed().as_millis() < 4_500;
    tell(
        "stop",
        ok,
        format!(
            "{:?} after {} ms, {} letters stay",
            w.ends(thing).last().unwrap(),
            began.elapsed().as_millis(),
            said(&w, thing, from).len()
        ),
    );

    let (from, ends) = (w.words(thing).len(), w.ends(thing).len());
    let tool = match agent {
        "claude" => "AskUserQuestion",
        "codex" => "request_user_input",
        _ => "ask_user_question",
    };
    let ask = format!(
        "Ask me with your tool {tool}: Tea or coffee? with these two options. Then say in one line what I picked."
    );
    w.say(thing, &ask).await;
    w.until("a question, or an end", |w| w.thing(thing).mark == Mark::Asks || w.ends(thing).len() > ends).await;
    let open = w.asks(thing).into_iter().find(|a| a.state == AskState::Open).cloned();
    if let Some(ask) = open {
        let AskKind::Choice { options, .. } = &ask.kind else { panic!("{ask:?}") };
        let coffee = options.iter().position(|o| o.label.to_lowercase().contains("coffee")).unwrap() as u32;
        let mark = w.thing(thing).mark;
        w.ok(Act::Answer { ask: ask.id, answer: Answer::Picked(vec![coffee]) }).await;
        w.ended(thing, ends + 1).await;
        let words = said(&w, thing, from);
        tell(
            "a question",
            mark == Mark::Asks && words.to_lowercase().contains("coffee"),
            format!("{:?}, row {mark:?}, answered, it said {words:?}", ask.text),
        );
    } else {
        tell("a question", false, format!("it did not ask, it said {:?}", said(&w, thing, from)));
    }

    let (from, ends) = (w.words(thing).len(), w.ends(thing).len());
    let cut = w.say(thing, "Write 600 words about mountains. Use no tool.").await;
    w.until("words", |w| w.words(thing).len() > from && w.words(thing)[from].len() > 200).await;
    w.wait(1_500).await;
    let there = said(&w, thing, from).len();
    host.kill_and_start();
    w.until("the host again", |w| w.starts.len() == 2 && w.ends(thing).len() > ends && !w.busy(thing)).await;
    let kept = said(&w, thing, from).len();
    let ok = w.ends(thing).last() == Some(&Why::CutOff) && w.sent(cut) == Some(Sent::Taken) && kept > 0;
    tell(
        "the host is killed in the middle",
        ok,
        format!("{:?}, {kept} of {there} letters kept", w.ends(thing).last().unwrap()),
    );
    w.assert_closed(thing);

    let (from, ends) = (w.words(thing).len(), w.ends(thing).len());
    w.say(thing, "What is the secret word? Say only that word.").await;
    w.ended(thing, ends + 1).await;
    let words = said(&w, thing, from).to_lowercase();
    let once = w.all(thing).filter(|i| matches!(&i.body, Body::Said(_))).count();
    tell(
        "and it goes on in the same talk",
        words.contains("marmalade") && once == 8,
        format!("it said {words:?}, {once} messages, none sent again"),
    );
    println!("{}", if good { "ALL GOOD" } else { "NOT GOOD" });
    drop(host);
    // The programs that it started end with it, and let go of the folder.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    println!("the folder is free again: {}", place.close().is_ok());
}
