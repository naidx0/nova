//! Sample data behind `--demo`: the approved mockup's story, told through the same [`Event`]s an engine sends.
//! It keeps no clock of its own, so a test or a picture can run it as fast as it likes.

use std::collections::HashMap;

use nova_model::{
    Act, Agent, Ask, Block, Changes, Computer, Event, FileDiff, Id, Line, Link, Model, Phase, Pick, Project, Session,
    Side, Space, Status, Step,
};

use crate::state::Input;

struct Timed {
    at: f64,
    /// The session whose turn this belongs to; stopping it drops the rest.
    turn: Option<Id>,
    event: Event,
}

pub struct Demo {
    /// Kept in the order things happen.
    queue: Vec<Timed>,
    sessions: Vec<Session>,
    chats: HashMap<Id, Vec<Block>>,
    /// Messages sent while a turn runs, by session.
    waiting: HashMap<Id, Vec<String>>,
    asks: Vec<Ask>,
    /// No waiting between words and steps.
    fast: bool,
    /// Wall time at zero, for "2h ago".
    epoch_ms: i64,
    started: u32,
}

const CART: &str = "cart";
const FIX: [&str; 3] = [
    "Compared 212 orders with the bank",
    "Found three small errors that add up to a cent",
    "Moved the rounding to the end",
];
const PLAN: [(&str, &[&str]); 3] = [
    ("Understand", &["Find the missing cent", "Compare with the bank"]),
    ("Fix", &["Round once, at the end", "Give Switzerland its own rule", "Correct the two old tests"]),
    ("Check", &["Run all 48 tests", "Replay 1,204 old receipts", "Look at the cart page"]),
];
/// Steps done, memory used, what it says while it works and after, the tools, the thought.
const STEPS: [(usize, f32, &str, &str, &str, &str); 4] = [
    (
        3,
        0.34,
        "Checking every country",
        "Checked every country",
        "Read 4 files",
        "The fix changes every country at once, and I only checked one. Switzerland rounds to five cents, so a single rule will be wrong there. I want to see how each country does it before I touch more.",
    ),
    (
        4,
        0.38,
        "Adding up two receipts by hand",
        "Added up two receipts by hand",
        "Read 2 files, changed 1",
        "Two tests still want the old cent. They could be wrong, or they could be the only ones that saw the problem. Both come out one cent lower by hand, so the tests were written for the bug.",
    ),
    (
        5,
        0.42,
        "Running all 48 tests",
        "Ran all 48 tests",
        "48 passed",
        "Everything passes. That does not show the number on the page changed, so I also want to see a real cart with a real order in it.",
    ),
    (
        7,
        0.45,
        "Looking at the cart page",
        "Looked at the cart page",
        "Opened localhost:3000/cart",
        "The page says 41.97 and the bank says 41.97. The old receipts agree too. I have what I need.",
    ),
];
const ANSWER: &str = "Every country now rounds by its own rule, and all 48 tests pass. Switzerland was the odd one, since it rounds to five cents. I checked the real cart page too, and it matches the bank.";
const REPLY: &str = "On it. I will read the project first, then show you a short plan before I change anything.";
const AGENTS: [(&str, &[&str], &str); 4] = [
    (
        "Tax rules",
        &["Reading 27 countries", "Two round too early", "Writing the Swiss rule"],
        "Most countries round once per order. Switzerland rounds to five cents, and Sweden drops coins only for cash. I will keep the rules in one table, so a new country is one line.",
    ),
    (
        "Rounding tests",
        &["Writing a test per order type", "46 of 48 pass", "47 of 48 pass"],
        "The two failures are both old receipts written for the bug. I am passing the numbers up before I change what they expect.",
    ),
    (
        "Old receipts",
        &["31 of 1,204 were a cent off"],
        "I replayed 1,204 old orders. 31 were off by one cent and none by more.",
    ),
    (
        "Cart page",
        &["Opening the cart on a phone", "Checking the total line"],
        "I am looking at the real page, since a passing test does not show that the total on screen changed.",
    ),
];
const MODELS: [(&str, &str, &str, f32, f32); 6] = [
    ("claude", "claude-fable-5-2", "Fable 5.2", 0.94, 0.92),
    ("claude", "claude-opus-5-6", "Opus 5.6", 0.72, 0.82),
    ("codex", "astra-6.3", "Astra 6.3", 0.56, 0.7),
    ("claude", "claude-sonnet-5-6", "Sonnet 5.6", 0.4, 0.54),
    ("omp", "grok-4.7", "Grok 4.7", 0.48, 0.34),
    ("claude", "claude-haiku-5-5", "Haiku 5.5", 0.08, 0.12),
];
const HOUR: i64 = 3_600_000;

impl Demo {
    /// `long` is one quiet chat of this many blocks instead of the story.
    pub fn new(fast: bool, long: Option<usize>, epoch_ms: i64) -> Self {
        let mut demo = Self {
            queue: Vec::new(),
            sessions: Vec::new(),
            chats: HashMap::new(),
            waiting: HashMap::new(),
            asks: Vec::new(),
            fast,
            epoch_ms,
            started: 0,
        };
        demo.send(Event::Link(Link::Ready));
        demo.send(Event::Spaces(vec![space("work", "Work"), space("home", "Home")]));
        demo.send(Event::Projects(vec![
            project("shop", "work", "corner-shop", Some("main")),
            project("site", "work", "Website", Some("redesign")),
            project("notes", "work", "Field notes", Some("main")),
            project("food", "home", "Recipes", None),
        ]));
        demo.send(Event::Computers(vec![
            Computer { id: "studio".into(), name: "Studio".into(), here: true, online: true, why: None },
            Computer { id: "laptop".into(), name: "Laptop".into(), here: false, online: true, why: None },
        ]));
        let list = MODELS.map(|(provider, id, name, cost, smart)| Model {
            provider: provider.into(),
            id: id.into(),
            name: name.into(),
            efforts: vec!["low".into(), "medium".into(), "high".into()],
            smart: Some(smart),
            cost: Some(cost),
        });
        let pick = Pick { provider: "claude".into(), model: "claude-opus-5-6".into(), effort: Some("medium".into()) };
        demo.send(Event::Models { list: list.into(), pick: Some(pick) });
        match long {
            Some(blocks) => demo.long(blocks),
            None => demo.stories(),
        }
        demo
    }

    /// What to open first: the tabs the mockup starts with.
    pub fn opening(wide: bool) -> Vec<Input> {
        let mut inputs = vec![Input::Go(CART.into())];
        if wide {
            inputs.extend([Input::Side(nova_model::Tool::Changes), Input::Side(nova_model::Tool::Terminal)]);
        }
        inputs.extend(["uploads", "home"].map(|id| Input::OpenTab(id.into())));
        inputs.push(Input::Tab(0));
        inputs
    }

    /// When the next thing happens.
    pub fn next(&self) -> Option<f64> {
        self.queue.first().map(|t| t.at)
    }

    /// What happened by `now`.
    pub fn due(&mut self, now: f64) -> Vec<Event> {
        let mut events = Vec::new();
        while self.queue.first().is_some_and(|t| t.at <= now) {
            let mut timed = self.queue.remove(0);
            let at = timed.at;
            match &mut timed.event {
                Event::Session(session) => match self.sessions.iter_mut().find(|s| s.id == session.id) {
                    Some(old) => old.clone_from(session),
                    None => self.sessions.push(session.clone()),
                },
                Event::Chat { session, at, blocks } => {
                    let chat = self.chats.entry(session.clone()).or_default();
                    chat.truncate(*at);
                    chat.extend(blocks.iter().cloned());
                    let waiting = self.waiting.get(session).into_iter().flatten();
                    blocks.extend(waiting.map(|text| Block::You { text: text.clone(), queued: true }));
                }
                Event::Text { session, at, more } => {
                    if let Some(Block::Work { text, .. } | Block::Say { text, .. }) =
                        self.chats.get_mut(session).and_then(|c| c.get_mut(*at))
                    {
                        text.push_str(more);
                    }
                }
                _ => {}
            }
            let over = match &timed.event {
                Event::Session(s) if s.status != Status::Working && timed.turn.is_some() => Some(s.id.clone()),
                _ => None,
            };
            events.push(timed.event);
            if let Some(id) = over
                && let Some(texts) = self.waiting.remove(&id)
            {
                self.say(at + self.ms(500.0), &id, &texts.join("\n\n"));
            }
        }
        events
    }

    pub fn act(&mut self, now: f64, act: Act) {
        match act {
            Act::Send { session, text } if self.is_working(&session) => {
                let len = self.chats.get(&session).map_or(0, Vec::len);
                self.waiting.entry(session.clone()).or_default().push(text);
                self.at(now, None, Event::Chat { session, at: len, blocks: Vec::new() });
            }
            Act::Send { session, text } => self.say(now, &session, &text),
            Act::Stop { session } => self.stop(now, &session),
            Act::Answer { ask, session, text } => {
                self.asks.retain(|a| a.id != ask);
                self.at(now, None, Event::Asks(self.asks.clone()));
                let at = self.chats.get(&session).map_or(0, Vec::len);
                let title = "Resizing with your answer";
                let blocks = vec![Block::You { text, queued: false }, work(title, "", &[], false)];
                self.at(now, None, Event::Chat { session: session.clone(), at, blocks });
                self.change(now, None, &session, |s| (s.status, s.now) = (Status::Working, title.into()));
            }
            Act::Settle { session, on } => self.change(now, None, &session, |s| s.settled = on),
            Act::Rename { session, title } => self.change(now, None, &session, |s| s.title = title),
            Act::Start { project, text, computer, .. } => {
                self.started += 1;
                let id = format!("new{}", self.started);
                let title = if text.chars().count() > 20 {
                    format!("{}…", text.chars().take(20).collect::<String>().trim_end())
                } else {
                    text.clone()
                };
                self.sessions.push(Session {
                    id: id.clone(),
                    project,
                    title,
                    status: Status::Working,
                    now: "Getting started".into(),
                    computer,
                    last_at_ms: self.epoch_ms + now as i64,
                    ..Session::default()
                });
                let new = self.sessions.last().cloned().unwrap_or_default();
                self.at(now, None, Event::Session(new));
                self.say(now, &id, &text);
            }
            Act::Diffs { session } => {
                let files = if session == CART { diffs() } else { Vec::new() };
                self.at(now, None, Event::Diffs { session, files });
            }
            Act::Files { session, folder } => {
                let entries = files(&folder);
                self.at(now, None, Event::Files { session, folder, entries });
            }
            Act::Watch { .. }
            | Act::Choose { .. }
            | Act::TermOpen { .. }
            | Act::TermWrite { .. }
            | Act::TermSize { .. }
            | Act::TermClose { .. } => {}
        }
    }

    fn ms(&self, ms: f64) -> f64 {
        if self.fast { 1.0 } else { ms }
    }

    fn send(&mut self, event: Event) {
        self.at(0.0, None, event);
    }

    fn at(&mut self, at: f64, turn: Option<&str>, event: Event) {
        let i = self.queue.partition_point(|t| t.at <= at);
        self.queue.insert(i, Timed { at, turn: turn.map(Id::from), event });
    }

    fn is_working(&self, id: &str) -> bool {
        self.sessions.iter().any(|s| s.id == id && s.status == Status::Working)
    }

    fn change(&mut self, at: f64, turn: Option<&str>, id: &str, change: impl FnOnce(&mut Session)) {
        if let Some(mut session) = self.sessions.iter().find(|s| s.id == id).cloned() {
            change(&mut session);
            self.at(at, turn, Event::Session(session));
        }
    }

    /// Types `text` into the block at `index` from `t` on, and gives the time it is all there.
    fn typed(&mut self, mut t: f64, session: &str, index: usize, text: &str, pace: f64) -> f64 {
        for word in text.split_inclusive(' ') {
            self.at(t, Some(session), Event::Text { session: session.into(), at: index, more: word.into() });
            t += self.ms(if word.trim_end().ends_with(['.', ',']) { pace + 80.0 } else { pace });
        }
        t
    }

    /// The person says something and a short answer comes.
    fn say(&mut self, now: f64, id: &str, text: &str) {
        let chat = |at, blocks| Event::Chat { session: id.into(), at, blocks };
        let at = self.chats.get(id).map_or(0, Vec::len);
        let you = Block::You { text: text.into(), queued: false };
        self.at(now, Some(id), chat(at, vec![you, work("Thinking", "", &[], false)]));
        self.change(now, Some(id), id, |s| (s.status, s.now) = (Status::Working, "Thinking".into()));
        let t = now + self.ms(1300.0);
        self.at(t, Some(id), chat(at + 1, vec![Block::Say { text: String::new(), done: false }]));
        let t = self.typed(t, id, at + 1, REPLY, 28.0);
        let took_ms = (t - now) as u64;
        let done = vec![Block::Say { text: REPLY.into(), done: true }, Block::Ended { took_ms, status: Status::Done }];
        self.at(t, Some(id), chat(at + 1, done));
        let last_at_ms = self.epoch_ms + t as i64;
        self.change(t, Some(id), id, |s| {
            (s.status, s.now, s.last_at_ms) = (Status::Done, "Waiting for your next message.".into(), last_at_ms);
        });
    }

    fn stop(&mut self, now: f64, id: &str) {
        self.queue.retain(|t| t.turn.as_deref() != Some(id));
        let Some(chat) = self.chats.get(id) else { return };
        let turn = chat.iter().rposition(|b| matches!(b, Block::You { .. })).map_or(0, |i| i + 1);
        let mut blocks = chat[turn..].to_vec();
        for block in &mut blocks {
            if let Block::Work { done, .. } | Block::Say { done, .. } = block {
                *done = true;
            }
        }
        blocks.push(Block::Ended { took_ms: now as u64, status: Status::Stopped });
        self.at(now, None, Event::Chat { session: id.into(), at: turn, blocks });
        self.change(now, None, id, |s| (s.status, s.now) = (Status::Stopped, "Stopped".into()));
    }

    fn stories(&mut self) {
        let day = 24 * HOUR;
        let ago = |ms: i64| self.epoch_ms - ms;
        let changed = |files| Some(Changes { files, ..Changes::default() });
        let session = |id: &str, project: &str, title: &str, status, now: &str| Session {
            id: id.into(),
            project: project.into(),
            title: title.into(),
            status,
            now: now.into(),
            last_at_ms: ago(0),
            ..Session::default()
        };
        use Status::{Asks, Done, Working};
        let mut sessions = vec![
            Session {
                changes: Some(Changes { files: 12, added: 84, removed: 20 }),
                steps: Some((3, 8)),
                agents: 4,
                ..session(CART, "shop", "Cart totals", Working, STEPS[0].2)
            },
            Session {
                changes: changed(4),
                ..session("uploads", "shop", "Photo uploads", Asks, "Should I keep the original photos after resizing?")
            },
            Session {
                changes: changed(9),
                last_at_ms: ago(HOUR),
                ..session("search", "shop", "Faster search", Done, "Search answers in 90 ms. It took 840 before.")
            },
            Session {
                steps: Some((2, 4)),
                ..session("pics", "site", "Slow pictures", Working, "Shrinking 214 pictures")
            },
            Session {
                changes: changed(6),
                last_at_ms: ago(3 * HOUR),
                ..session("home", "site", "New home page", Done, "Live on the test address.")
            },
            Session {
                steps: Some((1, 6)),
                computer: Some("laptop".into()),
                ..session("drafts", "notes", "Offline drafts", Working, "Joining two edits of one draft")
            },
            Session {
                last_at_ms: ago(5 * HOUR),
                ..session("release", "notes", "Release notes", Done, "Tom started this one. It is ready to read.")
            },
            Session {
                last_at_ms: ago(day),
                ..session("menu", "food", "Weekly menu", Done, "Seven dinners, one shopping list.")
            },
        ];
        let old = [
            ("shop", "Old checkout"),
            ("shop", "Gift cards"),
            ("site", "Cookie banner"),
            ("notes", "Login page"),
            ("food", "Import from photos"),
        ];
        for (i, (project, title)) in old.into_iter().enumerate() {
            let when = ago(day * (i as i64 + 2));
            sessions.push(Session {
                settled: true,
                last_at_ms: when,
                ..session(&format!("old{i}"), project, title, Done, "Settled.")
            });
        }
        let texts = [
            (
                "uploads",
                "Photo uploads are slow on phones. Make them faster.",
                "Photos now shrink on the phone before they are sent, so uploads are about six times smaller.\n\nOne thing is up to you: should I keep the original photos after resizing?",
            ),
            (
                "search",
                "Search feels slow. Make it feel instant.",
                "Search now answers in 90 ms. It took 840 ms before, and the results are the same.",
            ),
            (
                "pics",
                "The blog takes ages to load. Fix the pictures.",
                "The pictures were sent at full size to every phone. I am making three sizes of each and letting the phone pick.",
            ),
            (
                "home",
                "Make the home page calmer.",
                "The new page is up on the test address. Half the words, one picture, one button.",
            ),
            (
                "drafts",
                "Let people write drafts with no connection.",
                "Drafts are saved on the phone first, then sent when there is a network. I am now working out what happens when two people edit the same one.",
            ),
            ("release", "Write the release notes for 2.4.", "The notes for 2.4 are ready to read."),
            ("menu", "Plan dinners for the week.", "Seven dinners and one shopping list, sorted by aisle."),
        ];
        self.asks = vec![Ask {
            id: "originals".into(),
            session: "uploads".into(),
            text: "Keep the original photos?".into(),
            options: vec!["Keep".into(), "Delete".into()],
            free_text: true,
        }];
        self.send(Event::Asks(self.asks.clone()));
        for (id, you, answer) in texts {
            let mut blocks = vec![Block::You { text: you.into(), queued: false }, said(answer)];
            if let Some(s) = sessions.iter().find(|s| s.id == id && s.status == Working) {
                blocks.push(work(&s.now, "", &[], false));
            }
            self.send(Event::Chat { session: id.into(), at: 0, blocks });
        }
        for s in sessions.iter().filter(|s| s.settled) {
            let blocks = vec![
                Block::You { text: format!("{}, please.", s.title), queued: false },
                said("Done, checked and merged."),
            ];
            self.send(Event::Chat { session: s.id.clone(), at: 0, blocks });
        }
        self.sessions.clone_from(&sessions);
        self.send(Event::Sessions(sessions));
        self.cart();
    }

    /// The turn the mockup plays: four thoughts, then the answer and what changed.
    fn cart(&mut self) {
        let chat = |at, blocks| Event::Chat { session: CART.into(), at, blocks };
        let mut blocks =
            vec![Block::You { text: "Some orders are off by a cent. Find out why and fix it.".into(), queued: false }];
        blocks.extend(FIX.map(|title| work(title, "", &[], true)));
        blocks.push(Block::Ended { took_ms: 48_000, status: Status::Done });
        blocks.push(said("Tax was rounded on every line and then added up. I now round once, at the end, and all 212 orders match the bank."));
        blocks.push(Block::You { text: "Check the other countries too. Plan it first.".into(), queued: false });
        let first = blocks.len();
        self.send(chat(0, blocks));
        for (i, agent) in AGENTS.iter().enumerate() {
            self.send(Event::Chat { session: format!("agent{i}"), at: 0, blocks: vec![said(agent.2)] });
        }
        let mut t = 0.0;
        for (i, (done, memory, now, after, tools, thought)) in STEPS.into_iter().enumerate() {
            self.at(t, Some(CART), Event::Plan { session: CART.into(), phases: plan(done) });
            self.at(t, Some(CART), Event::Memory { session: CART.into(), used: memory });
            self.at(t, Some(CART), Event::Agents { session: CART.into(), list: agents(i, true) });
            self.change(t, Some(CART), CART, |s| (s.now, s.steps) = (now.into(), Some((done as u32, 8))));
            self.at(t, Some(CART), chat(first + i, vec![work(now, "", &[], false)]));
            t = self.typed(t + self.ms(350.0), CART, first + i, thought, 34.0);
            t += self.ms(1360.0);
            self.at(t, Some(CART), chat(first + i, vec![work(after, thought, &[tools], true)]));
            t += self.ms(320.0);
        }
        self.at(t, Some(CART), Event::Plan { session: CART.into(), phases: plan(8) });
        let at = first + STEPS.len();
        let ended = Block::Ended { took_ms: 31_000 + t as u64, status: Status::Done };
        self.at(t, Some(CART), chat(at, vec![ended, Block::Say { text: String::new(), done: false }]));
        t = self.typed(t, CART, at + 1, ANSWER, 24.0) + self.ms(260.0);
        self.at(t, Some(CART), chat(at + 1, vec![said(ANSWER), Block::Diff(diffs().remove(0))]));
        self.at(t, Some(CART), Event::Agents { session: CART.into(), list: agents(9, false) });
        let last_at_ms = self.epoch_ms + t as i64;
        self.change(t, Some(CART), CART, |s| {
            (s.status, s.now, s.steps) = (Status::Done, "Every country rounds by its own rule.".into(), None);
            (s.agents, s.last_at_ms) = (0, last_at_ms);
        });
    }

    /// One finished chat with every kind of block, to measure with.
    fn long(&mut self, len: usize) {
        let mut blocks = Vec::with_capacity(len);
        for i in 0.. {
            if blocks.len() >= len {
                break;
            }
            blocks.push(match i % 8 {
				0 => Block::You { text: format!("Question {}: why is order {} a cent off, and what else could be?", i / 8 + 1, 800 + i), queued: false },
				1 | 2 => work("Compared the orders with the bank", STEPS[i % 4].5, &["Read 4 files"], true),
				3 => Block::Ended { took_ms: 48_000, status: Status::Done },
				4 => said(&format!("{ANSWER}\n\n- **Switzerland** rounds to `0.05`\n- Sweden drops coins only for cash\n- Everyone else rounds once per order\n\nSee [the table](tax/rules.json) for the rest.")),
				5 => Block::Diff(diffs().remove(i / 8 % 3)),
				6 => said("```rust\nlet tax = lines.iter().map(|l| l.tax).sum::<Money>();\nrules.of(order.country).round(tax)\n```"),
				_ => said(REPLY),
			});
        }
        let quiet = |id: &str, title: &str| Session {
            id: id.into(),
            project: "shop".into(),
            title: title.into(),
            status: Status::Done,
            now: "Finished.".into(),
            last_at_ms: self.epoch_ms - HOUR,
            ..Session::default()
        };
        self.sessions = vec![quiet(CART, "Long chat"), quiet("uploads", "Short chat"), quiet("home", "Another")];
        self.send(Event::Sessions(self.sessions.clone()));
        self.send(Event::Chat { session: CART.into(), at: 0, blocks });
        self.send(Event::Chat { session: "uploads".into(), at: 0, blocks: vec![said(REPLY)] });
    }
}

fn space(id: &str, name: &str) -> Space {
    Space { id: id.into(), name: name.into() }
}

fn project(id: &str, space: &str, name: &str, branch: Option<&str>) -> Project {
    Project {
        id: id.into(),
        space: space.into(),
        name: name.into(),
        folder: name.into(),
        branch: branch.map(Into::into),
    }
}

fn work(title: &str, text: &str, calls: &[&str], done: bool) -> Block {
    Block::Work { title: title.into(), text: text.into(), calls: calls.iter().map(|&c| c.into()).collect(), done }
}

fn said(text: &str) -> Block {
    Block::Say { text: text.into(), done: true }
}

fn plan(done: usize) -> Vec<Phase> {
    let mut left = done;
    let mut now = Some(Step::Now);
    let mut state = || {
        if left > 0 {
            left -= 1;
            return Step::Done;
        }
        now.take().unwrap_or(Step::Todo)
    };
    PLAN.map(|(name, steps)| Phase { name: name.into(), steps: steps.iter().map(|&s| (s.into(), state())).collect() })
        .into()
}

fn agents(turn: usize, working: bool) -> Vec<Agent> {
    let list = AGENTS.iter().enumerate().map(|(i, (name, now, _))| {
        let busy = working && now.len() > 1;
        Agent {
            id: format!("agent{i}"),
            name: (*name).into(),
            status: if busy { Status::Working } else { Status::Done },
            now: if working { now[(turn + i / 2) % now.len()] } else { now[now.len() - 1] }.into(),
            started_at_ms: None,
        }
    });
    list.collect()
}

fn files(folder: &str) -> Vec<(String, bool)> {
    let list: &[(&str, bool)] = match folder {
        "" => &[
            ("cart", true),
            ("drafts", true),
            ("tax", true),
            ("upload", true),
            ("Cargo.toml", false),
            ("README.md", false),
        ],
        "cart" => &[("tests", true), ("totals.rs", false)],
        "cart/tests" => &[("old_receipts.rs", false), ("rounding.rs", false)],
        "tax" => &[("apply.rs", false), ("rules.json", false)],
        "drafts" => &[("sync.ts", false)],
        "upload" => &[("resize.ts", false)],
        _ => &[],
    };
    list.iter().map(|&(name, folder)| (name.into(), folder)).collect()
}

fn diffs() -> Vec<FileDiff> {
    let file = |path: &str, added, removed, lines: &[(u32, char, &str)]| FileDiff {
        path: path.into(),
        added,
        removed,
        lines: lines
            .iter()
            .map(|&(number, side, text)| Line {
                number: Some(number),
                side: match side {
                    '+' => Side::Added,
                    '-' => Side::Removed,
                    _ => Side::Same,
                },
                text: text.into(),
            })
            .collect(),
    };
    vec![
        file(
            "cart/totals.rs",
            12,
            4,
            &[
                (41, ' ', "    let tax = lines.iter()"),
                (42, '-', "        .map(|l| l.tax.round())"),
                (42, '+', "        .map(|l| l.tax)"),
                (43, ' ', "        .sum::<Money>();"),
                (44, '+', "    rules.of(order.country).round(tax)"),
            ],
        ),
        file(
            "tax/rules.json",
            4,
            0,
            &[
                (18, ' ', "  \"DE\": { \"round_to\": 0.01 },"),
                (19, '+', "  \"CH\": { \"round_to\": 0.05 },"),
                (20, '+', "  \"SE\": { \"round_to\": 1.00, \"cash\": true },"),
                (21, ' ', "  \"FR\": { \"round_to\": 0.01 },"),
            ],
        ),
        file(
            "cart/tests/old_receipts.rs",
            9,
            9,
            &[
                (112, ' ', "fn one_cent_off() {"),
                (113, '-', "    assert_eq!(total(ORDER_811), 41_98);"),
                (113, '+', "    assert_eq!(total(ORDER_811), 41_97);"),
                (114, ' ', "}"),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::State;

    /// Runs until nothing is left to happen and gives the time that took.
    fn run(demo: &mut Demo, state: &mut State) -> f64 {
        let mut now = 0.0;
        while let Some(next) = demo.next() {
            now = next;
            for event in demo.due(now) {
                for act in state.apply(event) {
                    demo.act(now, act);
                }
            }
        }
        now
    }

    fn on(demo: &mut Demo, state: &mut State, now: f64, input: Input) {
        for act in state.on(input) {
            demo.act(now, act);
        }
    }

    #[test]
    fn the_story_ends_with_the_answer_and_what_changed() {
        let (mut demo, mut state) = (Demo::new(true, None, 0), State::default());
        run(&mut demo, &mut state);
        let blocks = &state.talk(CART).unwrap().blocks;
        assert!(
            matches!(&blocks[blocks.len() - 2..], [Block::Say { text, done: true }, Block::Diff(_)] if text == ANSWER)
        );
        assert_eq!(state.session(CART).map(|s| s.status), Some(Status::Done));
        assert_eq!(state.progress(CART).map(|p| (p.1, p.2)), Some((8, 8)));
    }

    #[test]
    fn a_message_sent_while_it_works_waits_and_is_then_answered() {
        let (mut demo, mut state) = (Demo::new(true, None, 0), State::default());
        demo.due(0.0).into_iter().for_each(|e| _ = state.apply(e));
        on(&mut demo, &mut state, 0.0, Input::Go(CART.into()));
        let pane = state.panes()[0].key;
        on(&mut demo, &mut state, 0.0, Input::Typed { pane, text: "Also Norway".into() });
        on(&mut demo, &mut state, 0.0, Input::Send(pane));
        demo.due(0.0).into_iter().for_each(|e| _ = state.apply(e));
        let waits =
            |s: &State| s.talk(CART).unwrap().blocks.iter().any(|b| matches!(b, Block::You { queued: true, .. }));
        assert!(waits(&state));
        run(&mut demo, &mut state);
        assert!(!waits(&state));
        let blocks = &state.talk(CART).unwrap().blocks;
        assert!(blocks.iter().any(|b| matches!(b, Block::Say { text, .. } if text == REPLY)));
    }

    #[test]
    fn stopping_ends_the_turn_and_nothing_more_comes() {
        let (mut demo, mut state) = (Demo::new(false, None, 0), State::default());
        demo.due(1000.0).into_iter().for_each(|e| _ = state.apply(e));
        demo.act(1000.0, Act::Stop { session: CART.into() });
        run(&mut demo, &mut state);
        assert_eq!(state.session(CART).map(|s| s.status), Some(Status::Stopped));
        assert!(matches!(state.talk(CART).unwrap().blocks.last(), Some(Block::Ended { status: Status::Stopped, .. })));
    }

    #[test]
    fn a_new_session_opens_and_is_answered() {
        let (mut demo, mut state) = (Demo::new(true, None, 0), State::default());
        run(&mut demo, &mut state);
        let pane = state.panes()[0].key;
        on(&mut demo, &mut state, 9e9, Input::Typed { pane, text: "Tidy the readme".into() });
        on(&mut demo, &mut state, 9e9, Input::Send(pane));
        run(&mut demo, &mut state);
        assert_eq!(state.name(&state.panes()[0].show), "Tidy the readme");
        assert_eq!(state.talk("new1").map(|t| t.blocks.len()), Some(3));
    }
}
