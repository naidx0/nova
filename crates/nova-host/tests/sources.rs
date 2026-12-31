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
    let heard = p.reads(&talk, &first, FERRY).await;
    assert!(heard.contains("source s1, of 2026-05-14"), "{agent}: {heard}");
    assert!(heard.contains("[s1 vs s"), "how to write it is said with the first one: {heard}");
    let heard = p.reads(&talk, &copy, FERRY).await;
    assert!(heard.contains("same text as source s1") && !heard.contains(" vs "), "{agent}: {heard}");
    let heard = p.reads(&talk, &other, OTHER).await;
    assert!(heard.contains("source s3, of 2026-09-02"), "a price is another: {heard}");
    let heard = p.reads(&talk, &gone, GONE).await;
    assert!(heard.contains("s4 is no source. Not there (404)"), "{agent}: {heard}");
    let heard = p.reads(&talk, &closed, "Sign in to go on").await;
    assert!(heard.contains("s5 is no source. Needs a sign-in"), "{agent}: {heard}");

    let all = p.does(&talk, json!({"read": {"what": "sources"}})).await;
    for it in [
        "s1 2026-05-14",
        "s2 same text as s1",
        "s3 2026-09-02",
        "s4 no source, Not there (404)",
        "s5 no source, Needs a sign-in",
    ] {
        assert!(all.contains(it), "{it} in {all}");
    }
    assert!(!all.contains("only-for-this-boat"), "{all}");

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
    // The step says it too, and not that all went well.
    let no = p.w.all(talk.thing).filter_map(|it| match &it.body {
        Body::Did(it) => it.no.clone(),
        _ => None,
    });
    assert_eq!(no.collect::<Vec<_>>(), ["Not there", "Needs a sign-in"], "{agent}");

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
