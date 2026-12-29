//! Models that run on this computer, from nothing to one that works. Whatever runs them here only pretends, at a port of its
//! own: no test starts one of the real programs, or asks one that the person has open.
#![allow(clippy::unwrap_used)]

use crate::house;

use house::*;
use nova_host::{
    Limits, Options, Places, PretendKeys, Room, Within, pretend_agents,
    pretend_local::{Model, Speaks, State, Town},
};
use nova_model::{
    local::{DoLocal, Local, LocalIs, Secret, Step},
    rooms::{May, See},
    *,
};
use serde_json::json;
use std::{fs, sync::Arc, time::Duration};
use tokio::time::{sleep, timeout};

const GB: u64 = 1_000_000_000;
const SMALL: &str = "ollama/mimo-v2.6:9b";
const MADE: &str = "ollama/mimo-v2.6-nova:9b";
/// Nobody listens there.
const NOWHERE: &str = "http://127.0.0.1:9";

struct Home {
    folder: tempfile::TempDir,
    town: Town,
    places: Places,
    host: Option<Within>,
}

impl Drop for Home {
    fn drop(&mut self) {
        self.host = None;
    }
}

fn shop() -> Vec<Model> {
    vec![Model::new("mimo-v2.6:9b", 7 * GB), Model::new("gemma4:12b", 8 * GB)]
}

impl Home {
    /// A Mac with 24 GB, Ollama with these models, and an agent that works with them.
    fn new(here: Vec<Model>) -> Self {
        let town = Town::new(Speaks::Ollama);
        town.now(|it| (it.here, it.shop) = (here, shop()));
        Self::with(town)
    }

    fn with(town: Town) -> Self {
        let places = Places {
            ollama: town.url,
            studio: NOWHERE,
            llama: &[],
            room: || Room { card: None, all: 24 << 30 },
            free: || None,
            has_ollama: || false,
            pause: Duration::from_millis(50),
            news: Duration::from_millis(500),
        };
        let folder = tempfile::tempdir().unwrap();
        let far = json!({"name": "far", "efforts": ["low"]});
        let it = Self { folder, town, places, host: None };
        it.agent(&json!({"name": "made", "label": "Made", "version": "1", "signed_in": true, "local": true,
            "models": [far, "ollama/huge:cloud"]}));
        it
    }

    fn agent(&self, is: &serde_json::Value) {
        fs::write(self.folder.path().join("agents.json"), json!([is]).to_string()).unwrap();
    }

    async fn opens(&mut self) -> Seat {
        self.host = None;
        let folder = self.folder.path().to_owned();
        let options = Options {
            name: "The computer".into(),
            agents: pretend_agents(&folder),
            limits: Limits { local: Some(self.places), ..Limits::default() },
            tools: None,
            outside: vec![],
            keys: Some(Arc::new(PretendKeys { folder: folder.clone(), all: Default::default() })),
            folder: folder.clone(),
        };
        self.host = Some(Within::new(options, None));
        let mut seat = here(&folder).await;
        // As a window does: how its agents are, and then the models.
        seat.up(&Up::Get { id: 2, get: Get::Agents });
        let said = |it: &Down| {
            matches!(it, Down::Got { id: 2, got: Ok(Got::Agents(all)) }
                if all.iter().any(|it| it.name == "made" && it.version.as_deref() != Some("")))
        };
        while !said(&seat.hear().await.unwrap()) {}
        seat.up(&Up::Get { id: 1, get: Get::Local });
        seat
    }

    /// A session in a folder of its own.
    async fn session(&self, seat: &mut Seat) -> ThingId {
        let (space, thread) = (WorkspaceId::new(), ThingId::new());
        let path = Some(self.folder.path().display().to_string());
        seat.does(Act::MakeWorkspace { id: space, name: "One".into(), folder: path }).await;
        seat.does(Act::Make { id: thread, workspace: space, kind: Kind::Thread { pick: None }, name: None }).await;
        seat.open(thread);
        thread
    }

    fn log(&self) -> String {
        fs::read_to_string(self.folder.path().join("pretend.log")).unwrap_or_default()
    }
}

fn last(seat: &Seat) -> Option<&Local> {
    seat.heard.iter().rev().find_map(|it| if let Down::Local(it) = it { Some(it) } else { None })
}

/// What it says of them once that is so.
async fn until(seat: &mut Seat, what: &str, is: impl Fn(&Local) -> bool) -> Local {
    let waits = async {
        while !last(seat).is_some_and(&is) {
            seat.hear().await.unwrap();
        }
    };
    let done = timeout(LONG_ENOUGH, waits).await.is_ok();
    assert!(done, "never {what}: {:#?}", last(seat));
    last(seat).unwrap().clone()
}

async fn done(seat: &mut Seat, id: &str) -> Local {
    until(seat, "done", |it| it.goes.is_none() && it.here.iter().any(|one| one.id == id && one.is == LocalIs::Ready))
        .await
}

fn act(does: DoLocal) -> Act {
    Act::Local(does)
}

async fn models(seat: &mut Seat) -> Vec<(String, bool)> {
    seat.up(&Up::Get { id: 7, get: Get::Agents });
    loop {
        if let Down::Got { id: 7, got: Ok(Got::Agents(all)) } = seat.hear().await.unwrap()
            && let Some(it) = all.iter().find(|it| it.name == "made" && it.version.as_deref() == Some("1"))
        {
            return it.models.iter().map(|it| (it.id.clone(), it.here.is_some())).collect();
        }
    }
}

fn pick(model: &str) -> Option<Pick> {
    Some(Pick { agent: "made".into(), model: Some(model.into()), effort: None })
}

fn says(thing: ThingId, text: &str, model: &str) -> Act {
    let how = How::Next;
    Act::Say { thing, item: ItemId::new(), text: text.into(), files: vec![], pick: pick(model), how }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn from_nothing_to_a_model_that_works_with_one_press() {
    let mut home = Home::new(vec![]);
    let mut w = home.opens().await;
    let it = until(&mut w, "looked", |it| !it.looks && !it.offers.is_empty()).await;
    assert_eq!((it.memory, it.most), (24 << 30, 16 << 30), "8 GB stay free");
    assert_eq!((it.missing.len(), it.here.len()), (0, 0));
    let offers: Vec<_> = it.offers.iter().map(|it| (&*it.id, it.size > 6 * GB, it.keeps)).collect();
    assert_eq!(offers, [(SMALL, true, 65_536), ("ollama/gemma4:12b", true, 65_536)]);
    assert_eq!(home.town.asked("/api/pull").len(), 0, "nothing comes without a press");
    assert_eq!(models(&mut w).await, [("far".into(), false)], "one of the cloud is none of this computer");

    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    let it = done(&mut w, MADE).await;
    let row = &it.here[0];
    assert_eq!((it.here.len(), &*row.label, &*row.by), (1, "MiMo 2.6 9B", "Ollama"), "one row for both names");
    assert_eq!((row.keeps, row.takes, row.slow), (65_536, 7 * GB + 65_536_000, false), "as Ollama says that it runs");
    assert_eq!(row.holds, row.takes);
    assert_eq!(it.offers.len(), 0, "there is one now");
    let made = &home.town.asked("/api/create")[0];
    assert_eq!((&made["from"], &made["parameters"]["num_ctx"]), (&"mimo-v2.6:9b".into(), &65_536.into()));

    // It said how far it is on the way, and the numbers only grew.
    let goes: Vec<_> =
        w.heard.iter().filter_map(|it| if let Down::Local(it) = it { it.goes.clone() } else { None }).collect();
    assert!(goes.iter().all(|it| it.label == "MiMo 2.6 9B" && it.no.is_empty()), "{goes:?}");
    assert!(
        goes.windows(2).all(|two| two[0].done <= two[1].done && two[0].step as u8 <= two[1].step as u8),
        "{goes:?}"
    );

    assert_eq!(models(&mut w).await, [(MADE.into(), true), ("far".into(), false)]);
    let thread = home.session(&mut w).await;
    w.does(says(thread, "hello", MADE)).await;
    w.until_over().await;
    assert!(home.log().contains(&format!("here {} no key 65536", home.town.url)), "{}", home.log());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_goes_on_by_itself_once_the_missing_programs_are_there() {
    let mut home = Home::new(vec![]);
    home.town.now(|it| it.closed = true);
    home.places.has_ollama = || true;
    home.agent(&json!({"name": "made", "label": "Made", "local": true, "models": []}));
    let mut w = home.opens().await;
    let it = until(&mut w, "looked", |it| !it.looks && !it.missing.is_empty()).await;
    let missing: Vec<_> = it.missing.iter().map(|it| (&*it.name, &*it.agent, it.there)).collect();
    assert_eq!(missing, [("Ollama", "", true), ("Made", "made", false)]);
    assert_eq!(it.missing[0].page, "https://ollama.com/download");
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    until(&mut w, "waits", |it| it.goes.as_ref().is_some_and(|it| it.step == Step::Programs)).await;

    // Nobody is signed in to it, and nobody has to be.
    let there =
        json!({"name": "made", "label": "Made", "version": "1", "signed_in": false, "local": true, "models": []});
    home.agent(&there);
    assert_eq!(models(&mut w).await, []);
    until(&mut w, "one of them came", |it| it.missing.len() == 1).await;
    sleep(Duration::from_millis(300)).await;
    let goes = last(&w).unwrap().goes.clone().unwrap();
    assert_eq!((goes.step, &*goes.no), (Step::Programs, ""), "to wait is no fault");
    home.town.now(|it| it.closed = false);
    done(&mut w, MADE).await;
    assert_eq!(models(&mut w).await, [(MADE.into(), true)]);
    let said = w.heard.iter().rev().find_map(|it| match it {
        Down::Got { id: 7, got: Ok(Got::Agents(all)) } => all.iter().find(|it| it.name == "made")?.signed_in,
        _ => None,
    });
    assert_eq!(said, Some(true));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_that_breaks_goes_on_from_there_and_one_that_is_stopped_too() {
    let mut home = Home::new(vec![]);
    home.town.now(|it| it.cuts = vec![20, 40]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.offers.is_empty()).await;
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    done(&mut w, MADE).await;
    assert_eq!(home.town.asked("/api/pull").len(), 3, "by itself");

    // The other one is stopped in the middle, and by another window.
    let other = "ollama/gemma4:12b";
    w.does(act(DoLocal::Delete(MADE.into()))).await;
    until(&mut w, "offered again", |it| it.offers.iter().any(|it| it.id == other)).await;
    home.town.now(|it| it.pace = Duration::from_millis(30));
    w.does(act(DoLocal::SetUp(other.into()))).await;
    until(&mut w, "on its way", |it| it.goes.as_ref().is_some_and(|it| it.done > GB)).await;
    let mut second = here(home.folder.path()).await;
    second.up(&Up::Get { id: 1, get: Get::Local });
    let seen = until(&mut second, "there as well", |it| it.goes.is_some()).await;
    assert_eq!(seen.goes.unwrap().id, other);
    let no = second.act(act(DoLocal::SetUp(SMALL.into()))).await;
    assert!(matches!(&no, Outcome::No(it) if it.code == NoCode::Late), "one at a time: {no:?}");
    assert_eq!(second.act(act(DoLocal::SetUp(other.into()))).await, Outcome::Ok, "the same press twice");
    second.does(act(DoLocal::Stop)).await;
    until(&mut w, "stopped", |it| it.goes.is_none()).await;
    let part = |home: &Home| home.town.now(|it| it.parts["gemma4:12b"]);
    sleep(Duration::from_millis(150)).await;
    let had = part(&home);
    sleep(Duration::from_millis(300)).await;
    assert_eq!(part(&home), had, "the line is closed, so nothing more comes");
    assert!(had > 0 && had < 8 * GB);
    home.town.now(|it| it.pace = Duration::from_millis(1));
    w.does(act(DoLocal::SetUp(other.into()))).await;
    done(&mut w, "ollama/gemma4-nova:12b").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_download_goes_on_after_nova_was_closed() {
    let mut home = Home::new(vec![]);
    home.town.now(|it| it.pace = Duration::from_millis(30));
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.offers.is_empty()).await;
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    until(&mut w, "on its way", |it| it.goes.as_ref().is_some_and(|it| it.done > GB)).await;
    home.host = None;
    home.town.now(|it| it.pace = Duration::from_millis(1));
    let mut w = home.opens().await;
    done(&mut w, MADE).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_stops_it_is_one_sentence_and_the_next_press_goes_on() {
    let mut home = Home::new(vec![]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.offers.is_empty()).await;
    for (state, words) in [
        ((vec![], Some("write /models/blobs/1: no space left on device")), "The disk is too full. It takes 7 GB."),
        ((vec![], Some("pull model manifest: file does not exist")), "Ollama does not have this model any more."),
        ((vec![10, 10, 10, 10], None), "The download broke off. It goes on from there when you try again."),
    ] {
        home.town.now(|it: &mut State| (it.cuts, it.fails) = (state.0, state.1.map(Into::into)));
        w.does(act(DoLocal::SetUp(SMALL.into()))).await;
        until(&mut w, words, |it| it.goes.as_ref().is_some_and(|it| it.no == words)).await;
    }
    home.town.now(|it| it.cuts.clear());
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    done(&mut w, MADE).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_disk_without_room_says_so_before_it_is_full() {
    let mut home = Home::new(vec![]);
    home.places.free = || Some(3_000_000_000);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.offers.is_empty()).await;
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    let it = until(&mut w, "too full", |it| it.goes.as_ref().is_some_and(|it| !it.no.is_empty())).await;
    assert_eq!(it.goes.unwrap().no, "The disk is too full. It takes 7 GB.");
    assert!(home.town.now(|it| it.parts.values().sum::<u64>()) < GB, "it did not go on");
    // Most of it is there from before, so the rest fits.
    home.town.now(|it| _ = it.parts.insert("mimo-v2.6:9b".into(), 6 * GB));
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    done(&mut w, MADE).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_is_there_already_is_tried_and_what_cannot_do_it_says_why() {
    let model = |name: &str, change: fn(&mut Model)| {
        let mut it = Model::new(name, 5 * GB);
        change(&mut it);
        it
    };
    let mut home = Home::new(vec![
        model("one:9b", |_| {}),
        model("mute:9b", |it| it.tools = false),
        model("words:1b", |it| it.embeds = true),
        model("far:cloud", |it| it.cloud = true),
        model("short:1b", |it| it.can = 8_192),
        model("huge:120b", |it| it.size = 60 * GB),
        model("own:9b", |it| it.keeps = 100_000),
    ]);
    let mut w = home.opens().await;
    let it = until(&mut w, "looked", |it| !it.here.is_empty()).await;
    let is: Vec<_> = it.here.iter().map(|it| (&*it.label, it.is.clone())).collect();
    let no = |words: &str| LocalIs::No(words.into());
    assert_eq!(
        is,
        [
            ("mute:9b", LocalIs::Untried),
            ("one:9b", LocalIs::Untried),
            ("own:9b", LocalIs::Untried),
            ("huge:120b", no("It is too large for this computer.")),
            ("short:1b", no("It keeps too little in mind for a task.")),
        ]
    );

    w.does(act(DoLocal::SetUp("ollama/mute:9b".into()))).await;
    let row = |it: &Local, label: &str| it.here.iter().find(|it| it.label == label).unwrap().is.clone();
    let said = until(&mut w, "tried", |it| matches!(row(it, "mute:9b"), LocalIs::No(_)) && it.goes.is_none()).await;
    assert_eq!(row(&said, "mute:9b"), no("It cannot use tools."));

    // The person gave this one enough themselves, so it gets no second name.
    w.does(act(DoLocal::SetUp("ollama/own:9b".into()))).await;
    let it = done(&mut w, "ollama/own:9b").await;
    assert_eq!(it.here[0].keeps, 100_000);
    assert_eq!(home.town.asked("/api/pull").len(), 0);
    assert!(home.town.asked("/api/create").iter().all(|it| it["from"] != "own:9b"));
}

/// Ollama takes a word that it does not know in silence, and the model forgets without one.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_what_really_runs_counts_and_not_what_was_asked_for() {
    let mut home = Home::new(vec![Model::new("one:9b", 5 * GB)]);
    home.town.now(|it| (it.stubborn, it.beside) = (Some(4_096), 0));
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.here.is_empty()).await;
    w.does(act(DoLocal::SetUp("ollama/one:9b".into()))).await;
    let it = until(&mut w, "tried", |it| it.goes.is_none() && it.here[0].is != LocalIs::Untried).await;
    assert_eq!(it.here[0].is, LocalIs::No("It keeps too little in mind for a task.".into()));

    home.town.now(|it| (it.stubborn, it.beside, it.loaded) = (None, 30, vec![]));
    w.does(act(DoLocal::SetUp(it.here[0].id.clone()))).await;
    let it = done(&mut w, "ollama/one-nova:9b").await;
    assert!(it.here[0].slow, "part of it runs on the processor");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_is_in_memory_at_a_time_and_goes_with_a_press() {
    let mut home =
        Home::new(vec![Model::new("one:9b", 9 * GB), Model::new("two:9b", 9 * GB), Model::new("theirs:9b", 9 * GB)]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| it.here.len() == 3).await;
    let loaded = |home: &Home| home.town.now(|it| it.loaded.iter().map(|it| it.0.clone()).collect::<Vec<_>>());
    for (id, made) in [("ollama/one:9b", "ollama/one-nova:9b"), ("ollama/two:9b", "ollama/two-nova:9b")] {
        w.does(act(DoLocal::SetUp(id.into()))).await;
        done(&mut w, made).await;
    }
    assert_eq!(loaded(&home), ["two-nova:9b"], "the first one went for it");

    let thread = home.session(&mut w).await;
    w.does(says(thread, "hello", "ollama/one-nova:9b")).await;
    w.until_over().await;
    assert_eq!(loaded(&home), [""; 0], "it goes before the next begins");

    // The person has another one open. That is theirs, and there is no room beside it.
    home.town.now(|it| it.loaded = vec![("theirs:9b".into(), 4_096)]);
    let thread = home.session(&mut w).await;
    w.does(says(thread, "hello", "ollama/one-nova:9b")).await;
    w.until("the reason", |w| w.all().contains("theirs:9b is still in memory. Let go of it first.")).await;
    assert_eq!(loaded(&home), ["theirs:9b"]);
    w.up(&Up::Get { id: 1, get: Get::Local });
    until(&mut w, "seen", |it| it.here.iter().any(|it| it.holds > 0 && it.label == "theirs:9b")).await;
    w.does(act(DoLocal::LetGo("ollama/theirs:9b".into()))).await;
    until(&mut w, "gone", |it| it.here.iter().all(|it| it.holds == 0)).await;
    assert_eq!(loaded(&home), [""; 0]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn to_delete_it_takes_both_names_and_the_choice() {
    let mut home = Home::new(vec![Model::new("one:9b", 5 * GB)]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.here.is_empty()).await;
    w.does(act(DoLocal::SetUp("ollama/one:9b".into()))).await;
    done(&mut w, "ollama/one-nova:9b").await;
    assert_eq!(models(&mut w).await.len(), 2);
    w.does(act(DoLocal::Delete("ollama/one-nova:9b".into()))).await;
    until(&mut w, "gone", |it| it.here.is_empty()).await;
    let gone = home.town.asked("/api/delete");
    let gone: Vec<_> = gone.iter().map(|it| it["model"].as_str().unwrap()).collect();
    assert_eq!(gone, ["one-nova:9b", "one:9b"], "as long as the first is there the files stay");
    assert_eq!(models(&mut w).await, [("far".into(), false)]);
    assert!(matches!(w.act(act(DoLocal::Delete("ollama/one-nova:9b".into()))).await, Outcome::No(_)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lm_studio_and_llama_cpp_work_without_ollama() {
    let (studio, llama) = (Town::new(Speaks::Studio), Town::new(Speaks::Llama));
    studio.now(|it| it.here = vec![Model::new("maker/one", 5 * GB), Model { tools: false, ..Model::new("mute", GB) }]);
    llama.now(|it| it.here = vec![Model { keeps: 40_000, ..Model::new("three.gguf", 5 * GB) }]);
    let mut home = Home::new(vec![]);
    home.places.ollama = NOWHERE;
    home.places.studio = studio.url;
    home.places.llama = vec![NOWHERE, llama.url].leak();
    let mut w = home.opens().await;
    let it = until(&mut w, "looked", |it| it.here.len() == 3).await;
    assert_eq!(it.missing.len(), 0, "nobody needs Ollama then: {:?}", it.missing);
    let is: Vec<_> = it.here.iter().map(|it| (&*it.id, &*it.by, it.is.clone())).collect();
    assert_eq!(is[0], ("lm-studio/maker/one", "LM Studio", LocalIs::Untried));
    assert_eq!(is[1], ("llama.cpp/three.gguf", "llama.cpp", LocalIs::Untried));
    assert_eq!(is[2].2, LocalIs::No("It cannot use tools.".into()));

    w.does(act(DoLocal::SetUp("lm-studio/maker/one".into()))).await;
    done(&mut w, "lm-studio/maker/one").await;
    assert_eq!(studio.asked("/api/v1/models/load")[0]["context_length"], 65_536);
    w.does(act(DoLocal::SetUp("llama.cpp/three.gguf".into()))).await;
    let it = done(&mut w, "llama.cpp/three.gguf").await;
    let row = it.here.iter().find(|it| it.by == "llama.cpp").unwrap();
    assert_eq!(row.keeps, 40_000, "as somebody started it");
    let no = w.act(act(DoLocal::Delete("lm-studio/maker/one".into()))).await;
    assert!(matches!(&no, Outcome::No(it) if it.words == "Nova cannot delete it. Do that in LM Studio."), "{no:?}");

    // It was closed and opened again, and would come back with the little it takes by itself.
    studio.now(|it| it.loaded.clear());
    let thread = home.session(&mut w).await;
    w.does(says(thread, "hello", "lm-studio/maker/one")).await;
    w.until_over().await;
    assert_eq!(studio.now(|it| it.loaded.clone()), [("maker/one".to_owned(), 65_536)]);
    assert!(home.log().contains(&format!("here {} no key 65536", studio.url)), "{}", home.log());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_address_is_one_of_this_computer_and_its_key_is_in_no_row() {
    let own = Town::new(Speaks::OpenAi);
    own.now(|it| it.here = vec![Model { keeps: 50_000, ..Model::new("house/four", 0) }]);
    let mut home = Home::new(vec![]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.looks).await;
    let at = |url: &str, key: &str| act(DoLocal::Address { url: url.into(), key: Secret(key.into()) });
    for url in ["https://models.example.com", "http://192.168.1.20:8000"] {
        let no = w.act(at(url, "hush-hush")).await;
        let words = "Only a program on this computer, such as http://127.0.0.1:8000.";
        assert!(matches!(&no, Outcome::No(it) if it.words == words), "{url}: {no:?}");
    }
    w.does(at(&format!("{}/v1", own.url), "hush-hush")).await;
    let it = until(&mut w, "found", |it| !it.here.is_empty()).await;
    assert_eq!((&*it.here[0].id, &*it.here[0].by), ("own/house/four", own.url.trim_start_matches("http://")));
    w.does(act(DoLocal::SetUp("own/house/four".into()))).await;
    done(&mut w, "own/house/four").await;
    assert!(own.now(|it| it.keys.iter().all(|it| it == "hush-hush")));
    let thread = home.session(&mut w).await;
    w.does(says(thread, "hello", "own/house/four")).await;
    w.until_over().await;
    assert!(home.log().contains(&format!("here {} hush-hush 50000", own.url)));

    // Nowhere but in the store of the system, which here is only in memory.
    assert!(!format!("{:?}", w.heard).contains("hush-hush"));
    home.host = None;
    for file in fs::read_dir(home.folder.path()).unwrap().flatten().filter(|it| it.file_name() != "pretend.log") {
        let bytes = fs::read(file.path()).unwrap_or_default();
        assert!(!bytes.windows(9).any(|it| it == b"hush-hush"), "{:?}", file.path());
    }
    let mut w = home.opens().await;
    until(&mut w, "still there", |it| !it.here.is_empty()).await;
    w.does(at("", "")).await;
    until(&mut w, "taken out", |it| it.here.is_empty()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_talk_begins_anew_between_a_model_here_and_one_elsewhere() {
    let mut home = Home::new(vec![Model { keeps: 65_536, ..Model::new("one:9b", 5 * GB) }]);
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.here.is_empty()).await;
    let thread = home.session(&mut w).await;
    let starts = |home: &Home| home.log().lines().filter(|it| it.starts_with("start ")).count();
    let all = [("far", 1), ("far", 1), ("ollama/one:9b", 2), ("ollama/one:9b", 2), ("far", 3)];
    for (turns, (model, times)) in (1..).zip(all) {
        w.does(says(thread, "hello", model)).await;
        let ended = |w: &Seat| w.items().iter().filter(|it| matches!(it.body, Body::Ended(_))).count();
        w.until("the end of the turn", |w| ended(w) == turns).await;
        assert_eq!(starts(&home), times, "{model}: {}", home.log());
    }
    home.town.now(|it| it.here.clear());
    w.does(says(thread, "hello", "ollama/one:9b")).await;
    w.until("the reason", |w| w.all().contains("This model does not answer. Is the program that runs it open?")).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn it_is_told_twice_a_second_at_most_and_to_nobody_but_the_owner() {
    let mut home = Home::new(vec![]);
    home.town.now(|it| it.pace = Duration::from_millis(20));
    let mut w = home.opens().await;
    until(&mut w, "looked", |it| !it.offers.is_empty()).await;
    let mut quiet = here(home.folder.path()).await;
    let before = w.heard.len();
    let began = std::time::Instant::now();
    w.does(act(DoLocal::SetUp(SMALL.into()))).await;
    done(&mut w, MADE).await;
    let told = w.heard[before..].iter().filter(|it| matches!(it, Down::Local(_))).count();
    let most = began.elapsed().as_millis() / 500 + 2;
    assert!(told > 2 && told as u128 <= most, "{told} of {most}");
    quiet.up(&Up::Get { id: 9, get: Get::Agents });
    quiet.until("an answer", |it| it.heard.iter().any(|it| matches!(it, Down::Got { id: 9, .. }))).await;
    assert!(last(&quiet).is_none(), "it did not ask");

    let (house, mut owner) = House::new().await;
    let (_, mut guest) = house.guest(&mut owner, May::Ask, See::All, "Sam").await;
    assert!(matches!(guest.act(act(DoLocal::SetUp(SMALL.into()))).await, Outcome::No(_)));
    guest.up(&Up::Get { id: 5, get: Get::Local });
    guest.until("a no", |it| it.heard.iter().any(|it| matches!(it, Down::Got { id: 5, got: Err(_) }))).await;
    assert!(last(&guest).is_none());
}
