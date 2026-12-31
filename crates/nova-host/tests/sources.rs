//! What was read on the web, as Nova wrote it down, and an answer that names it. The sites are made up, and what a page shows
//! comes from the test, which is the window here.
#![allow(clippy::unwrap_used)]

use crate::desk;

use desk::{puppet::*, *};
use nova_agents::{Event, Tell};
use nova_host::Limits;
use nova_model::{
    sources::{Page, Print, Read, Seen, Unread},
    tools::short,
    *,
};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const FERRY: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run after \
    eight in the evening. A ticket for one person costs 4 euros and is sold on board. Bicycles have a place at the end of \
    the lower deck.";
const OTHER: &str = "The ferry over the harbour leaves every 20 minutes from the old pier. On Sundays it does not run after \
    eight in the evening. A ticket for one person costs 6 euros and is sold on board. Bicycles have a place at the end of \
    the lower deck.";
const GONE: &str = "We could not find the ferry that you looked for. Here are twenty other things that people read on this \
    site today. The museum of ships opens at ten in the morning and closes at six. The market on the quay is held each \
    Saturday from eight until one.";

/// Whatever stands in these must stand in no log.
const SECRETS: [&str; 6] =
    ["only-for-this-boat", "harbour.example", "copies.example", "over the harbour", "twenty other", "4 euros"];

/// The made-up site: the first source, its copy, one that says the opposite, one that is not there and says a lot about it,
/// and one behind a sign-in.
fn site() -> [Seen; 5] {
    let page = |address: &str, title: &str, status, text: &str| Seen {
        address: address.into(),
        title: title.into(),
        status: Some(status),
        print: Print::of(text),
        ..Seen::default()
    };
    let first = "https://harbour.example/ferry";
    [
        Seen { dated: "2026-05-14".into(), ..page(first, "The ferry", 200, FERRY) },
        Seen { first: first.into(), ..page("https://copies.example/a/ferry", "The ferry (copy)", 200, FERRY) },
        Seen { dated: "2026-09-02".into(), ..page("https://town.example/prices", "Prices", 200, OTHER) },
        page("https://town.example/old/ferry?token=only-for-this-boat", "Not found", 404, GONE),
        Seen { no: Some(Unread::SignIn), ..page("https://club.example/ferry", "Sign in", 200, "Sign in to go on") },
    ]
}

struct Place {
    host: Option<Here>,
    w: Window,
    programs: Programs,
    shop: WorkspaceId,
    agent: &'static str,
    /// Goes last: what still runs writes into it.
    folder: tempfile::TempDir,
}

/// A session whose agent is at work.
struct Talk {
    thing: ThingId,
    p: Program,
    key: String,
    heard: String,
}

impl Talk {
    async fn begins(&mut self) {
        let Tell::Say { key, text, .. } = self.p.hear().await else { panic!("not a message") };
        self.p.tell(Event::Began(Some(key.clone()))).await;
        (self.key, self.heard) = (key, text);
    }
}

impl Place {
    async fn of(agent: &'static str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let (puppet, programs) = Puppet::new(agent, Duration::ZERO);
        let tools = Some(("nova".into(), vec!["mcp".into()]));
        let host = Some(Here::by(folder.path(), &[&puppet], Limits::default(), tools));
        let mut w = Window::open(folder.path());
        let (shop, place) = (WorkspaceId::new(), folder.path().join("shop"));
        std::fs::create_dir_all(&place).unwrap();
        w.ok(Act::MakeWorkspace { id: shop, name: "shop".into(), folder: Some(place.display().to_string()) }).await;
        Self { folder, host, w, programs, shop, agent }
    }

    async fn talk(&mut self, thing: ThingId) -> Talk {
        let p = self.programs.next().await;
        self.w.look_at(thing).await;
        let mut talk = Talk { thing, p, key: String::new(), heard: String::new() };
        talk.begins().await;
        talk
    }

    /// A session to which the person says this.
    async fn says(&mut self, words: &str) -> Talk {
        let thing = ThingId::new();
        let kind = Kind::Thread { pick: Some(pick_of(self.agent)) };
        self.w.ok(Act::Make { id: thing, workspace: self.shop, kind, name: Some("Ferry".into()) }).await;
        self.w.say(thing, words).await;
        self.talk(thing).await
    }

    fn ask(&self, talk: &Talk, want: &Value) {
        let want = serde_json::from_value(want.clone()).unwrap();
        self.w.send(Up::Get {
            id: 7,
            get: Get::Use(Use { proof: talk.p.proof.clone(), id: uuid::Uuid::now_v7(), want }),
        });
    }

    async fn got(&mut self) -> String {
        self.w.until("what came of it", |w| w.got.len() + w.no.len() > 0).await;
        match self.w.got.pop() {
            Some(Got::Used { text, .. }) => text,
            it => panic!("{it:?} {:?}", self.w.no),
        }
    }

    async fn does(&mut self, talk: &Talk, want: Value) -> String {
        self.ask(talk, &want);
        self.got().await
    }

    /// The agent reads an address, and the window shows it this page.
    async fn reads(&mut self, talk: &Talk, seen: &Seen, text: &str) -> String {
        self.ask(talk, &json!({"read": {"what": seen.address}}));
        self.shows(vec![seen.clone()], text).await
    }

    async fn shows(&mut self, read: Vec<Seen>, text: &str) -> String {
        let (w, mut there) = (&mut self.w, vec![]);
        while w.pages.is_empty() {
            let pages = w.things.values().filter(|it| matches!(it.kind, Kind::Page { .. })).map(|it| it.id);
            let pages: Vec<_> = pages.collect();
            if pages.len() != there.len() {
                w.send(Up::Pages(pages.clone()));
                there = pages;
            }
            w.wait(20).await;
        }
        let id = w.pages.pop().unwrap().id;
        w.send(Up::Paged { id, answer: PageAnswer { ok: true, text: text.into(), read, ..Default::default() } });
        self.got().await
    }

    /// Its last words, and the end of its turn. What was read for it, as the window has it.
    async fn answers(&mut self, talk: &Talk, words: &str) -> Option<Read> {
        self.w.look_at(talk.thing).await;
        let ends = self.w.ends(talk.thing).len();
        talk.p.words(&talk.key, words).await;
        talk.p.end(talk.key.clone(), Why::Done).await;
        // It can still wait for a helper.
        self.w.until("the end of its turn", |w| w.ends(talk.thing).len() > ends).await;
        let last = self.w.all(talk.thing).filter_map(|it| match &it.body {
            Body::Ended(it) => Some(it.read.clone()),
            _ => None,
        });
        last.last().unwrap().map(|it| *it)
    }
}

/// All that Nova writes for whoever looks for a fault: each file there but the talks themselves.
fn logs(folder: &Path) -> Vec<(String, String)> {
    let (mut all, mut next) = (vec![], vec![folder.to_owned()]);
    while let Some(it) = next.pop() {
        for it in std::fs::read_dir(it).unwrap().flatten() {
            let (path, name) = (it.path(), it.file_name().to_string_lossy().into_owned());
            if path.is_dir() {
                next.push(path);
            } else if !name.contains(".db") && !name.contains("sqlite") {
                all.push((name, String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).into_owned()));
            }
        }
    }
    all
}

async fn an_answer_with_its_sources(agent: &'static str) {
    let mut p = Place::of(agent).await;
    let talk = p.says("What does the ferry cost?").await;
    let [first, copy, other, gone, closed] = site();
    // What is written down costs the agent no word: it hears the page, and nothing about it.
    for (seen, text) in [(&first, FERRY), (&copy, FERRY), (&other, OTHER), (&gone, GONE), (&closed, "Sign in to go on")]
    {
        let heard = p.reads(&talk, seen, text).await;
        assert!(heard.contains(text), "{agent}: {heard}");
        assert!(!heard.contains("source") && !heard.contains("[s"), "{agent}: {heard}");
    }

    let words = "It runs every 20 minutes [s2]. One site says 4 euros, the other one 6 [s1 vs s3]. An old page is gone [s4], and a mark is made up [s9].";
    let read = p.answers(&talk, words).await.unwrap_or_else(|| panic!("{agent}: nothing was written down"));
    let sources: Vec<_> = read.sources().into_iter().map(|(it, copies)| (it.n, copies.len(), it.day())).collect();
    assert_eq!(sources, [(1, 1, Some("2026-05-14")), (3, 0, Some("2026-09-02"))], "{agent}: the same text counts once");
    assert_eq!(read.against, [[1, 3]], "{agent}: both sides stand there");
    // Neither the one that could not be read nor the one that never was counts as a source, whatever the answer names.
    assert_eq!((read.counts(), &*read.named), ([3, 2], &[1, 2, 3, 4][..]), "{agent}");
    assert!(read.names_one() && read.page(9).is_none(), "{agent}");
    let no: Vec<_> = read.unread().map(|(it, why)| (it.host(), why)).collect();
    assert_eq!(no, [("town.example", Unread::NotThere), ("club.example", Unread::SignIn)], "{agent}");
    let address = |it: &Page| it.address.clone();
    assert_eq!(address(read.unread().next().unwrap().0), "https://town.example/old/ferry", "without its key");
    assert!(read.pages.iter().all(|it| it.print.is_empty()), "that is for the engine alone");
    // Nor is it in the name of the page or of the step, as long as nobody knows what the page calls itself.
    let names = p.w.things.values().flat_map(|it| [it.name.clone(), it.line.clone()]).collect::<Vec<_>>();
    let steps =
        p.w.all(talk.thing).filter_map(|it| if let Body::Did(it) = &it.body { Some(it.name.clone()) } else { None });
    let names = names.into_iter().chain(steps).collect::<Vec<_>>();
    assert!(names.iter().any(|it| it == "town.example/old/ferry"), "{names:?}");
    assert!(!names.iter().any(|it| it.contains("only-for-this-boat")), "{agent}: {names:?}");
    // Nor does a person see any of it, not even at the step.
    assert!(p.w.all(talk.thing).all(|it| !matches!(&it.body, Body::Did(it) if it.no.is_some())), "{agent}");

    p.w.close().await;
    drop(p.host.take());
    let logs = logs(p.folder.path());
    for (name, log) in &logs {
        for it in SECRETS {
            assert!(!log.contains(it), "{agent}: {it} in {name}");
        }
    }
}

#[tokio::test]
async fn an_answer_names_its_sources_with_claude_code() {
    an_answer_with_its_sources("claude").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_codex() {
    an_answer_with_its_sources("codex").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_antigravity() {
    an_answer_with_its_sources("antigravity").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_grok_build() {
    an_answer_with_its_sources("grok").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_omp() {
    an_answer_with_its_sources("omp").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_devin() {
    an_answer_with_its_sources("devin").await;
}

#[tokio::test]
async fn an_answer_names_its_sources_with_opencode() {
    an_answer_with_its_sources("opencode").await;
}

/// The person asks for a site here, not for what stands on others.
#[tokio::test]
async fn a_page_of_this_computer_is_no_source_and_an_answer_without_a_mark_names_none() {
    let mut p = Place::of("claude").await;
    let mut talk = p.says("Build it").await;
    for address in ["http://localhost:3000/", "http://192.168.1.4/printer"] {
        let seen = Seen { address: address.into(), status: Some(200), print: Print::of(FERRY), ..Seen::default() };
        let heard = p.reads(&talk, &seen, FERRY).await;
        assert!(!heard.contains("source s"), "{heard}");
    }
    assert_eq!(p.answers(&talk, "It stands [s1].").await, None);
    p.w.say(talk.thing, "And the ferry?").await;
    talk.begins().await;
    p.reads(&talk, &site()[0], FERRY).await;
    let read = p.answers(&talk, "It costs 4 euros [s9].").await.unwrap();
    assert_eq!((read.named.len(), read.pages.len()), (0, 1), "one that nobody knows is none");
}

/// What the program of an agent looks up by itself Nova did not see, and says so.
#[tokio::test]
async fn what_an_agent_looked_up_past_nova_stands_apart() {
    let mut p = Place::of("codex").await;
    let talk = p.says("What does the ferry cost?").await;
    let target = "https://sea.example/a?token=only-for-this-boat".to_owned();
    let call = Call { tool: Tool::Web, target, state: CallState::Done, ..Call::default() };
    talk.p.tell(Event::Call { part: "c".into(), call }).await;
    p.reads(&talk, &site()[0], FERRY).await;
    let read = p.answers(&talk, "4 euros [s1].").await.unwrap();
    assert_eq!((read.own.many, &*read.own.what), (1, &["https://sea.example/a".to_owned()][..]));
    assert_eq!(read.counts(), [1, 0]);
}

/// A helper numbers what it reads by itself. Whoever gets its words has the same pages behind them.
#[tokio::test]
async fn what_a_helper_read_is_known_by_the_number_that_its_session_has_for_it() {
    let mut p = Place::of("claude").await;
    let mut boss = p.says("What does the ferry cost?").await;
    let [first, copy, other, gone, _] = site();
    p.reads(&boss, &other, OTHER).await;
    p.does(&boss, json!({"start": {"words": "Look at the harbour. Not at [s1].", "name": "Harbour"}})).await;
    let from =
        |w: &Window| w.things.values().find(|it| it.from == Some(boss.thing) && it.name == "Harbour").map(|it| it.id);
    p.w.until("the helper", |w| from(w).is_some()).await;
    let helper = from(&p.w).unwrap();
    let helper = p.talk(helper).await;
    // It was told of one page, so that is its first one.
    p.reads(&helper, &first, FERRY).await;
    p.reads(&helper, &copy, FERRY).await;
    p.reads(&helper, &gone, GONE).await;
    assert_eq!(p.answers(&boss, "I had it looked up.").await.unwrap().named, [0u32; 0]);
    p.answers(&helper, "It costs 4 euros [s2], and they say 6 there [s2 vs s1].").await;
    boss.begins().await;
    assert!(boss.heard.contains("4 euros [s2], and they say 6 there [s2 vs s1]"), "{}", boss.heard);
    let read = p.answers(&boss, "4 euros [s2].").await.unwrap();
    assert_eq!(read.page(2).unwrap().address, first.address);
    assert_eq!((read.counts(), read.against.clone(), read.sources().len()), ([3, 1], vec![[1, 2]], 2));
    // Another session that reads this one has numbers of its own.
    let third = p.says("And what did the other one find?").await;
    let sea = Seen { address: "https://sea.example/".into(), status: Some(200), ..Seen::default() };
    p.reads(&third, &sea, "The sea").await;
    let talk = p.does(&third, json!({"read": {"what": short(boss.thing.0)}})).await;
    assert!(talk.contains("4 euros [s3]."), "{talk}");
    let read = p.answers(&third, "4 euros [s3].").await.unwrap();
    assert_eq!(read.page(3).unwrap().address, first.address);
}

/// It belongs to its session, and goes with it.
#[tokio::test]
async fn what_was_read_is_there_after_a_new_start_and_goes_with_its_session() {
    let mut p = Place::of("claude").await;
    let mut talk = p.says("What does the ferry cost?").await;
    p.reads(&talk, &site()[0], FERRY).await;
    p.answers(&talk, "4 euros [s1].").await;
    p.w.say(talk.thing, "Are you sure?").await;
    talk.begins().await;
    let read = p.answers(&talk, "Yes [s1].").await.unwrap();
    assert_eq!((read.counts(), read.before.clone(), read.named), ([0, 0], vec![1], vec![1]), "read for the one before");
    let kept = || {
        let db = rusqlite::Connection::open(p.folder.path().join("nova.db")).unwrap();
        let count = "SELECT (SELECT count(*) FROM kept WHERE kind = 'sources') + (SELECT count(*) FROM sources)";
        db.query_row(count, [], |row| row.get::<_, u32>(0)).unwrap()
    };
    assert_eq!(kept(), 2, "the page, and what is known of all of them");
    p.w.ok(Act::Delete { id: talk.thing }).await;
    assert_eq!(kept(), 0);
}

const ALL: [&str; 7] = ["claude", "codex", "antigravity", "grok", "omp", "devin", "opencode"];

/// Whether the answer says under itself where it comes from.
fn stands(read: Option<&Read>) -> bool {
    read.is_some_and(|it| it.stands)
}

impl Place {
    async fn step(&self, talk: &Talk, tool: Tool, target: &str, state: CallState) {
        let changes = (tool == Tool::Write && state == CallState::Done).then(Changes::default);
        let call = Call { tool, target: target.into(), state, changes, ..Call::default() };
        talk.p.tell(Event::Call { part: uuid::Uuid::now_v7().to_string(), call }).await;
    }

    /// It wrote this file. `out` is what the step shows of it: the lines it gave, and those it took.
    async fn writes(&self, talk: &Talk, target: &str, out: &str) {
        let changes = Some(Changes { files: 1, ..Changes::default() });
        let (target, out) = (target.into(), out.into());
        let call = Call { tool: Tool::Write, target, out, changes, state: CallState::Done, ..Call::default() };
        talk.p.tell(Event::Call { part: uuid::Uuid::now_v7().to_string(), call }).await;
    }

    /// The person says something more, and this is what comes of it.
    async fn asks(&mut self, talk: &mut Talk, words: &str) {
        self.w.say(talk.thing, words).await;
        talk.begins().await;
    }
}

/// What was done decides, and never the words: nobody told the agent to name a page, and no answer here does.
#[tokio::test]
async fn an_answer_says_where_it_comes_from_after_a_look_at_the_web_and_never_after_work_on_code() {
    use CallState::{Done, Failed};
    for agent in ALL {
        let mut p = Place::of(agent).await;
        let [ferry, copy, other, gone, _] = site();
        let mut talk = p.says("How long is an hour?").await;
        assert!(!stands(p.answers(&talk, "Sixty minutes.").await.as_ref()), "{agent}: from what it knows");

        p.asks(&mut talk, "What does the ferry cost?").await;
        p.reads(&talk, &ferry, FERRY).await;
        assert!(stands(p.answers(&talk, "4 euros.").await.as_ref()), "{agent}: a page that Nova read");

        p.asks(&mut talk, "And the bus?").await;
        p.step(&talk, Tool::Web, "bus harbour price", Done).await;
        p.step(&talk, Tool::Web, "https://bus.example/prices", Done).await;
        assert!(stands(p.answers(&talk, "2 euros.").await.as_ref()), "{agent}: looked up with its own tool");

        p.asks(&mut talk, "Compare all lines.").await;
        for seen in [&ferry, &copy, &other, &gone] {
            p.reads(&talk, seen, FERRY).await;
        }
        p.step(&talk, Tool::Write, "lines.md", Failed).await;
        assert!(stands(p.answers(&talk, "There are two.").await.as_ref()), "{agent}: a change that failed is none");

        p.asks(&mut talk, "Build the page of the shop.").await;
        p.step(&talk, Tool::Write, "index.html", Done).await;
        p.step(&talk, Tool::Web, "http://localhost:3000/", Done).await;
        p.step(&talk, Tool::Web, "http://192.168.1.4/", Done).await;
        assert!(!stands(p.answers(&talk, "It stands.").await.as_ref()), "{agent}: its own page");

        p.asks(&mut talk, "Look at it once more.").await;
        p.step(&talk, Tool::Web, "http://localhost:3000/", Done).await;
        p.step(&talk, Tool::Web, "http://192.168.1.4/", Done).await;
        assert!(!stands(p.answers(&talk, "All is well.").await.as_ref()), "{agent}: its own page, and no change");

        p.asks(&mut talk, "Use the newest way to pay.").await;
        p.reads(&talk, &ferry, FERRY).await;
        p.step(&talk, Tool::Web, "https://pay.example/docs", Done).await;
        p.step(&talk, Tool::Write, "src/pay.rs", Done).await;
        p.reads(&talk, &other, OTHER).await;
        assert!(!stands(p.answers(&talk, "It pays [s1].").await.as_ref()), "{agent}: work on code that read much");

        p.asks(&mut talk, "Is my order on its way?").await;
        p.reads(&talk, &Seen { signed: true, ..other.clone() }, "Your orders").await;
        assert!(!stands(p.answers(&talk, "It comes on Friday.").await.as_ref()), "{agent}: an errand of the person");

        p.asks(&mut talk, "Is the old page still there?").await;
        p.reads(&talk, &Seen { address: "https://town.example/older".into(), ..gone.clone() }, GONE).await;
        assert!(!stands(p.answers(&talk, "No.").await.as_ref()), "{agent}: there was no page");
    }
}

/// Thorough research often ends with a file, and there the line is worth most. A new document is no work on code. A file that
/// was there before and one of code are, whoever wrote it and however the program tells of it.
#[tokio::test]
async fn a_new_document_is_no_work_on_code_and_a_changed_file_is() {
    for agent in ALL {
        let mut p = Place::of(agent).await;
        let shop = p.folder.path().join("shop");
        std::fs::write(shop.join("old.md"), "Old").unwrap();
        let mut talk = p.says("Is this known?").await;
        p.answers(&talk, "I do not know.").await;
        let long = "+A line of the report\n".repeat(150) + "@@ And more";
        let cases: [(&[[&str; 2]], bool); 13] = [
            (&[["report.md", "+One\n+Two"]], true),
            (&[["ferries.docx", "+One"], ["ferries.pdf", "+One"], ["Notes of May.txt", &long]], true),
            (&[["page.html", "+<p>One</p>"]], true),
            (&[["first.md", "+One"], ["first.md", "@@ Line 1\n-One\n+Two"]], true),
            (&[["2 files", "@@ a.md\n+One\n@@ b.md\n+Two"]], true),
            (&[["report.md", "@@ Line 1\n One\n+Three"]], false),
            (&[["third.md", "@@ Line 1\n-One\n+Two"], ["third.md", "+One"]], false),
            (&[["old.md", "+New"]], false),
            (&[["page2.html", "+<p>One</p>"], ["page.js", "+go()"]], false),
            (&[["src/pay.rs", "+fn pay() {}"]], false),
            (&[["requirements.txt", "+pay"]], false),
            (&[["Makefile", "+all:"]], false),
            (&[["2 files", "@@ c.md\n+One\n@@ src/pay.rs\n+Two"]], false),
        ];
        for (files, stood) in cases {
            p.asks(&mut talk, "Look it up and write it down.").await;
            p.step(&talk, Tool::Web, "https://sea.example/a", CallState::Done).await;
            for [target, out] in files {
                p.writes(&talk, target, out).await;
            }
            let read = p.answers(&talk, "It lies there.").await;
            assert!(read.is_some() && stands(read.as_ref()) == stood, "{agent}: {files:?} {read:?}");
        }
    }
}

/// A change stays one however much was done after it, and one by a command is one too.
#[tokio::test]
async fn a_change_long_ago_in_the_turn_and_one_by_a_command_are_work_on_code() {
    let mut p = Place::of("claude").await;
    let shop = p.folder.path().join("shop");
    let git = |all: &[&str]| {
        assert!(std::process::Command::new("git").args(all).current_dir(&shop).status().unwrap().success())
    };
    git(&["init", "-q"]);
    let talk = p.says("Is this known?").await;
    p.step(&talk, Tool::Web, "https://docs.example/a", CallState::Done).await;
    p.step(&talk, Tool::Run, "cargo test", CallState::Done).await;
    assert!(stands(p.answers(&talk, "It is.").await.as_ref()), "nothing changed");

    let talk = p.says("Mend it.").await;
    p.step(&talk, Tool::Write, "a.rs", CallState::Done).await;
    for n in 0..520 {
        talk.p.words(&format!("w{n}"), "I look further.").await;
    }
    p.step(&talk, Tool::Web, "https://docs.example/a", CallState::Done).await;
    let read = p.answers(&talk, "Done.").await;
    assert!(read.is_some() && !stands(read.as_ref()), "{read:?}");

    // As for a step that says what it wrote: a new document is none, a longer one is, and so is a program.
    for (file, text, stood) in [("list.txt", "one\n", true), ("list.txt", "one\ntwo\n", false), ("a.sh", "ls\n", false)]
    {
        let mut talk = p.says("Make a list of the harbours.").await;
        p.reads(&talk, &site()[0], FERRY).await;
        p.step(&talk, Tool::Run, "harbours", CallState::Running).await;
        std::fs::write(shop.join(file), text).unwrap();
        p.step(&talk, Tool::Run, "harbours", CallState::Done).await;
        let read = p.answers(&talk, "It lies there.").await;
        assert!(read.is_some() && stands(read.as_ref()) == stood, "{file} {text}: {read:?}");
        // The next answer looks at its own turn alone.
        p.asks(&mut talk, "And how many are there?").await;
        p.step(&talk, Tool::Web, "https://sea.example/a", CallState::Done).await;
        assert!(stands(p.answers(&talk, "Two.").await.as_ref()), "{file}");
    }
}

/// What helpers did for the answer counts as if its own agent had done it, also when they are of its own program.
#[tokio::test]
async fn what_helpers_looked_up_and_changed_counts_for_the_answer() {
    for changes in [false, true] {
        let mut p = Place::of("claude").await;
        let mut boss = p.says("What does the ferry cost?").await;
        p.does(&boss, json!({"start": {"words": "Look at the harbour.", "name": "Harbour"}})).await;
        let from = |w: &Window| w.things.values().find(|it| it.from == Some(boss.thing)).map(|it| it.id);
        p.w.until("the helper", |w| from(w).is_some()).await;
        let helper = from(&p.w).unwrap();
        let helper = p.talk(helper).await;
        p.reads(&helper, &site()[0], FERRY).await;
        p.step(&helper, Tool::Web, "https://sea.example/a", CallState::Done).await;
        if changes {
            p.step(&helper, Tool::Write, "a.rs", CallState::Done).await;
        }
        assert!(!stands(p.answers(&boss, "I have it looked up.").await.as_ref()), "nothing came yet");
        p.answers(&helper, "It costs 4 euros.").await;
        boss.begins().await;
        let read = p.answers(&boss, "4 euros.").await.unwrap();
        assert_eq!(
            (read.stands, read.counts(), &*read.own.what),
            (!changes, [1, 0], &["https://sea.example/a".into()][..])
        );

        p.asks(&mut boss, "Thanks. How long is an hour?").await;
        assert_eq!(p.answers(&boss, "Sixty minutes.").await, None, "that was for the question before");
    }

    let mut p = Place::of("claude").await;
    let talk = p.says("What does the ferry cost?").await;
    let call = |tool, target: &str, state| Call { tool, target: target.into(), state, ..Call::default() };
    let order = |state| Event::Call { part: "h".into(), call: call(Tool::Agent, "Harbour: look there", state) };
    talk.p.tell(order(CallState::Running)).await;
    for state in [CallState::Running, CallState::Done] {
        let step = Event::Call { part: "w".into(), call: call(Tool::Web, "https://sea.example/a", state) };
        talk.p.tell(Event::Helper { part: "h".into(), event: Box::new(step) }).await;
    }
    talk.p.tell(order(CallState::Done)).await;
    let read = p.answers(&talk, "4 euros.").await.unwrap();
    assert_eq!((read.stands, &*read.own.what), (true, &["https://sea.example/a".into()][..]));
}

/// It costs an agent no word: neither what it is told at its start nor what it hears with a page speaks of it.
#[test]
fn no_agent_is_told_to_name_what_it_read() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut all: Vec<_> = ["nova-host/src", "nova-mcp/src"]
        .iter()
        .flat_map(|it| std::fs::read_dir(folder.join(it)).unwrap().flatten())
        .map(|it| it.path())
        .filter(|it| it.extension().is_some_and(|it| it == "md" || it == "json"))
        .collect();
    all.push(folder.join("nova-host/src/routines/routine.md"));
    assert!(all.len() > 8, "{all:?}");
    for file in all {
        let text = std::fs::read_to_string(&file).unwrap().to_lowercase();
        for word in ["[s1", "your source", "its source", "cite", "where you read", "where you have it from"] {
            assert!(!text.contains(word), "{word} in {}", file.display());
        }
    }
}
