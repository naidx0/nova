//! What an agent pays for Nova: the words it gets before the first one of the person, what each message and each tool puts
//! on top, and what usual errands come to. The agent is a script; the tools, their program and the engine are the real
//! ones. The table for `docs/proof/thrift.md`: `NOVA_TABLE=1 cargo nextest run -p nova-host -E 'test(/^thrift::/)' --no-capture`.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::{
    tools::{PROOF, short},
    *,
};
use serde_json::{Value, json};
use std::{collections::VecDeque, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    time::{Instant, timeout},
};

/// A row of the table. Tokens are about a fourth of the letters: see the page for how far that is right.
fn row(what: &str, letters: usize, more: &str) {
    if std::env::var_os("NOVA_TABLE").is_some() {
        println!("| {what} | {letters} | {} | {more} |", letters.div_ceil(4));
    }
}

/// Nova's tools as the program of an agent has them.
pub struct Tools {
    _child: Child,
    up: ChildStdin,
    down: Lines<BufReader<ChildStdout>>,
    n: u64,
}

impl Tools {
    pub async fn of(folder: &std::path::Path, proof: &str, who: &[String]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_nova-host"));
        child.arg("mcp").arg(folder).args(who).env(PROOF, proof);
        let mut child = child.stdin(Stdio::piped()).stdout(Stdio::piped()).kill_on_drop(true).spawn().unwrap();
        let (up, down) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()).lines());
        let mut it = Self { _child: child, up, down, n: 0 };
        it.say("initialize", json!({"protocolVersion": "2025-06-18"})).await;
        it.next().await;
        it
    }

    pub async fn say(&mut self, method: &str, params: Value) -> u64 {
        self.n += 1;
        let line = json!({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params});
        self.up.write_all(format!("{line}\n").as_bytes()).await.unwrap();
        self.n
    }

    pub async fn next(&mut self) -> Value {
        let line = timeout(LONG_ENOUGH, self.down.next_line()).await.expect("no answer").unwrap().unwrap();
        serde_json::from_str(&line).unwrap()
    }

    async fn list(&mut self) -> Vec<Value> {
        self.say("tools/list", json!({})).await;
        self.next().await["result"]["tools"].as_array().unwrap().clone()
    }
}

struct Place {
    _host: Here,
    w: Window,
    programs: Programs,
    shop: WorkspaceId,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

/// A session whose agent is at work, and what that has cost so far.
struct Talk {
    thing: ThingId,
    p: Program,
    key: String,
    tools: Tools,
    /// Letters of the list of tools.
    list: usize,
    /// All it has in front of it now, and what it had in front of it at each step together.
    holds: usize,
    read: usize,
    wrote: usize,
    calls: usize,
    steps: usize,
    turns: usize,
    ours: Duration,
    /// What each step has in front of it that no step before had. The rest its provider keeps, for about a tenth.
    new: Vec<usize>,
    /// How much of `wrote` stands in a step already.
    counted: usize,
    /// What the next pages and windows say, and what the person answers.
    pages: VecDeque<String>,
    answers: VecDeque<&'static str>,
}

fn holds(what: &str, is: &[usize], most: &[usize]) {
    assert_eq!(is.len(), most.len());
    for (n, (is, most)) in is.iter().zip(most).enumerate() {
        assert!(is <= most, "{what}, number {}: {is} letters, and {most} is the most", n + 1);
    }
}

/// Letters of what an agent hears first, as if it ran on this computer: a longer name is no more that Nova says.
fn anywhere(told: &str) -> usize {
    const HERE: &str = "You run in Nova on ";
    let cut = told.split_once(HERE).and_then(|(before, it)| Some((before, it.split_once("), as ")?.1)));
    cut.map_or(told.len(), |(before, after)| format!("{before}{HERE}Mac mini (macOS), as {after}").len())
}

fn letters(tools: &[Value]) -> usize {
    tools.iter().map(|it| it.to_string().len() + 1).sum()
}

impl Place {
    async fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (agent, programs) = Puppet::new("a", Duration::ZERO);
        let host = Here::by(folder.path(), &[&agent], Limits::default(), Some(("nova".into(), vec!["mcp".into()])));
        let w = Window::open(folder.path());
        let mut it = Self { folder, _host: host, w, programs, shop: WorkspaceId::new() };
        it.project(it.shop, "shop").await;
        it
    }

    async fn project(&mut self, id: WorkspaceId, name: &str) {
        let at = self.folder.path().join(name);
        std::fs::create_dir_all(&at).unwrap();
        let folder = Some(at.display().to_string());
        self.w.ok(Act::MakeWorkspace { id, name: name.into(), folder }).await;
    }

    async fn make(&mut self, workspace: WorkspaceId, name: &str) -> ThingId {
        let id = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of("a")) };
        self.w.ok(Act::Make { id, workspace, kind, name: Some(name.into()) }).await;
        self.w.look_at(id).await;
        id
    }

    async fn talk(&mut self, thing: ThingId, says: &str) -> Talk {
        if !self.w.items.contains_key(&thing) {
            self.w.look_at(thing).await;
        }
        // The program that it had before is gone by then.
        self.w.wait(50).await;
        self.w.say_to(thing, says, "a").await;
        let mut p = self.programs.next().await;
        let mut tools = Tools::of(self.folder.path(), &p.proof, &p.who).await;
        let list = letters(&tools.list().await);
        let Tell::Say { key, text, .. } = p.hear().await else { panic!("not a message") };
        p.tell(Event::Began(Some(key.clone()))).await;
        let holds = list + anywhere(&p.about) + anywhere(&text);
        Talk {
            thing,
            p,
            key,
            tools,
            list,
            holds,
            read: holds,
            wrote: 0,
            calls: 0,
            steps: 1,
            turns: 1,
            ours: Duration::ZERO,
            new: vec![holds],
            counted: 0,
            pages: VecDeque::new(),
            answers: VecDeque::new(),
        }
    }

    /// The next message, and what its agent hears.
    async fn says(&mut self, talk: &mut Talk, words: &str) -> String {
        self.w.say_to(talk.thing, words, "a").await;
        self.hears(talk).await
    }

    async fn hears(&mut self, talk: &mut Talk) -> String {
        let Tell::Say { key, text, .. } = talk.p.hear().await else { panic!("not a message") };
        talk.p.tell(Event::Began(Some(key.clone()))).await;
        talk.key = key;
        talk.turns += 1;
        talk.goes(text.len());
        text
    }

    async fn ends(&mut self, talk: &mut Talk, words: &str) {
        let ends = self.w.ends(talk.thing).len();
        talk.wrote += words.len();
        talk.holds += words.len();
        talk.p.words(&talk.key, words).await;
        talk.p.end(talk.key.clone(), Why::Done).await;
        self.w.until("the end of a turn", |w| w.ends(talk.thing).len() > ends).await;
    }

    /// Calls that do not wait for each other, in one step of the model.
    async fn does(&mut self, talk: &mut Talk, all: &[(&str, Value)]) -> Vec<String> {
        let began = Instant::now();
        let mut ids = vec![];
        for (name, given) in all {
            talk.calls += 1;
            // About what a model writes around a call.
            let wrote = name.len() + given.to_string().len() + 20;
            talk.wrote += wrote;
            talk.holds += wrote;
            ids.push(talk.tools.say("tools/call", json!({"name": name, "arguments": given})).await);
        }
        let mut came = vec![String::new(); ids.len()];
        let mut open = ids.len();
        let (mut person, end) = (Duration::ZERO, Instant::now() + LONG_ENOUGH);
        while open > 0 {
            assert!(Instant::now() < end, "never: {all:?}");
            if let Ok(line) = timeout(Duration::from_millis(1), talk.tools.down.next_line()).await {
                let line: Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
                let at = ids.iter().position(|id| line["id"] == *id).unwrap();
                assert_ne!(line["result"]["isError"], true, "{line}");
                let content = line["result"]["content"].as_array().unwrap_or_else(|| panic!("{line}"));
                came[at] = content.iter().filter_map(|it| it["text"].as_str()).collect();
                open -= 1;
            }
            self.w.wait(1).await;
            let pages: Vec<_> =
                self.w.things.values().filter(|t| matches!(t.kind, Kind::Page { .. })).map(|t| t.id).collect();
            if !pages.is_empty() {
                self.w.send(Up::Pages(pages));
            }
            let asked: Vec<_> =
                self.w.pages.drain(..).map(|it| it.id).chain(self.w.windows.drain(..).map(|it| it.id)).collect();
            for id in asked {
                let text = talk.pages.pop_front().expect("a page nobody prepared");
                self.w.send(Up::Paged { id, answer: PageAnswer { ok: true, text, ..Default::default() } });
            }
            let ask = self
                .w
                .asks(talk.thing)
                .iter()
                .find(|it| it.state == AskState::Open)
                .map(|it| (it.id, it.window.is_some()));
            if let Some((ask, window)) = ask {
                let now = Instant::now();
                if window {
                    let (id, to) = (LentId::new(), talk.thing);
                    let it = Lent {
                        id,
                        to,
                        name: "Invoices 2026".into(),
                        program: "Ledger".into(),
                        tab: false,
                        whole: false,
                        needs: None,
                    };
                    self.w.send(Up::Lent(vec![it]));
                }
                let answer = talk.answers.pop_front().map_or(Answer::Picked(vec![0]), |it| {
                    if it == "No" { Answer::Picked(vec![1]) } else { Answer::Words(it.into()) }
                });
                self.w.ok(Act::Answer { ask, answer }).await;
                person += now.elapsed();
            }
        }
        talk.ours += began.elapsed().saturating_sub(person);
        talk.goes(came.iter().map(|it| it.len()).sum());
        came
    }

    async fn one(&mut self, talk: &mut Talk, name: &str, given: Value) -> String {
        self.does(talk, &[(name, given)]).await.remove(0)
    }
}

impl Talk {
    /// So much more, and the model reads it all once more.
    fn goes(&mut self, more: usize) {
        self.holds += more;
        self.read += self.holds;
        self.steps += 1;
        self.new.push(more + self.wrote - self.counted);
        self.counted = self.wrote;
    }

    fn tells(&self, what: &str) {
        let Self { turns, steps, calls, wrote, holds, ours, .. } = self;
        let new: usize = self.new.iter().sum();
        let each: Vec<_> = self.new.iter().map(|it| it.div_ceil(4).to_string()).collect();
        let (all, again) = (new.div_ceil(4), (self.read - new).div_ceil(4));
        let more = format!(
            "{} | {all} | {again} | {} | {turns} | {steps} | {calls} | {wrote} | {holds} | {:.0} ms",
            each.join(" + "),
            all + again.div_ceil(10),
            ours.as_secs_f64() * 1000.0
        );
        row(what, self.read, &more);
    }
}

/// What a shop says when one reads it: a head, a list with prices, and a foot.
fn page(rows: usize) -> String {
    let mut all = String::from(
        "\"Harbour Bakery\" https://shop.example/breads\nIn sight: 0 to 900 of 4200 pixels.\n1 link \"Harbour Bakery\"\n2 searchbox \"Search\"\n3 link \"Basket (0)\"\nheading \"Breads\"\n",
    );
    for n in 0..rows {
        let at = 4 + 3 * n;
        all += &format!(
            "listitem\n  {at} link \"Country loaf number {n}, stone baked\"\n  {}.{}0 euros, ready tomorrow from 8\n  {} combobox \"Size\" = \"Small\"\n  {} button \"Add to basket\"\n",
            3 + n % 5,
            n % 10,
            at + 1,
            at + 2
        );
    }
    all + "contentinfo\n  link \"Terms\"\n  link \"Imprint\"\n"
}

const ANSWER: &str = "The search was slow because every word asked the whole table again. I made one index for the names and \
one for the words, and the list of orders reads both. The slowest search took 840 ms before and takes 31 ms now. All 212 \
tests are green. Two things are left: the index is made anew at each start, which takes four seconds, and the page of the \
returns still asks the old way.";

/// Thirty sessions in three projects as somebody has them after a week, with a dozen sentences to remember.
async fn a_week(p: &mut Place) -> Vec<ThingId> {
    let mut all = vec![];
    for (project, names) in [
        (
            "shop",
            [
                "Speed up the search",
                "Orders on Sundays",
                "Mend the returns",
                "A page for wholesale",
                "Numbers of March",
                "Tidy the basket",
                "Emails that bounce",
                "New prices",
                "The photos of the breads",
                "Tests that flicker",
            ],
        ),
        (
            "site",
            [
                "Words for the front page",
                "A darker foot",
                "Links that lead nowhere",
                "The map of the branches",
                "Smaller pictures",
                "The form for jobs",
                "Opening hours",
                "Translate the terms",
                "Search on a phone",
                "Who wrote what",
            ],
        ),
        (
            "books",
            [
                "Invoices of the mill",
                "Match the bank",
                "Costs of the vans",
                "Taxes in spring",
                "Wages with bonus",
                "Who still owes",
                "Export for the office",
                "A chart of the costs",
                "Receipts by photo",
                "Old accounts",
            ],
        ),
    ] {
        let space = if project == "shop" { p.shop } else { WorkspaceId::new() };
        if project != "shop" {
            p.project(space, project).await;
        }
        for (n, name) in names.iter().enumerate() {
            let id = p.make(space, name).await;
            if n < 3 {
                let mut talk = p.talk(id, "Look into it, please, and mend what you find. Say what it was.").await;
                p.ends(&mut talk, ANSWER).await;
            }
            all.push(id);
        }
    }
    all
}

/// Walks through all of it once. The sums at the end hold them where they are.
#[tokio::test]
async fn what_an_agent_pays() {
    let mut p = Place::new().await;
    if std::env::var_os("NOVA_TABLE").is_some() {
        println!("| What | Letters | Tokens, about | More |\n|---|---:|---:|---|");
    }

    // Before the first word.
    let plain = p.make(p.shop, "Clerk").await;
    let nowhere = WorkspaceId::new();
    p.w.ok(Act::MakeWorkspace { id: nowhere, name: "Talks".into(), folder: None }).await;
    let alone = p.make(nowhere, "A question").await;
    let nova = p.w.nova.unwrap();
    let (mut starts, mut lists) = (vec![], vec![]);
    for (what, thing) in
        [("a session in a project", plain), ("a session without a project", alone), ("Nova itself", nova)]
    {
        let mut talk = p.talk(thing, "Hello").await;
        row(&format!("Start of {what}: tools"), talk.list, "each step");
        row(&format!("Start of {what}: words about Nova"), talk.p.about.len(), "each step");
        starts.push(talk.list + talk.p.about.len());
        lists.push(talk.list);
        p.ends(&mut talk, "Hello.").await;
        if thing == plain {
            for words in [
                "We never charge twice",
                "Prices are in cents",
                "Always say what a test proves",
                "The mill delivers on Tuesdays",
                "Orders close at 18:00",
                "Keep the words of buttons short",
                "The old till is gone since May",
                "Never write to a customer without a yes",
            ] {
                p.one(&mut talk, "remember", json!({"words": words})).await;
            }
        }
    }

    let week = a_week(&mut p).await;
    let clerk = p.make(p.shop, "Second clerk").await;
    let mut talk = p.talk(clerk, "Hello").await;
    let about = talk.p.about.clone();
    row("The same with eight sentences remembered: words", about.len(), "each step");

    // What tools give back.
    let most = page(140);
    let most = &most[..15_000];
    std::fs::write(
        p.folder.path().join("shop/orders.ts"),
        "export const total = (rows: Row[]) => rows.reduce((sum, row) => sum + row.cents, 0);\n".repeat(400),
    )
    .unwrap();
    talk.pages = [page(12), page(12), "Order 4711 is in. It is ready tomorrow from 8.".into(), most.into()].into();
    let opened = p.one(&mut talk, "open", json!({"what": "https://shop.example/breads", "read": true})).await;
    row("`open` with `read`, the first page of a run", opened.len(), "with how to work on it");
    let id = opened.split_whitespace().nth(1).unwrap().to_owned();
    let mut gives = vec![];
    for (what, name, given) in [
        ("`read` of a page", "read", json!({"what": id})),
        ("`run` on a page", "run", json!({"page": id, "program": "press('Pay')"})),
        ("`read` of the longest page", "read", json!({"what": id})),
        ("`read` of a file", "read", json!({"what": "orders.ts"})),
        ("the same file once more", "read", json!({"what": "orders.ts"})),
        ("`read` of a session", "read", json!({"what": short(week[0].0)})),
        ("the same session once more", "read", json!({"what": short(week[0].0)})),
        ("`find` without words", "find", json!({})),
        ("`find` with words", "find", json!({"words": "search"})),
        (
            "`show`",
            "show",
            json!({"as": "bar", "title": "Orders", "columns": ["Day", "Orders"], "rows": [["Mon", "214"], ["Tue", "198"]]}),
        ),
        ("`remember`", "remember", json!({"words": "The oven is off on Mondays"})),
    ] {
        let before = talk.ours;
        let came = p.one(&mut talk, name, given).await;
        gives.push(came.len());
        row(&format!("{what} gives"), came.len(), &format!("{:.0} ms", (talk.ours - before).as_secs_f64() * 1000.0));
        if std::env::var_os("NOVA_WORDS").is_some() {
            println!("--- {what}\n{}\n---", &came[..came.floor_char_boundary(3_000)]);
        }
    }
    p.ends(&mut talk, "Done.").await;

    // Ten turns of Nova with errands and a plan open: what stood there before stays as it is, and what comes on top is counted.
    let mut talk = p.talk(nova, "What is open?").await;
    for (what, thread) in [
        ("Bring December back from the hosting", week[0]),
        ("Ask the mill about Tuesdays", week[1]),
        ("Compare three offers for the van", week[2]),
    ] {
        p.one(
            &mut talk,
            "errand",
            json!({"what": what, "thread": short(thread.0), "state": "waits", "say": "Which of the two?"}),
        )
        .await;
    }
    let steps: Vec<_> = [
        "Find where the hours are",
        "Change them for Sundays",
        "Look at the page on a phone",
        "Tell the branches",
        "Take down the old sign",
    ]
    .iter()
    .map(|it| json!({"words": it, "done": "Somebody saw it"}))
    .collect();
    p.one(&mut talk, "plan", json!({"title": "Open on Sundays", "steps": steps, "project": "shop"})).await;
    p.ends(&mut talk, "Three.").await;
    let mut behind = vec![];
    for n in 0..10 {
        let says = format!("And number {n}?");
        let heard = p.says(&mut talk, &says).await;
        assert!(heard.starts_with(&says), "what changes stands at the end: {heard}");
        behind.push(heard.len() - says.len());
        p.ends(&mut talk, "Fine.").await;
    }
    row(
        "Behind each message to Nova with three errands and a plan open",
        behind.iter().sum::<usize>() / 10,
        &format!("letters behind each of ten: {behind:?}"),
    );

    let list = letters(&talk.tools.list().await);
    assert_eq!(list, talk.list, "the list of tools stays as it is");
    println!("lists {lists:?} starts {starts:?} gives {gives:?} behind {behind:?}");
    // Where they were on 25 December 2026. Whoever needs more writes down why. 650 more since 27 December: how an agent
    // writes numbers, steps, colours, pictures and a small page in its answer, and asks for a choice, a number or a day.
    // 210 more for `tell_person`: before it an agent could say nothing in full until its turn was over.
    // 30 more, here and at a start, for numbers that the person may change: without a word of it no agent writes one.
    holds("a list of tools", &lists, &[6_230, 6_230, 8_630]);
    // Since a session is told where it is (the person asked for that) a start has 360 letters more, 110 that of Nova, and each step reads them.
    // 70 more since 2 January 2027: how an agent shows in its answer what something looked like before and looks like now, and
    // how a table says what it advises. A link to a page of pictures was what nobody opened.
    holds("a start", &starts, &[7_520, 7_520, 10_400]);
    holds("what a tool gives", &gives, &[2_100, 120, 15_100, 8_300, 110, 760, 180, 1_300, 1_130, 80, 220]);
    holds("behind a message", &behind, &[910, 110, 110, 110, 110, 110, 110, 110, 110, 110]);
}

/// Twelve errands as people have them, each from the first word to the end.
#[tokio::test]
async fn what_twelve_errands_cost() {
    let mut p = Place::new().await;
    a_week(&mut p).await;
    let id_of = |it: &str| it.split_whitespace().nth(1).unwrap_or_default().to_owned();
    if std::env::var_os("NOVA_TABLE").is_some() {
        println!(
            "| Errand | Letters read by the model, all steps | Tokens, about | New at each step, tokens | New, all | Read again | Worth (new and a tenth of again) | Turns | Steps | Calls | Letters written | Letters in the talk at the end | Ours |\n|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|"
        );
    }
    let (mut sums, mut steps_of, mut new) = (vec![], vec![], vec![]);

    let it = p.make(p.shop, "1").await;
    let mut t = p.talk(it, "Order two country loaves at shop.example for tomorrow.").await;
    t.pages = [page(12), "Thank you. Order 4711 is in, ready tomorrow from 8.".into()].into();
    let open = p.one(&mut t, "open", json!({"what": "https://shop.example/breads", "read": true})).await;
    let page_id = id_of(&open);
    p.one(&mut t, "run", json!({"page": page_id, "ask": "Order two country loaves for 7.80 euros?", "program": "choose(5, \"Large\"); press(6); press(6); press(\"Basket\"); waitFor(\"7.80 euros\"); press(\"Order now\"); waitFor(\"Thank you\"); return read()"})).await;
    p.ends(&mut t, "Ordered: two country loaves, 7.80 euros, ready tomorrow from 8. Order 4711.").await;
    t.tells("1. Something on a shop page");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let nova = p.w.nova.unwrap();
    let mut own = p.talk(nova, "Tell me every day at 8 what changed in the shop.").await;
    p.one(
        &mut own,
        "routine",
        json!({"when": "every day at 8", "what": "Tell me what changed in the shop since yesterday"}),
    )
    .await;
    p.ends(&mut own, "Every day at 8, from tomorrow.").await;
    own.tells("2. A routine");
    sums.push(own.read);
    steps_of.push(own.steps);
    new.push(own.new.iter().sum::<usize>());
    let now = |t: &Talk| (t.read, t.turns, t.steps, t.calls, t.wrote, t.ours);
    let since = |t: &mut Talk, b: (usize, usize, usize, usize, usize, Duration)| {
        (t.read, t.turns, t.steps, t.calls, t.wrote, t.ours) =
            (t.read - b.0, t.turns - b.1, t.steps - b.2, t.calls - b.3, t.wrote - b.4, t.ours - b.5);
    };
    let before = now(&own);
    own.new.clear();
    p.says(&mut own, "What is everyone working on?").await;
    p.one(&mut own, "find", json!({})).await;
    p.ends(&mut own, "Nothing in progress [Speed up the search](nova:9f3ab2) is done: 840 ms before, 31 ms now.").await;
    since(&mut own, before);
    own.tells("3. What is everybody doing");
    sums.push(own.read);
    steps_of.push(own.steps);
    new.push(own.new.iter().sum::<usize>());

    // From here on every list has three tools of a mailbox in it, so it comes last.
    let it = p.make(p.shop, "5").await;
    let mut t = p.talk(it, "Ask the one that sped up the search what is left there.").await;
    let ask = json!({"to": "search", "words": "What is left to do in the search?", "wait": true});
    let id = t.tools.say("tools/call", json!({"name": "say", "arguments": ask})).await;
    let mut other = p.programs.next().await;
    other.answer(ANSWER).await;
    loop {
        p.w.wait(1).await;
        if let Ok(line) = timeout(Duration::from_millis(1), t.tools.down.next_line()).await {
            let line: Value = serde_json::from_str(&line.unwrap().unwrap()).unwrap();
            assert_eq!(line["id"], id);
            t.calls += 1;
            t.goes(line["result"]["content"][0]["text"].as_str().unwrap().len() + 120);
            break;
        }
    }
    p.ends(&mut t, "Two things: the index is made anew at each start, and the returns still ask the old way.").await;
    t.tells("5. A question to another session");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "6").await;
    let mut t = p.talk(it, "Change the closing time to 19:00 and show me the page.").await;
    p.one(&mut t, "open", json!({"what": "localhost:3000"})).await;
    p.ends(&mut t, "Changed in src/hours.ts, and the page is open beside this.").await;
    t.tells("6. A change in a project, what Nova adds to it");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "7").await;
    let mut t = p.talk(it, "Go on with what was done about the returns.").await;
    let found = p.one(&mut t, "find", json!({"words": "returns"})).await;
    assert!(found.contains("still asks the old way"), "nobody has to read it as well: {found}");
    p.ends(&mut t, "The page of the returns still asks the old way. I change that now.").await;
    t.tells("7. Go on with the work of another session");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "8").await;
    let mut t = p.talk(it, "Three helpers: look for slow pages, dead links and wrong prices.").await;
    let helper = |words: &str| {
        (
            "start",
            json!({"name": words, "words": format!("Look for {words} in this project. Change nothing. Give back a list with the file and the line.")}),
        )
    };
    p.does(&mut t, &[helper("slow pages"), helper("dead links"), helper("wrong prices")]).await;
    p.ends(&mut t, "Three are on their way.").await;
    for _ in 0..3 {
        p.programs.next().await.answer(ANSWER).await;
    }
    p.hears(&mut t).await;
    p.ends(&mut t, "Two slow pages, no dead links, one wrong price.").await;
    t.tells("8. Three helpers");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "9").await;
    let mut t = p.talk(it, "Plan how we open on Sundays. Do not start.").await;
    let steps: Vec<_> =
        ["Find where the hours are", "Change them for Sundays", "Look at the page on a phone", "Tell the branches"]
            .iter()
            .map(|it| json!({"words": it}))
            .collect();
    p.one(&mut t, "plan", json!({"title": "Open on Sundays", "steps": steps})).await;
    p.ends(&mut t, "Four steps. Press Start when they are right.").await;
    p.says(&mut t, "Is the third one needed?").await;
    p.ends(&mut t, "Yes, the hours broke there last time.").await;
    p.says(&mut t, "Good. And who tells the branches?").await;
    p.ends(&mut t, "You do, I write the words.").await;
    t.tells("9. A plan and two questions about it");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "10").await;
    let mut t = p.talk(it, "Compare the orders of the five days: 214, 198, 240, 260, 310.").await;
    p.one(&mut t, "show", json!({"as": "bar", "title": "Orders last week", "columns": ["Day", "Orders"], "rows": [["Mon", "214"], ["Tue", "198"], ["Wed", "240"], ["Thu", "260"], ["Fri", "310"]]})).await;
    p.ends(&mut t, "Friday was the best day, 45 % over Monday.").await;
    t.tells("10. A chart");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "11").await;
    let mut t = p.talk(it, "Put the invoice of the mill into Ledger.").await;
    t.pages = ["window \"Invoices 2026\"\n1 textbox \"Name\"\n2 textbox \"Amount\"\n3 combobox \"Country\"\n4 button \"Save\"\n".repeat(6), "4 button \"Save\" off\ntext \"Saved\"".into()].into();
    p.one(&mut t, "borrow", json!({"window": "Ledger", "why": "The invoices are only there."})).await;
    p.one(&mut t, "run", json!({"page": "Invoices 2026", "program": "type(1, \"Mill\"); type(2, \"412.50\"); press(4); waitFor(\"Saved\"); return look()"})).await;
    p.ends(&mut t, "The invoice of the mill stands in Ledger, 412.50 euros.").await;
    t.tells("11. A window that was lent");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let it = p.make(p.shop, "12").await;
    let mut t = p.talk(it, "We never deliver on Sundays, remember that.").await;
    p.one(&mut t, "remember", json!({"words": "We never deliver on Sundays"})).await;
    p.ends(&mut t, "Kept.").await;
    t.tells("12. Something to remember");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    let post = tempfile::tempdir().unwrap();
    let given = |name: &str| json!({"type": "object", "properties": {name: {"type": "string"}}, "required": [name]});
    let list = json!([
        {"name": "search_mail", "description": "Search the mailbox. Gives id, sender, subject and the first line.", "inputSchema": given("query"), "annotations": {"readOnlyHint": true}},
        {"name": "read_mail", "description": "Read one mail in full.", "inputSchema": given("id"), "annotations": {"readOnlyHint": true}},
        {"name": "draft_mail", "description": "Write an answer into the drafts.", "inputSchema": given("text")},
    ]);
    std::fs::write(post.path().join("behave"), "only-listed").unwrap();
    std::fs::write(post.path().join("tools.json"), list.to_string()).unwrap();
    let mail = "From: the mill\nSubject: Flour on Tuesday\n\nGood morning, on Tuesday we come at 6 and not at 8, because the road is closed. Is somebody there to open?";
    std::fs::write(post.path().join("answers.json"), json!({"search_mail": format!("m1 {mail}\nm2 the bank: Your statement\nm3 a customer: Rye without nuts"), "read_mail": mail, "draft_mail": "Kept as a draft."}).to_string()).unwrap();
    let text = json!({"mcpServers": {"post": {"command": env!("CARGO_BIN_EXE_nova-host"), "args": ["pretend-server", post.path()]}}}).to_string();
    p.w.send(Up::Get { id: 7, get: Get::Server(servers::AskServer::Add { text, mail: false }) });
    p.w.until("the mailbox", |w| w.servers.values().any(|it| it.works == servers::Works::Yes)).await;
    let id = *p.w.servers.keys().next().unwrap();
    p.w.ok(Act::Server(servers::DoServer::May { id, may: servers::May::Agents })).await;
    drop(own);
    let mut t = p.talk(nova, "What does the mill want? Write them an answer, I send it.").await;
    p.one(&mut t, "post__search_mail", json!({"query": "mill"})).await;
    p.one(&mut t, "post__draft_mail", json!({"text": "Good morning, yes, somebody opens at 6."})).await;
    p.ends(&mut t, "They come at 6 on Tuesday, because the road is closed. The answer is in your drafts.").await;
    t.tells("4. A mail and its answer");
    sums.push(t.read);
    steps_of.push(t.steps);
    new.push(t.new.iter().sum::<usize>());

    println!("sums {sums:?} all {}", sums.iter().sum::<usize>());
    println!(
        "steps {steps_of:?} all {}, new {new:?} all {}",
        steps_of.iter().sum::<usize>(),
        new.iter().sum::<usize>()
    );
    holds("the steps of an errand", &steps_of, &[3, 2, 2, 2, 2, 2, 3, 4, 2, 3, 2, 3]);
    // The tenth reads the list of tools at each of its three steps, and with it the 30 letters for numbers one may change.
    // That is 29,751 with the name of the computer counted by `anywhere`; 29,739 was with a name of four letters less.
    // The seventh, the eighth and the tenth read the start at each of their three or four steps, and with it the 70 letters
    // for a look before and after.
    holds(
        "an errand",
        &sums,
        &[33_780, 22_020, 23_720, 15_820, 15_320, 16_720, 26_000, 33_610, 15_520, 29_970, 15_420, 34_680],
    );
}

/// What stands before a talk is what its provider keeps ready. One other letter in it, and all of the talk is paid anew.
#[tokio::test]
async fn a_program_that_starts_again_hears_the_same_beginning_and_what_is_new_behind_the_message() {
    let mut p = Place::new().await;
    // Nova: no other session is told what is remembered.
    let one = p.w.nova.unwrap();
    let writes = |text: &str| Act::Remember { id: MemoryId::new(), text: text.into(), folder: None, at: None };
    for words in ["We never charge twice", "The mill delivers on Tuesdays"] {
        p.w.ok(writes(words)).await;
    }
    let first = p.talk(one, "Hello").await;
    let (about, list) = (first.p.about.clone(), first.list);
    assert!(about.contains("charge twice") && about.contains("Tuesdays"), "{about}");
    p.ends(&mut { first }, "Hello.").await;
    let again = p.talk(one, "And now?").await;
    assert_eq!((again.p.about.as_str(), again.list), (about.as_str(), list));
    p.ends(&mut { again }, "Fine.").await;

    p.w.ok(writes("Always round up to whole euros")).await;
    p.w.say_to(one, "Go on", "a").await;
    let mut program = p.programs.next().await;
    assert_eq!(program.about, about);
    let Tell::Say { text, key, .. } = program.hear().await else { panic!("not a message") };
    assert!(text.starts_with("Go on\n\n") && text.contains("Always round up"), "{text}");
    program.tell(Event::Began(Some(key.clone()))).await;
    program.end(key, Why::Done).await;
    p.w.say_to(one, "And on", "a").await;
    let Tell::Say { text, .. } = program.hear().await else { panic!("not a message") };
    assert_eq!(text, "And on", "it was told once");
}

/// The same is not said twice in one talk, until the agent has forgotten it.
#[tokio::test]
async fn what_an_agent_knows_already_is_said_in_a_line() {
    let mut p = Place::new().await;
    let (one, other) = (p.make(p.shop, "Clerk").await, p.make(p.shop, "Till").await);
    let mut t = p.talk(other, "Look at the till").await;
    p.ends(&mut t, ANSWER).await;
    let file = p.folder.path().join("shop/hours.ts");
    std::fs::write(&file, "export const closes = 18;\n".repeat(50)).unwrap();
    let mut me = p.talk(one, "Look").await;
    let (hours, till) = (json!({"what": "hours.ts"}), json!({"what": short(other.0)}));
    for (what, has) in [(&hours, "closes = 18"), (&till, "index")] {
        let first = p.one(&mut me, "read", what.clone()).await;
        let again = p.one(&mut me, "read", what.clone()).await;
        assert!(first.contains(has) && !again.contains(has) && again.len() < 200, "{first}\n{again}");
        // It says how to get all of it once more, and that is true.
        let from: u64 =
            again.split("from ").nth(1).unwrap().split(|c: char| !c.is_ascii_digit()).next().unwrap().parse().unwrap();
        let mut whole = what.clone();
        whole["from"] = from.into();
        assert!(p.one(&mut me, "read", whole).await.contains(has), "{again}");
    }
    std::fs::write(&file, "export const closes = 19;\n").unwrap();
    assert!(p.one(&mut me, "read", hours.clone()).await.contains("closes = 19"));
    p.says(&mut t, "And the drawer?").await;
    p.ends(&mut t, "The drawer sticks.").await;
    let new = p.one(&mut me, "read", till.clone()).await;
    assert!(new.contains("The drawer sticks.") && new.contains("And the drawer?") && !new.contains("index"), "{new}");

    me.p.tell(Event::Shortened(Default::default())).await;
    p.w.until("it is shorter", |w| w.notes(one).iter().any(|it| it.contains("shortened its memory"))).await;
    assert!(p.one(&mut me, "read", hours).await.contains("closes = 19"));
    assert!(p.one(&mut me, "read", till).await.contains("index"));
}

/// Not every program says that it dropped what it read long ago. So that comes whole again after a while.
#[tokio::test]
async fn what_was_read_long_ago_comes_whole_again() {
    let mut p = Place::new().await;
    let one = p.make(p.shop, "Clerk").await;
    std::fs::write(p.folder.path().join("shop/hours.ts"), "export const closes = 18;\n").unwrap();
    let mut t = p.talk(one, "Look").await;
    let hours = json!({"what": "hours.ts"});
    // Its program says how full its memory is: 30,000 tokens later, and when there is less in it than before.
    for (used, whole) in [(10_000, true), (39_000, false), (41_000, true), (42_000, false), (9_000, true)] {
        t.p.tell(Event::Fill(Fill { used, all: 200_000, ..Fill::default() })).await;
        p.w.until("how full it is", |w| w.thing(one).fill.is_some_and(|it| it.used == used)).await;
        assert_eq!(p.one(&mut t, "read", hours.clone()).await.contains("closes = 18"), whole, "{used}");
    }
    // It says nothing: thirty places later.
    for n in 0..30 {
        t.p.words(&format!("w{n}"), "More.").await;
        t.p.tell(call(&format!("c{n}"))).await;
    }
    p.w.until("a long talk", |w| w.all(one).count() > 60).await;
    assert!(p.one(&mut t, "read", hours).await.contains("closes = 18"));
}

fn call(part: &str) -> Event {
    Event::Call {
        part: part.into(),
        call: Call { tool: Tool::Read, target: "a".into(), state: CallState::Done, ..Call::default() },
    }
}

/// What the person lets agents do changes while a program runs. It never does more than it may now, whatever its list
/// says, and with the next message it has the list that fits.
#[tokio::test]
async fn the_tools_follow_what_the_person_allows() {
    let mut p = Place::new().await;
    let one = p.make(p.shop, "Clerk").await;
    let mut t = p.talk(one, "Hello").await;
    let runs = |all: &[Value]| all.iter().any(|it| it["name"] == "run");
    assert!(runs(&t.tools.list().await));
    p.w.ok(Act::Rights(Rights::Reads)).await;
    t.tools.say("tools/call", json!({"name": "run", "arguments": {"page": "x", "program": "press(1)"}})).await;
    let said = t.tools.next().await.to_string();
    assert!(said.contains("only read") && said.contains("\"isError\":true"), "{said}");
    for (rights, may) in [(Rights::Reads, false), (Rights::All, true)] {
        p.ends(&mut t, "Fine.").await;
        p.w.ok(Act::Rights(rights)).await;
        p.w.say_to(one, "Go on", "a").await;
        let mut next = p.programs.next().await;
        assert!(next.resume.is_some(), "it goes on with the same talk");
        t.tools = Tools::of(p.folder.path(), &next.proof, &next.who).await;
        assert_eq!(runs(&t.tools.list().await), may, "{rights:?}");
        t.key = next.begin().await;
        t.p = next;
    }
}

/// The same when somebody comes into the talk, and when they are gone.
#[tokio::test]
async fn the_tools_follow_who_is_in_the_room() {
    use crate::house::House;
    use nova_model::rooms::{DoRoom, May, See};
    let (house, mut owner) = House::new().await;
    let one = house.thread;
    let who = || house.log().lines().filter_map(|it| it.strip_prefix("who ").map(str::to_owned)).next_back().unwrap();
    owner.says(one, "say alone").await;
    owner.until_said("alone").await;
    owner.until_over().await;
    assert_eq!(who(), "");
    let (id, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Ada").await;
    let run = "tool run {\"page\": \"x\", \"program\": \"press(1)\"}";
    assert_eq!(guest.says(one, &format!("@agent\n{run}\nsay together")).await, Outcome::Ok);
    owner.until_said("together").await;
    owner.until_over().await;
    assert_eq!(who(), "room");
    assert!(owner.talk().iter().any(|(_, it)| it.contains("Others are in this room")), "the call itself refuses");
    owner.does(Act::Room(DoRoom::End { guest: id })).await;
    owner.says(one, "say alone again").await;
    owner.until_said("alone again").await;
    assert_eq!(who(), "", "the wide list is back with the next message");
}

/// What stays open stands behind each message, in full only when it is news.
#[tokio::test]
async fn a_list_that_stays_as_it_is_is_told_once() {
    let mut p = Place::new().await;
    let nova = p.w.nova.unwrap();
    let mut t = p.talk(nova, "Bring December back").await;
    p.one(&mut t, "errand", json!({"what": "Bring December back", "state": "waits", "say": "Which one?"})).await;
    p.one(&mut t, "errand", json!({"what": "Ask the mill", "state": "waits", "say": "When?"})).await;
    p.ends(&mut t, "Which one?").await;
    let mut heard = vec![];
    for says in ["Hm", "Still here", "And now?"] {
        heard.push(p.says(&mut t, says).await);
        if says == "And now?" {
            p.one(&mut t, "errand", json!({"what": "Ring the bank", "state": "waits", "say": "Who?"})).await;
        }
        p.ends(&mut t, "Fine.").await;
    }
    assert!(heard[0].contains("Bring December back") && heard[0].contains("Ask the mill"), "{heard:?}");
    assert!(heard[1..].iter().all(|it| it.contains("What you are at:") && !it.contains("mill")), "{heard:?}");
    let next = p.says(&mut t, "Go on").await;
    assert!(next.contains("Ring the bank") && next.contains("Ask the mill"), "{next}");
    t.p.tell(Event::Shortened(Default::default())).await;
    p.ends(&mut t, "Fine.").await;
    assert!(p.says(&mut t, "What is open?").await.contains("Ask the mill"), "it forgot them");
    p.ends(&mut t, "Three.").await;
    // Another program that goes on with the talk knows them, one that begins anew does not.
    drop(t);
    let t = p.talk(nova, "And today?").await;
    let resumes = t.p.resume.is_some();
    assert!(resumes && t.holds < t.list + t.p.about.len() + 100, "{} letters", t.holds - t.list - t.p.about.len());
}

/// Nobody hears of a tool that would refuse them, and what is left is what they had.
#[tokio::test]
async fn each_agent_hears_only_of_the_tools_it_may_use() {
    let mut p = Place::new().await;
    let one = p.make(p.shop, "Clerk").await;
    let names = |all: &[Value]| all.iter().map(|it| it["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let mut plain = p.talk(one, "Hello").await;
    let all = names(&plain.tools.list().await);
    assert!(
        ["run", "draw", "inbox", "borrow", "plan", "use_tool"].iter().all(|it| all.contains(&it.to_string()))
            && !all.contains(&"app".into()),
        "{all:?}"
    );

    let nova = p.w.nova.unwrap();
    let mut t = p.talk(nova, "Every day").await;
    assert!(names(&t.tools.list().await).contains(&"app".into()));
    p.one(&mut t, "routine", json!({"when": "every day at 8", "what": "Tell me what changed"})).await;
    let id = *p.w.routines.keys().next().unwrap();
    p.w.ok(Act::Routine(routines::DoRoutine::Now { id })).await;
    let run = p.programs.next().await;
    let alone = names(&Tools::of(p.folder.path(), &run.proof, &run.who).await.list().await);
    assert!(
        ["find", "inbox", "read", "say", "start", "ask"].iter().all(|it| alone.contains(&it.to_string())),
        "{alone:?}"
    );
    assert!(
        !["run", "draw", "borrow", "app", "open", "remember"].iter().any(|it| alone.contains(&it.to_string())),
        "{alone:?}"
    );

    // One that reads pages as the person has those two more.
    let two = RoutineId::new();
    let text = "Every day at 9: Tell me what my inbox says".into();
    p.w.ok(Act::Routine(routines::DoRoutine::Put { id: two, text, project: None, name: None })).await;
    p.w.ok(Act::Routine(routines::DoRoutine::AsYou { id: two, on: true })).await;
    p.w.ok(Act::Routine(routines::DoRoutine::Now { id: two })).await;
    let run = p.programs.next().await;
    let mut there = names(&Tools::of(p.folder.path(), &run.proof, &run.who).await.list().await);
    there.retain(|it| !alone.contains(it));
    there.sort();
    assert_eq!(there, ["open", "run"]);

    p.w.ok(Act::Rights(Rights::Reads)).await;
    let two = p.make(p.shop, "Reader").await;
    let mut t = p.talk(two, "Hello").await;
    let reads = names(&t.tools.list().await);
    assert!(all.iter().all(|it| reads.contains(it) != ["run", "draw", "borrow"].contains(&&**it)), "{reads:?}");
}

/// Four agents write at once. What a window is sent while somebody looks at them, while only the list is there, and
/// what the engine works for that.
#[tokio::test]
#[ignore = "measures for half a minute, by hand"]
async fn what_it_costs_to_watch() {
    let folder = tempfile::tempdir().unwrap();
    let host = Engine::start(folder.path());
    let mut w = Window::open(folder.path());
    let mut all = vec![];
    for _ in 0..4 {
        all.push(w.thread().await);
    }
    println!("| Who looks | Bytes a second | Pieces a second | Engine, part of a core |\n|---|---:|---:|---:|");
    for (what, works, open) in [
        ("nobody works, four open", false, true),
        ("four write, all four in sight", true, true),
        ("four write, only the list", true, false),
    ] {
        for thing in &all {
            if open { w.look_at(*thing).await } else { w.send(Up::Close { thing: *thing }) }
        }
        if works {
            for thing in &all {
                w.say(*thing, "stream 9").await;
            }
        }
        w.wait(1_500).await;
        (w.received, w.grown) = (Some(0), 0);
        let before = crate::terminal::pane::used(host.pid()).1;
        w.wait(6_000).await;
        let core = (crate::terminal::pane::used(host.pid()).1 - before) / 6.0;
        println!("| {what} | {} | {} | {:.1} % |", w.received.unwrap() / 6, w.grown / 6, core * 100.0);
        w.wait(3_000).await;
    }
}

/// What costs something is asked in the same call. Whatever is not a yes, and nothing was done.
#[tokio::test]
async fn a_program_that_asks_first_runs_only_after_a_yes() {
    let mut p = Place::new().await;
    let one = p.make(p.shop, "Clerk").await;
    let mut t = p.talk(one, "Order a loaf").await;
    t.pages = [page(2), "Order 4711 is in.".into()].into();
    let opened = p.one(&mut t, "open", json!({"what": "https://shop.example", "read": true})).await;
    let id = opened.split_whitespace().nth(1).unwrap().to_owned();
    let order = json!({"page": id, "program": "press('Order')", "ask": "Order it for 3.90 euros?"});
    t.answers = ["No"].into();
    let said = p.one(&mut t, "run", order.clone()).await;
    assert!(said.contains("did not run") && said.contains("answers: No"), "{said}");
    assert_eq!(t.pages.len(), 1, "it ran");
    let asked = p.w.asks(one)[0].clone();
    assert_eq!(asked.text, "Order it for 3.90 euros?");
    let said = p.one(&mut t, "run", order).await;
    assert!(said.contains("4711"), "{said}");
    // Nobody is asked for a page that is not there.
    let asks = p.w.asks(one).len();
    let n = t
        .tools
        .say("tools/call", json!({"name": "run", "arguments": {"page": "abcdef", "program": "1", "ask": "Pay?"}}))
        .await;
    let no = t.tools.next().await;
    assert!(no["id"] == n && no.to_string().contains("no such page"), "{no}");
    assert_eq!(p.w.asks(one).len(), asks);
}

/// Words of its name are enough for one session, but not to stop it, and not when they fit two.
#[tokio::test]
async fn a_session_hears_what_is_said_to_words_of_its_name() {
    let mut p = Place::new().await;
    let (me, search) = (p.make(p.shop, "Clerk").await, p.make(p.shop, "Speed up the search").await);
    p.make(p.shop, "Mend the till").await;
    p.make(p.shop, "Count the till").await;
    let mut t = p.talk(me, "Ask them").await;
    let said = p.one(&mut t, "say", json!({"to": "Search speed", "words": "What is left?"})).await;
    assert!(said.contains(&short(search.0)) && said.contains("Speed up the search"), "it hears who that was: {said}");
    for (to, when, no) in [
        ("till", "next", "Say which"),
        ("search", "instead", "no session"),
        ("clerk", "next", "is you"),
        ("oven", "next", "no session"),
    ] {
        t.tools.say("tools/call", json!({"name": "say", "arguments": {"to": to, "words": "Hm", "when": when}})).await;
        let said = t.tools.next().await.to_string();
        assert!(said.contains(no) && said.contains("\"isError\":true"), "{to}: {said}");
    }
}

/// What the list of tools leaves out is said where it is needed.
#[tokio::test]
async fn what_few_need_is_said_when_it_is_needed() {
    let mut p = Place::new().await;
    let one = p.make(p.shop, "Clerk").await;
    let mut t = p.talk(one, "Plan it").await;
    let list = json!(t.tools.list().await).to_string();
    let written =
        p.one(&mut t, "plan", json!({"title": "Sundays", "steps": [{"words": "Find it"}, {"words": "Edit"}]})).await;
    let stands = p.one(&mut t, "plan", json!({})).await;
    for word in ["change: true", "drop: true", "after", "folder", "copy: true"] {
        assert!(written.contains(word) && stands.contains(word), "{word}: {written}\n{stands}");
    }
    assert!(!list.contains("\"drop\"") && !list.contains("\"goal\"") && !list.contains("\"forget\""));
    let kept = p.one(&mut t, "remember", json!({"words": "Sundays are free"})).await;
    let about = p.one(&mut t, "find", json!({"words": "Sundays are free"})).await;
    let id = about
        .lines()
        .find(|it| it.ends_with("Sundays are free"))
        .unwrap_or_else(|| panic!("{kept} {about}"))
        .split(' ')
        .next()
        .unwrap()
        .to_owned();
    p.one(&mut t, "remember", json!({"instead": id})).await;
    assert!(!p.one(&mut t, "find", json!({"words": "Sundays are free"})).await.contains(&id));
    t.tools.say("tools/call", json!({"name": "remember", "arguments": {}})).await;
    assert!(t.tools.next().await.to_string().contains("\"isError\":true"), "nothing is no sentence");
    // The goal is reached through the door that is there, and still only after the person's word.
    t.tools
        .say(
            "tools/call",
            json!({"name": "use_tool", "arguments": {"tool": "goal", "arguments": {"command": "exit 0", "files": []}}}),
        )
        .await;
    let said = t.tools.next().await.to_string();
    assert!(said.contains("Only the person gives a goal"), "{said}");
}
